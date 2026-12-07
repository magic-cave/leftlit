use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

use leftlit_core::protocol::{
    AgentHello, AgentMessage, ClientHello, ClientMessage, PROTOCOL_VERSION, ProtocolError, Reply,
    Request, decode_line, encode_line,
};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;

const CONNECT_RETRY_INTERVAL: Duration = Duration::from_millis(100);
const HELLO_REQUEST_ID: u32 = 1;

#[derive(Debug, thiserror::Error)]
pub enum AgentClientError {
    #[error("cannot connect to the Agent socket {path}: {source}")]
    Connect { path: String, source: io::Error },
    #[error("the Agent connection failed: {0}")]
    Io(#[from] io::Error),
    #[error("the Agent closed the connection before answering")]
    Closed,
    #[error("cannot read the Agent's reply: {0}")]
    Decode(#[from] serde_json::Error),
    #[error("the Agent rejected the request: {0:?}")]
    Rejected(ProtocolError),
    #[error("the Agent did not answer within {0:?}")]
    Timeout(Duration),
}

/// Keeps retrying while a freshly started Agent opens its socket.
pub async fn connect_local(
    socket: &Path,
    timeout: Duration,
) -> Result<UnixStream, AgentClientError> {
    let deadline = Instant::now() + timeout;
    loop {
        match UnixStream::connect(socket).await {
            Ok(stream) => return Ok(stream),
            Err(_) if Instant::now() < deadline => tokio::time::sleep(CONNECT_RETRY_INTERVAL).await,
            Err(source) => {
                return Err(AgentClientError::Connect {
                    path: socket.display().to_string(),
                    source,
                });
            }
        }
    }
}

/// Works over any byte stream, so a local socket and an SSH bridge share this code.
pub async fn greet<S>(stream: S) -> Result<AgentHello, AgentClientError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let (reader, mut writer) = tokio::io::split(stream);
    let request = ClientMessage {
        id: HELLO_REQUEST_ID,
        request: Request::Hello(ClientHello {
            client_version: env!("CARGO_PKG_VERSION").to_string(),
            protocol_version: PROTOCOL_VERSION,
        }),
    };
    writer.write_all(encode_line(&request)?.as_bytes()).await?;

    let mut line = String::new();
    if BufReader::new(reader).read_line(&mut line).await? == 0 {
        return Err(AgentClientError::Closed);
    }
    match decode_line::<AgentMessage>(&line)?.reply {
        Reply::Hello(hello) => Ok(hello),
        Reply::Error(error) => Err(AgentClientError::Rejected(error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use leftlit_core::protocol::ProtocolErrorCode;

    async fn greet_against(agent_line: &str) -> Result<AgentHello, AgentClientError> {
        let (client, agent) = tokio::io::duplex(1024);
        let agent_line = agent_line.to_string();
        let agent_task = tokio::spawn(async move {
            let (reader, mut writer) = tokio::io::split(agent);
            let mut request = String::new();
            BufReader::new(reader)
                .read_line(&mut request)
                .await
                .unwrap();
            writer.write_all(agent_line.as_bytes()).await.unwrap();
            request
        });

        let result = greet(client).await;
        let request = agent_task.await.unwrap();
        assert!(request.contains("\"method\":\"hello\""));
        result
    }

    #[tokio::test]
    async fn returns_the_agent_hello() {
        let hello = AgentHello {
            agent_version: "9.9.9".into(),
            protocol_version: PROTOCOL_VERSION,
            os: "linux".into(),
            arch: "x86_64".into(),
        };
        let line = encode_line(&AgentMessage {
            id: 1,
            reply: Reply::Hello(hello.clone()),
        })
        .unwrap();

        assert_eq!(greet_against(&line).await.unwrap(), hello);
    }

    #[tokio::test]
    async fn surfaces_a_protocol_error() {
        let error = ProtocolError {
            code: ProtocolErrorCode::InvalidMessage,
            message: "bad".into(),
        };
        let line = encode_line(&AgentMessage {
            id: 1,
            reply: Reply::Error(error.clone()),
        })
        .unwrap();

        let result = greet_against(&line).await;

        assert!(matches!(result, Err(AgentClientError::Rejected(rejected)) if rejected == error));
    }

    #[tokio::test]
    async fn fails_when_the_agent_hangs_up() {
        let (client, agent) = tokio::io::duplex(1024);
        drop(agent);

        assert!(greet(client).await.is_err());
    }
}
