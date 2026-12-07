use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

use leftlit_core::protocol::{
    AgentHello, AgentMessage, ClientHello, ClientMessage, PROTOCOL_VERSION, ProtocolError, Reply,
    Request, Snapshot, decode_line, encode_line,
};
use tokio::io::{
    AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader, ReadHalf, WriteHalf,
};
use tokio::net::UnixStream;

const CONNECT_RETRY_INTERVAL: Duration = Duration::from_millis(100);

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
    #[error("the Agent answered request {expected} with {actual:?}")]
    UnexpectedReply {
        expected: u32,
        actual: Box<AgentMessage>,
    },
    #[error("the Agent did not answer within {0:?}")]
    Timeout(Duration),
    #[error("cannot start the bridge command: {0}")]
    Spawn(io::Error),
    /// The bridge command (`ssh <alias> leftlit-agent bridge`) ended before the Agent greeted.
    #[error("{cause} (bridge exit code {exit_code:?}: {stderr})")]
    Bridge {
        exit_code: Option<i32>,
        stderr: String,
        cause: Box<AgentClientError>,
    },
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

/// One greeted connection to an Agent. Works over any byte stream, so a local socket and an
/// SSH bridge share this code.
pub struct AgentSession<S> {
    reader: BufReader<ReadHalf<S>>,
    writer: WriteHalf<S>,
    next_id: u32,
    hello: AgentHello,
}

impl<S: AsyncRead + AsyncWrite + Unpin> AgentSession<S> {
    pub async fn open(stream: S) -> Result<Self, AgentClientError> {
        let (reader, writer) = tokio::io::split(stream);
        let mut session = Self {
            reader: BufReader::new(reader),
            writer,
            next_id: 1,
            hello: AgentHello {
                agent_version: String::new(),
                protocol_version: 0,
                os: String::new(),
                arch: String::new(),
            },
        };
        let reply = session
            .request(Request::Hello(ClientHello {
                client_version: env!("CARGO_PKG_VERSION").to_string(),
                protocol_version: PROTOCOL_VERSION,
            }))
            .await?;
        match reply {
            Reply::Hello(hello) => {
                session.hello = hello;
                Ok(session)
            }
            other => Err(unexpected(0, other)),
        }
    }

    pub fn hello(&self) -> &AgentHello {
        &self.hello
    }

    pub async fn snapshot(&mut self) -> Result<Snapshot, AgentClientError> {
        match self.request(Request::Snapshot).await? {
            Reply::Snapshot(snapshot) => Ok(snapshot),
            other => Err(unexpected(0, other)),
        }
    }

    /// Sends one request and returns its reply; an Agent error becomes [`AgentClientError::Rejected`].
    pub async fn request(&mut self, request: Request) -> Result<Reply, AgentClientError> {
        let id = self.send(request).await?;
        self.read_reply(id).await
    }

    /// Sends a request the Agent answers with a stream (`log_tail`) and returns its first reply;
    /// read the rest with [`Self::read_reply`] and the returned id.
    pub async fn start_stream(
        &mut self,
        request: Request,
    ) -> Result<(u32, Reply), AgentClientError> {
        let id = self.send(request).await?;
        Ok((id, self.read_reply(id).await?))
    }

    async fn send(&mut self, request: Request) -> Result<u32, AgentClientError> {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        let line = encode_line(&ClientMessage { id, request })?;
        self.writer.write_all(line.as_bytes()).await?;
        Ok(id)
    }

    pub async fn read_reply(&mut self, id: u32) -> Result<Reply, AgentClientError> {
        let mut reply_line = String::new();
        if self.reader.read_line(&mut reply_line).await? == 0 {
            return Err(AgentClientError::Closed);
        }
        let message = decode_line::<AgentMessage>(&reply_line)?;
        match message {
            AgentMessage {
                reply: Reply::Error(error),
                ..
            } => Err(AgentClientError::Rejected(error)),
            AgentMessage {
                id: reply_id,
                reply,
            } if reply_id == id => Ok(reply),
            actual => Err(AgentClientError::UnexpectedReply {
                expected: id,
                actual: Box::new(actual),
            }),
        }
    }
}

fn unexpected(expected: u32, reply: Reply) -> AgentClientError {
    AgentClientError::UnexpectedReply {
        expected,
        actual: Box::new(AgentMessage {
            id: expected,
            reply,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use leftlit_core::protocol::{MemorySummary, ProtocolErrorCode};

    fn hello() -> AgentHello {
        AgentHello {
            agent_version: "9.9.9".into(),
            protocol_version: PROTOCOL_VERSION,
            os: "linux".into(),
            arch: "x86_64".into(),
        }
    }

    fn empty_snapshot() -> Snapshot {
        Snapshot {
            sampled_at_ms: 1,
            home: "/home/me".into(),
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

    /// A fake Agent that answers each request line with the next scripted reply, echoing its id.
    fn fake_agent(replies: Vec<Reply>) -> tokio::io::DuplexStream {
        let (client, agent) = tokio::io::duplex(64 * 1024);
        tokio::spawn(async move {
            let (reader, mut writer) = tokio::io::split(agent);
            let mut lines = BufReader::new(reader).lines();
            for reply in replies {
                let Ok(Some(line)) = lines.next_line().await else {
                    return;
                };
                let request: ClientMessage = decode_line(&line).unwrap();
                let answer = encode_line(&AgentMessage {
                    id: request.id,
                    reply,
                })
                .unwrap();
                writer.write_all(answer.as_bytes()).await.unwrap();
            }
        });
        client
    }

    #[tokio::test]
    async fn greets_then_reads_snapshots_on_the_same_connection() {
        let stream = fake_agent(vec![
            Reply::Hello(hello()),
            Reply::Snapshot(empty_snapshot()),
            Reply::Snapshot(empty_snapshot()),
        ]);

        let mut session = AgentSession::open(stream).await.unwrap();

        assert_eq!(session.hello(), &hello());
        assert_eq!(session.snapshot().await.unwrap(), empty_snapshot());
        assert_eq!(session.snapshot().await.unwrap(), empty_snapshot());
    }

    #[tokio::test]
    async fn surfaces_a_protocol_error() {
        let error = ProtocolError {
            code: ProtocolErrorCode::InvalidMessage,
            message: "bad".into(),
        };
        let stream = fake_agent(vec![Reply::Error(error.clone())]);

        let result = AgentSession::open(stream).await;

        assert!(matches!(result, Err(AgentClientError::Rejected(rejected)) if rejected == error));
    }

    #[tokio::test]
    async fn rejects_a_reply_of_the_wrong_kind() {
        let stream = fake_agent(vec![Reply::Snapshot(empty_snapshot())]);

        let result = AgentSession::open(stream).await;

        assert!(matches!(
            result,
            Err(AgentClientError::UnexpectedReply { .. })
        ));
    }

    #[tokio::test]
    async fn fails_when_the_agent_hangs_up() {
        let (client, agent) = tokio::io::duplex(1024);
        drop(agent);

        assert!(AgentSession::open(client).await.is_err());
    }
}
