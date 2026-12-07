//! Stops one Leftover: SIGTERM to that process alone, then SIGKILL when it outlives the grace
//! period. Its process group is left alone, since a group of unknown origin may hold a terminal
//! or an IDE.

use std::thread;
use std::time::{Duration, Instant};

use leftlit_core::classify::{StopRefusal, stop_refusal};
use leftlit_core::protocol::{
    ProtocolError, ProtocolErrorCode, ServerRole, Snapshot, StopOutcome, StopRequest, Stopped,
    SweepFailure, SweepRequest, SweepResult,
};
use sysinfo::{
    Pid, Process, ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, Signal, System, UpdateKind,
};

use crate::observe::{SamplerError, agent_lineage, current_user_id, new_system};

const LEFTOVER_GRACE: Duration = Duration::from_secs(5);
// Goal: SIGKILL cannot be caught, so this only covers the kernel tearing down a large process.
const KILL_WAIT: Duration = Duration::from_secs(2);
const EXIT_POLL_INTERVAL: Duration = Duration::from_millis(100);

/// Blocks for up to [`LEFTOVER_GRACE`] plus [`KILL_WAIT`]; run it off the async workers.
/// `latest` is the Agent's latest sample; only a Leftover in it may be stopped here.
pub fn stop_leftover(request: &StopRequest, latest: &Snapshot) -> Result<Stopped, ProtocolError> {
    let mut system = new_system().map_err(unreadable_table)?;
    let current_uid = current_user_id(&mut system).map_err(unreadable_table)?;
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    let pid = Pid::from_u32(request.pid);
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing().with_user(UpdateKind::Always),
    );
    let target = system
        .process(pid)
        .filter(|process| process.status() != ProcessStatus::Zombie)
        .ok_or_else(|| {
            refuse(
                ProtocolErrorCode::ProcessNotFound,
                format!("no running process has PID {pid}"),
            )
        })?;
    let lineage = agent_lineage(&system);
    if let Some(refusal) = stop_refusal(
        request.pid,
        target.user_id().map(|uid| **uid),
        current_uid,
        &lineage,
    ) {
        return Err(refused(refusal, pid));
    }
    if !is_sampled_leftover(latest, request.pid) {
        return Err(refuse(
            ProtocolErrorCode::NotALeftover,
            format!("PID {pid} is not a Leftover in the latest sample"),
        ));
    }
    if target.start_time() != request.started_at {
        return Err(refuse(
            ProtocolErrorCode::ProcessChanged,
            format!(
                "PID {pid} started at {} but the request expects {}; another process reused the PID",
                target.start_time(),
                request.started_at
            ),
        ));
    }

    if send_signal(&mut system, request, Signal::Term)? == Delivery::AlreadyExited
        || wait_for_exit(&mut system, request, LEFTOVER_GRACE)
    {
        return Ok(stopped(request, StopOutcome::Terminated));
    }
    if send_signal(&mut system, request, Signal::Kill)? == Delivery::AlreadyExited {
        return Ok(stopped(request, StopOutcome::Terminated));
    }
    if wait_for_exit(&mut system, request, KILL_WAIT) {
        Ok(stopped(request, StopOutcome::Killed))
    } else {
        Err(refuse(
            ProtocolErrorCode::StillRunning,
            format!("PID {pid} is still running {KILL_WAIT:?} after SIGKILL"),
        ))
    }
}

fn is_sampled_leftover(latest: &Snapshot, pid: u32) -> bool {
    latest
        .servers
        .iter()
        .any(|server| server.pid == pid && server.role == ServerRole::Leftover)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Delivery {
    Sent,
    AlreadyExited,
}

/// Stops every target at once, so the whole Sweep takes one grace period rather than one each.
pub fn sweep(request: &SweepRequest, latest: &Snapshot) -> SweepResult {
    let outcomes: Vec<(u32, Result<Stopped, ProtocolError>)> = thread::scope(|scope| {
        let handles: Vec<_> = request
            .targets
            .iter()
            .map(|target| (target.pid, scope.spawn(|| stop_leftover(target, latest))))
            .collect();
        handles
            .into_iter()
            .map(|(pid, handle)| {
                let outcome = handle.join().unwrap_or_else(|_| {
                    Err(refuse(
                        ProtocolErrorCode::AgentFailure,
                        format!("stopping PID {pid} panicked"),
                    ))
                });
                (pid, outcome)
            })
            .collect()
    });
    let mut result = SweepResult {
        stopped: Vec::new(),
        failed: Vec::new(),
    };
    for (pid, outcome) in outcomes {
        match outcome {
            Ok(stopped) => result.stopped.push(stopped),
            Err(error) => result.failed.push(SweepFailure { pid, error }),
        }
    }
    result
}

/// A send that fails because the process exited in the meantime is not a refusal: the process
/// is gone, which is what the stop wanted.
fn send_signal(
    system: &mut System,
    request: &StopRequest,
    signal: Signal,
) -> Result<Delivery, ProtocolError> {
    let pid = Pid::from_u32(request.pid);
    let Some(target) = same_process(system, request) else {
        return Ok(Delivery::AlreadyExited);
    };
    match target.kill_with(signal) {
        Some(true) => return Ok(Delivery::Sent),
        Some(false) => {}
        None => {
            return Err(refuse(
                ProtocolErrorCode::SignalFailed,
                format!("{signal:?} does not exist on this platform"),
            ));
        }
    }
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing(),
    );
    if same_process(system, request).is_none() {
        return Ok(Delivery::AlreadyExited);
    }
    Err(refuse(
        ProtocolErrorCode::SignalFailed,
        format!("the system refused {signal:?} for PID {pid}"),
    ))
}

/// True once the process is gone, a zombie, or replaced by another process with its PID.
fn wait_for_exit(system: &mut System, request: &StopRequest, timeout: Duration) -> bool {
    let pid = Pid::from_u32(request.pid);
    let deadline = Instant::now() + timeout;
    loop {
        system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[pid]),
            true,
            ProcessRefreshKind::nothing(),
        );
        if same_process(system, request).is_none() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(EXIT_POLL_INTERVAL);
    }
}

fn same_process<'a>(system: &'a System, request: &StopRequest) -> Option<&'a Process> {
    system
        .process(Pid::from_u32(request.pid))
        .filter(|process| {
            process.status() != ProcessStatus::Zombie && process.start_time() == request.started_at
        })
}

fn stopped(request: &StopRequest, outcome: StopOutcome) -> Stopped {
    Stopped {
        pid: request.pid,
        outcome,
    }
}

fn refused(refusal: StopRefusal, pid: Pid) -> ProtocolError {
    match refusal {
        StopRefusal::OtherUser => refuse(
            ProtocolErrorCode::NotYourProcess,
            format!("PID {pid} belongs to another user"),
        ),
        StopRefusal::AgentLineage => refuse(
            ProtocolErrorCode::AgentProcess,
            format!("PID {pid} is the Agent or one of its ancestors"),
        ),
    }
}

fn unreadable_table(error: SamplerError) -> ProtocolError {
    refuse(ProtocolErrorCode::ProcessTableUnreadable, error.to_string())
}

fn refuse(code: ProtocolErrorCode, message: String) -> ProtocolError {
    ProtocolError { code, message }
}
