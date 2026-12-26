//! Samples this Host: TCP listeners, the connections to them and the process table, every few seconds.

mod library;
mod lsof;
mod procfs;

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use leftlit_core::classify::build_snapshot;
use leftlit_core::connection_history::ConnectionHistory;
use leftlit_core::observation::{
    HostSample, ListenerSocket, ListenerSource, ListenerSourceError, ProcessSample, TcpSockets,
};
use leftlit_core::protocol::Snapshot;
use sysinfo::{
    Pid, Process, ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, System, UpdateKind,
};

use crate::presets::PresetSupervisor;
use crate::project::BackgroundProjects;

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
    fn list_sockets(&self) -> Result<TcpSockets, ListenerSourceError> {
        self.primary.list_sockets().or_else(|primary_error| {
            self.fallback.list_sockets().map_err(|fallback_error| {
                format!("listener library failed ({primary_error}); /proc fallback failed ({fallback_error})").into()
            })
        })
    }
}

pub struct Sampler {
    system: System,
    listeners: Box<dyn ListenerSource>,
    connection_history: ConnectionHistory,
    presets: Arc<PresetSupervisor>,
    projects: BackgroundProjects,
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
    pub fn new(
        listeners: Box<dyn ListenerSource>,
        presets: Arc<PresetSupervisor>,
        home: String,
    ) -> Result<Self, SamplerError> {
        let mut system = new_system()?;
        let current_uid = current_user_id(&mut system)?;
        Ok(Self {
            system,
            listeners,
            connection_history: ConnectionHistory::default(),
            presets,
            projects: BackgroundProjects::new(&home),
            home,
            current_uid,
        })
    }

    pub fn sample(&mut self) -> Result<Snapshot, ListenerSourceError> {
        let TcpSockets {
            listeners: sockets,
            connections,
        } = self.listeners.list_sockets()?;
        self.refresh_processes(&sockets);
        self.presets.reload_if_changed();
        let (presets, preset_config_error) = self.presets.samples();
        let mut snapshot = build_snapshot(&HostSample {
            sampled_at_ms: now_ms(),
            home: self.home.clone(),
            current_uid: self.current_uid,
            agent_lineage: agent_lineage(&self.system),
            processes: self.process_samples(&sockets),
            sockets,
            connections,
            presets,
            preset_config_error,
        });
        self.connection_history.carry_over(&mut snapshot.servers);
        Ok(snapshot)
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

    fn process_samples(&mut self, sockets: &[ListenerSocket]) -> Vec<ProcessSample> {
        let listener_pids: HashSet<u32> = sockets.iter().map(|socket| socket.pid).collect();
        let mut processes: Vec<ProcessSample> = whole_processes(&self.system)
            .map(|process| process_sample(process, listener_pids.contains(&process.pid().as_u32())))
            .collect();
        let listener_folders: HashSet<String> = processes
            .iter()
            .filter(|process| listener_pids.contains(&process.pid))
            .filter_map(|process| process.cwd.clone())
            .collect();
        let projects = self.projects.read(listener_folders);
        for process in &mut processes {
            process.project = process
                .cwd
                .as_ref()
                .and_then(|cwd| projects.get(cwd))
                .cloned();
        }
        processes
    }
}

/// Owner, working folder and command line are read only for listeners; see `refresh_processes`.
/// The project is filled in afterwards, once for each working folder.
fn process_sample(process: &Process, is_listener: bool) -> ProcessSample {
    ProcessSample {
        pid: process.pid().as_u32(),
        parent_pid: process.parent().map(Pid::as_u32),
        uid: process.user_id().map(|uid| **uid),
        memory_bytes: process.memory(),
        cpu_percent: process.cpu_usage(),
        started_at: process.start_time(),
        cwd: process.cwd().map(|cwd| cwd.to_string_lossy().into_owned()),
        project: None,
        command_line: join_command(process.cmd()),
        program_name: program_name(process.cmd()),
        name: process.name().to_string_lossy().into_owned(),
        process_group: is_listener
            .then(|| process_group_of(process.pid().as_u32()))
            .flatten(),
    }
}

/// Linux lists each thread as a process of its own; counted as children, a server's threads
/// would multiply its memory.
fn whole_processes(system: &System) -> impl Iterator<Item = &Process> {
    system
        .processes()
        .values()
        .filter(|process| process.thread_kind().is_none())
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

/// `None` once the process has exited.
fn process_group_of(pid: u32) -> Option<u32> {
    let pid = rustix::process::Pid::from_raw(i32::try_from(pid).ok()?)?;
    let group = rustix::process::getpgid(Some(pid)).ok()?;
    u32::try_from(group.as_raw_nonzero().get()).ok()
}

/// The start time of a live, non-zombie process, read fresh; `None` when there is none.
pub fn live_start_time(pid: u32) -> Option<u64> {
    let mut system = match new_system() {
        Ok(system) => system,
        Err(error) => {
            eprintln!("leftlit-agent: cannot check whether PID {pid} lives: {error}");
            return None;
        }
    };
    let pid = Pid::from_u32(pid);
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing(),
    );
    system
        .process(pid)
        .filter(|process| process.status() != ProcessStatus::Zombie)
        .map(Process::start_time)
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

/// Read from the first argument rather than the joined command line, which cannot be split
/// back when a path or a title such as `Paseo Daemon` holds a space.
fn program_name(parts: &[std::ffi::OsString]) -> Option<String> {
    let first = parts.first()?;
    let file_name = std::path::Path::new(first).file_name()?;
    Some(file_name.to_string_lossy().into_owned())
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn threads_are_not_counted_as_processes() {
        let parked: Vec<_> = (0..3)
            .map(|_| {
                std::thread::spawn(|| std::thread::park_timeout(std::time::Duration::from_secs(5)))
            })
            .collect();
        let own_pid = std::process::id();
        let thread_ids: Vec<u32> = std::fs::read_dir("/proc/self/task")
            .unwrap()
            .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok())
            .filter(|tid| *tid != own_pid)
            .collect();
        let mut system = new_system().unwrap();
        system.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing(),
        );

        let pids: HashSet<u32> = whole_processes(&system)
            .map(|process| process.pid().as_u32())
            .collect();

        assert!(pids.contains(&own_pid));
        assert!(!thread_ids.is_empty());
        assert!(
            thread_ids.iter().all(|tid| !pids.contains(tid)),
            "{thread_ids:?}"
        );
        for thread in parked {
            thread.thread().unpark();
            thread.join().unwrap();
        }
    }

    mod program_name {
        use super::*;
        use std::os::unix::process::CommandExt;
        use std::process::{Child, Command};

        struct Running(Child);

        impl Drop for Running {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }

        /// Starts `sleep` under another first argument, as a launcher or a process title would.
        fn sampled_as(first_argument: &str) -> ProcessSample {
            let child = Running(
                Command::new("sleep")
                    .arg0(first_argument)
                    .arg("30")
                    .spawn()
                    .unwrap(),
            );
            let pid = Pid::from_u32(child.0.id());
            let mut system = new_system().unwrap();
            // Until `exec` completes, the child still carries this test binary's command line.
            for _ in 0..200 {
                system.refresh_processes_specifics(
                    ProcessesToUpdate::Some(&[pid]),
                    true,
                    ProcessRefreshKind::nothing().with_cmd(UpdateKind::Always),
                );
                let process = system.process(pid).unwrap();
                if process.cmd().first().map(std::ffi::OsString::as_os_str)
                    == Some(std::ffi::OsStr::new(first_argument))
                {
                    return process_sample(process, true);
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            panic!("PID {pid} never ran as {first_argument}");
        }

        #[test]
        fn is_the_file_name_of_the_first_argument_even_when_its_path_holds_a_space() {
            let sample = sampled_as("/home/me/my tools/claude");

            assert_eq!(sample.program_name.as_deref(), Some("claude"));
        }

        #[test]
        fn keeps_a_process_title_that_holds_a_space_whole() {
            let sample = sampled_as("Paseo Daemon");

            assert_eq!(sample.program_name.as_deref(), Some("Paseo Daemon"));
        }
    }
}
