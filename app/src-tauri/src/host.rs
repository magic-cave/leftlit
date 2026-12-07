//! Keeps this Mac's Host view fresh: polls the Agent every 2 seconds while the popover is open
//! and every 10 seconds while it is closed, updates the menu bar count, and tells the UI.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use leftlit_core::protocol::{
    AgentHello, PROTOCOL_VERSION, ProtocolErrorCode, Snapshot, StopRequest, Stopped,
};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tokio::net::UnixStream;
use tokio::sync::Notify;
use ts_rs::TS;

use crate::agent_client::{self, AgentClientError, AgentSession};
use crate::launch_agent;
use crate::popover;

pub const HOST_VIEW_EVENT: &str = "host-view";
const OPEN_INTERVAL: Duration = Duration::from_secs(2);
const CLOSED_INTERVAL: Duration = Duration::from_secs(10);
// Goal: cover a LaunchAgent that launchd is still starting right after registration.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(3);
const RESTART_TIMEOUT: Duration = Duration::from_secs(10);
const RESTART_RETRY_INTERVAL: Duration = Duration::from_millis(200);
// Constraint: covers the Agent's 5-second grace period, its 2-second wait after SIGKILL and the
// fresh sample it takes before answering.
const STOP_TIMEOUT: Duration = Duration::from_secs(10);
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// What the popover shows for one Host.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(tag = "status", rename_all = "snake_case")]
#[ts(export, export_to = "../host/")]
pub enum HostView {
    Connecting,
    Connected {
        hello: AgentHello,
        snapshot: Snapshot,
    },
    /// `detail` is technical; the UI shows its own translated message above it.
    Unreachable {
        detail: String,
    },
}

/// Why a Stop did not happen. `code` is set when the Agent refused it; `detail` is technical,
/// and the UI shows its own translated message above it.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export, export_to = "../host/")]
pub struct StopFailure {
    pub code: Option<ProtocolErrorCode>,
    pub detail: String,
}

impl From<AgentClientError> for StopFailure {
    fn from(error: AgentClientError) -> Self {
        match error {
            AgentClientError::Rejected(refusal) => Self {
                code: Some(refusal.code),
                detail: refusal.message,
            },
            other => Self {
                code: None,
                detail: other.to_string(),
            },
        }
    }
}

pub struct LocalHost {
    socket: PathBuf,
    registration: Result<(), String>,
    view: Mutex<HostView>,
    is_popover_open: AtomicBool,
    wake: Notify,
}

impl LocalHost {
    pub fn new(socket: PathBuf, registration: Result<(), String>) -> Self {
        Self {
            socket,
            registration,
            view: Mutex::new(HostView::Connecting),
            is_popover_open: AtomicBool::new(false),
            wake: Notify::new(),
        }
    }

    pub fn view(&self) -> HostView {
        self.view
            .lock()
            .map(|view| view.clone())
            .unwrap_or(HostView::Connecting)
    }

    /// Opening the popover refreshes at once, then every [`OPEN_INTERVAL`].
    pub fn set_popover_open(&self, is_open: bool) {
        self.is_popover_open.store(is_open, Ordering::Relaxed);
        if is_open {
            self.wake.notify_one();
        }
    }

    pub fn refresh_now(&self) {
        self.wake.notify_one();
    }

    /// Uses a connection of its own so polling goes on during the grace period, then refreshes
    /// at once so a stopped server leaves the list.
    pub async fn stop(&self, request: StopRequest) -> Result<Stopped, StopFailure> {
        if let Err(detail) = &self.registration {
            return Err(StopFailure {
                code: None,
                detail: detail.clone(),
            });
        }
        let result = match open_session(&self.socket).await {
            Ok(mut session) => tokio::time::timeout(STOP_TIMEOUT, session.stop(request))
                .await
                .unwrap_or(Err(AgentClientError::Timeout(STOP_TIMEOUT))),
            Err(error) => Err(error),
        };
        self.refresh_now();
        result.map_err(StopFailure::from)
    }
}

pub fn start_polling(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let host = app.state::<LocalHost>();
        let mut session: Option<AgentSession<UnixStream>> = None;
        loop {
            let view = poll(&host, &mut session).await;
            publish(&app, &host, view);
            let interval = if host.is_popover_open.load(Ordering::Relaxed) {
                OPEN_INTERVAL
            } else {
                CLOSED_INTERVAL
            };
            tokio::select! {
                () = tokio::time::sleep(interval) => {}
                () = host.wake.notified() => {}
            }
        }
    });
}

async fn poll(host: &LocalHost, session: &mut Option<AgentSession<UnixStream>>) -> HostView {
    if let Err(detail) = &host.registration {
        return HostView::Unreachable {
            detail: detail.clone(),
        };
    }
    if session.is_none() {
        match open_current_session(&host.socket).await {
            Ok(opened) => *session = Some(opened),
            Err(detail) => return HostView::Unreachable { detail },
        }
    }
    let Some(active) = session.as_mut() else {
        return HostView::Connecting;
    };
    match with_timeout(active.snapshot()).await {
        Ok(snapshot) => HostView::Connected {
            hello: active.hello().clone(),
            snapshot,
        },
        Err(error) => {
            // A broken connection is reopened on the next poll.
            *session = None;
            HostView::Unreachable {
                detail: error.to_string(),
            }
        }
    }
}

fn publish(app: &AppHandle, host: &LocalHost, view: HostView) {
    let server_count = match &view {
        HostView::Connected { snapshot, .. } => Some(snapshot.summary.server_count),
        _ => None,
    };
    popover::show_server_count(app, server_count);
    if let Err(error) = app.emit(HOST_VIEW_EVENT, &view) {
        eprintln!("leftlit: sending the Host view to the UI failed: {error}");
    }
    if let Ok(mut current) = host.view.lock() {
        *current = view;
    }
}

fn is_current(hello: &AgentHello) -> bool {
    hello.agent_version == APP_VERSION && hello.protocol_version == PROTOCOL_VERSION
}

/// Greets the Agent and, when it is an older build launchd still runs after an in-place app
/// upgrade (another version, or a reply this app cannot read), restarts it and greets again.
async fn open_current_session(socket: &Path) -> Result<AgentSession<UnixStream>, String> {
    match open_session(socket).await {
        Ok(session) if is_current(session.hello()) => return Ok(session),
        Err(error @ AgentClientError::Connect { .. }) => return Err(error.to_string()),
        Ok(_) | Err(_) => {}
    }
    launch_agent::restart().map_err(|error| error.to_string())?;
    let deadline = Instant::now() + RESTART_TIMEOUT;
    loop {
        let result = open_session(socket).await;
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

async fn open_session(socket: &Path) -> Result<AgentSession<UnixStream>, AgentClientError> {
    let stream = agent_client::connect_local(socket, CONNECT_TIMEOUT).await?;
    with_timeout(AgentSession::open(stream)).await
}

async fn with_timeout<T>(
    request: impl Future<Output = Result<T, AgentClientError>>,
) -> Result<T, AgentClientError> {
    tokio::time::timeout(REQUEST_TIMEOUT, request)
        .await
        .map_err(|_| AgentClientError::Timeout(REQUEST_TIMEOUT))?
}
