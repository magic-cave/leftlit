//! Keeps every Host's view fresh. Each Host polls on its own task — every 2 seconds while the
//! popover or another window is open and every 10 seconds otherwise — so a Host that does not
//! answer never holds up the others. Remote Hosts get their Agent installed and upgraded here.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use leftlit_core::protocol::{
    AgentHello, AgentMessage, LogLines, LogTailRequest, PROTOCOL_VERSION, ProtocolErrorCode, Reply,
    Request, Snapshot,
};
use serde::Serialize;
use tokio::sync::Notify;
use ts_rs::TS;

use crate::agent_client::AgentClientError;
use crate::host_config::RemoteHostConfig;
use crate::launch_agent;
use crate::remote_install::{self, LingerReport};
use crate::transport::{SSH_FAILURE_EXIT_CODE, Session, Transport};
use crate::tunnel::{PortTunnel, Tunnels};

pub const LOCAL_HOST_ID: &str = "local";
pub const HOSTS_VIEW_EVENT: &str = "hosts-view";
const REMOTE_HOST_ID_PREFIX: &str = "ssh:";
const OPEN_INTERVAL: Duration = Duration::from_secs(2);
const CLOSED_INTERVAL: Duration = Duration::from_secs(10);
// Constraint: a remote snapshot crosses the network, so it gets more room than a local one needs.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
const RESTART_TIMEOUT: Duration = Duration::from_secs(10);
const RESTART_RETRY_INTERVAL: Duration = Duration::from_millis(200);
// Constraint: covers the longest change, stopping a Preset: its 10-second grace period, the
// 2-second wait after SIGKILL and the fresh sample the Agent takes before answering.
const CHANGE_TIMEOUT: Duration = Duration::from_secs(20);
// Goal: a Host whose install keeps failing is not sent the Agent on every poll.
const INSTALL_RETRY_INTERVAL: Duration = Duration::from_secs(300);
// Goal: a lingering warning goes away soon after the user runs the command it shows.
const LINGER_RECHECK_INTERVAL: Duration = Duration::from_secs(60);
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// What the popover shows for one Host.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(tag = "status", rename_all = "snake_case")]
#[ts(export, export_to = "../host/")]
pub enum HostView {
    Connecting,
    /// The app is installing or upgrading the Agent on a remote Host.
    Installing,
    Connected {
        hello: AgentHello,
        snapshot: Box<Snapshot>,
    },
    /// `detail` is technical; the UI shows its own translated message above it.
    Unreachable {
        detail: String,
    },
}

/// One Host as the UI lists it.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export, export_to = "../host/")]
pub struct HostEntry {
    pub id: String,
    /// `None` for this Mac, which the UI names in the user's language.
    pub remote: Option<RemoteHostConfig>,
    pub view: HostView,
    /// When the Agent last answered, in milliseconds since the Unix epoch.
    #[ts(type = "number | null")]
    pub last_seen_at_ms: Option<u64>,
    /// Set when the Host stops the Agent at logout: the command that keeps it running.
    pub linger_command: Option<String>,
    /// The Host's ports opened on this Mac's localhost, or that could not be; none for this Mac.
    pub tunnels: Vec<PortTunnel>,
}

/// What a log window receives while it follows a Preset's log.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(tag = "kind", content = "data", rename_all = "snake_case")]
#[ts(export, export_to = "../host/")]
pub enum LogEvent {
    Lines(LogLines),
    /// The stream stopped (the Agent restarted or the connection broke); `detail` is technical.
    Ended {
        detail: String,
    },
}

/// Why a request that changes the Host did not happen. `code` is set when the Agent refused it;
/// `detail` is technical, and the UI shows its own translated message above it.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export, export_to = "../host/")]
pub struct RequestFailure {
    pub code: Option<ProtocolErrorCode>,
    pub detail: String,
}

impl RequestFailure {
    pub fn unexpected(reply: &Reply) -> Self {
        Self::app(format!("the Agent answered with {reply:?}"))
    }

    /// A failure on the app's side, before or around the Agent.
    pub fn app(detail: impl Into<String>) -> Self {
        Self {
            code: None,
            detail: detail.into(),
        }
    }
}

impl From<AgentClientError> for RequestFailure {
    fn from(error: AgentClientError) -> Self {
        match error {
            AgentClientError::Rejected(refusal) => Self {
                code: Some(refusal.code),
                detail: refusal.message,
            },
            other => Self::app(other.to_string()),
        }
    }
}

/// How a Host's Agent is kept running and current.
pub enum AgentSetup {
    /// This Mac: launchd runs the bundled Agent, restarted when it is an older build.
    LaunchAgent { registration: Result<(), String> },
    /// A remote Host: installed over ssh, and installed again when its version differs.
    Ssh { linux_agents_dir: PathBuf },
    /// Connect only; nothing installs or restarts the Agent.
    #[cfg(test)]
    Manual,
}

pub fn remote_host_id(alias: &str) -> String {
    format!("{REMOTE_HOST_ID_PREFIX}{alias}")
}

pub struct Host {
    pub id: String,
    pub remote: Option<RemoteHostConfig>,
    /// `None` for this Mac, whose ports are on its localhost already.
    pub tunnels: Option<Tunnels>,
    transport: Box<dyn Transport>,
    setup: AgentSetup,
    status: Mutex<HostStatus>,
    wake: Notify,
}

#[derive(Default)]
struct HostStatus {
    view: Option<HostView>,
    last_seen_at_ms: Option<u64>,
    linger_command: Option<String>,
    linger_checked_at: Option<Instant>,
    last_install_at: Option<Instant>,
    is_reinstall_requested: bool,
}

/// Called after each change to a Host's view.
pub type OnChange = Arc<dyn Fn(&Host) + Send + Sync>;

impl Host {
    pub fn new(
        id: String,
        remote: Option<RemoteHostConfig>,
        transport: Box<dyn Transport>,
        setup: AgentSetup,
    ) -> Self {
        Self {
            id,
            tunnels: remote
                .as_ref()
                .map(|remote| Tunnels::over_ssh(&remote.alias)),
            remote,
            transport,
            setup,
            status: Mutex::new(HostStatus::default()),
            wake: Notify::new(),
        }
    }

    pub fn entry(&self) -> HostEntry {
        let status = self.lock_status();
        HostEntry {
            id: self.id.clone(),
            remote: self.remote.clone(),
            view: status.view.clone().unwrap_or(HostView::Connecting),
            last_seen_at_ms: status.last_seen_at_ms,
            linger_command: status.linger_command.clone(),
            tunnels: self.tunnels.as_ref().map_or_else(Vec::new, Tunnels::list),
        }
    }

    #[cfg(test)]
    pub fn view(&self) -> HostView {
        self.entry().view
    }

    pub fn refresh_now(&self) {
        self.wake.notify_one();
    }

    /// Installs the Agent again on the next poll, even when its version matches.
    pub fn request_reinstall(&self) {
        self.lock_status().is_reinstall_requested = true;
        self.wake.notify_one();
    }

    /// Sends a request that changes the Host (Stop, Preset start or stop) on a connection of its
    /// own, so polling goes on during a grace period, then refreshes at once to show the effect.
    pub async fn change(&self, request: Request) -> Result<Reply, RequestFailure> {
        self.check_registration()?;
        let result = match self.transport.open().await {
            Ok(mut session) => tokio::time::timeout(CHANGE_TIMEOUT, session.request(request))
                .await
                .unwrap_or(Err(AgentClientError::Timeout(CHANGE_TIMEOUT))),
            Err(error) => Err(error),
        };
        self.refresh_now();
        result.map_err(RequestFailure::from)
    }

    /// Sends a request that changes nothing on the Host, on a connection of its own.
    pub async fn ask(&self, request: Request) -> Result<Reply, RequestFailure> {
        self.check_registration()?;
        let mut session = self.transport.open().await?;
        Ok(with_timeout(session.request(request)).await?)
    }

    /// Opens a connection of its own for the log, so polling and changes go on beside it.
    pub async fn open_log(
        &self,
        name: String,
        lines: u32,
    ) -> Result<(LogStream, LogLines), RequestFailure> {
        self.check_registration()?;
        let mut session = self.transport.open().await?;
        let (id, first) =
            with_timeout(session.start_stream(Request::LogTail(LogTailRequest { name, lines })))
                .await?;
        match first {
            Reply::LogLines(first) => Ok((LogStream { session, id }, first)),
            other => Err(RequestFailure::unexpected(&other)),
        }
    }

    /// The log's last lines, without following it.
    pub async fn read_log_tail(
        &self,
        name: String,
        lines: u32,
    ) -> Result<Vec<String>, RequestFailure> {
        let (stream, tail) = self.open_log(name, lines).await?;
        // Closing the connection ends the Agent's side of the stream.
        drop(stream);
        Ok(tail.lines)
    }

    fn check_registration(&self) -> Result<(), RequestFailure> {
        match &self.setup {
            AgentSetup::LaunchAgent {
                registration: Err(detail),
            } => Err(RequestFailure::app(detail.clone())),
            _ => Ok(()),
        }
    }

    fn lock_status(&self) -> MutexGuard<'_, HostStatus> {
        // A panic while holding the lock leaves plain data behind, which is still usable.
        self.status.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn close_tunnels_without_server(&self, snapshot: &Snapshot) {
        if let Some(tunnels) = &self.tunnels {
            let listening_ports = snapshot
                .servers
                .iter()
                .flat_map(|server| server.ports.iter().copied())
                .collect();
            tunnels.close_except(&listening_ports);
        }
    }

    fn set_view(&self, view: HostView) {
        if let HostView::Connected { snapshot, .. } = &view {
            self.close_tunnels_without_server(snapshot);
        }
        let mut status = self.lock_status();
        if matches!(view, HostView::Connected { .. }) {
            status.last_seen_at_ms = Some(now_ms());
        }
        status.view = Some(view);
    }

    async fn poll(&self, session: &mut Option<Session>, on_change: &OnChange) -> HostView {
        if self.lock_status().is_reinstall_requested {
            *session = None;
        }
        if session.is_none() {
            match self.open_current_session(on_change).await {
                Ok(opened) => *session = Some(opened),
                Err(detail) => return HostView::Unreachable { detail },
            }
        }
        let Some(active) = session.as_mut() else {
            return HostView::Connecting;
        };
        match with_timeout(active.snapshot()).await {
            Ok(snapshot) => {
                self.check_linger_if_due().await;
                HostView::Connected {
                    hello: active.hello().clone(),
                    snapshot: Box::new(snapshot),
                }
            }
            Err(error) => {
                // A broken connection is reopened on the next poll.
                *session = None;
                HostView::Unreachable {
                    detail: error.to_string(),
                }
            }
        }
    }

    async fn open_current_session(&self, on_change: &OnChange) -> Result<Session, String> {
        match &self.setup {
            AgentSetup::LaunchAgent { registration } => {
                registration.clone()?;
                self.open_restarting_launch_agent().await
            }
            AgentSetup::Ssh { linux_agents_dir } => {
                self.open_installing_over_ssh(linux_agents_dir, on_change)
                    .await
            }
            #[cfg(test)]
            AgentSetup::Manual => self
                .transport
                .open()
                .await
                .map_err(|error| error.to_string()),
        }
    }

    /// Greets the Agent and, when it is an older build launchd still runs after an in-place app
    /// upgrade (another version, or a reply this app cannot read), restarts it and greets again.
    async fn open_restarting_launch_agent(&self) -> Result<Session, String> {
        match self.transport.open().await {
            Ok(session) if is_current(session.hello()) => return Ok(session),
            Err(error @ AgentClientError::Connect { .. }) => return Err(error.to_string()),
            Ok(_) | Err(_) => {}
        }
        launch_agent::restart().map_err(|error| error.to_string())?;
        self.wait_for_current_agent().await
    }

    /// Greets the Agent and installs it first when it is missing, not running, another version,
    /// or the user asked for a reinstall. A Host ssh cannot reach is left alone.
    async fn open_installing_over_ssh(
        &self,
        linux_agents_dir: &std::path::Path,
        on_change: &OnChange,
    ) -> Result<Session, String> {
        let Some(alias) = self.remote.as_ref().map(|remote| remote.alias.clone()) else {
            return Err("a remote Host needs an ssh alias".to_string());
        };
        let is_forced = std::mem::take(&mut self.lock_status().is_reinstall_requested);
        let reason = if is_forced {
            "the user asked for a reinstall".to_string()
        } else {
            match self.transport.open().await {
                Ok(session) if is_current(session.hello()) => return Ok(session),
                Ok(session) => format!(
                    "the Host runs Agent {} (protocol {}); the app is {APP_VERSION} (protocol {PROTOCOL_VERSION})",
                    session.hello().agent_version,
                    session.hello().protocol_version
                ),
                Err(error) if is_ssh_failure(&error) => return Err(error.to_string()),
                // ssh got in but nothing answered: either the network stalled, or the Agent
                // there is broken; only a Host that ssh still reaches gets a new Agent.
                Err(error) if is_silent(&error) => {
                    if !remote_install::is_reachable(&alias).await {
                        return Err(error.to_string());
                    }
                    error.to_string()
                }
                Err(error) => error.to_string(),
            }
        };
        if !is_forced && !self.claim_install_attempt() {
            return Err(format!(
                "{reason}; the last install did not help, so the next try waits {} minutes",
                INSTALL_RETRY_INTERVAL.as_secs() / 60
            ));
        }
        self.lock_status().last_install_at = Some(Instant::now());
        eprintln!("leftlit: installing the Agent on {alias}: {reason}");
        self.set_view(HostView::Installing);
        on_change(self);
        let report = remote_install::install(&alias, linux_agents_dir)
            .await
            .map_err(|error| format!("installing the Agent on {alias} failed: {error}"))?;
        self.record_linger(&report);
        self.wait_for_current_agent().await
    }

    fn claim_install_attempt(&self) -> bool {
        self.lock_status()
            .last_install_at
            .is_none_or(|at| at.elapsed() >= INSTALL_RETRY_INTERVAL)
    }

    async fn wait_for_current_agent(&self) -> Result<Session, String> {
        let deadline = Instant::now() + RESTART_TIMEOUT;
        loop {
            let result = self.transport.open().await;
            if let Ok(session) = &result
                && is_current(session.hello())
            {
                return result.map_err(|error| error.to_string());
            }
            if Instant::now() >= deadline {
                return Err(match result {
                    Ok(session) => format!(
                        "the Agent still reports version {} (protocol {}) after a restart; the app is {APP_VERSION} (protocol {PROTOCOL_VERSION})",
                        session.hello().agent_version,
                        session.hello().protocol_version
                    ),
                    Err(error) => error.to_string(),
                });
            }
            tokio::time::sleep(RESTART_RETRY_INTERVAL).await;
        }
    }

    /// A remote Host is checked once per app run, and again every minute while it shows the
    /// warning, so running the suggested command clears it.
    async fn check_linger_if_due(&self) {
        let (AgentSetup::Ssh { .. }, Some(remote)) = (&self.setup, &self.remote) else {
            return;
        };
        let is_due = {
            let status = self.lock_status();
            status.linger_checked_at.is_none_or(|at| {
                status.linger_command.is_some() && at.elapsed() >= LINGER_RECHECK_INTERVAL
            })
        };
        if !is_due {
            return;
        }
        match remote_install::read_linger(&remote.alias).await {
            Ok(report) => self.record_linger(&report),
            Err(error) => {
                eprintln!(
                    "leftlit: checking lingering on {} failed: {error}",
                    remote.alias
                );
                self.lock_status().linger_checked_at = Some(Instant::now());
            }
        }
    }

    fn record_linger(&self, report: &LingerReport) {
        let mut status = self.lock_status();
        status.linger_checked_at = Some(Instant::now());
        status.linger_command = (report.is_lingering == Some(false))
            .then(|| format!("sudo loginctl enable-linger {}", report.user));
    }
}

/// Whether ssh itself could not run or reach the Host, as opposed to the Agent there.
fn is_ssh_failure(error: &AgentClientError) -> bool {
    match error {
        AgentClientError::Spawn(_) => true,
        AgentClientError::Bridge { exit_code, .. } => *exit_code == Some(SSH_FAILURE_EXIT_CODE),
        _ => false,
    }
}

/// The bridge ran but no greeting came back in time.
fn is_silent(error: &AgentClientError) -> bool {
    matches!(
        error,
        AgentClientError::Bridge { cause, .. } if matches!(**cause, AgentClientError::Timeout(_))
    )
}

fn is_current(hello: &AgentHello) -> bool {
    hello.agent_version == APP_VERSION && hello.protocol_version == PROTOCOL_VERSION
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}

async fn with_timeout<T>(
    request: impl Future<Output = Result<T, AgentClientError>>,
) -> Result<T, AgentClientError> {
    tokio::time::timeout(REQUEST_TIMEOUT, request)
        .await
        .map_err(|_| AgentClientError::Timeout(REQUEST_TIMEOUT))?
}

/// A connection that carries one Preset's log, and the request id its batches come under.
pub struct LogStream {
    session: Session,
    id: u32,
}

impl LogStream {
    /// The next batch; an error ends the stream.
    pub async fn next(&mut self) -> Result<LogLines, AgentClientError> {
        match self.session.read_reply(self.id).await? {
            Reply::LogLines(lines) => Ok(lines),
            other => Err(AgentClientError::UnexpectedReply {
                expected: self.id,
                actual: Box::new(AgentMessage {
                    id: self.id,
                    reply: other,
                }),
            }),
        }
    }
}

/// Whether anyone is looking, which sets how often every Host polls.
pub struct Viewing {
    is_popover_open: AtomicBool,
    /// Labels of the app's other open windows (table, settings, log).
    open_windows: Mutex<BTreeSet<String>>,
    open_interval: Duration,
    closed_interval: Duration,
}

impl Default for Viewing {
    fn default() -> Self {
        Self::with_intervals(OPEN_INTERVAL, CLOSED_INTERVAL)
    }
}

impl Viewing {
    pub fn with_intervals(open_interval: Duration, closed_interval: Duration) -> Self {
        Self {
            is_popover_open: AtomicBool::new(false),
            open_windows: Mutex::new(BTreeSet::new()),
            open_interval,
            closed_interval,
        }
    }

    /// True when this made someone start looking.
    pub fn set_popover_open(&self, is_open: bool) -> bool {
        let was_viewed = self.is_viewed();
        self.is_popover_open.store(is_open, Ordering::Relaxed);
        is_open && !was_viewed
    }

    /// True when this made someone start looking.
    pub fn set_window_open(&self, label: &str, is_open: bool) -> bool {
        let was_viewed = self.is_viewed();
        let mut open_windows = self
            .open_windows
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if is_open {
            open_windows.insert(label.to_string());
        } else {
            open_windows.remove(label);
        }
        is_open && !was_viewed
    }

    fn is_viewed(&self) -> bool {
        self.is_popover_open.load(Ordering::Relaxed)
            || !self
                .open_windows
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .is_empty()
    }

    fn interval(&self) -> Duration {
        if self.is_viewed() {
            self.open_interval
        } else {
            self.closed_interval
        }
    }
}

/// Polls one Host until the task is aborted.
pub async fn poll_forever(host: Arc<Host>, viewing: Arc<Viewing>, on_change: OnChange) {
    let mut session: Option<Session> = None;
    loop {
        let view = host.poll(&mut session, &on_change).await;
        host.set_view(view);
        on_change(&host);
        tokio::select! {
            () = tokio::time::sleep(viewing.interval()) => {}
            () = host.wake.notified() => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use leftlit_core::preset::PresetDefinition;
    use leftlit_core::protocol::{
        PresetPutRequest, PresetStartRequest, PresetState, RunCommand, RunCommandsRequest,
    };
    use tokio::net::{UnixListener, UnixStream};
    use tokio::sync::mpsc;

    use super::*;
    use crate::transport::LocalSocket;
    use crate::transport::tests::{TestAgent, silent_bridge};

    const FAST_INTERVAL: Duration = Duration::from_millis(100);
    const AGENT_TIMEOUT: Duration = Duration::from_secs(10);

    /// Runs a Preset that prints three lines and fails, and returns once the Agent reports it.
    async fn run_failing_preset(agent: &TestAgent, name: &str) {
        let socket = agent.socket();
        let mut session = LocalSocket { socket }.open().await.expect("open a session");
        session
            .request(Request::PresetPut(PresetPutRequest {
                original_name: None,
                definition: PresetDefinition {
                    name: name.into(),
                    command: "echo first; echo second; echo third; exit 1".into(),
                    cwd: agent.config.path().display().to_string(),
                    ports: Vec::new(),
                    env: Default::default(),
                },
            }))
            .await
            .expect("save the Preset");
        session
            .request(Request::PresetStart(PresetStartRequest {
                name: name.into(),
                is_port_conflict_accepted: false,
            }))
            .await
            .expect("start the Preset");
        let has_failed = async {
            loop {
                let snapshot = session.snapshot().await.expect("snapshot");
                if snapshot.presets[0].state == (PresetState::Exited { code: Some(1) }) {
                    return;
                }
                tokio::time::sleep(FAST_INTERVAL).await;
            }
        };
        tokio::time::timeout(AGENT_TIMEOUT, has_failed)
            .await
            .expect("the Preset exits with code 1");
    }

    #[tokio::test]
    async fn reading_a_log_tail_closes_its_connection_after_the_first_answer() {
        let agent = TestAgent::start();
        run_failing_preset(&agent, "fails").await;
        // Stands between the app and the Agent: its copy ends only once the app hangs up,
        // because the Agent keeps a log connection open for as long as the app does.
        let folder = tempfile::tempdir().unwrap();
        let socket = folder.path().join("between.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        let agent_socket = agent.socket();
        let connection = tokio::spawn(async move {
            let (mut app_side, _) = listener.accept().await.unwrap();
            let mut agent_side = UnixStream::connect(agent_socket).await.unwrap();
            tokio::io::copy_bidirectional(&mut app_side, &mut agent_side).await
        });
        let host = Host::new(
            LOCAL_HOST_ID.into(),
            None,
            Box::new(LocalSocket { socket }),
            AgentSetup::Manual,
        );

        let tail = host.read_log_tail("fails".into(), 2).await.unwrap();

        assert_eq!(tail, ["second", "third"]);
        // How the copy ended does not matter: macOS may report an error for a peer that is gone.
        let _ = tokio::time::timeout(AGENT_TIMEOUT, connection)
            .await
            .expect("the connection closes after the first answer")
            .unwrap();
    }

    #[tokio::test]
    async fn reading_the_log_of_an_unknown_preset_passes_on_the_refusal() {
        let agent = TestAgent::start();
        let host = Host::new(
            "remote".into(),
            None,
            Box::new(agent.bridge()),
            AgentSetup::Manual,
        );

        let failure = host.read_log_tail("missing".into(), 2).await.unwrap_err();

        assert_eq!(failure.code, Some(ProtocolErrorCode::PresetNotFound));
    }

    #[tokio::test]
    async fn asking_a_remote_host_reads_the_run_commands_of_a_folder() {
        let agent = TestAgent::start();
        let folder = agent.config.path();
        std::fs::write(
            folder.join("package.json"),
            r#"{"scripts": {"dev": "vite"}}"#,
        )
        .unwrap();
        let host = Host::new(
            "remote".into(),
            None,
            Box::new(agent.bridge()),
            AgentSetup::Manual,
        );

        let reply = host
            .ask(Request::RunCommands(RunCommandsRequest {
                folder: folder.display().to_string(),
            }))
            .await
            .unwrap();

        let expected = RunCommand {
            script: "dev".into(),
            command: "npm run dev".into(),
        };
        assert_eq!(reply, Reply::RunCommands(vec![expected]));
    }

    #[tokio::test]
    async fn a_silent_host_does_not_hold_up_the_others() {
        let agent = TestAgent::start();
        let viewing = Arc::new(Viewing::with_intervals(FAST_INTERVAL, FAST_INTERVAL));
        viewing.set_popover_open(true);
        let silent_timeout = Duration::from_secs(30);
        let silent = Arc::new(Host::new(
            "silent".into(),
            None,
            Box::new(silent_bridge(silent_timeout)),
            AgentSetup::Manual,
        ));
        let healthy = Arc::new(Host::new(
            "healthy".into(),
            None,
            Box::new(agent.bridge()),
            AgentSetup::Manual,
        ));
        let (sender, mut receiver) = mpsc::unbounded_channel();
        let on_change: OnChange = Arc::new(move |host: &Host| {
            let _ = sender.send((host.id.clone(), host.view()));
        });
        let tasks = [&silent, &healthy].map(|host| {
            tokio::spawn(poll_forever(
                Arc::clone(host),
                Arc::clone(&viewing),
                Arc::clone(&on_change),
            ))
        });

        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        let mut healthy_updates = 0;
        while healthy_updates < 3 {
            let (id, view) = tokio::time::timeout_at(deadline, receiver.recv())
                .await
                .ok()
                .flatten()
                .expect("the healthy Host kept updating");
            if id == "healthy" && matches!(view, HostView::Connected { .. }) {
                healthy_updates += 1;
            }
        }

        assert!(matches!(silent.view(), HostView::Connecting));
        assert!(healthy.entry().last_seen_at_ms.is_some());
        for task in tasks {
            task.abort();
        }
    }

    #[test]
    fn tells_an_ssh_failure_from_a_silent_or_missing_agent() {
        let bridge = |exit_code, cause| AgentClientError::Bridge {
            exit_code,
            stderr: String::new(),
            cause: Box::new(cause),
        };
        let unreachable = bridge(Some(SSH_FAILURE_EXIT_CODE), AgentClientError::Closed);
        let silent = bridge(None, AgentClientError::Timeout(Duration::from_secs(1)));
        let missing = bridge(Some(127), AgentClientError::Closed);

        assert!(is_ssh_failure(&unreachable) && !is_silent(&unreachable));
        assert!(!is_ssh_failure(&silent) && is_silent(&silent));
        assert!(!is_ssh_failure(&missing) && !is_silent(&missing));
    }

    #[test]
    fn a_host_without_lingering_shows_the_command_that_turns_it_on() {
        let host = Host::new(
            remote_host_id("n97"),
            None,
            Box::new(silent_bridge(Duration::from_secs(1))),
            AgentSetup::Manual,
        );

        host.record_linger(&LingerReport {
            user: "shlee".into(),
            is_lingering: Some(false),
        });
        assert_eq!(
            host.entry().linger_command.as_deref(),
            Some("sudo loginctl enable-linger shlee")
        );

        host.record_linger(&LingerReport {
            user: "shlee".into(),
            is_lingering: Some(true),
        });
        assert_eq!(host.entry().linger_command, None);
    }
}
