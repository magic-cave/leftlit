//! JSON-lines messages between the app and an Agent. One message per line, UTF-8.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Bumped on any change an older peer cannot read.
pub const PROTOCOL_VERSION: u32 = 2;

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
    pub duplicate_groups: Vec<DuplicateGroup>,
    pub summary: MemorySummary,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Server {
    pub pid: u32,
    /// Sorted, without duplicates.
    pub ports: Vec<u16>,
    /// Resident memory of the process and all its descendants.
    #[ts(type = "number")]
    pub memory_bytes: u64,
    pub cpu_percent: f32,
    /// Seconds since the Unix epoch.
    #[ts(type = "number")]
    pub started_at: u64,
    pub cwd: Option<String>,
    pub command_line: String,
    pub name: String,
    pub role: ServerRole,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ServerRole {
    /// Started by the user, outside any Preset.
    Leftover,
    /// Another user's process, or an app or system service; shown only with "show all".
    Hidden,
}

/// Leftovers on one Host started from the same working folder.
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
pub struct ProtocolError {
    pub code: ProtocolErrorCode,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ProtocolErrorCode {
    InvalidMessage,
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
            "{\"id\":7,\"method\":\"hello\",\"params\":{\"client_version\":\"0.1.0\",\"protocol_version\":2}}\n"
        );
        assert_eq!(decode_line::<ClientMessage>(&line).unwrap(), message);
    }

    #[test]
    fn snapshot_request_needs_no_params() {
        let message = decode_line::<ClientMessage>("{\"id\":2,\"method\":\"snapshot\"}").unwrap();

        assert_eq!(message.request, Request::Snapshot);
    }

    #[test]
    fn unknown_method_is_rejected() {
        let result = decode_line::<ClientMessage>("{\"id\":1,\"method\":\"reboot\",\"params\":{}}");

        assert!(result.is_err());
    }
}
