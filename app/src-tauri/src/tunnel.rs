//! Opens a port of a remote Host on this Mac's localhost, through an ssh connection of its own per
//! port. Only this Mac can use it: ssh listens on 127.0.0.1.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::io;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream as StdTcpStream};
use std::process::Stdio;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use serde::Serialize;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::net::TcpStream;
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use ts_rs::TS;

use crate::transport::{collect_stderr, lock, ssh_options};

const GUARD_SHELL: &str = "/bin/sh";
/// Runs ssh so that it ends the moment the app closes its end of the pipe, also by dying. Left to
/// itself, ssh stays until the last connection through it closes, and a page with live reload never
/// closes its own. Both sides are in one process group, and whichever ends first ends the group.
const GUARD_SCRIPT: &str = r#"{ cat; kill -s TERM 0; } | { "$@"; kill -s TERM 0; }"#;
const GUARD_NAME: &str = "leftlit-tunnel";
// Goal: the ssh process never counts as a Leftover, which runs from a project folder.
const GUARD_WORKING_FOLDER: &str = "/";

const READY_LINE: &str = "leftlit-tunnel-ready";
/// Run by the remote user's login shell, so it keeps to what sh, zsh and fish all read alike.
const REMOTE_COMMAND: &str = "echo leftlit-tunnel-ready; exec cat";
const ECHO_LINE: &str = "leftlit-tunnel-echo";

// Constraint: longer than ssh's own ConnectTimeout plus the login and the check that follows.
const OPEN_TIMEOUT: Duration = Duration::from_secs(15);
// Goal: what ssh wrote to stderr has been read by the time the reason is looked up in it.
const STDERR_SETTLE: Duration = Duration::from_millis(300);
const UNUSED_PORT_ATTEMPTS: usize = 10;
const LOOPBACK_CONNECT_TIMEOUT: Duration = Duration::from_millis(200);

const CHANNEL_REFUSED: &str = "open failed";
const FORWARDING_PROHIBITED: &str = "administratively prohibited";
/// Followed by the number. ssh also writes it for the forwards in the user's own ssh settings.
const LOCAL_PORT_REFUSED: &str = "cannot listen to port: ";
const LOGIN_ERRORS: [&str; 3] = [
    "Permission denied",
    "Host key verification failed",
    "Too many authentication failures",
];

/// One port of a remote Host that is, was or could not be opened on this Mac.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../host/")]
pub struct PortTunnel {
    /// The port on the Host.
    pub port: u16,
    pub state: TunnelState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(tag = "status", rename_all = "snake_case")]
#[ts(export, export_to = "../host/")]
pub enum TunnelState {
    Opening,
    /// `local_port` differs from the Host's port when this Mac already uses that number.
    Open {
        local_port: u16,
    },
    /// Kept until the user tries again or dismisses it; `detail` is technical.
    Failed {
        reason: TunnelFailureReason,
        detail: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../host/")]
pub enum TunnelFailureReason {
    /// It was open, and then the ssh connection ended.
    Disconnected,
    /// The Host's ssh server does not allow port forwarding.
    ForwardingRefused,
    HostUnreachable,
    LocalPortTaken,
    LoginRefused,
    /// ssh got in, but nothing on the Host accepted a connection on that port.
    ServerUnreachable,
    TimedOut,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TunnelFailure {
    pub reason: TunnelFailureReason,
    pub detail: String,
}

impl TunnelFailure {
    fn new(reason: TunnelFailureReason, detail: impl Into<String>) -> Self {
        Self {
            reason,
            detail: detail.into(),
        }
    }
}

/// Called after each change to a tunnel's state.
pub type OnTunnelChange = Arc<dyn Fn() + Send + Sync>;

/// The tunnels to one remote Host, keyed by the Host's port. Dropping it ends them all.
pub struct Tunnels {
    ssh: Arc<SshCommand>,
    slots: Arc<Mutex<Slots>>,
}

#[derive(Default)]
struct Slots {
    next_generation: u64,
    by_port: BTreeMap<u16, Slot>,
}

struct Slot {
    generation: u64,
    state: TunnelState,
    /// Owns the ssh connection.
    task: JoinHandle<()>,
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.task.abort();
    }
}

enum Opening {
    AlreadyOpen(u16),
    InProgress,
    Started(oneshot::Receiver<Result<u16, TunnelFailure>>),
}

impl Tunnels {
    pub fn over_ssh(alias: &str) -> Self {
        Self::new(SshCommand::for_host(alias))
    }

    fn new(ssh: SshCommand) -> Self {
        Self {
            ssh: Arc::new(ssh),
            slots: Arc::default(),
        }
    }

    pub fn list(&self) -> Vec<PortTunnel> {
        lock(&self.slots)
            .by_port
            .iter()
            .map(|(port, slot)| PortTunnel {
                port: *port,
                state: slot.state.clone(),
            })
            .collect()
    }

    /// The port on this Mac that now leads to the Host's `port`. `None` when it was closed before
    /// it opened, or when an earlier call is still opening it and will answer that caller.
    pub async fn open(
        &self,
        port: u16,
        on_change: OnTunnelChange,
    ) -> Result<Option<u16>, TunnelFailure> {
        match self.begin(port, Arc::clone(&on_change)) {
            Opening::AlreadyOpen(local_port) => Ok(Some(local_port)),
            Opening::InProgress => Ok(None),
            Opening::Started(answer) => {
                on_change();
                // The task drops its sender without an answer only when the tunnel was closed.
                answer.await.map_or(Ok(None), |opened| opened.map(Some))
            }
        }
    }

    pub fn close(&self, port: u16) {
        lock(&self.slots).by_port.remove(&port);
    }

    pub fn close_all(&self) {
        lock(&self.slots).by_port.clear();
    }

    /// Closes the tunnels whose port nothing on the Host listens on any more.
    pub fn close_except(&self, listening_ports: &BTreeSet<u16>) {
        lock(&self.slots)
            .by_port
            .retain(|port, _| listening_ports.contains(port));
    }

    fn begin(&self, port: u16, on_change: OnTunnelChange) -> Opening {
        let mut slots = lock(&self.slots);
        match slots.by_port.get(&port).map(|slot| &slot.state) {
            Some(TunnelState::Open { local_port }) => return Opening::AlreadyOpen(*local_port),
            Some(TunnelState::Opening) => return Opening::InProgress,
            Some(TunnelState::Failed { .. }) | None => {}
        }
        let generation = slots.next_generation;
        slots.next_generation += 1;
        let (sender, answer) = oneshot::channel();
        let reporter = Reporter {
            port,
            generation,
            slots: Arc::downgrade(&self.slots),
            on_change,
        };
        let slot = Slot {
            generation,
            state: TunnelState::Opening,
            task: tokio::spawn(keep_open(Arc::clone(&self.ssh), reporter, sender)),
        };
        slots.by_port.insert(port, slot);
        Opening::Started(answer)
    }
}

/// Writes a task's progress into its own slot, never into one that replaced it.
struct Reporter {
    port: u16,
    generation: u64,
    // Weak, so that a running task does not keep the tunnels of a removed Host alive.
    slots: Weak<Mutex<Slots>>,
    on_change: OnTunnelChange,
}

impl Reporter {
    fn report(&self, state: TunnelState) {
        let Some(slots) = self.slots.upgrade() else {
            return;
        };
        if let Some(slot) = lock(&slots)
            .by_port
            .get_mut(&self.port)
            .filter(|slot| slot.generation == self.generation)
        {
            slot.state = state;
        }
        (self.on_change)();
    }

    fn report_failure(&self, failure: TunnelFailure) {
        let TunnelFailure { reason, detail } = failure;
        eprintln!(
            "leftlit: the tunnel to port {} failed ({reason:?}): {detail}",
            self.port
        );
        self.report(TunnelState::Failed { reason, detail });
    }
}

async fn keep_open(
    ssh: Arc<SshCommand>,
    reporter: Reporter,
    answer: oneshot::Sender<Result<u16, TunnelFailure>>,
) {
    let (mut connection, local_port) = match connect(&ssh, reporter.port).await {
        Ok(connected) => connected,
        Err(failure) => {
            reporter.report_failure(failure.clone());
            // The caller may be gone by now; the state above still shows the failure.
            let _ = answer.send(Err(failure));
            return;
        }
    };
    reporter.report(TunnelState::Open { local_port });
    let _ = answer.send(Ok(local_port));
    reporter.report_failure(connection.wait_until_disconnected().await);
}

async fn connect(ssh: &SshCommand, port: u16) -> Result<(Connection, u16), TunnelFailure> {
    let local_port = pick_local_port(port).map_err(no_local_port)?;
    match open_on(ssh, port, local_port).await {
        // Something took the port between the check and ssh.
        Err(failure) if failure.reason == TunnelFailureReason::LocalPortTaken => {
            let other_port = pick_unused_port().map_err(no_local_port)?;
            let connection = open_on(ssh, port, other_port).await?;
            Ok((connection, other_port))
        }
        opened => opened.map(|connection| (connection, local_port)),
    }
}

fn no_local_port(error: io::Error) -> TunnelFailure {
    TunnelFailure::new(
        TunnelFailureReason::LocalPortTaken,
        format!("cannot find a free port on this Mac: {error}"),
    )
}

async fn open_on(
    ssh: &SshCommand,
    port: u16,
    local_port: u16,
) -> Result<Connection, TunnelFailure> {
    let mut connection = ssh.spawn(port, local_port).map_err(|error| {
        TunnelFailure::new(
            TunnelFailureReason::HostUnreachable,
            format!("cannot run ssh: {error}"),
        )
    })?;
    match tokio::time::timeout(ssh.open_timeout, connection.check(local_port)).await {
        Ok(Ok(())) => Ok(connection),
        Ok(Err(error)) => Err(connection.explain_failed_check(&error, local_port).await),
        Err(_) => Err(TunnelFailure::new(
            TunnelFailureReason::TimedOut,
            format!(
                "ssh did not open the tunnel within {:?}: {}",
                ssh.open_timeout,
                connection.stderr_text()
            ),
        )),
    }
}

/// The same number as on the Host when this Mac does not use it, so that addresses written into
/// the server's own pages and settings keep working.
fn pick_local_port(preferred: u16) -> io::Result<u16> {
    if !is_answered(preferred) && TcpListener::bind((Ipv4Addr::LOCALHOST, preferred)).is_ok() {
        return Ok(preferred);
    }
    pick_unused_port()
}

fn pick_unused_port() -> io::Result<u16> {
    for _ in 0..UNUSED_PORT_ATTEMPTS {
        let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?
            .local_addr()?
            .port();
        if !is_answered(port) {
            return Ok(port);
        }
    }
    Err(io::ErrorKind::AddrInUse.into())
}

/// Whether a server on this Mac already answers there. Binding to 127.0.0.1 succeeds beside a
/// server on `::1` or on every address, and the browser would then open that one: it tries `::1`
/// first for `localhost`.
fn is_answered(port: u16) -> bool {
    [
        SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
        SocketAddr::from((Ipv6Addr::LOCALHOST, port)),
    ]
    .iter()
    .any(|address| StdTcpStream::connect_timeout(address, LOOPBACK_CONNECT_TIMEOUT).is_ok())
}

/// How to run ssh for a tunnel; a stand-in program in tests.
struct SshCommand {
    program: OsString,
    options: Vec<OsString>,
    alias: String,
    open_timeout: Duration,
}

impl SshCommand {
    fn for_host(alias: &str) -> Self {
        let mut options = ssh_options();
        options.extend(
            [
                // Constraint: the app's bridge already holds the ports of any LocalForward or
                // RemoteForward in the alias's own ssh settings, so with "yes" no tunnel to that
                // Host would ever open. Whether this tunnel's port opened is checked instead.
                "-o",
                "ExitOnForwardFailure=no",
                // Goal: a refused forward is always written to stderr, where it is looked up.
                "-o",
                "LogLevel=INFO",
                // Constraint: a shared connection would keep the forward after this ssh ends.
                "-S",
                "none",
            ]
            .map(OsString::from),
        );
        Self {
            program: "ssh".into(),
            options,
            alias: alias.to_string(),
            open_timeout: OPEN_TIMEOUT,
        }
    }

    fn spawn(&self, port: u16, local_port: u16) -> io::Result<Connection> {
        let forward = format!("{}:{local_port}:localhost:{port}", Ipv4Addr::LOCALHOST);
        let mut child = Command::new(GUARD_SHELL)
            .args(["-c", GUARD_SCRIPT, GUARD_NAME])
            .arg(&self.program)
            .args(&self.options)
            .args(["-L", forward.as_str(), self.alias.as_str(), REMOTE_COMMAND])
            .current_dir(GUARD_WORKING_FOLDER)
            .process_group(0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let (Some(stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return Err(io::Error::other("ssh has no stdin, stdout or stderr"));
        };
        Ok(Connection {
            child,
            stdin,
            stdout: BufReader::new(stdout).lines(),
            stderr: collect_stderr("tunnel", stderr),
        })
    }
}

/// A running ssh with its guard; dropping it ends both.
struct Connection {
    child: Child,
    stdin: ChildStdin,
    stdout: Lines<BufReader<ChildStdout>>,
    stderr: Arc<Mutex<String>>,
}

impl Connection {
    /// Succeeds once a connection to `local_port` reaches the Host's port. ssh accepts local
    /// connections even when the Host refuses to forward them, so one is made to find out.
    async fn check(&mut self, local_port: u16) -> io::Result<()> {
        self.read_until(READY_LINE).await?;
        let _probe = TcpStream::connect((Ipv4Addr::LOCALHOST, local_port)).await?;
        // The echo follows the probe through the same connection, so by the time it is back ssh
        // has also heard whether the Host let the probe through.
        self.stdin
            .write_all(format!("{ECHO_LINE}\n").as_bytes())
            .await?;
        self.read_until(ECHO_LINE).await?;
        tokio::time::sleep(STDERR_SETTLE).await;
        let stderr = self.stderr_text();
        // Whatever took the port here may be what answered the probe.
        if is_local_port_refused(&stderr, local_port) {
            return Err(io::Error::other("ssh could not listen on this Mac's port"));
        }
        if stderr.contains(CHANNEL_REFUSED) {
            return Err(io::Error::other("the Host refused the connection"));
        }
        Ok(())
    }

    async fn read_until(&mut self, expected: &str) -> io::Result<()> {
        while let Some(line) = self.stdout.next_line().await? {
            // A login shell may print something of its own in front.
            if line.ends_with(expected) {
                return Ok(());
            }
        }
        Err(io::ErrorKind::UnexpectedEof.into())
    }

    async fn explain_failed_check(&mut self, error: &io::Error, local_port: u16) -> TunnelFailure {
        tokio::time::sleep(STDERR_SETTLE).await;
        let stderr = self.stderr_text();
        TunnelFailure::new(
            failure_reason(&stderr, local_port),
            format!("{error}: {stderr}"),
        )
    }

    async fn wait_until_disconnected(&mut self) -> TunnelFailure {
        let ending = match self.child.wait().await {
            Ok(status) => format!("ssh ended ({status})"),
            Err(error) => format!("cannot wait for ssh: {error}"),
        };
        tokio::time::sleep(STDERR_SETTLE).await;
        TunnelFailure::new(
            TunnelFailureReason::Disconnected,
            format!("{ending}: {}", self.stderr_text()),
        )
    }

    fn stderr_text(&self) -> String {
        lock(&self.stderr).trim().to_string()
    }
}

impl Drop for Connection {
    /// Closing stdin ends the group too, but not while another program the app was starting at
    /// that very moment still holds a copy of the pipe.
    fn drop(&mut self) {
        let Some(group) = self.child.id().and_then(|pid| i32::try_from(pid).ok()) else {
            return;
        };
        // SAFETY: killpg only sends a signal. The group is this child's: its PID is not reused
        // before the child has been waited for, and `id` is `None` from then on.
        // A failure means the group has already ended.
        unsafe { libc::killpg(group, libc::SIGTERM) };
    }
}

/// Read from ssh's messages, since the guard hides ssh's exit code, and 255 says no more.
fn failure_reason(stderr: &str, local_port: u16) -> TunnelFailureReason {
    // The login comes last: "Permission denied" is also why ssh could not open a port of the
    // user's own settings, and forwarding is only refused once the login has worked.
    if is_local_port_refused(stderr, local_port) {
        TunnelFailureReason::LocalPortTaken
    } else if stderr.contains(FORWARDING_PROHIBITED) {
        TunnelFailureReason::ForwardingRefused
    } else if stderr.contains(CHANNEL_REFUSED) {
        TunnelFailureReason::ServerUnreachable
    } else if LOGIN_ERRORS.iter().any(|message| stderr.contains(message)) {
        TunnelFailureReason::LoginRefused
    } else {
        TunnelFailureReason::HostUnreachable
    }
}

fn is_local_port_refused(stderr: &str, local_port: u16) -> bool {
    let refusal = format!("{LOCAL_PORT_REFUSED}{local_port}");
    stderr
        .lines()
        .any(|line| line.trim_end().ends_with(&refusal))
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    const STAND_IN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/test-support/stand-in-ssh.pl");
    const END_TIMEOUT: Duration = Duration::from_secs(5);
    const HOST_PORT: u16 = 5173;

    /// A Host that behaves as `mode` says; see the stand-in program.
    fn stand_in(mode: &str) -> SshCommand {
        SshCommand {
            program: "perl".into(),
            options: vec![STAND_IN.into(), mode.into()],
            alias: "host".into(),
            open_timeout: END_TIMEOUT,
        }
    }

    fn unnoticed() -> OnTunnelChange {
        Arc::new(|| {})
    }

    fn states(tunnels: &Tunnels) -> Vec<TunnelState> {
        tunnels.list().into_iter().map(|each| each.state).collect()
    }

    async fn open(tunnels: &Tunnels, port: u16) -> u16 {
        tunnels
            .open(port, unnoticed())
            .await
            .expect("the tunnel opens")
            .expect("nothing closed it meanwhile")
    }

    async fn wait_until(what: &str, is_reached: impl Fn() -> bool) {
        let deadline = Instant::now() + END_TIMEOUT;
        while !is_reached() {
            assert!(Instant::now() < deadline, "{what}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    async fn assert_ends(local_port: u16) {
        wait_until("the tunnel still listens on this Mac", || {
            !is_answered(local_port)
        })
        .await;
    }

    mod local_port {
        use super::*;

        #[test]
        fn is_the_hosts_number_when_this_mac_does_not_use_it() {
            let unused = pick_unused_port().unwrap();

            assert_eq!(pick_local_port(unused).unwrap(), unused);
        }

        #[test]
        fn is_another_number_when_a_server_here_listens_on_any_loopback_address() {
            for address in ["127.0.0.1:0", "[::1]:0", "0.0.0.0:0"] {
                let server = TcpListener::bind(address).unwrap();
                let taken = server.local_addr().unwrap().port();

                let picked = pick_local_port(taken).unwrap();

                assert_ne!(picked, taken, "{address}");
            }
        }
    }

    mod lifetime {
        use super::*;

        // Tests run side by side, so each takes a number of its own to see its tunnel end.
        fn unused_port() -> u16 {
            pick_unused_port().unwrap()
        }

        #[tokio::test]
        async fn closing_ends_ssh_even_while_a_page_keeps_its_connection() {
            let host_port = unused_port();
            let tunnels = Tunnels::new(stand_in("serve"));
            let local_port = open(&tunnels, host_port).await;
            assert_eq!(states(&tunnels), vec![TunnelState::Open { local_port }]);
            let _page = StdTcpStream::connect((Ipv4Addr::LOCALHOST, local_port)).unwrap();

            tunnels.close(host_port);

            assert!(tunnels.list().is_empty());
            assert_ends(local_port).await;
        }

        /// The app's end of the pipe closes and nothing else happens, as when the app is killed.
        #[tokio::test]
        async fn a_dead_app_leaves_no_ssh_behind() {
            let host_port = unused_port();
            let local_port = unused_port();
            let opened = open_on(&stand_in("serve"), host_port, local_port).await;
            let Ok(mut connection) = opened else {
                panic!("the tunnel opens");
            };
            let _page = StdTcpStream::connect((Ipv4Addr::LOCALHOST, local_port)).unwrap();
            let mut unrelated = Command::new("true").stdin(Stdio::piped()).spawn().unwrap();
            let unrelated_stdin = unrelated.stdin.take().unwrap();

            drop(std::mem::replace(&mut connection.stdin, unrelated_stdin));

            let ended = tokio::time::timeout(END_TIMEOUT, connection.child.wait()).await;
            assert!(ended.is_ok(), "the guard outlived the app");
            assert_ends(local_port).await;
        }

        #[tokio::test]
        async fn dropping_the_host_ends_its_tunnels() {
            let host_port = unused_port();
            let tunnels = Tunnels::new(stand_in("serve"));
            let local_port = open(&tunnels, host_port).await;

            drop(tunnels);

            assert_ends(local_port).await;
        }

        #[tokio::test]
        async fn a_server_that_left_the_list_takes_only_its_own_tunnel_along() {
            let host_port = unused_port();
            let other_port = unused_port();
            let tunnels = Tunnels::new(stand_in("serve"));
            let gone = open(&tunnels, host_port).await;
            let kept = open(&tunnels, other_port).await;

            tunnels.close_except(&BTreeSet::from([other_port]));

            assert_ends(gone).await;
            assert!(is_answered(kept));
            assert_eq!(tunnels.list().len(), 1);
        }

        /// The app's bridge holds the forwards in the alias's own ssh settings.
        #[tokio::test]
        async fn a_forward_from_the_users_ssh_settings_that_fails_does_not_matter() {
            let host_port = unused_port();
            let tunnels = Tunnels::new(stand_in("refuse_other_forward"));

            let local_port = open(&tunnels, host_port).await;

            assert_eq!(states(&tunnels), vec![TunnelState::Open { local_port }]);
        }

        #[tokio::test]
        async fn an_open_tunnel_is_used_again() {
            let host_port = unused_port();
            let tunnels = Tunnels::new(stand_in("serve"));

            let first = open(&tunnels, host_port).await;
            let second = open(&tunnels, host_port).await;

            assert_eq!(first, second);
        }

        #[tokio::test]
        async fn closing_one_that_is_still_opening_answers_its_caller_with_nothing() {
            let host_port = unused_port();
            let tunnels = Tunnels::new(stand_in("never_answer"));

            let (opened, second, ()) = tokio::join!(
                tunnels.open(host_port, unnoticed()),
                tunnels.open(host_port, unnoticed()),
                async { tunnels.close(host_port) },
            );

            assert_eq!(opened, Ok(None));
            assert_eq!(second, Ok(None));
            assert!(tunnels.list().is_empty());
        }

        #[tokio::test]
        async fn a_connection_that_breaks_later_shows_as_disconnected() {
            let host_port = unused_port();
            let tunnels = Tunnels::new(stand_in("drop_later"));
            let local_port = open(&tunnels, host_port).await;

            wait_until("the broken tunnel still counts as open", || {
                matches!(
                    states(&tunnels).as_slice(),
                    [TunnelState::Failed { reason: TunnelFailureReason::Disconnected, detail }]
                        if detail.contains("Timeout, server host not responding.")
                )
            })
            .await;
            assert_ends(local_port).await;
        }
    }

    mod failure {
        use super::*;

        async fn fail(ssh: SshCommand) -> TunnelFailureReason {
            let tunnels = Tunnels::new(ssh);
            let failure = tunnels
                .open(HOST_PORT, unnoticed())
                .await
                .expect_err("the tunnel must not open");
            assert_eq!(
                states(&tunnels),
                vec![TunnelState::Failed {
                    reason: failure.reason,
                    detail: failure.detail,
                }]
            );
            failure.reason
        }

        #[tokio::test]
        async fn a_refused_login_is_told_apart() {
            let reason = fail(stand_in("refuse_login")).await;

            assert_eq!(reason, TunnelFailureReason::LoginRefused);
        }

        #[tokio::test]
        async fn a_host_that_forbids_forwarding_is_found_before_the_browser_opens() {
            let reason = fail(stand_in("refuse_forward")).await;

            assert_eq!(reason, TunnelFailureReason::ForwardingRefused);
        }

        #[tokio::test]
        async fn a_port_taken_here_meanwhile_is_not_mistaken_for_the_tunnel() {
            let other_server = TcpListener::bind("127.0.0.1:0").unwrap();
            let taken = other_server.local_addr().unwrap().port();

            let opened = open_on(&stand_in("serve"), HOST_PORT, taken).await;

            let reason = opened.err().map(|failure| failure.reason);
            assert_eq!(reason, Some(TunnelFailureReason::LocalPortTaken));
        }

        #[tokio::test]
        async fn a_host_that_never_answers_times_out() {
            let reason = fail(SshCommand {
                open_timeout: Duration::from_millis(300),
                ..stand_in("never_answer")
            })
            .await;

            assert_eq!(reason, TunnelFailureReason::TimedOut);
        }

        #[test]
        fn reasons_come_from_what_ssh_writes() {
            let cases = [
                (
                    "bind [127.0.0.1]:80: Permission denied\nchannel_setup_fwd_listener_tcpip: cannot listen to port: 80\nCould not request local forwarding.",
                    TunnelFailureReason::LocalPortTaken,
                ),
                (
                    "bind [127.0.0.1]:8080: Permission denied\nchannel_setup_fwd_listener_tcpip: cannot listen to port: 8080\nchannel 3: open failed: connect failed: Connection refused",
                    TunnelFailureReason::ServerUnreachable,
                ),
                (
                    "Host key verification failed.",
                    TunnelFailureReason::LoginRefused,
                ),
                (
                    "channel 3: open failed: connect failed: Connection refused",
                    TunnelFailureReason::ServerUnreachable,
                ),
                (
                    "ssh: connect to host studio port 22: Operation timed out",
                    TunnelFailureReason::HostUnreachable,
                ),
            ];

            for (stderr, reason) in cases {
                assert_eq!(failure_reason(stderr, 80), reason, "{stderr}");
            }
        }
    }

    #[test]
    fn ssh_never_shares_a_connection_and_outlives_a_failed_forward_of_the_users_own() {
        let ssh = SshCommand::for_host("n97");

        assert_eq!(ssh.program, "ssh");
        assert!(ssh.options.windows(2).any(|pair| pair == ["-S", "none"]));
        assert!(
            ssh.options
                .contains(&OsString::from("ExitOnForwardFailure=no"))
        );
    }
}
