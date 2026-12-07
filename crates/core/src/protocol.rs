//! JSON-lines messages between the app and an Agent. One message per line, UTF-8.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Bumped on any change an older peer cannot read.
pub const PROTOCOL_VERSION: u32 = 1;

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
            "{\"id\":7,\"method\":\"hello\",\"params\":{\"client_version\":\"0.1.0\",\"protocol_version\":1}}\n"
        );
        assert_eq!(decode_line::<ClientMessage>(&line).unwrap(), message);
    }

    #[test]
    fn unknown_method_is_rejected() {
        let result = decode_line::<ClientMessage>("{\"id\":1,\"method\":\"reboot\",\"params\":{}}");

        assert!(result.is_err());
    }
}
