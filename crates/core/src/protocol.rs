//! JSON-lines messages between the app and an Agent. One message per line, UTF-8.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::preset::PresetDefinition;

/// Bumped on any change an older peer cannot read.
pub const PROTOCOL_VERSION: u32 = 7;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ClientMessage {
    pub id: u32,
    #[serde(flatten)]
    pub request: Request,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
#[ts(export)]
pub enum Request {
    Hello(ClientHello),
    /// The Agent's latest sample of the Host.
    Snapshot,
    /// Stops one Leftover: SIGTERM, then SIGKILL when it outlives the grace period.
    Stop(StopRequest),
    PresetStart(PresetStartRequest),
    /// Stops the Preset's whole process group: SIGTERM, then SIGKILL after its grace period.
    PresetStop(PresetName),
    /// Stops the Preset if it runs, then starts it like `preset_start`.
    PresetRestart(PresetStartRequest),
    /// Adds a Preset to `presets.toml`, or replaces one; a running Preset keeps running.
    PresetPut(PresetPutRequest),
    /// Removes a Preset from `presets.toml`; a running Preset keeps running until stopped.
    PresetDelete(PresetName),
    /// Which commands the `package.json` of a folder offers for a Preset; nothing is run.
    RunCommands(RunCommandsRequest),
    /// Answers with the last lines of the Preset's log, then sends each new batch of lines
    /// under the same id until the client closes the connection. The connection carries
    /// nothing else from then on.
    LogTail(LogTailRequest),
    /// Which Leftovers a Sweep would stop, from the latest sample; nothing is stopped.
    SweepPlan(SweepSelection),
    /// Stops the confirmed targets of a plan, each like `stop`.
    Sweep(SweepRequest),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export)]
pub enum SweepSelection {
    /// Every member of each Duplicate group but its newest; only those among `pids`, the members
    /// of the group the user saw, when it is set.
    KeepNewest { pids: Option<Vec<u32>> },
    /// The Leftovers the user checked, with the start times the user saw.
    Checked { targets: Vec<StopRequest> },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SweepRequest {
    /// From a `sweep_plan` reply, so each target is checked against the start time the user saw.
    pub targets: Vec<StopRequest>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PresetName {
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PresetStartRequest {
    pub name: String,
    /// False makes the Agent decline to start while another process holds an expected port,
    /// so the user sees the conflict first; true starts anyway.
    pub is_port_conflict_accepted: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PresetPutRequest {
    /// The Preset being edited, which may be renamed; `None` adds a new one.
    pub original_name: Option<String>,
    pub definition: PresetDefinition,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RunCommandsRequest {
    /// `~/` is the Host user's home folder.
    pub folder: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LogTailRequest {
    pub name: String,
    /// How many of the last lines to send first; the Agent caps it.
    pub lines: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct StopRequest {
    pub pid: u32,
    /// `Server::started_at` from the sample the request is based on; a process with this PID
    /// but another start time is a different process that reused the PID, and is not stopped.
    #[ts(type = "number")]
    pub started_at: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ClientHello {
    pub client_version: String,
    pub protocol_version: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AgentMessage {
    /// Echoes the request id; 0 when the request could not be read.
    pub id: u32,
    #[serde(flatten)]
    pub reply: Reply,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", content = "data", rename_all = "snake_case")]
#[ts(export)]
pub enum Reply {
    Hello(AgentHello),
    Snapshot(Snapshot),
    Stopped(Stopped),
    PresetStarted(PresetStartResult),
    PresetStopped(PresetStopped),
    PresetSaved(PresetName),
    PresetDeleted(PresetName),
    /// Likeliest to start a server first; empty without a readable `package.json`.
    RunCommands(Vec<RunCommand>),
    LogLines(LogLines),
    SweepPlanned(SweepPlan),
    Swept(SweepResult),
    Error(ProtocolError),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AgentHello {
    pub agent_version: String,
    pub protocol_version: u32,
    /// `std::env::consts::OS` of the Host, e.g. `macos`, `linux`.
    pub os: String,
    /// `std::env::consts::ARCH` of the Host, e.g. `aarch64`, `x86_64`.
    pub arch: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Snapshot {
    #[ts(type = "number")]
    pub sampled_at_ms: u64,
    /// The Host user's home folder, for showing working folders as `~/...`.
    pub home: String,
    /// Set when the latest sampling attempt failed; the rest is then the last good sample.
    pub sampling_error: Option<String>,
    /// Every listening process; one row per server, its ports and listening children folded in.
    pub servers: Vec<Server>,
    /// Every Preset defined in `presets.toml`, in file order.
    pub presets: Vec<PresetView>,
    /// Set when `presets.toml` cannot be read; `presets` then keeps the last good definitions.
    pub preset_config_error: Option<String>,
    pub duplicate_groups: Vec<DuplicateGroup>,
    pub summary: MemorySummary,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Server {
    pub pid: u32,
    /// Sorted, without duplicates.
    pub ports: Vec<u16>,
    /// The `ports` that only programs on the Host itself can connect to, sorted.
    pub loopback_only_ports: Vec<u16>,
    /// Resident memory of the process and all its descendants.
    #[ts(type = "number")]
    pub memory_bytes: u64,
    pub cpu_percent: f32,
    /// Seconds since the Unix epoch.
    #[ts(type = "number")]
    pub started_at: u64,
    pub cwd: Option<String>,
    /// Where `cwd` is in a Git repository; `None` outside one, or when it cannot be read.
    pub project: Option<Project>,
    pub command_line: String,
    pub name: String,
    pub role: ServerRole,
    /// The Preset that started it, when `role` is `preset`.
    pub preset: Option<String>,
    /// True only for a Leftover that `stop` accepts: not another user's, nor the Agent or its ancestors.
    pub is_stoppable: bool,
    /// Connections open to its ports when the sample was taken; one that came and went between
    /// two samples is missed, so 0 never proves that nobody uses the server.
    pub connection_count: u32,
    /// When a sample last found a connection, by the Host's clock; `None` when none has since
    /// `watched_since_ms`.
    #[ts(type = "number | null")]
    pub last_connected_at_ms: Option<u64>,
    /// When the Agent first saw the server, by the Host's clock. The Agent forgets it when it
    /// restarts, and knows nothing of the connections before it.
    #[ts(type = "number")]
    pub watched_since_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Project {
    /// The repository's folder name; for a worktree, the one of the repository it is linked to.
    pub repository: String,
    /// The working folder inside the checkout, such as `crates/agent`; `None` at its root.
    pub path: Option<String>,
    /// The first 7 characters of the commit when no branch is checked out; `None` when the
    /// repository keeps it where the Agent cannot read it.
    pub branch: Option<String>,
    pub is_default_branch: bool,
    /// Checked out with `git worktree`, beside the repository's main checkout.
    pub is_worktree: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ServerRole {
    /// Started by the user, outside any Preset.
    Leftover,
    /// Started by a running Preset, or by one of its descendants.
    Preset,
    /// Another user's process, or an app or system service; shown only with "show all".
    Hidden,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PresetView {
    pub definition: PresetDefinition,
    /// False for a run whose Preset was renamed or removed from `presets.toml`; it can still be
    /// stopped, but not started or edited.
    pub is_defined: bool,
    /// Ports its processes actually listen on, sorted.
    pub ports: Vec<u16>,
    pub state: PresetState,
    /// The process group leader while it runs.
    pub pid: Option<u32>,
    /// Resident memory of the whole process tree while it runs.
    #[ts(type = "number")]
    pub memory_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "state", rename_all = "snake_case")]
#[ts(export)]
pub enum PresetState {
    Stopped,
    /// Running, but not every expected port listens yet.
    Starting,
    Running,
    /// `code` is the login shell's exit status (128 + N when the command died of signal N), or
    /// `None` when the wrapper itself was killed and could not record it.
    Exited {
        code: Option<i32>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PresetStartResult {
    pub name: String,
    pub is_started: bool,
    /// Other processes already listening on expected ports; `is_started` is false when there are
    /// any and the request did not accept them.
    pub port_conflicts: Vec<PortConflict>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RunCommand {
    /// The script's name in `package.json`, such as `dev`.
    pub script: String,
    /// Runs the script with the project's own tool, such as `pnpm dev`.
    pub command: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LogLines {
    /// Complete lines, without their line breaks; a line still being written waits for its end.
    pub lines: Vec<String>,
    /// True when the Preset was started again and these lines begin its new log.
    pub is_new_run: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PortConflict {
    pub port: u16,
    pub pid: u32,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SweepPlan {
    /// When the targets were sampled, by the Host's clock.
    #[ts(type = "number")]
    pub sampled_at_ms: u64,
    /// Never a Preset's server, another user's process, or the Agent or its ancestors.
    pub targets: Vec<Server>,
    #[ts(type = "number")]
    pub freed_memory_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SweepResult {
    pub stopped: Vec<Stopped>,
    pub failed: Vec<SweepFailure>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SweepFailure {
    pub pid: u32,
    pub error: ProtocolError,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PresetStopped {
    pub name: String,
    pub outcome: StopOutcome,
}

/// Leftovers on one Host started from the same working folder by the same command, whatever port
/// each was given. One folder can hold several groups.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DuplicateGroup {
    pub cwd: String,
    /// Newest first; the first one is the one "keep the newest" leaves running.
    pub pids: Vec<u32>,
    /// Memory freed by stopping every member but the newest.
    #[ts(type = "number")]
    pub redundant_memory_bytes: u64,
}

/// Memory of the servers the default view shows, split for the summary bar.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MemorySummary {
    pub server_count: u32,
    #[ts(type = "number")]
    pub preset_bytes: u64,
    /// Leftovers, not counting the redundant members of duplicate groups.
    #[ts(type = "number")]
    pub leftover_bytes: u64,
    #[ts(type = "number")]
    pub duplicate_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Stopped {
    pub pid: u32,
    pub outcome: StopOutcome,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum StopOutcome {
    /// Exited within the grace period after SIGTERM.
    Terminated,
    /// Outlived the grace period and was sent SIGKILL.
    Killed,
    /// Had already exited before the stop; nothing was signalled.
    AlreadyExited,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ProtocolError {
    pub code: ProtocolErrorCode,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ProtocolErrorCode {
    InvalidMessage,
    /// The Agent could not read the process table to check the request.
    ProcessTableUnreadable,
    /// No live process has the PID; it may have exited on its own.
    ProcessNotFound,
    /// The PID now belongs to a process with another start time.
    ProcessChanged,
    /// The process belongs to another user.
    NotYourProcess,
    /// The process is the Agent or one of its ancestors.
    AgentProcess,
    /// The process is not a Leftover in the Agent's latest sample.
    NotALeftover,
    /// The operating system refused the signal.
    SignalFailed,
    /// The process outlived SIGKILL's wait too.
    StillRunning,
    /// No Preset in `presets.toml` has that name.
    PresetNotFound,
    PresetAlreadyRunning,
    /// The Preset has no process to stop.
    PresetNotRunning,
    /// Its log file or process could not be created.
    PresetStartFailed,
    /// The name holds characters other than letters, digits, `-`, `_` and `.`, or starts with `.`.
    PresetNameInvalid,
    /// Another Preset already has the name.
    PresetNameTaken,
    PresetCommandEmpty,
    /// The working folder does not exist on the Host.
    PresetFolderMissing,
    /// `presets.toml` does not parse, or keeps Presets in a form the Agent cannot edit without
    /// losing what the user wrote; it is left untouched.
    PresetConfigUneditable,
    /// The log file exists but cannot be read.
    LogUnreadable,
    /// The Agent hit an internal error while answering.
    AgentFailure,
}

pub fn encode_line<T: Serialize>(message: &T) -> serde_json::Result<String> {
    let mut line = serde_json::to_string(message)?;
    line.push('\n');
    Ok(line)
}

pub fn decode_line<'a, T: Deserialize<'a>>(line: &'a str) -> serde_json::Result<T> {
    serde_json::from_str(line.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_hello_wire_format_is_flat_method_and_params() {
        let message = ClientMessage {
            id: 7,
            request: Request::Hello(ClientHello {
                client_version: "0.1.0".into(),
                protocol_version: PROTOCOL_VERSION,
            }),
        };

        let line = encode_line(&message).unwrap();

        assert_eq!(
            line,
            "{\"id\":7,\"method\":\"hello\",\"params\":{\"client_version\":\"0.1.0\",\"protocol_version\":7}}\n"
        );
        assert_eq!(decode_line::<ClientMessage>(&line).unwrap(), message);
    }

    #[test]
    fn snapshot_request_needs_no_params() {
        let message = decode_line::<ClientMessage>("{\"id\":2,\"method\":\"snapshot\"}").unwrap();

        assert_eq!(message.request, Request::Snapshot);
    }

    #[test]
    fn stop_request_carries_the_pid_and_its_sampled_start_time() {
        let message = decode_line::<ClientMessage>(
            "{\"id\":3,\"method\":\"stop\",\"params\":{\"pid\":4242,\"started_at\":1700000000}}",
        )
        .unwrap();

        assert_eq!(
            message.request,
            Request::Stop(StopRequest {
                pid: 4242,
                started_at: 1_700_000_000,
            })
        );
    }

    #[test]
    fn unknown_method_is_rejected() {
        let result = decode_line::<ClientMessage>("{\"id\":1,\"method\":\"reboot\",\"params\":{}}");

        assert!(result.is_err());
    }
}
