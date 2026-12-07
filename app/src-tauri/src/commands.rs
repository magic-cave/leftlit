use std::path::Path;
use std::time::{Duration, Instant};

use leftlit_core::protocol::AgentHello;
use tauri::{AppHandle, State};

use crate::LocalAgent;
use crate::agent_client::{self, AgentClientError};
use crate::launch_agent;

// Goal: cover a LaunchAgent that launchd is still starting right after registration.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const HELLO_TIMEOUT: Duration = Duration::from_secs(3);
const RESTART_TIMEOUT: Duration = Duration::from_secs(10);
const RESTART_RETRY_INTERVAL: Duration = Duration::from_millis(200);
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const FALLBACK_LOCALE: &str = "en";

/// Errors reach the UI as technical detail; the UI shows its own translated message above it.
#[tauri::command]
pub async fn agent_hello(agent: State<'_, LocalAgent>) -> Result<AgentHello, String> {
    agent.registration.clone()?;
    let _one_at_a_time = agent.hello_lock.lock().await;
    match greet_local(&agent.socket).await {
        Ok(hello) if hello.agent_version == APP_VERSION => return Ok(hello),
        Err(error @ AgentClientError::Connect { .. }) => return Err(error.to_string()),
        Ok(_) | Err(_) => {}
    }
    // An Agent that answers with another version, or in a shape this app cannot read, is an older
    // build that launchd keeps running after an in-place app upgrade.
    launch_agent::restart().map_err(|error| error.to_string())?;
    wait_for_current_agent(&agent.socket).await
}

async fn wait_for_current_agent(socket: &Path) -> Result<AgentHello, String> {
    let deadline = Instant::now() + RESTART_TIMEOUT;
    loop {
        let result = greet_local(socket).await;
        if let Ok(hello) = &result
            && hello.agent_version == APP_VERSION
        {
            return Ok(hello.clone());
        }
        if Instant::now() >= deadline {
            return Err(match result {
                Ok(hello) => format!(
                    "the Agent still reports version {} after a restart; the app is {APP_VERSION}",
                    hello.agent_version
                ),
                Err(error) => error.to_string(),
            });
        }
        tokio::time::sleep(RESTART_RETRY_INTERVAL).await;
    }
}

async fn greet_local(socket: &Path) -> Result<AgentHello, AgentClientError> {
    let stream = agent_client::connect_local(socket, CONNECT_TIMEOUT).await?;
    tokio::time::timeout(HELLO_TIMEOUT, agent_client::greet(stream))
        .await
        .map_err(|_| AgentClientError::Timeout(HELLO_TIMEOUT))?
}

#[tauri::command]
pub fn system_locale() -> String {
    sys_locale::get_locale().unwrap_or_else(|| FALLBACK_LOCALE.to_string())
}

#[tauri::command]
pub fn quit_app(app: AppHandle) {
    app.exit(0);
}
