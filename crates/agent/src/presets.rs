//! Starts and stops Presets and remembers their runs across Agent restarts.
//!
//! Each Preset runs in a process group of its own, led by a small `/bin/sh` wrapper that runs
//! `$SHELL -lc "<command>"` and writes the exit code to a file. Output goes straight to a log
//! file, so the server neither depends on the Agent's pipes nor dies of SIGPIPE when the Agent
//! restarts; the recorded leader PID and start time let the next Agent own it again.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use leftlit_core::observation::{PresetRun, PresetSample};
use leftlit_core::paths;
use leftlit_core::preset::{
    PresetDefinition, PresetEditError, delete_preset, expand_home, parse_presets, put_preset,
};
use leftlit_core::protocol::{
    PortConflict, PresetPutRequest, PresetStartRequest, PresetStartResult, PresetStopped,
    ProtocolError, ProtocolErrorCode, RunCommand, Snapshot, StopOutcome,
};
use rustix::io::Errno;
use rustix::process::{Pid as GroupId, Signal, kill_process_group, test_kill_process_group};
use serde::{Deserialize, Serialize};

use crate::observe::live_start_time;
use crate::run_commands::read_run_commands;

const PRESET_GRACE: Duration = Duration::from_secs(10);
// Goal: SIGKILL cannot be caught, so this only covers the kernel tearing down a large group.
const KILL_WAIT: Duration = Duration::from_secs(2);
const EXIT_POLL_INTERVAL: Duration = Duration::from_millis(100);
/// A Preset's `env` and command can hold secrets, so a new `presets.toml` is the user's alone.
const NEW_CONFIG_MODE: u32 = 0o600;
const PERMISSION_BITS: u32 = 0o777;
const RUNS_FILE_NAME: &str = "presets.json";
const FALLBACK_SHELL: &str = "/bin/sh";
/// `$0` is the user's shell, `$1` the command, `$2` the exit file. The temporary name keeps a
/// reader from seeing a half-written code.
const WRAPPER_SCRIPT: &str =
    r#""$0" -lc "$1"; code=$?; printf '%s' "$code" > "$2.tmp" && mv "$2.tmp" "$2"; exit "$code""#;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct RecordedRun {
    leader_pid: u32,
    /// 0 when the leader exited before its start time could be read.
    started_at: u64,
    /// The definition it was started with, so a run stays visible and stoppable after the
    /// Preset is renamed or removed from `presets.toml`.
    definition: PresetDefinition,
}

impl RecordedRun {
    fn to_sample_run(&self, read_exit_code: impl FnOnce() -> Option<i32>) -> PresetRun {
        // Constraint: checked before the exit code is read. The leader writes the code and then
        // exits, so the other order can miss the code of a run that ends in between.
        let is_group_alive = group_id(self.leader_pid).is_ok_and(is_group_alive);
        PresetRun {
            leader_pid: self.leader_pid,
            started_at: self.started_at,
            exit_code: read_exit_code(),
            is_group_alive,
        }
    }
}

struct Definitions {
    presets: Vec<PresetDefinition>,
    error: Option<String>,
    /// `None` when the file does not exist.
    modified_at: Option<SystemTime>,
}

pub struct PresetSupervisor {
    config_path: PathBuf,
    runs_path: PathBuf,
    logs_dir: PathBuf,
    exits_dir: PathBuf,
    home: String,
    definitions: Mutex<Definitions>,
    runs: Mutex<BTreeMap<String, RecordedRun>>,
    /// Presets being stopped. Their processes are gone a moment before their run is removed, and
    /// a sample taken in between must not report a server the user stopped as one that exited.
    stopping: Mutex<BTreeSet<String>>,
}

impl PresetSupervisor {
    pub fn new(config_dir: &Path, state_dir: &Path, home: String) -> Self {
        let runs_path = state_dir.join(RUNS_FILE_NAME);
        let supervisor = Self {
            config_path: paths::presets_path(config_dir),
            logs_dir: state_dir.join("logs"),
            exits_dir: state_dir.join("exits"),
            runs: Mutex::new(read_runs(&runs_path)),
            stopping: Mutex::new(BTreeSet::new()),
            runs_path,
            home,
            definitions: Mutex::new(Definitions {
                presets: Vec::new(),
                error: None,
                modified_at: None,
            }),
        };
        supervisor.reload_if_changed();
        supervisor
    }

    /// Rereads `presets.toml` when its modification time changed. A broken file keeps the last
    /// good definitions and reports why.
    pub fn reload_if_changed(&self) {
        let modified_at = fs::metadata(&self.config_path)
            .and_then(|metadata| metadata.modified())
            .ok();
        let mut definitions = lock(&self.definitions);
        if definitions.modified_at == modified_at && modified_at.is_some() {
            return;
        }
        definitions.modified_at = modified_at;
        let text = match fs::read_to_string(&self.config_path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            Err(error) => {
                definitions.error = Some(format!(
                    "cannot read {}: {error}",
                    self.config_path.display()
                ));
                return;
            }
        };
        match parse_presets(&text) {
            Ok(presets) => {
                definitions.presets = presets;
                definitions.error = None;
            }
            Err(error) => definitions.error = Some(error.to_string()),
        }
    }

    /// Defined Presets in file order, then runs whose Preset is no longer defined.
    pub fn samples(&self) -> (Vec<PresetSample>, Option<String>) {
        let definitions = lock(&self.definitions);
        let runs = lock(&self.runs);
        let sample_run = |run: &RecordedRun| {
            let name = &run.definition.name;
            let sampled = run.to_sample_run(|| self.read_exit_code(name));
            let is_stopped = !sampled.is_group_alive && lock(&self.stopping).contains(name);
            (!is_stopped).then_some(sampled)
        };
        let defined = definitions.presets.iter().map(|definition| PresetSample {
            definition: definition.clone(),
            is_defined: true,
            run: runs.get(&definition.name).and_then(sample_run),
        });
        let undefined = runs
            .iter()
            .filter(|(name, _)| {
                !definitions
                    .presets
                    .iter()
                    .any(|definition| &definition.name == *name)
            })
            .filter_map(|(_, run)| {
                Some(PresetSample {
                    definition: run.definition.clone(),
                    is_defined: false,
                    run: Some(sample_run(run)?),
                })
            });
        (
            defined.chain(undefined).collect(),
            definitions.error.clone(),
        )
    }

    /// Blocks only for the spawn. `latest` supplies the listeners checked for port conflicts.
    pub fn start(
        &self,
        request: &PresetStartRequest,
        latest: &Snapshot,
    ) -> Result<PresetStartResult, ProtocolError> {
        let definition = self.definition(&request.name)?;
        let mut runs = lock(&self.runs);
        if runs.get(&request.name).is_some_and(is_alive) {
            return Err(refuse(
                ProtocolErrorCode::PresetAlreadyRunning,
                format!("Preset {:?} is already running", request.name),
            ));
        }
        let port_conflicts = find_port_conflicts(&definition, latest);
        if !port_conflicts.is_empty() && !request.is_port_conflict_accepted {
            return Ok(PresetStartResult {
                name: definition.name,
                is_started: false,
                port_conflicts,
            });
        }
        let run = self.launch(definition.clone())?;
        runs.insert(definition.name.clone(), run);
        self.write_runs(&runs);
        Ok(PresetStartResult {
            name: definition.name,
            is_started: true,
            port_conflicts,
        })
    }

    /// Blocks up to the grace period plus the SIGKILL wait.
    pub fn stop(&self, name: &str) -> Result<PresetStopped, ProtocolError> {
        lock(&self.stopping).insert(name.to_string());
        let result = self.stop_run(name);
        lock(&self.stopping).remove(name);
        result
    }

    fn stop_run(&self, name: &str) -> Result<PresetStopped, ProtocolError> {
        let Some(run) = lock(&self.runs).get(name).cloned() else {
            return Err(refuse(
                ProtocolErrorCode::PresetNotRunning,
                format!("Preset {name:?} has no process to stop"),
            ));
        };
        let outcome = stop_group(&run)?;
        let mut runs = lock(&self.runs);
        // Goal: a start that raced this stop keeps its own record.
        if runs.get(name) == Some(&run) {
            runs.remove(name);
            self.write_runs(&runs);
        }
        drop(runs);
        self.remove_exit_file(name);
        Ok(PresetStopped {
            name: name.to_string(),
            outcome,
        })
    }

    pub fn restart(
        &self,
        request: &PresetStartRequest,
        latest: &Snapshot,
    ) -> Result<PresetStartResult, ProtocolError> {
        self.definition(&request.name)?;
        match self.stop(&request.name) {
            Ok(_) => {}
            Err(error) if error.code == ProtocolErrorCode::PresetNotRunning => {}
            Err(error) => return Err(error),
        }
        self.start(request, latest)
    }

    /// Writes the Preset into `presets.toml`, keeping the rest of the file as it was.
    pub fn put(&self, request: &PresetPutRequest) -> Result<(), ProtocolError> {
        let definition = &request.definition;
        self.edit_config(|text| {
            let edited = put_preset(text, request.original_name.as_deref(), definition)
                .map_err(refuse_edit)?;
            let folder = expand_home(&definition.cwd, &self.home);
            if !Path::new(&folder).is_dir() {
                return Err(refuse(
                    ProtocolErrorCode::PresetFolderMissing,
                    format!("the working folder {folder} does not exist"),
                ));
            }
            Ok(edited)
        })
    }

    pub fn delete(&self, name: &str) -> Result<(), ProtocolError> {
        self.edit_config(|text| delete_preset(text, name).map_err(refuse_edit))
    }

    /// What the `package.json` of the folder offers as a Preset's command.
    pub fn run_commands(&self, folder: &str) -> Vec<RunCommand> {
        let folder = expand_home(folder.trim(), &self.home);
        read_run_commands(Path::new(&folder), Path::new(&self.home))
    }

    pub fn is_running(&self, name: &str) -> bool {
        lock(&self.runs).get(name).is_some_and(is_alive)
    }

    /// The log of a Preset that is defined or has a recorded run.
    pub fn log_path(&self, name: &str) -> Result<PathBuf, ProtocolError> {
        let is_defined = lock(&self.definitions)
            .presets
            .iter()
            .any(|preset| preset.name == name);
        if !is_defined && !lock(&self.runs).contains_key(name) {
            return Err(refuse(
                ProtocolErrorCode::PresetNotFound,
                format!("no Preset is named {name:?}"),
            ));
        }
        Ok(self.logs_dir.join(format!("{name}.log")))
    }

    /// Reads, edits and replaces `presets.toml` in one step, so two edits from the app cannot
    /// lose each other's change, then picks up the result like a hand edit.
    fn edit_config(
        &self,
        edit: impl FnOnce(&str) -> Result<String, ProtocolError>,
    ) -> Result<(), ProtocolError> {
        let definitions = lock(&self.definitions);
        // A symlinked file (dotfiles) is edited where it lives instead of replacing the link.
        let target =
            fs::canonicalize(&self.config_path).unwrap_or_else(|_| self.config_path.clone());
        let uneditable = |what: &str, error: io::Error| {
            refuse(
                ProtocolErrorCode::PresetConfigUneditable,
                format!("cannot {what} {}: {error}", target.display()),
            )
        };
        let text = match fs::read_to_string(&target) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            Err(error) => return Err(uneditable("read", error)),
        };
        let edited = edit(&text)?;
        if let Some(folder) = target.parent() {
            fs::create_dir_all(folder)
                .map_err(|error| uneditable("create the folder of", error))?;
        }
        replace_config(&target, &edited).map_err(|error| uneditable("write", error))?;
        drop(definitions);
        self.reload_if_changed();
        Ok(())
    }

    fn definition(&self, name: &str) -> Result<PresetDefinition, ProtocolError> {
        lock(&self.definitions)
            .presets
            .iter()
            .find(|preset| preset.name == name)
            .cloned()
            .ok_or_else(|| {
                refuse(
                    ProtocolErrorCode::PresetNotFound,
                    format!("no Preset is named {name:?}"),
                )
            })
    }

    fn launch(&self, definition: PresetDefinition) -> Result<RecordedRun, ProtocolError> {
        let start_failed = |what: &str, error: io::Error| {
            refuse(
                ProtocolErrorCode::PresetStartFailed,
                format!("cannot {what} for Preset {:?}: {error}", definition.name),
            )
        };
        let log = self
            .open_fresh_log(&definition.name)
            .map_err(|error| start_failed("open the log file", error))?;
        let log_for_errors = log
            .try_clone()
            .map_err(|error| start_failed("share the log file", error))?;
        fs::create_dir_all(&self.exits_dir)
            .map_err(|error| start_failed("create the exit code folder", error))?;
        self.remove_exit_file(&definition.name);
        let shell = std::env::var("SHELL").unwrap_or_else(|_| FALLBACK_SHELL.to_string());
        let mut child = Command::new("/bin/sh")
            .arg("-c")
            .arg(WRAPPER_SCRIPT)
            .arg(shell)
            .arg(&definition.command)
            .arg(self.exit_path(&definition.name))
            .current_dir(expand_home(&definition.cwd, &self.home))
            .envs(&definition.env)
            .stdin(Stdio::null())
            .stdout(log)
            .stderr(log_for_errors)
            .process_group(0)
            .spawn()
            .map_err(|error| {
                start_failed(&format!("start the command in {}", definition.cwd), error)
            })?;
        let leader_pid = child.id();
        let name = definition.name.clone();
        // Side effect: reaps the leader so it does not linger as a zombie; the exit code comes
        // from the exit file, which also survives an Agent restart.
        thread::spawn(move || {
            if let Err(error) = child.wait() {
                eprintln!("leftlit-agent: waiting for Preset {name:?} failed: {error}");
            }
        });
        Ok(RecordedRun {
            leader_pid,
            // A command that exits at once is still recorded, so it shows as `exited(code)`.
            started_at: live_start_time(leader_pid).unwrap_or(0),
            definition,
        })
    }

    /// Keeps the previous run's log as `<name>.previous.log`.
    fn open_fresh_log(&self, name: &str) -> io::Result<File> {
        fs::create_dir_all(&self.logs_dir)?;
        let current = self.logs_dir.join(format!("{name}.log"));
        match fs::rename(&current, self.logs_dir.join(format!("{name}.previous.log"))) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        File::create(current)
    }

    fn exit_path(&self, name: &str) -> PathBuf {
        self.exits_dir.join(format!("{name}.exit"))
    }

    fn read_exit_code(&self, name: &str) -> Option<i32> {
        fs::read_to_string(self.exit_path(name))
            .ok()
            .and_then(|text| text.trim().parse().ok())
    }

    fn remove_exit_file(&self, name: &str) {
        match fs::remove_file(self.exit_path(name)) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => {
                eprintln!("leftlit-agent: cannot remove the exit code of Preset {name:?}: {error}")
            }
        }
    }

    fn write_runs(&self, runs: &BTreeMap<String, RecordedRun>) {
        let result = serde_json::to_vec_pretty(runs)
            .map_err(io::Error::other)
            .and_then(|bytes| {
                let temporary = self.runs_path.with_extension("json.tmp");
                fs::write(&temporary, bytes)?;
                fs::rename(&temporary, &self.runs_path)
            });
        if let Err(error) = result {
            eprintln!(
                "leftlit-agent: cannot record Preset runs in {}; a restarted Agent will not own them again: {error}",
                self.runs_path.display()
            );
        }
    }
}

/// Replaces the file in one step and keeps its permissions, so a file the user closed to others
/// stays closed.
fn replace_config(target: &Path, text: &str) -> io::Result<()> {
    let mode = match fs::metadata(target) {
        Ok(metadata) => metadata.permissions().mode() & PERMISSION_BITS,
        Err(error) if error.kind() == io::ErrorKind::NotFound => NEW_CONFIG_MODE,
        Err(error) => return Err(error),
    };
    let temporary = target.with_extension("toml.tmp");
    // One left by an interrupted save would keep the permissions it was made with.
    match fs::remove_file(&temporary) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(NEW_CONFIG_MODE)
        .open(&temporary)?;
    file.write_all(text.as_bytes())?;
    file.set_permissions(Permissions::from_mode(mode))?;
    fs::rename(&temporary, target)
}

fn read_runs(path: &Path) -> BTreeMap<String, RecordedRun> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            eprintln!(
                "leftlit-agent: ignoring the unreadable Preset run record {}: {error}",
                path.display()
            );
            BTreeMap::new()
        }),
        Err(error) if error.kind() == io::ErrorKind::NotFound => BTreeMap::new(),
        Err(error) => {
            eprintln!(
                "leftlit-agent: cannot read the Preset run record {}: {error}",
                path.display()
            );
            BTreeMap::new()
        }
    }
}

/// Same rule as the snapshot's: the leader lives, or its shell exited while its group remains.
fn is_alive(run: &RecordedRun) -> bool {
    match live_start_time(run.leader_pid) {
        Some(started_at) => started_at == run.started_at,
        None => group_id(run.leader_pid).is_ok_and(is_group_alive),
    }
}

fn find_port_conflicts(definition: &PresetDefinition, latest: &Snapshot) -> Vec<PortConflict> {
    latest
        .servers
        .iter()
        .filter(|server| server.preset.as_deref() != Some(definition.name.as_str()))
        .flat_map(|server| {
            server
                .ports
                .iter()
                .filter(|port| definition.ports.contains(port))
                .map(|port| PortConflict {
                    port: *port,
                    pid: server.pid,
                    name: server.name.clone(),
                })
        })
        .collect()
}

/// A process group ID cannot be handed to a new process while any member lives, so signalling
/// the group is safe once its leader is gone; a leader PID that now has another start time
/// means the group is long gone and the PID belongs to someone else.
fn stop_group(run: &RecordedRun) -> Result<StopOutcome, ProtocolError> {
    if live_start_time(run.leader_pid).is_some_and(|started_at| started_at != run.started_at) {
        return Ok(StopOutcome::AlreadyExited);
    }
    let group = group_id(run.leader_pid)?;
    if !is_group_alive(group) {
        return Ok(StopOutcome::AlreadyExited);
    }
    if !signal_group(group, Signal::TERM)? || wait_for_group_exit(group, PRESET_GRACE) {
        return Ok(StopOutcome::Terminated);
    }
    if !signal_group(group, Signal::KILL)? {
        return Ok(StopOutcome::Terminated);
    }
    if wait_for_group_exit(group, KILL_WAIT) {
        Ok(StopOutcome::Killed)
    } else {
        Err(refuse(
            ProtocolErrorCode::StillRunning,
            format!(
                "process group {} is still running {KILL_WAIT:?} after SIGKILL",
                run.leader_pid
            ),
        ))
    }
}

fn group_id(leader_pid: u32) -> Result<GroupId, ProtocolError> {
    i32::try_from(leader_pid)
        .ok()
        .and_then(GroupId::from_raw)
        .ok_or_else(|| {
            refuse(
                ProtocolErrorCode::SignalFailed,
                format!("{leader_pid} is not a valid process group ID"),
            )
        })
}

fn is_group_alive(group: GroupId) -> bool {
    test_kill_process_group(group).is_ok()
}

/// False when the group had already exited.
fn signal_group(group: GroupId, signal: Signal) -> Result<bool, ProtocolError> {
    match kill_process_group(group, signal) {
        Ok(()) => Ok(true),
        Err(Errno::SRCH) => Ok(false),
        Err(error) => Err(refuse(
            ProtocolErrorCode::SignalFailed,
            format!("the system refused {signal:?} for process group {group:?}: {error}"),
        )),
    }
}

fn wait_for_group_exit(group: GroupId, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if !is_group_alive(group) {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(EXIT_POLL_INTERVAL);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // A panic while holding the lock leaves plain data behind, which is still usable.
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn refuse_edit(error: PresetEditError) -> ProtocolError {
    let code = match error {
        PresetEditError::UneditableFile(_) => ProtocolErrorCode::PresetConfigUneditable,
        PresetEditError::InvalidName(_) => ProtocolErrorCode::PresetNameInvalid,
        PresetEditError::NameTaken(_) => ProtocolErrorCode::PresetNameTaken,
        PresetEditError::EmptyCommand => ProtocolErrorCode::PresetCommandEmpty,
        PresetEditError::NotFound(_) => ProtocolErrorCode::PresetNotFound,
    };
    refuse(code, error.to_string())
}

fn refuse(code: ProtocolErrorCode, message: String) -> ProtocolError {
    ProtocolError { code, message }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use leftlit_core::protocol::MemorySummary;

    use super::*;

    fn empty_snapshot() -> Snapshot {
        Snapshot {
            sampled_at_ms: 1,
            home: String::new(),
            sampling_error: None,
            servers: Vec::new(),
            presets: Vec::new(),
            preset_config_error: None,
            duplicate_groups: Vec::new(),
            summary: MemorySummary {
                server_count: 0,
                preset_bytes: 0,
                leftover_bytes: 0,
                duplicate_bytes: 0,
            },
        }
    }

    #[test]
    fn a_preset_the_user_stops_is_never_sampled_as_exited() {
        let config = tempfile::tempdir().unwrap();
        let state = tempfile::tempdir().unwrap();
        let home = config.path().display().to_string();
        fs::write(
            paths::presets_path(config.path()),
            "[[preset]]\nname = \"web\"\ncommand = \"sleep 30\"\ncwd = \"~/\"\n",
        )
        .unwrap();
        let supervisor = PresetSupervisor::new(config.path(), state.path(), home);
        let request = PresetStartRequest {
            name: "web".into(),
            is_port_conflict_accepted: false,
        };
        assert!(
            supervisor
                .start(&request, &empty_snapshot())
                .unwrap()
                .is_started
        );
        let is_stopped = AtomicBool::new(false);

        let exited_samples = thread::scope(|scope| {
            let sampling = scope.spawn(|| {
                let mut exited = 0;
                while !is_stopped.load(Ordering::Relaxed) {
                    let (presets, _) = supervisor.samples();
                    exited += presets
                        .iter()
                        .filter_map(|preset| preset.run.as_ref())
                        .filter(|run| !run.is_group_alive)
                        .count();
                }
                exited
            });
            let stopped = supervisor.stop("web");
            is_stopped.store(true, Ordering::Relaxed);
            stopped.unwrap();
            sampling.join().unwrap()
        });

        assert_eq!(exited_samples, 0);
        assert!(supervisor.samples().0[0].run.is_none());
    }
}
