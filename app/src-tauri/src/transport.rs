//! How the app reaches a Host's Agent: this Mac's socket, or `ssh <alias> leftlit-agent bridge`.
//! Both hand back the same greeted [`AgentSession`], so the protocol code never knows which.

use std::ffi::OsString;
use std::path::PathBuf;
use std::pin::Pin;
use std::process::{ExitStatus, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll};
use std::time::Duration;

use tokio::io::{
    AsyncBufReadExt, AsyncRead, AsyncWrite, BufReader, Join, ReadBuf, join as join_halves,
};
use tokio::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command};

use crate::agent_client::{self, AgentClientError, AgentSession};

pub trait AgentIo: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> AgentIo for T {}

pub type AgentStream = Box<dyn AgentIo>;
pub type Session = AgentSession<AgentStream>;
pub type OpenFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Session, AgentClientError>> + Send + 'a>>;

// Goal: cover a LaunchAgent that launchd is still starting right after registration.
const LOCAL_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const LOCAL_GREETING_TIMEOUT: Duration = Duration::from_secs(3);
// Constraint: longer than ssh's own ConnectTimeout below plus the key exchange.
const BRIDGE_OPEN_TIMEOUT: Duration = Duration::from_secs(12);
const SSH_CONNECT_TIMEOUT_SECONDS: u32 = 6;
// Goal: a connection whose network went away ends within about 10 seconds instead of hanging.
const SSH_ALIVE_INTERVAL_SECONDS: u32 = 5;
const SSH_ALIVE_COUNT: u32 = 2;
const BRIDGE_EXIT_WAIT: Duration = Duration::from_secs(1);
const STDERR_KEPT_BYTES: usize = 2048;
/// What ssh exits with when it cannot reach or log in to the Host, as opposed to the remote
/// command's own exit code.
pub const SSH_FAILURE_EXIT_CODE: i32 = 255;
/// Run by the remote user's login shell from their home folder, so it needs no PATH entry.
const REMOTE_BRIDGE_COMMAND: &str = "exec \"$HOME/.local/bin/leftlit-agent\" bridge";

pub trait Transport: Send + Sync {
    /// Connects and greets the Agent.
    fn open(&self) -> OpenFuture<'_>;
}

pub struct LocalSocket {
    pub socket: PathBuf,
}

impl Transport for LocalSocket {
    fn open(&self) -> OpenFuture<'_> {
        Box::pin(async move {
            let stream = agent_client::connect_local(&self.socket, LOCAL_CONNECT_TIMEOUT).await?;
            tokio::time::timeout(
                LOCAL_GREETING_TIMEOUT,
                AgentSession::open(Box::new(stream) as AgentStream),
            )
            .await
            .map_err(|_| AgentClientError::Timeout(LOCAL_GREETING_TIMEOUT))?
        })
    }
}

/// Speaks the protocol over a command's stdin and stdout: `ssh <alias> leftlit-agent bridge`
/// in the app, a local `leftlit-agent bridge` in tests.
pub struct CommandBridge {
    program: OsString,
    args: Vec<OsString>,
    open_timeout: Duration,
}

impl CommandBridge {
    pub fn new(program: impl Into<OsString>, args: Vec<OsString>) -> Self {
        Self {
            program: program.into(),
            args,
            open_timeout: BRIDGE_OPEN_TIMEOUT,
        }
    }

    pub fn ssh(alias: &str) -> Self {
        let mut args = ssh_options();
        args.extend([alias.into(), REMOTE_BRIDGE_COMMAND.into()]);
        Self::new("ssh", args)
    }

    async fn open_session(&self) -> Result<Session, AgentClientError> {
        let mut child = Command::new(&self.program)
            .args(&self.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(AgentClientError::Spawn)?;
        let (Some(stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return Err(AgentClientError::Closed);
        };
        let stderr_tail = collect_stderr("bridge", stderr);
        let child = Arc::new(Mutex::new(Some(child)));
        let stream = ChildStream {
            io: join_halves(stdout, stdin),
            child: Arc::clone(&child),
        };
        let greeting = tokio::time::timeout(
            self.open_timeout,
            AgentSession::open(Box::new(stream) as AgentStream),
        )
        .await
        .unwrap_or(Err(AgentClientError::Timeout(self.open_timeout)));
        match greeting {
            Ok(session) => Ok(session),
            Err(cause) => {
                let exit_code = wait_for_exit(&child).await.and_then(|status| status.code());
                Err(AgentClientError::Bridge {
                    exit_code,
                    stderr: lock(&stderr_tail).trim().to_string(),
                    cause: Box::new(cause),
                })
            }
        }
    }
}

impl Transport for CommandBridge {
    fn open(&self) -> OpenFuture<'_> {
        Box::pin(self.open_session())
    }
}

/// Never asks for a password or a host key: a GUI app has no terminal to answer on.
pub fn ssh_options() -> Vec<OsString> {
    [
        "-T".to_string(),
        "-o".to_string(),
        "BatchMode=yes".to_string(),
        "-o".to_string(),
        format!("ConnectTimeout={SSH_CONNECT_TIMEOUT_SECONDS}"),
        "-o".to_string(),
        format!("ServerAliveInterval={SSH_ALIVE_INTERVAL_SECONDS}"),
        "-o".to_string(),
        format!("ServerAliveCountMax={SSH_ALIVE_COUNT}"),
    ]
    .into_iter()
    .map(OsString::from)
    .collect()
}

/// Keeps the end of a command's stderr for the error message and logs every line under `source`.
pub fn collect_stderr(source: &'static str, stderr: ChildStderr) -> Arc<Mutex<String>> {
    let tail = Arc::new(Mutex::new(String::new()));
    let writer = Arc::clone(&tail);
    tokio::spawn(async move {
        let mut lines = BufReader::new(stderr).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            eprintln!("leftlit: {source}: {line}");
            let mut kept = lock(&writer);
            kept.push_str(&line);
            kept.push('\n');
            if kept.len() > STDERR_KEPT_BYTES {
                let cut = kept.len() - STDERR_KEPT_BYTES;
                let boundary = (cut..kept.len())
                    .find(|index| kept.is_char_boundary(*index))
                    .unwrap_or(kept.len());
                kept.drain(..boundary);
            }
        }
    });
    tail
}

/// The bridge's exit status once its output has closed. Dropping the stream has already sent
/// SIGKILL, which leaves the status of a command that had exited on its own untouched.
async fn wait_for_exit(child: &Mutex<Option<Child>>) -> Option<ExitStatus> {
    let mut child = lock(child).take()?;
    tokio::time::timeout(BRIDGE_EXIT_WAIT, child.wait())
        .await
        .ok()?
        .ok()
}

pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // A panic while holding the lock leaves plain data behind, which is still usable.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The bridge's stdout and stdin as one stream; dropping it ends the bridge.
struct ChildStream {
    io: Join<ChildStdout, ChildStdin>,
    child: Arc<Mutex<Option<Child>>>,
}

impl Drop for ChildStream {
    fn drop(&mut self) {
        if let Some(child) = lock(&self.child).as_mut()
            && let Err(error) = child.start_kill()
        {
            eprintln!("leftlit: ending the bridge command failed: {error}");
        }
    }
}

impl AsyncRead for ChildStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.io).poll_read(context, buffer)
    }
}

impl AsyncWrite for ChildStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.io).poll_write(context, buffer)
    }

    fn poll_flush(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.io).poll_flush(context)
    }

    fn poll_shutdown(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.io).poll_shutdown(context)
    }
}

#[cfg(test)]
pub mod tests {
    use std::path::Path;
    use std::process::Child as StdChild;
    use std::time::Instant;

    use leftlit_core::paths;
    use leftlit_core::preset::PresetDefinition;
    use leftlit_core::protocol::{
        LogTailRequest, PROTOCOL_VERSION, PresetName, PresetPutRequest, ProtocolErrorCode, Reply,
        Request,
    };
    use tempfile::TempDir;

    use super::*;

    pub const AGENT: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/binaries/leftlit-agent-",
        env!("LEFTLIT_TARGET_TRIPLE")
    );
    const STARTUP_TIMEOUT: Duration = Duration::from_secs(10);

    /// The staged Agent serving from temporary folders, killed on drop.
    pub struct TestAgent {
        child: StdChild,
        pub state: TempDir,
        pub config: TempDir,
    }

    impl TestAgent {
        pub fn start() -> Self {
            let state = tempfile::tempdir().expect("temp state folder");
            let config = tempfile::tempdir().expect("temp config folder");
            let child = std::process::Command::new(AGENT)
                .args(["serve", "--state-dir"])
                .arg(state.path())
                .arg("--config-dir")
                .arg(config.path())
                .spawn()
                .expect("spawn the staged Agent; run `just stage-agent` first");
            let agent = Self {
                child,
                state,
                config,
            };
            agent.wait_for_socket();
            agent
        }

        pub fn socket(&self) -> PathBuf {
            paths::socket_path(self.state.path())
        }

        /// What `ssh <alias> leftlit-agent bridge` runs on the Host, run here instead.
        pub fn bridge(&self) -> CommandBridge {
            CommandBridge::new(
                AGENT,
                vec![
                    "--state-dir".into(),
                    self.state.path().into(),
                    "bridge".into(),
                ],
            )
        }

        fn wait_for_socket(&self) {
            let deadline = Instant::now() + STARTUP_TIMEOUT;
            while std::os::unix::net::UnixStream::connect(self.socket()).is_err() {
                assert!(Instant::now() < deadline, "the Agent socket never opened");
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }

    impl Drop for TestAgent {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    fn definition(name: &str, cwd: &Path) -> PresetDefinition {
        PresetDefinition {
            name: name.into(),
            command: "echo first; echo second; sleep 30".into(),
            cwd: cwd.display().to_string(),
            ports: Vec::new(),
            env: Default::default(),
        }
    }

    /// The same conversation over any transport: greet, read a snapshot, save and start a
    /// Preset, follow its log, have a bad request refused, and keep going on the connection.
    async fn converse(transport: &dyn Transport, agent: &TestAgent) {
        let mut session = transport.open().await.expect("open a session");
        assert_eq!(session.hello().protocol_version, PROTOCOL_VERSION);
        assert_eq!(session.hello().agent_version, env!("CARGO_PKG_VERSION"));

        let snapshot = session.snapshot().await.expect("snapshot");
        assert!(snapshot.presets.is_empty());

        let saved = session
            .request(Request::PresetPut(PresetPutRequest {
                original_name: None,
                definition: definition("echo", agent.config.path()),
            }))
            .await
            .expect("save a Preset");
        assert!(matches!(saved, Reply::PresetSaved(_)));
        let started = session
            .request(Request::PresetStart(
                leftlit_core::protocol::PresetStartRequest {
                    name: "echo".into(),
                    is_port_conflict_accepted: false,
                },
            ))
            .await
            .expect("start the Preset");
        assert!(matches!(started, Reply::PresetStarted(result) if result.is_started));

        let refused = session
            .request(Request::PresetStart(
                leftlit_core::protocol::PresetStartRequest {
                    name: "missing".into(),
                    is_port_conflict_accepted: false,
                },
            ))
            .await;
        assert!(matches!(
            refused,
            Err(AgentClientError::Rejected(error)) if error.code == ProtocolErrorCode::PresetNotFound
        ));
        assert!(session.snapshot().await.is_ok());

        let mut log = transport.open().await.expect("open a log session");
        let (id, first) = log
            .start_stream(Request::LogTail(LogTailRequest {
                name: "echo".into(),
                lines: 10,
            }))
            .await
            .expect("follow the log");
        let deadline = Instant::now() + STARTUP_TIMEOUT;
        let mut seen = match first {
            Reply::LogLines(batch) => batch.lines,
            other => panic!("expected log lines, got {other:?}"),
        };
        let tail_first_lines = async {
            while !seen.contains(&"second".to_string()) {
                if let Reply::LogLines(batch) = log.read_reply(id).await.expect("log batch") {
                    seen.extend(batch.lines);
                }
            }
        };
        let is_in_time = tokio::time::timeout_at(deadline.into(), tail_first_lines)
            .await
            .is_ok();
        assert!(is_in_time, "the log never showed the Preset's output");

        let stopped = session
            .request(Request::PresetStop(PresetName {
                name: "echo".into(),
            }))
            .await
            .expect("stop the Preset");
        assert!(matches!(stopped, Reply::PresetStopped(_)));
    }

    #[tokio::test]
    async fn the_protocol_works_over_the_local_socket() {
        let agent = TestAgent::start();
        let local = LocalSocket {
            socket: agent.socket(),
        };

        converse(&local, &agent).await;
    }

    #[tokio::test]
    async fn the_protocol_works_over_the_bridge_command() {
        let agent = TestAgent::start();

        converse(&agent.bridge(), &agent).await;
    }

    #[tokio::test]
    async fn a_bridge_that_cannot_reach_its_agent_reports_its_exit_and_stderr() {
        let missing = tempfile::tempdir().unwrap();
        let bridge = CommandBridge::new(
            AGENT,
            vec!["--state-dir".into(), missing.path().into(), "bridge".into()],
        );

        let Err(error) = bridge.open().await else {
            panic!("a bridge without an Agent must fail");
        };

        let AgentClientError::Bridge {
            exit_code, stderr, ..
        } = error
        else {
            panic!("expected a bridge failure, got {error:?}");
        };
        assert_eq!(exit_code, Some(1));
        assert!(
            stderr.contains("cannot connect to the Agent socket"),
            "{stderr}"
        );
    }

    /// A Host whose network went silent: the command runs but never answers.
    pub fn silent_bridge(open_timeout: Duration) -> CommandBridge {
        CommandBridge {
            open_timeout,
            ..CommandBridge::new("sleep", vec!["60".into()])
        }
    }

    #[tokio::test]
    async fn a_bridge_command_that_never_answers_times_out() {
        let open_timeout = Duration::from_millis(300);
        let started = Instant::now();

        let result = silent_bridge(open_timeout).open().await;

        assert!(matches!(
            result,
            Err(AgentClientError::Bridge { cause, .. }) if matches!(*cause, AgentClientError::Timeout(_))
        ));
        assert!(started.elapsed() < open_timeout + BRIDGE_EXIT_WAIT + Duration::from_secs(1));
    }
}
