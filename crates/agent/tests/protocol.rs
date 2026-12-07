use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use leftlit_core::paths;
use leftlit_core::protocol::{
    AgentHello, AgentMessage, ClientHello, ClientMessage, PROTOCOL_VERSION, ProtocolErrorCode,
    Reply, Request, ServerRole, Snapshot, decode_line, encode_line,
};
use tempfile::TempDir;

const AGENT: &str = env!("CARGO_BIN_EXE_leftlit-agent");
const STARTUP_TIMEOUT: Duration = Duration::from_secs(10);
// Constraint: the Agent samples every 2 seconds, so a new listener shows up within a few.
const SAMPLE_TIMEOUT: Duration = Duration::from_secs(15);
const LISTEN_HELPER_ENV: &str = "LEFTLIT_TEST_LISTEN_HELPER";
const LISTEN_HELPER_TEST: &str = "snapshot::listen_helper";

struct RunningAgent {
    child: Child,
    state_dir: TempDir,
}

impl RunningAgent {
    fn start() -> Self {
        let state_dir = tempfile::tempdir().expect("temp state folder");
        let child = Command::new(AGENT)
            .arg("serve")
            .arg("--state-dir")
            .arg(state_dir.path())
            .spawn()
            .expect("spawn the Agent");
        let agent = Self { child, state_dir };
        agent.wait_for_socket();
        agent
    }

    fn socket(&self) -> PathBuf {
        paths::socket_path(self.state_dir.path())
    }

    fn wait_for_socket(&self) {
        let deadline = Instant::now() + STARTUP_TIMEOUT;
        while UnixStream::connect(self.socket()).is_err() {
            assert!(Instant::now() < deadline, "the Agent socket never opened");
            thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for RunningAgent {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn hello_line(id: u32) -> String {
    encode_line(&ClientMessage {
        id,
        request: Request::Hello(ClientHello {
            client_version: "test".into(),
            protocol_version: PROTOCOL_VERSION,
        }),
    })
    .unwrap()
}

fn expected_hello() -> AgentHello {
    AgentHello {
        agent_version: env!("CARGO_PKG_VERSION").into(),
        protocol_version: PROTOCOL_VERSION,
        os: std::env::consts::OS.into(),
        arch: std::env::consts::ARCH.into(),
    }
}

fn exchange(stream: &mut UnixStream, line: &str) -> AgentMessage {
    stream.write_all(line.as_bytes()).unwrap();
    let mut reply = String::new();
    BufReader::new(stream.try_clone().unwrap())
        .read_line(&mut reply)
        .unwrap();
    decode_line(&reply).unwrap()
}

fn mode_of(path: &Path) -> u32 {
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

mod socket {
    use super::*;

    #[test]
    fn answers_hello_with_versions_and_platform() {
        let agent = RunningAgent::start();
        let mut stream = UnixStream::connect(agent.socket()).unwrap();

        let reply = exchange(&mut stream, &hello_line(1));

        assert_eq!(
            reply,
            AgentMessage {
                id: 1,
                reply: Reply::Hello(expected_hello()),
            }
        );
    }

    #[test]
    fn is_readable_by_the_user_alone() {
        let agent = RunningAgent::start();

        assert_eq!(mode_of(&agent.socket()), 0o600);
        assert_eq!(mode_of(agent.state_dir.path()), 0o700);
    }

    #[test]
    fn rejects_an_unreadable_line_and_keeps_the_connection() {
        let agent = RunningAgent::start();
        let mut stream = UnixStream::connect(agent.socket()).unwrap();

        let rejected = exchange(&mut stream, "not json\n");
        let greeted = exchange(&mut stream, &hello_line(2));

        assert!(matches!(
            rejected.reply,
            Reply::Error(ref error) if error.code == ProtocolErrorCode::InvalidMessage
        ));
        assert_eq!(greeted.id, 2);
    }

    #[test]
    fn rejects_a_line_that_is_not_utf8_and_keeps_the_connection() {
        let agent = RunningAgent::start();
        let mut stream = UnixStream::connect(agent.socket()).unwrap();

        stream.write_all(b"\xff\n").unwrap();
        let mut reply = String::new();
        BufReader::new(stream.try_clone().unwrap())
            .read_line(&mut reply)
            .unwrap();
        let greeted = exchange(&mut stream, &hello_line(4));

        let rejected: AgentMessage = decode_line(&reply).unwrap();
        assert!(matches!(
            rejected.reply,
            Reply::Error(ref error) if error.code == ProtocolErrorCode::InvalidMessage
        ));
        assert_eq!(greeted.id, 4);
    }

    #[test]
    fn rejects_an_oversized_line_and_reads_the_next_one() {
        let agent = RunningAgent::start();
        let mut stream = UnixStream::connect(agent.socket()).unwrap();
        let mut oversized = vec![b'a'; 100 * 1024];
        oversized.push(b'\n');

        stream.write_all(&oversized).unwrap();
        let mut reply = String::new();
        BufReader::new(stream.try_clone().unwrap())
            .read_line(&mut reply)
            .unwrap();
        let greeted = exchange(&mut stream, &hello_line(5));

        let rejected: AgentMessage = decode_line(&reply).unwrap();
        assert!(matches!(
            rejected.reply,
            Reply::Error(ref error) if error.code == ProtocolErrorCode::InvalidMessage
        ));
        assert_eq!(greeted.id, 5);
    }

    #[test]
    fn refuses_to_start_while_another_agent_answers() {
        let agent = RunningAgent::start();

        let second = Command::new(AGENT)
            .arg("--state-dir")
            .arg(agent.state_dir.path())
            .output()
            .unwrap();

        assert!(!second.status.success());
        assert!(UnixStream::connect(agent.socket()).is_ok());
    }
}

mod bridge {
    use super::*;

    #[test]
    fn pipes_stdio_to_the_socket_and_exits_when_stdin_closes() {
        let agent = RunningAgent::start();
        let mut bridge = Command::new(AGENT)
            .arg("bridge")
            .arg("--state-dir")
            .arg(agent.state_dir.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();

        bridge
            .stdin
            .take()
            .unwrap()
            .write_all(hello_line(3).as_bytes())
            .unwrap();
        let output = bridge.wait_with_output().unwrap();

        assert!(output.status.success());
        let reply: AgentMessage =
            decode_line(std::str::from_utf8(&output.stdout).unwrap()).unwrap();
        assert_eq!(
            reply,
            AgentMessage {
                id: 3,
                reply: Reply::Hello(expected_hello()),
            }
        );
    }

    #[test]
    fn fails_when_no_agent_is_running() {
        let state_dir = tempfile::tempdir().unwrap();

        let output = Command::new(AGENT)
            .arg("bridge")
            .arg("--state-dir")
            .arg(state_dir.path())
            .stdin(Stdio::null())
            .output()
            .unwrap();

        assert!(!output.status.success());
    }
}

/// A dev server stand-in: this test binary re-run as a child that only opens a TCP listener.
struct ChildListener {
    child: Child,
    port: u16,
}

impl ChildListener {
    fn start_in(folder: &Path) -> Self {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([LISTEN_HELPER_TEST, "--exact", "--ignored", "--nocapture"])
            .env(LISTEN_HELPER_ENV, "1")
            .current_dir(folder)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        let port = stdout
            .lines()
            .map_while(Result::ok)
            .find_map(|line| line.trim().parse::<u16>().ok())
            .expect("the helper printed its port");
        Self { child, port }
    }

    fn pid(&self) -> u32 {
        self.child.id()
    }
}

impl Drop for ChildListener {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn request_snapshot(stream: &mut UnixStream) -> Snapshot {
    let line = encode_line(&ClientMessage {
        id: 9,
        request: Request::Snapshot,
    })
    .unwrap();
    match exchange(stream, &line).reply {
        Reply::Snapshot(snapshot) => snapshot,
        other => panic!("expected a snapshot, got {other:?}"),
    }
}

fn wait_for_snapshot(stream: &mut UnixStream, is_ready: impl Fn(&Snapshot) -> bool) -> Snapshot {
    let deadline = Instant::now() + SAMPLE_TIMEOUT;
    loop {
        let snapshot = request_snapshot(stream);
        if is_ready(&snapshot) {
            return snapshot;
        }
        assert!(
            Instant::now() < deadline,
            "the expected servers never appeared: {:?}",
            snapshot
                .servers
                .iter()
                .map(|server| (server.pid, server.ports.clone(), server.role))
                .collect::<Vec<_>>()
        );
        thread::sleep(Duration::from_millis(250));
    }
}

mod snapshot {
    use super::*;

    #[test]
    #[ignore = "helper process for groups_listeners_from_one_folder_into_one_duplicate_group"]
    fn listen_helper() {
        if std::env::var_os(LISTEN_HELPER_ENV).is_none() {
            return;
        }
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        println!("{}", listener.local_addr().unwrap().port());
        std::io::stdout().flush().unwrap();
        loop {
            thread::sleep(Duration::from_secs(60));
        }
    }

    #[test]
    fn groups_listeners_from_one_folder_into_one_duplicate_group() {
        let project = tempfile::tempdir().unwrap();
        let project_path = std::fs::canonicalize(project.path()).unwrap();
        let helpers: Vec<ChildListener> = (0..3)
            .map(|_| ChildListener::start_in(&project_path))
            .collect();
        let helper_pids: BTreeSet<u32> = helpers.iter().map(ChildListener::pid).collect();
        let agent = RunningAgent::start();
        let mut stream = UnixStream::connect(agent.socket()).unwrap();

        let snapshot = wait_for_snapshot(&mut stream, |snapshot| {
            helper_pids
                .iter()
                .all(|pid| snapshot.servers.iter().any(|server| server.pid == *pid))
        });

        let project_cwd = project_path.to_string_lossy();
        let groups: Vec<_> = snapshot
            .duplicate_groups
            .iter()
            .filter(|group| group.cwd == project_cwd)
            .collect();
        assert_eq!(groups.len(), 1, "{snapshot:#?}");
        assert_eq!(
            groups[0].pids.iter().copied().collect::<BTreeSet<_>>(),
            helper_pids
        );
        for helper in &helpers {
            let server = snapshot
                .servers
                .iter()
                .find(|server| server.pid == helper.pid())
                .unwrap();
            assert_eq!(server.ports, vec![helper.port]);
            assert_eq!(server.role, ServerRole::Leftover);
            assert!(server.memory_bytes > 0);
        }
    }
}
