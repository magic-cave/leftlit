//! What an Agent reads from its Host before classifying it. The Agent fills these in;
//! core never calls the operating system.

use std::error::Error;
use std::net::SocketAddr;

use crate::preset::PresetDefinition;
use crate::protocol::Project;

/// One TCP socket in the LISTEN state and the process that owns it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListenerSocket {
    pub pid: u32,
    pub port: u16,
    /// Bound to a loopback address, so nothing outside the Host can connect to it.
    pub is_loopback: bool,
}

impl ListenerSocket {
    pub fn new(pid: u32, address: SocketAddr) -> Self {
        Self {
            pid,
            port: address.port(),
            // An IPv6 socket bound to an IPv4 address reports it as `::ffff:127.0.0.1`.
            is_loopback: address.ip().to_canonical().is_loopback(),
        }
    }
}

/// One established TCP connection, as the process at one of its ends sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TcpConnection {
    pub pid: u32,
    pub local: SocketAddr,
    /// `None` when the Host only tells that the process has a connection on `local`, not to whom.
    pub peer: Option<SocketAddr>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TcpSockets {
    pub listeners: Vec<ListenerSocket>,
    /// At least every connection on a port in `listeners`; others may be among them.
    pub connections: Vec<TcpConnection>,
}

pub type ListenerSourceError = Box<dyn Error + Send + Sync>;

/// Lists the Host's TCP listeners and the connections to them. Kept behind this seam because the
/// listener library has a single maintainer; Linux also has a `/proc` implementation to fall
/// back on.
pub trait ListenerSource: Send {
    fn list_sockets(&self) -> Result<TcpSockets, ListenerSourceError>;
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProcessSample {
    pub pid: u32,
    pub parent_pid: Option<u32>,
    /// `None` when the Agent may not read the owner.
    pub uid: Option<u32>,
    /// Resident set size of this process alone.
    pub memory_bytes: u64,
    pub cpu_percent: f32,
    /// Seconds since the Unix epoch.
    pub started_at: u64,
    /// `None` when the Agent may not read it, as for other users' processes.
    pub cwd: Option<String>,
    /// Read for listeners only; `None` when `cwd` is in no repository the Agent can read.
    pub project: Option<Project>,
    pub command_line: String,
    /// The file name of the first command-line argument: the program the process was started
    /// as, which outlives an executable renamed to a version number. `None` when the command
    /// line is unreadable, as for processes that do not listen.
    pub program_name: Option<String>,
    pub name: String,
    /// Read for listeners only, to tell which Preset's process group they are in.
    pub process_group: Option<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HostSample {
    pub sampled_at_ms: u64,
    pub home: String,
    pub current_uid: u32,
    /// The Agent's PID followed by its ancestors'; none of them may be stopped.
    pub agent_lineage: Vec<u32>,
    pub sockets: Vec<ListenerSocket>,
    pub connections: Vec<TcpConnection>,
    /// Every process on the Host, so children can be found for memory totals.
    pub processes: Vec<ProcessSample>,
    pub presets: Vec<PresetSample>,
    pub preset_config_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PresetSample {
    pub definition: PresetDefinition,
    /// False for a recorded run whose Preset is no longer in `presets.toml`.
    pub is_defined: bool,
    /// The last start the Agent recorded; `None` when stopped or never started.
    pub run: Option<PresetRun>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PresetRun {
    /// Also the process group ID: the leader is started in a group of its own.
    pub leader_pid: u32,
    /// Tells the leader from a later process that reused its PID.
    pub started_at: u64,
    /// Written by the leader when the command exits; `None` while it runs or when it was killed.
    pub exit_code: Option<i32>,
    /// Whether any process is still in the group, which outlives a leader whose shell exited.
    pub is_group_alive: bool,
}
