//! Samples this Host: TCP listeners plus the process table, every few seconds.

mod library;
mod procfs;

use std::time::{SystemTime, UNIX_EPOCH};

use leftlit_core::classify::build_snapshot;
use leftlit_core::observation::{
    HostSample, ListenerSocket, ListenerSource, ListenerSourceError, ProcessSample,
};
use leftlit_core::protocol::Snapshot;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

pub use library::LibraryListeners;
pub use procfs::ProcListeners;

/// The listener library everywhere; on Linux, the `/proc` reader takes over when the library fails.
pub fn listeners_for_this_host() -> Box<dyn ListenerSource> {
    if cfg!(target_os = "linux") {
        Box::new(FallbackListeners {
            primary: Box::new(LibraryListeners),
            fallback: Box::new(ProcListeners::default()),
        })
    } else {
        Box::new(LibraryListeners)
    }
}

struct FallbackListeners {
    primary: Box<dyn ListenerSource>,
    fallback: Box<dyn ListenerSource>,
}

impl ListenerSource for FallbackListeners {
    fn list_listeners(&self) -> Result<Vec<ListenerSocket>, ListenerSourceError> {
        self.primary.list_listeners().or_else(|primary_error| {
            self.fallback.list_listeners().map_err(|fallback_error| {
                format!("listener library failed ({primary_error}); /proc fallback failed ({fallback_error})").into()
            })
        })
    }
}

pub struct Sampler {
    system: System,
    listeners: Box<dyn ListenerSource>,
    home: String,
    current_uid: u32,
}

#[derive(Debug, thiserror::Error)]
pub enum SamplerError {
    #[error("cannot read the process table: {0}")]
    System(String),
    #[error("cannot tell which user the Agent runs as")]
    UnknownUser,
}

impl Sampler {
    pub fn new(listeners: Box<dyn ListenerSource>, home: String) -> Result<Self, SamplerError> {
        let mut system = new_system()?;
        let current_uid = current_user_id(&mut system)?;
        Ok(Self {
            system,
            listeners,
            home,
            current_uid,
        })
    }

    pub fn sample(&mut self) -> Result<Snapshot, ListenerSourceError> {
        let sockets = self.listeners.list_listeners()?;
        self.refresh_processes(&sockets);
        Ok(build_snapshot(&HostSample {
            sampled_at_ms: now_ms(),
            home: self.home.clone(),
            current_uid: self.current_uid,
            agent_lineage: agent_lineage(&self.system),
            processes: self.process_samples(),
            sockets,
        }))
    }

    /// Goal: keep a 2-second loop cheap — every process gets memory and CPU, only listeners
    /// get the costlier owner, working folder and command line.
    fn refresh_processes(&mut self, sockets: &[ListenerSocket]) {
        self.system.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing().with_memory().with_cpu(),
        );
        let listener_pids: Vec<Pid> = sockets
            .iter()
            .map(|socket| Pid::from_u32(socket.pid))
            .collect();
        self.system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&listener_pids),
            false,
            ProcessRefreshKind::nothing()
                .with_user(UpdateKind::Always)
                .with_cwd(UpdateKind::Always)
                .with_cmd(UpdateKind::Always),
        );
    }

    fn process_samples(&self) -> Vec<ProcessSample> {
        self.system
            .processes()
            .values()
            .map(|process| ProcessSample {
                pid: process.pid().as_u32(),
                parent_pid: process.parent().map(Pid::as_u32),
                uid: process.user_id().map(|uid| **uid),
                memory_bytes: process.memory(),
                cpu_percent: process.cpu_usage(),
                started_at: process.start_time(),
                cwd: process.cwd().map(|cwd| cwd.to_string_lossy().into_owned()),
                command_line: join_command(process.cmd()),
                name: process.name().to_string_lossy().into_owned(),
            })
            .collect()
    }
}

pub fn new_system() -> Result<System, SamplerError> {
    System::new().map_err(|error| SamplerError::System(error.to_string()))
}

/// The user the Agent runs as; only that user's processes may be stopped.
pub fn current_user_id(system: &mut System) -> Result<u32, SamplerError> {
    let current_pid = Pid::from_u32(std::process::id());
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[current_pid]),
        false,
        ProcessRefreshKind::nothing().with_user(UpdateKind::Always),
    );
    system
        .process(current_pid)
        .and_then(|process| process.user_id())
        .map(|uid| **uid)
        .ok_or(SamplerError::UnknownUser)
}

/// The Agent's PID and its ancestors', read from a process table refreshed for every process.
pub fn agent_lineage(system: &System) -> Vec<u32> {
    let current_pid = Pid::from_u32(std::process::id());
    let mut lineage = vec![current_pid.as_u32()];
    let mut next = system
        .process(current_pid)
        .and_then(sysinfo::Process::parent);
    while let Some(pid) = next.filter(|pid| !lineage.contains(&pid.as_u32())) {
        lineage.push(pid.as_u32());
        next = system.process(pid).and_then(sysinfo::Process::parent);
    }
    lineage
}

fn join_command(parts: &[std::ffi::OsString]) -> String {
    parts
        .iter()
        .map(|part| part.to_string_lossy())
        .collect::<Vec<_>>()
        .join(" ")
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}
