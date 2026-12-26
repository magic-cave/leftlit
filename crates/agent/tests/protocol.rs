use std::collections::BTreeSet;
use std::fs::Permissions;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use leftlit_core::paths;
use leftlit_core::preset::{PresetDefinition, parse_presets};
use leftlit_core::protocol::{
    AgentHello, AgentMessage, ClientHello, ClientMessage, LogLines, LogTailRequest,
    PROTOCOL_VERSION, PresetName, PresetPutRequest, PresetStartRequest, PresetStartResult,
    PresetState, PresetStopped, PresetView, Project, ProtocolErrorCode, Reply, Request, RunCommand,
    RunCommandsRequest, Server, ServerRole, Snapshot, StopOutcome, StopRequest, Stopped,
    SweepRequest, SweepSelection, decode_line, encode_line,
};
use rustix::process::{Pid as GroupId, Signal, kill_process_group, test_kill_process_group};
use tempfile::TempDir;

const AGENT: &str = env!("CARGO_BIN_EXE_leftlit-agent");
const STARTUP_TIMEOUT: Duration = Duration::from_secs(10);
// Constraint: the Agent samples every 2 seconds, so a new listener shows up within a few.
const SAMPLE_TIMEOUT: Duration = Duration::from_secs(15);
const LISTEN_HELPER_ENV: &str = "LEFTLIT_TEST_LISTEN_HELPER";
const LISTEN_HELPER_TEST: &str = "snapshot::listen_helper";
const LISTEN_PORT_ENV: &str = "LEFTLIT_TEST_LISTEN_PORT";
// Constraint: matches the Agent's grace period for a Leftover between SIGTERM and SIGKILL.
const LEFTOVER_GRACE: Duration = Duration::from_secs(5);
const PID_OF_INIT: u32 = 1;
const EXIT_TIMEOUT: Duration = Duration::from_secs(1);

/// The Agent's state and config folders, kept apart from the Agent so a restarted Agent finds
/// the same Preset runs.
struct AgentDirs {
    state: TempDir,
    config: TempDir,
}

impl AgentDirs {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            state: tempfile::tempdir().expect("temp state folder"),
            config: tempfile::tempdir().expect("temp config folder"),
        })
    }

    fn write_presets(&self, toml: &str) {
        std::fs::write(paths::presets_path(self.config.path()), toml).unwrap();
    }
}

struct RunningAgent {
    child: Child,
    dirs: Arc<AgentDirs>,
}

impl RunningAgent {
    fn start() -> Self {
        Self::start_in(AgentDirs::new())
    }

    fn start_in(dirs: Arc<AgentDirs>) -> Self {
        let child = Command::new(AGENT)
            .arg("serve")
            .arg("--state-dir")
            .arg(dirs.state.path())
            .arg("--config-dir")
            .arg(dirs.config.path())
            .spawn()
            .expect("spawn the Agent");
        let agent = Self { child, dirs };
        agent.wait_for_socket();
        agent
    }

    fn socket(&self) -> PathBuf {
        paths::socket_path(self.dirs.state.path())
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
        assert_eq!(mode_of(agent.dirs.state.path()), 0o700);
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
            .arg(agent.dirs.state.path())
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
            .arg(agent.dirs.state.path())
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

    /// The app keeps the bridge's stdin open for the whole session, so every reply has to come
    /// out before stdin closes.
    #[test]
    fn answers_each_request_while_stdin_stays_open() {
        let agent = RunningAgent::start();
        let mut bridge = Command::new(AGENT)
            .arg("bridge")
            .arg("--state-dir")
            .arg(agent.dirs.state.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = bridge.stdin.take().unwrap();
        let (sender, receiver) = std::sync::mpsc::channel();
        let mut replies = BufReader::new(bridge.stdout.take().unwrap()).lines();
        thread::spawn(move || {
            while let Some(Ok(line)) = replies.next() {
                if sender.send(line).is_err() {
                    return;
                }
            }
        });

        for id in [4, 5] {
            stdin.write_all(hello_line(id).as_bytes()).unwrap();
            let line = receiver
                .recv_timeout(STARTUP_TIMEOUT)
                .expect("a reply while stdin is still open");
            let reply: AgentMessage = decode_line(&line).unwrap();
            assert_eq!(reply.id, id);
        }

        drop(stdin);
        assert!(bridge.wait().unwrap().success());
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
        Self::spawn(Command::new(std::env::current_exe().unwrap()), folder)
    }

    /// A server started by another command: the test runner reads `argument` as one more filter
    /// that matches no test, so only the command line differs.
    fn start_with_argument_in(folder: &Path, argument: &str) -> Self {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command.arg(argument);
        Self::spawn(command, folder)
    }

    /// A server that does not exit on SIGTERM. The shell's ignored disposition survives `exec`,
    /// so the helper keeps the shell's PID and ignores SIGTERM without unsafe code.
    fn start_ignoring_sigterm_in(folder: &Path) -> Self {
        let mut command = Command::new("sh");
        command
            .args(["-c", "trap '' TERM; exec \"$0\" \"$@\""])
            .arg(std::env::current_exe().unwrap());
        Self::spawn(command, folder)
    }

    fn spawn(mut command: Command, folder: &Path) -> Self {
        let mut child = command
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

    fn is_running(&mut self) -> bool {
        self.child.try_wait().unwrap().is_none()
    }

    /// The Agent may report a stop while the kernel is still tearing the process down.
    fn has_exited_within(&mut self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        while self.is_running() {
            if Instant::now() >= deadline {
                return false;
            }
            thread::sleep(Duration::from_millis(20));
        }
        true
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
        let port = std::env::var(LISTEN_PORT_ENV).map_or(0, |port| port.parse().unwrap());
        let listener = TcpListener::bind(("127.0.0.1", port)).unwrap();
        println!("{}", listener.local_addr().unwrap().port());
        std::io::stdout().flush().unwrap();
        // Accepts like a real server, and holds every connection until its client closes it.
        let _held: Vec<_> = listener.incoming().collect();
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
            assert_eq!(server.loopback_only_ports, vec![helper.port]);
            assert_eq!(server.role, ServerRole::Leftover);
            assert!(server.memory_bytes > 0);
        }
    }

    #[test]
    fn counts_connections_and_remembers_when_the_last_one_was_seen() {
        let project = tempfile::tempdir().unwrap();
        let helper = ChildListener::start_in(project.path());
        let agent = RunningAgent::start();
        let mut stream = UnixStream::connect(agent.socket()).unwrap();

        let unused = wait_for_server(&mut stream, helper.pid());
        let clients = [(); 2].map(|()| TcpStream::connect(("127.0.0.1", helper.port)).unwrap());
        let connected = wait_for_matching_server(&mut stream, helper.pid(), |server| {
            server.connection_count == 2
        });
        drop(clients);
        let closed = wait_for_matching_server(&mut stream, helper.pid(), |server| {
            server.connection_count == 0
        });

        assert_eq!(unused.connection_count, 0);
        assert_eq!(unused.last_connected_at_ms, None);
        assert!(connected.last_connected_at_ms > Some(unused.watched_since_ms));
        assert!(closed.last_connected_at_ms >= connected.last_connected_at_ms);
        assert_eq!(closed.watched_since_ms, unused.watched_since_ms);
    }

    #[test]
    fn names_the_repository_folder_and_branch_and_follows_a_branch_switch() {
        let folder = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(folder.path()).unwrap().join("shop");
        let head = root.join(".git/HEAD");
        std::fs::create_dir_all(root.join("web")).unwrap();
        std::fs::create_dir(root.join(".git")).unwrap();
        std::fs::write(&head, "ref: refs/heads/main\n").unwrap();
        let helper = ChildListener::start_in(&root.join("web"));
        let agent = RunningAgent::start();
        let mut stream = UnixStream::connect(agent.socket()).unwrap();

        let on_main = wait_for_server(&mut stream, helper.pid()).project;
        std::fs::write(&head, "ref: refs/heads/fix-cart\n").unwrap();
        let after_switch = Some(Project {
            repository: "shop".into(),
            path: Some("web".into()),
            branch: Some("fix-cart".into()),
            is_default_branch: false,
            is_worktree: false,
        });

        assert_eq!(on_main.unwrap().branch.as_deref(), Some("main"));
        wait_for_snapshot(&mut stream, |snapshot| {
            snapshot
                .servers
                .iter()
                .any(|server| server.pid == helper.pid() && server.project == after_switch)
        });
    }
}

fn request_stop(stream: &mut UnixStream, pid: u32, started_at: u64) -> Reply {
    let line = encode_line(&ClientMessage {
        id: 11,
        request: Request::Stop(StopRequest { pid, started_at }),
    })
    .unwrap();
    exchange(stream, &line).reply
}

fn wait_for_server(stream: &mut UnixStream, pid: u32) -> Server {
    wait_for_matching_server(stream, pid, |_| true)
}

fn wait_for_matching_server(
    stream: &mut UnixStream,
    pid: u32,
    is_ready: impl Fn(&Server) -> bool,
) -> Server {
    let is_match = |server: &Server| server.pid == pid && is_ready(server);
    let snapshot = wait_for_snapshot(stream, |snapshot| snapshot.servers.iter().any(is_match));
    snapshot.servers.into_iter().find(is_match).unwrap()
}

fn assert_refused(reply: &Reply, expected: ProtocolErrorCode) {
    assert!(
        matches!(reply, Reply::Error(error) if error.code == expected),
        "expected {expected:?}, got {reply:?}"
    );
}

mod stop {
    use super::*;

    #[test]
    fn terminates_a_leftover_and_it_leaves_the_snapshot() {
        let project = tempfile::tempdir().unwrap();
        let mut helper = ChildListener::start_in(project.path());
        let agent = RunningAgent::start();
        let mut stream = UnixStream::connect(agent.socket()).unwrap();
        let server = wait_for_server(&mut stream, helper.pid());

        let reply = request_stop(&mut stream, server.pid, server.started_at);

        assert_eq!(
            reply,
            Reply::Stopped(Stopped {
                pid: helper.pid(),
                outcome: StopOutcome::Terminated,
            })
        );
        assert!(helper.has_exited_within(EXIT_TIMEOUT));
        let after = request_snapshot(&mut stream);
        assert!(
            after
                .servers
                .iter()
                .all(|server| server.pid != helper.pid())
        );
    }

    #[test]
    fn kills_a_listener_that_ignores_sigterm_after_the_grace_period() {
        let project = tempfile::tempdir().unwrap();
        let mut helper = ChildListener::start_ignoring_sigterm_in(project.path());
        let agent = RunningAgent::start();
        let mut stream = UnixStream::connect(agent.socket()).unwrap();
        let server = wait_for_server(&mut stream, helper.pid());

        let started = Instant::now();
        let reply = request_stop(&mut stream, server.pid, server.started_at);

        assert_eq!(
            reply,
            Reply::Stopped(Stopped {
                pid: helper.pid(),
                outcome: StopOutcome::Killed,
            })
        );
        assert!(started.elapsed() >= LEFTOVER_GRACE);
        assert!(helper.has_exited_within(EXIT_TIMEOUT));
    }

    #[test]
    fn refuses_a_pid_whose_start_time_differs_from_the_sample() {
        let project = tempfile::tempdir().unwrap();
        let mut helper = ChildListener::start_in(project.path());
        let agent = RunningAgent::start();
        let mut stream = UnixStream::connect(agent.socket()).unwrap();
        let server = wait_for_server(&mut stream, helper.pid());

        let reply = request_stop(&mut stream, server.pid, server.started_at - 1);

        assert_refused(&reply, ProtocolErrorCode::ProcessChanged);
        assert!(helper.is_running());
    }

    #[test]
    fn refuses_the_agent_and_its_ancestors() {
        let mut agent = RunningAgent::start();
        let mut stream = UnixStream::connect(agent.socket()).unwrap();

        let agent_reply = request_stop(&mut stream, agent.child.id(), 0);
        let ancestor_reply = request_stop(&mut stream, std::process::id(), 0);

        assert_refused(&agent_reply, ProtocolErrorCode::AgentProcess);
        assert_refused(&ancestor_reply, ProtocolErrorCode::AgentProcess);
        assert!(agent.child.try_wait().unwrap().is_none());
    }

    #[test]
    fn refuses_my_process_that_is_not_a_sampled_leftover() {
        let agent = RunningAgent::start();
        let mut stream = UnixStream::connect(agent.socket()).unwrap();
        let mut sleeper = Command::new("sleep").arg("30").spawn().unwrap();

        let reply = request_stop(&mut stream, sleeper.id(), 0);

        assert_refused(&reply, ProtocolErrorCode::NotALeftover);
        assert!(sleeper.try_wait().unwrap().is_none());
        sleeper.kill().unwrap();
        sleeper.wait().unwrap();
    }

    #[test]
    fn refuses_another_users_process() {
        let agent = RunningAgent::start();
        let mut stream = UnixStream::connect(agent.socket()).unwrap();

        let reply = request_stop(&mut stream, PID_OF_INIT, 0);

        assert_refused(&reply, ProtocolErrorCode::NotYourProcess);
    }
}

fn send(stream: &mut UnixStream, request: Request) -> Reply {
    let line = encode_line(&ClientMessage { id: 21, request }).unwrap();
    exchange(stream, &line).reply
}

fn start_preset(stream: &mut UnixStream, name: &str, is_port_conflict_accepted: bool) -> Reply {
    send(
        stream,
        Request::PresetStart(PresetStartRequest {
            name: name.into(),
            is_port_conflict_accepted,
        }),
    )
}

fn stop_preset(stream: &mut UnixStream, name: &str) -> Reply {
    send(
        stream,
        Request::PresetStop(PresetName { name: name.into() }),
    )
}

fn preset_view(snapshot: &Snapshot, name: &str) -> PresetView {
    snapshot
        .presets
        .iter()
        .find(|preset| preset.definition.name == name)
        .cloned()
        .unwrap_or_else(|| panic!("no Preset {name}: {:?}", snapshot.presets))
}

fn wait_for_preset_state(stream: &mut UnixStream, name: &str, state: PresetState) -> PresetView {
    let snapshot = wait_for_snapshot(stream, |snapshot| {
        snapshot
            .presets
            .iter()
            .any(|preset| preset.definition.name == name && preset.state == state)
    });
    preset_view(&snapshot, name)
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// A Preset whose server is the listen helper on `port`, with a `sleep` child that must die with it.
fn listening_preset(name: &str, port: u16) -> String {
    let helper = std::env::current_exe().unwrap();
    format!(
        r#"
[[preset]]
name = "{name}"
command = '''sleep 300 & exec '{helper}' {LISTEN_HELPER_TEST} --exact --ignored --nocapture'''
cwd = "/"
ports = [{port}]
env = {{ {LISTEN_HELPER_ENV} = "1", {LISTEN_PORT_ENV} = "{port}" }}
"#,
        helper = helper.display()
    )
}

/// Kills a Preset's process group if a test fails before stopping it.
struct GroupGuard(GroupId);

impl GroupGuard {
    fn of(view: &PresetView) -> Self {
        let leader = view.pid.expect("a running Preset has a leader");
        Self(GroupId::from_raw(i32::try_from(leader).unwrap()).unwrap())
    }

    fn is_alive(&self) -> bool {
        test_kill_process_group(self.0).is_ok()
    }
}

impl Drop for GroupGuard {
    fn drop(&mut self) {
        let _ = kill_process_group(self.0, Signal::KILL);
    }
}

mod preset {
    use super::*;

    #[test]
    fn owns_its_port_and_stopping_ends_the_whole_group() {
        let port = free_port();
        let dirs = AgentDirs::new();
        dirs.write_presets(&listening_preset("demo", port));
        let agent = RunningAgent::start_in(dirs);
        let mut stream = UnixStream::connect(agent.socket()).unwrap();

        let started = start_preset(&mut stream, "demo", false);
        let view = wait_for_preset_state(&mut stream, "demo", PresetState::Running);
        let group = GroupGuard::of(&view);
        let snapshot = request_snapshot(&mut stream);
        let stopped = stop_preset(&mut stream, "demo");

        assert_eq!(
            started,
            Reply::PresetStarted(PresetStartResult {
                name: "demo".into(),
                is_started: true,
                port_conflicts: Vec::new(),
            })
        );
        assert_eq!(view.ports, vec![port]);
        let server = snapshot
            .servers
            .iter()
            .find(|server| server.ports.contains(&port))
            .unwrap();
        assert_eq!(server.role, ServerRole::Preset);
        assert_eq!(server.preset.as_deref(), Some("demo"));
        assert_eq!(
            stopped,
            Reply::PresetStopped(PresetStopped {
                name: "demo".into(),
                outcome: StopOutcome::Terminated,
            })
        );
        assert!(!group.is_alive());
        assert_eq!(
            preset_view(&request_snapshot(&mut stream), "demo").state,
            PresetState::Stopped
        );
    }

    #[test]
    fn outlives_an_agent_restart_and_is_owned_again() {
        let port = free_port();
        let dirs = AgentDirs::new();
        dirs.write_presets(&listening_preset("demo", port));
        let first = RunningAgent::start_in(Arc::clone(&dirs));
        let mut stream = UnixStream::connect(first.socket()).unwrap();
        start_preset(&mut stream, "demo", false);
        let before = wait_for_preset_state(&mut stream, "demo", PresetState::Running);
        let group = GroupGuard::of(&before);

        drop(stream);
        drop(first);
        let second = RunningAgent::start_in(dirs);
        let mut stream = UnixStream::connect(second.socket()).unwrap();
        let after = wait_for_preset_state(&mut stream, "demo", PresetState::Running);
        let stopped = stop_preset(&mut stream, "demo");

        assert_eq!(after.pid, before.pid);
        assert!(matches!(stopped, Reply::PresetStopped(_)), "{stopped:?}");
        assert!(!group.is_alive());
    }

    #[test]
    fn keeps_a_server_whose_shell_exited_as_the_presets_while_its_group_lives() {
        let port = free_port();
        let helper = std::env::current_exe().unwrap();
        let dirs = AgentDirs::new();
        dirs.write_presets(&format!(
            r#"
[[preset]]
name = "forked"
command = '''('{helper}' {LISTEN_HELPER_TEST} --exact --ignored --nocapture &); exit 0'''
cwd = "/"
ports = [{port}]
env = {{ {LISTEN_HELPER_ENV} = "1", {LISTEN_PORT_ENV} = "{port}" }}
"#,
            helper = helper.display()
        ));
        let agent = RunningAgent::start_in(dirs);
        let mut stream = UnixStream::connect(agent.socket()).unwrap();

        start_preset(&mut stream, "forked", false);
        let snapshot = wait_for_snapshot(&mut stream, |snapshot| {
            snapshot
                .servers
                .iter()
                .any(|server| server.ports.contains(&port))
        });
        let view = preset_view(&snapshot, "forked");
        let group = GroupGuard::of(&view);
        let server = snapshot
            .servers
            .iter()
            .find(|server| server.ports.contains(&port))
            .unwrap();

        assert_eq!(server.role, ServerRole::Preset, "{snapshot:#?}");
        assert_eq!(view.state, PresetState::Running);
        assert!(matches!(
            stop_preset(&mut stream, "forked"),
            Reply::PresetStopped(_)
        ));
        assert!(!group.is_alive());
    }

    #[test]
    fn keeps_a_run_visible_and_stoppable_after_its_definition_is_removed() {
        let port = free_port();
        let dirs = AgentDirs::new();
        dirs.write_presets(&listening_preset("demo", port));
        let agent = RunningAgent::start_in(Arc::clone(&dirs));
        let mut stream = UnixStream::connect(agent.socket()).unwrap();
        start_preset(&mut stream, "demo", false);
        let view = wait_for_preset_state(&mut stream, "demo", PresetState::Running);
        let group = GroupGuard::of(&view);

        dirs.write_presets("# every Preset removed\n");
        thread::sleep(Duration::from_secs(3));
        let after = preset_view(&request_snapshot(&mut stream), "demo");
        let stopped = stop_preset(&mut stream, "demo");

        assert_eq!(after.state, PresetState::Running);
        assert!(matches!(stopped, Reply::PresetStopped(_)), "{stopped:?}");
        assert!(!group.is_alive());
        assert!(
            request_snapshot(&mut stream)
                .presets
                .iter()
                .all(|preset| preset.definition.name != "demo")
        );
    }

    #[test]
    fn reports_the_exit_code_once_the_command_exits() {
        let dirs = AgentDirs::new();
        dirs.write_presets("[[preset]]\nname = \"fails\"\ncommand = \"exit 3\"\ncwd = \"/\"\n");
        let agent = RunningAgent::start_in(dirs);
        let mut stream = UnixStream::connect(agent.socket()).unwrap();

        start_preset(&mut stream, "fails", false);

        let view =
            wait_for_preset_state(&mut stream, "fails", PresetState::Exited { code: Some(3) });
        assert_eq!(view.pid, None);
    }

    #[test]
    fn declines_to_start_while_another_process_holds_an_expected_port() {
        let project = tempfile::tempdir().unwrap();
        let holder = ChildListener::start_in(project.path());
        let dirs = AgentDirs::new();
        dirs.write_presets(&listening_preset("demo", holder.port));
        let agent = RunningAgent::start_in(dirs);
        let mut stream = UnixStream::connect(agent.socket()).unwrap();
        wait_for_server(&mut stream, holder.pid());

        let reply = start_preset(&mut stream, "demo", false);

        let Reply::PresetStarted(result) = reply else {
            panic!("expected a start result, got {reply:?}");
        };
        assert!(!result.is_started);
        let conflicts: Vec<(u16, u32)> = result
            .port_conflicts
            .iter()
            .map(|conflict| (conflict.port, conflict.pid))
            .collect();
        assert_eq!(conflicts, vec![(holder.port, holder.pid())]);
        assert_eq!(
            preset_view(&request_snapshot(&mut stream), "demo").state,
            PresetState::Stopped
        );
    }
}

mod sweep {
    use super::*;

    #[test]
    fn keeping_the_newest_leaves_one_of_three_listeners_from_one_folder() {
        let project = tempfile::tempdir().unwrap();
        let project_path = std::fs::canonicalize(project.path()).unwrap();
        let mut helpers: Vec<ChildListener> = (0..3)
            .map(|_| ChildListener::start_in(&project_path))
            .collect();
        let agent = RunningAgent::start();
        let mut stream = UnixStream::connect(agent.socket()).unwrap();
        let project_cwd = project_path.to_string_lossy().into_owned();
        let snapshot = wait_for_snapshot(&mut stream, |snapshot| {
            snapshot
                .duplicate_groups
                .iter()
                .any(|group| group.cwd == project_cwd && group.pids.len() == 3)
        });
        let group_pids = snapshot
            .duplicate_groups
            .iter()
            .find(|group| group.cwd == project_cwd)
            .unwrap()
            .pids
            .clone();
        let newest = group_pids[0];

        let planned = send(
            &mut stream,
            Request::SweepPlan(SweepSelection::KeepNewest {
                pids: Some(group_pids),
            }),
        );
        let Reply::SweepPlanned(plan) = planned else {
            panic!("expected a plan, got {planned:?}");
        };
        let targets: Vec<StopRequest> = plan
            .targets
            .iter()
            .map(|server| StopRequest {
                pid: server.pid,
                started_at: server.started_at,
            })
            .collect();
        let swept = send(&mut stream, Request::Sweep(SweepRequest { targets }));
        let after = request_snapshot(&mut stream);

        assert_eq!(plan.targets.len(), 2);
        assert!(plan.targets.iter().all(|server| server.pid != newest));
        let Reply::Swept(result) = swept else {
            panic!("expected a Sweep result, got {swept:?}");
        };
        assert_eq!(result.stopped.len(), 2, "{result:?}");
        assert!(result.failed.is_empty(), "{result:?}");
        let remaining: Vec<u32> = after
            .servers
            .iter()
            .filter(|server| server.cwd.as_deref() == Some(project_cwd.as_str()))
            .map(|server| server.pid)
            .collect();
        assert_eq!(remaining, vec![newest]);
        for helper in &mut helpers {
            let is_newest = helper.pid() == newest;
            assert_eq!(helper.has_exited_within(EXIT_TIMEOUT), !is_newest);
        }
    }

    #[test]
    fn keeping_the_newest_of_one_group_leaves_the_folders_other_group_alone() {
        let project = tempfile::tempdir().unwrap();
        let project_path = std::fs::canonicalize(project.path()).unwrap();
        let web: Vec<ChildListener> = (0..2)
            .map(|_| ChildListener::start_with_argument_in(&project_path, "web"))
            .collect();
        let api: Vec<ChildListener> = (0..2)
            .map(|_| ChildListener::start_with_argument_in(&project_path, "api"))
            .collect();
        let web_pids: BTreeSet<u32> = web.iter().map(ChildListener::pid).collect();
        let api_pids: BTreeSet<u32> = api.iter().map(ChildListener::pid).collect();
        let agent = RunningAgent::start();
        let mut stream = UnixStream::connect(agent.socket()).unwrap();
        let snapshot = wait_for_snapshot(&mut stream, |snapshot| {
            web_pids
                .union(&api_pids)
                .all(|pid| snapshot.servers.iter().any(|server| server.pid == *pid))
        });
        let project_cwd = project_path.to_string_lossy();
        let groups: Vec<&Vec<u32>> = snapshot
            .duplicate_groups
            .iter()
            .filter(|group| group.cwd == project_cwd)
            .map(|group| &group.pids)
            .collect();

        assert_eq!(groups.len(), 2, "{snapshot:#?}");
        let web_group = groups
            .into_iter()
            .find(|pids| pids.iter().copied().collect::<BTreeSet<_>>() == web_pids)
            .expect("a group of the web servers alone");
        let planned = send(
            &mut stream,
            Request::SweepPlan(SweepSelection::KeepNewest {
                pids: Some(web_group.clone()),
            }),
        );

        let Reply::SweepPlanned(plan) = planned else {
            panic!("expected a plan, got {planned:?}");
        };
        let target_pids: Vec<u32> = plan.targets.iter().map(|server| server.pid).collect();
        assert_eq!(target_pids, vec![web_group[1]]);
    }

    #[test]
    fn planning_alone_stops_nothing() {
        let project = tempfile::tempdir().unwrap();
        let project_path = std::fs::canonicalize(project.path()).unwrap();
        let mut helpers: Vec<ChildListener> = (0..2)
            .map(|_| ChildListener::start_in(&project_path))
            .collect();
        let agent = RunningAgent::start();
        let mut stream = UnixStream::connect(agent.socket()).unwrap();
        let targets: Vec<StopRequest> = helpers
            .iter()
            .map(|helper| {
                let server = wait_for_server(&mut stream, helper.pid());
                StopRequest {
                    pid: server.pid,
                    started_at: server.started_at,
                }
            })
            .collect();

        let planned = send(
            &mut stream,
            Request::SweepPlan(SweepSelection::Checked { targets }),
        );

        assert!(matches!(planned, Reply::SweepPlanned(ref plan) if plan.targets.len() == 2));
        assert!(helpers.iter_mut().all(ChildListener::is_running));
    }
}

fn put_preset(
    stream: &mut UnixStream,
    original_name: Option<&str>,
    definition: &PresetDefinition,
) -> Reply {
    send(
        stream,
        Request::PresetPut(PresetPutRequest {
            original_name: original_name.map(str::to_string),
            definition: definition.clone(),
        }),
    )
}

fn definition_in(name: &str, cwd: &Path) -> PresetDefinition {
    PresetDefinition {
        name: name.into(),
        command: "exec sleep 300".into(),
        cwd: cwd.display().to_string(),
        ports: vec![7004],
        env: [("NODE_ENV".to_string(), "development".to_string())].into(),
    }
}

fn presets_on_disk(dirs: &AgentDirs) -> Vec<PresetDefinition> {
    let text = std::fs::read_to_string(paths::presets_path(dirs.config.path())).unwrap();
    parse_presets(&text).unwrap()
}

mod preset_edit {
    use super::*;

    #[test]
    fn a_saved_preset_lands_in_the_file_and_the_next_snapshot() {
        let dirs = AgentDirs::new();
        let agent = RunningAgent::start_in(Arc::clone(&dirs));
        let mut stream = UnixStream::connect(agent.socket()).unwrap();
        let definition = definition_in("web", dirs.config.path());

        let saved = put_preset(&mut stream, None, &definition);
        let snapshot = request_snapshot(&mut stream);

        assert_eq!(saved, Reply::PresetSaved(PresetName { name: "web".into() }));
        assert_eq!(presets_on_disk(&dirs), vec![definition.clone()]);
        let view = preset_view(&snapshot, "web");
        assert_eq!(view.definition, definition);
        assert!(view.is_defined);
    }

    #[test]
    fn a_new_file_is_readable_by_the_user_alone() {
        let dirs = AgentDirs::new();
        let agent = RunningAgent::start_in(Arc::clone(&dirs));
        let mut stream = UnixStream::connect(agent.socket()).unwrap();

        put_preset(&mut stream, None, &definition_in("web", dirs.config.path()));

        assert_eq!(mode_of(&paths::presets_path(dirs.config.path())), 0o600);
    }

    #[test]
    fn saving_and_deleting_keep_the_files_permissions() {
        for mode in [0o600, 0o640] {
            let dirs = AgentDirs::new();
            dirs.write_presets("# mine\n");
            let file = paths::presets_path(dirs.config.path());
            std::fs::set_permissions(&file, Permissions::from_mode(mode)).unwrap();
            // An interrupted save left its file behind, open to everyone.
            let interrupted = file.with_extension("toml.tmp");
            std::fs::write(&interrupted, "").unwrap();
            std::fs::set_permissions(&interrupted, Permissions::from_mode(0o666)).unwrap();
            let agent = RunningAgent::start_in(Arc::clone(&dirs));
            let mut stream = UnixStream::connect(agent.socket()).unwrap();

            put_preset(&mut stream, None, &definition_in("web", dirs.config.path()));
            let mode_after_saving = mode_of(&file);
            let deleted = send(
                &mut stream,
                Request::PresetDelete(PresetName { name: "web".into() }),
            );

            assert!(matches!(deleted, Reply::PresetDeleted(_)));
            assert_eq!((mode_after_saving, mode_of(&file)), (mode, mode));
        }
    }

    #[test]
    fn a_symlinked_file_is_edited_where_it_lives_with_its_permissions() {
        let dirs = AgentDirs::new();
        let dotfiles = tempfile::tempdir().unwrap();
        let real_file = dotfiles.path().join("leftlit.toml");
        std::fs::write(&real_file, "").unwrap();
        std::fs::set_permissions(&real_file, Permissions::from_mode(0o600)).unwrap();
        let link = paths::presets_path(dirs.config.path());
        std::os::unix::fs::symlink(&real_file, &link).unwrap();
        let agent = RunningAgent::start_in(Arc::clone(&dirs));
        let mut stream = UnixStream::connect(agent.socket()).unwrap();

        put_preset(&mut stream, None, &definition_in("web", dirs.config.path()));

        assert!(link.is_symlink());
        assert_eq!(mode_of(&real_file), 0o600);
        let written = std::fs::read_to_string(&real_file).unwrap();
        assert_eq!(parse_presets(&written).unwrap()[0].name, "web");
    }

    #[test]
    fn lists_the_run_commands_of_a_folder_and_none_without_a_package() {
        let agent = RunningAgent::start();
        let mut stream = UnixStream::connect(agent.socket()).unwrap();
        let project = tempfile::tempdir().unwrap();
        std::fs::write(project.path().join("pnpm-lock.yaml"), "").unwrap();
        let mut run_commands = || {
            let folder = project.path().display().to_string();
            send(
                &mut stream,
                Request::RunCommands(RunCommandsRequest { folder }),
            )
        };

        let without_package = run_commands();
        std::fs::write(
            project.path().join("package.json"),
            r#"{"scripts": {"dev": "vite"}}"#,
        )
        .unwrap();
        let with_package = run_commands();

        assert_eq!(without_package, Reply::RunCommands(Vec::new()));
        assert_eq!(
            with_package,
            Reply::RunCommands(vec![RunCommand {
                script: "dev".into(),
                command: "pnpm dev".into(),
            }])
        );
    }

    #[test]
    fn renaming_replaces_the_preset_in_place() {
        let dirs = AgentDirs::new();
        let agent = RunningAgent::start_in(Arc::clone(&dirs));
        let mut stream = UnixStream::connect(agent.socket()).unwrap();
        put_preset(&mut stream, None, &definition_in("web", dirs.config.path()));
        put_preset(&mut stream, None, &definition_in("api", dirs.config.path()));

        put_preset(
            &mut stream,
            Some("web"),
            &definition_in("site", dirs.config.path()),
        );

        let names: Vec<_> = presets_on_disk(&dirs)
            .into_iter()
            .map(|preset| preset.name)
            .collect();
        assert_eq!(names, ["site", "api"]);
    }

    #[test]
    fn refuses_a_missing_folder_a_taken_name_and_an_empty_command() {
        let dirs = AgentDirs::new();
        let agent = RunningAgent::start_in(Arc::clone(&dirs));
        let mut stream = UnixStream::connect(agent.socket()).unwrap();
        put_preset(&mut stream, None, &definition_in("web", dirs.config.path()));
        let mut empty_command = definition_in("api", dirs.config.path());
        empty_command.command = "  ".into();

        let missing_folder = put_preset(
            &mut stream,
            None,
            &definition_in("api", Path::new("/no/such/folder")),
        );
        let taken = put_preset(&mut stream, None, &definition_in("web", dirs.config.path()));
        let empty = put_preset(&mut stream, None, &empty_command);

        assert_refused(&missing_folder, ProtocolErrorCode::PresetFolderMissing);
        assert_refused(&taken, ProtocolErrorCode::PresetNameTaken);
        assert_refused(&empty, ProtocolErrorCode::PresetCommandEmpty);
        assert_eq!(presets_on_disk(&dirs).len(), 1);
    }

    #[test]
    fn leaves_a_broken_file_untouched() {
        let dirs = AgentDirs::new();
        dirs.write_presets("[[preset]\n");
        let agent = RunningAgent::start_in(Arc::clone(&dirs));
        let mut stream = UnixStream::connect(agent.socket()).unwrap();

        let reply = put_preset(&mut stream, None, &definition_in("web", dirs.config.path()));

        assert_refused(&reply, ProtocolErrorCode::PresetConfigUneditable);
        assert_eq!(
            std::fs::read_to_string(paths::presets_path(dirs.config.path())).unwrap(),
            "[[preset]\n"
        );
    }

    #[test]
    fn deleting_removes_it_from_the_file_and_the_snapshot() {
        let dirs = AgentDirs::new();
        let agent = RunningAgent::start_in(Arc::clone(&dirs));
        let mut stream = UnixStream::connect(agent.socket()).unwrap();
        put_preset(&mut stream, None, &definition_in("web", dirs.config.path()));
        let delete = || Request::PresetDelete(PresetName { name: "web".into() });

        let deleted = send(&mut stream, delete());
        let missing = send(&mut stream, delete());

        assert_eq!(
            deleted,
            Reply::PresetDeleted(PresetName { name: "web".into() })
        );
        assert_refused(&missing, ProtocolErrorCode::PresetNotFound);
        assert!(presets_on_disk(&dirs).is_empty());
        assert!(request_snapshot(&mut stream).presets.is_empty());
    }

    #[test]
    fn a_hand_edit_shows_up_without_a_request() {
        let dirs = AgentDirs::new();
        let agent = RunningAgent::start_in(Arc::clone(&dirs));
        let mut stream = UnixStream::connect(agent.socket()).unwrap();
        request_snapshot(&mut stream);

        dirs.write_presets(
            "[[preset]]\nname = \"docs\"\ncommand = \"mkdocs serve\"\ncwd = \"/\"\n",
        );
        let snapshot = wait_for_snapshot(&mut stream, |snapshot| !snapshot.presets.is_empty());

        assert_eq!(
            preset_view(&snapshot, "docs").definition.command,
            "mkdocs serve"
        );
    }
}

/// One connection that follows a log; each read waits at most [`SAMPLE_TIMEOUT`].
struct LogStream {
    reader: BufReader<UnixStream>,
}

const LOG_REQUEST_ID: u32 = 31;

impl LogStream {
    fn open(agent: &RunningAgent, name: &str, lines: u32) -> Self {
        let mut stream = UnixStream::connect(agent.socket()).unwrap();
        stream.set_read_timeout(Some(SAMPLE_TIMEOUT)).unwrap();
        let line = encode_line(&ClientMessage {
            id: LOG_REQUEST_ID,
            request: Request::LogTail(LogTailRequest {
                name: name.into(),
                lines,
            }),
        })
        .unwrap();
        stream.write_all(line.as_bytes()).unwrap();
        Self {
            reader: BufReader::new(stream),
        }
    }

    fn next_lines(&mut self) -> LogLines {
        let mut line = String::new();
        self.reader
            .read_line(&mut line)
            .expect("a log batch within the timeout");
        let message: AgentMessage = decode_line(&line).unwrap();
        assert_eq!(message.id, LOG_REQUEST_ID);
        match message.reply {
            Reply::LogLines(lines) => lines,
            other => panic!("expected log lines, got {other:?}"),
        }
    }
}

/// Prints three lines, waits for a `go` file in its folder, prints a fourth, then idles.
fn chatty_preset(cwd: &Path) -> String {
    format!(
        "[[preset]]\nname = \"chatty\"\ncommand = '''printf 'one\\ntwo\\nthree\\n'; while [ ! -e go ]; do sleep 0.05; done; echo four; exec sleep 300'''\ncwd = \"{}\"\n",
        cwd.display()
    )
}

fn wait_for_log(dirs: &AgentDirs, name: &str, text: &str) {
    let path = dirs.state.path().join("logs").join(format!("{name}.log"));
    let deadline = Instant::now() + SAMPLE_TIMEOUT;
    while !std::fs::read_to_string(&path).is_ok_and(|log| log.contains(text)) {
        assert!(Instant::now() < deadline, "{path:?} never held {text:?}");
        thread::sleep(Duration::from_millis(50));
    }
}

fn restart_preset(stream: &mut UnixStream, name: &str) -> Reply {
    send(
        stream,
        Request::PresetRestart(PresetStartRequest {
            name: name.into(),
            is_port_conflict_accepted: false,
        }),
    )
}

mod log_tail {
    use super::*;

    #[test]
    fn sends_the_last_lines_then_new_ones_then_a_new_run() {
        let work = tempfile::tempdir().unwrap();
        let dirs = AgentDirs::new();
        dirs.write_presets(&chatty_preset(work.path()));
        let agent = RunningAgent::start_in(Arc::clone(&dirs));
        let mut control = UnixStream::connect(agent.socket()).unwrap();
        start_preset(&mut control, "chatty", false);
        let first_run = GroupGuard::of(&wait_for_preset_state(
            &mut control,
            "chatty",
            PresetState::Running,
        ));
        wait_for_log(&dirs, "chatty", "three\n");

        let mut log = LogStream::open(&agent, "chatty", 2);
        let last = log.next_lines();
        std::fs::write(work.path().join("go"), "").unwrap();
        let appended = log.next_lines();
        std::fs::remove_file(work.path().join("go")).unwrap();
        let restarted = restart_preset(&mut control, "chatty");
        let new_run = log.next_lines();
        let _second_run = GroupGuard::of(&wait_for_preset_state(
            &mut control,
            "chatty",
            PresetState::Running,
        ));

        assert_eq!(
            last,
            LogLines {
                lines: vec!["two".into(), "three".into()],
                is_new_run: false,
            }
        );
        assert_eq!(appended.lines, ["four"]);
        assert!(
            matches!(restarted, Reply::PresetStarted(_)),
            "{restarted:?}"
        );
        assert!(new_run.is_new_run);
        assert_eq!(new_run.lines[0], "one");
        drop(first_run);
    }

    #[test]
    fn a_preset_that_never_started_shows_its_first_lines_once_it_starts() {
        let work = tempfile::tempdir().unwrap();
        let dirs = AgentDirs::new();
        dirs.write_presets(&chatty_preset(work.path()));
        let agent = RunningAgent::start_in(Arc::clone(&dirs));
        let mut control = UnixStream::connect(agent.socket()).unwrap();

        let mut log = LogStream::open(&agent, "chatty", 100);
        let first = log.next_lines();
        start_preset(&mut control, "chatty", false);
        let started = log.next_lines();
        let _group = GroupGuard::of(&wait_for_preset_state(
            &mut control,
            "chatty",
            PresetState::Running,
        ));

        assert!(first.lines.is_empty());
        assert_eq!(started.lines[0], "one");
    }

    #[test]
    fn refuses_an_unknown_preset_and_keeps_answering() {
        let agent = RunningAgent::start();
        let mut stream = UnixStream::connect(agent.socket()).unwrap();

        let refused = send(
            &mut stream,
            Request::LogTail(LogTailRequest {
                name: "../../etc/passwd".into(),
                lines: 10,
            }),
        );

        assert_refused(&refused, ProtocolErrorCode::PresetNotFound);
        assert!(matches!(
            send(&mut stream, Request::Snapshot),
            Reply::Snapshot(_)
        ));
    }
}
