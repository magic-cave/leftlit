use std::process::Command;

use leftlit_core::preset::PresetDefinition;
use leftlit_core::protocol::{
    PresetName, PresetPutRequest, PresetStartRequest, PresetStartResult, PresetStopped, Reply,
    Request, RunCommand, RunCommandsRequest, StopRequest, Stopped, SweepPlan, SweepRequest,
    SweepResult, SweepSelection,
};
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, Manager, State, Window};

use crate::host::{HostEntry, LogEvent, RequestFailure};
use crate::host_config::RemoteHostConfig;
use crate::hosts::{self, HostChangeFailure, Hosts};
use crate::log_follow::LogFollows;
use crate::preset_handoff::{PRESET_DRAFT_EVENT, PresetDraft, PresetHandoff};
use crate::{login_item, popover, remote_install, windows};

const FALLBACK_LOCALE: &str = "en";

const LOCAL_BROWSER_ADDRESS: &str = "localhost";

#[tauri::command]
pub fn hosts_view(hosts: State<'_, Hosts>) -> Vec<HostEntry> {
    hosts.entries()
}

#[tauri::command]
pub fn refresh_host(hosts: State<'_, Hosts>, host_id: String) -> Result<(), RequestFailure> {
    hosts.get(&host_id)?.refresh_now();
    Ok(())
}

/// Adds a remote Host by its ssh alias; empty fields fall back to the alias and to the address
/// ssh resolves it to.
#[tauri::command]
pub async fn add_remote_host(
    hosts: State<'_, Hosts>,
    alias: String,
    name: String,
    browser_address: String,
) -> Result<(), HostChangeFailure> {
    let alias = alias.trim().to_string();
    // Checked before `ssh -G` sees it, so an alias can never act as an ssh option.
    hosts::check_alias(&alias)?;
    let name = non_empty(&name).unwrap_or(&alias).to_string();
    let browser_address = match non_empty(&browser_address) {
        Some(address) => address.to_string(),
        None => remote_install::ssh_hostname(&alias)
            .await
            .unwrap_or_else(|| alias.clone()),
    };
    hosts.add_remote(RemoteHostConfig {
        alias,
        name,
        browser_address,
    })
}

#[tauri::command]
pub fn remove_remote_host(
    hosts: State<'_, Hosts>,
    host_id: String,
) -> Result<(), HostChangeFailure> {
    hosts.remove_remote(&host_id)
}

#[tauri::command]
pub fn reinstall_agent(hosts: State<'_, Hosts>, host_id: String) -> Result<(), RequestFailure> {
    hosts.get(&host_id)?.request_reinstall();
    Ok(())
}

fn non_empty(text: &str) -> Option<&str> {
    Some(text.trim()).filter(|trimmed| !trimmed.is_empty())
}

/// Stops one Leftover; `started_at` comes from the sample the user saw, so a reused PID is refused.
#[tauri::command]
pub async fn stop_server(
    hosts: State<'_, Hosts>,
    host_id: String,
    pid: u32,
    started_at: u64,
) -> Result<Stopped, RequestFailure> {
    match hosts
        .get(&host_id)?
        .change(Request::Stop(StopRequest { pid, started_at }))
        .await?
    {
        Reply::Stopped(stopped) => Ok(stopped),
        other => Err(RequestFailure::unexpected(&other)),
    }
}

/// Declines with the port conflicts unless `is_port_conflict_accepted`, so the UI can warn first.
#[tauri::command]
pub async fn start_preset(
    hosts: State<'_, Hosts>,
    host_id: String,
    name: String,
    is_port_conflict_accepted: bool,
) -> Result<PresetStartResult, RequestFailure> {
    let request = PresetStartRequest {
        name,
        is_port_conflict_accepted,
    };
    expect_start_result(
        hosts
            .get(&host_id)?
            .change(Request::PresetStart(request))
            .await?,
    )
}

#[tauri::command]
pub async fn restart_preset(
    hosts: State<'_, Hosts>,
    host_id: String,
    name: String,
    is_port_conflict_accepted: bool,
) -> Result<PresetStartResult, RequestFailure> {
    let request = PresetStartRequest {
        name,
        is_port_conflict_accepted,
    };
    expect_start_result(
        hosts
            .get(&host_id)?
            .change(Request::PresetRestart(request))
            .await?,
    )
}

#[tauri::command]
pub async fn stop_preset(
    hosts: State<'_, Hosts>,
    host_id: String,
    name: String,
) -> Result<PresetStopped, RequestFailure> {
    match hosts
        .get(&host_id)?
        .change(Request::PresetStop(PresetName { name }))
        .await?
    {
        Reply::PresetStopped(stopped) => Ok(stopped),
        other => Err(RequestFailure::unexpected(&other)),
    }
}

/// `original_name` is the Preset being edited, which may be renamed; `None` adds one.
#[tauri::command]
pub async fn save_preset(
    hosts: State<'_, Hosts>,
    host_id: String,
    original_name: Option<String>,
    definition: PresetDefinition,
) -> Result<(), RequestFailure> {
    let request = PresetPutRequest {
        original_name,
        definition,
    };
    match hosts
        .get(&host_id)?
        .change(Request::PresetPut(request))
        .await?
    {
        Reply::PresetSaved(_) => Ok(()),
        other => Err(RequestFailure::unexpected(&other)),
    }
}

#[tauri::command]
pub async fn delete_preset(
    hosts: State<'_, Hosts>,
    host_id: String,
    name: String,
) -> Result<(), RequestFailure> {
    match hosts
        .get(&host_id)?
        .change(Request::PresetDelete(PresetName { name }))
        .await?
    {
        Reply::PresetDeleted(_) => Ok(()),
        other => Err(RequestFailure::unexpected(&other)),
    }
}

/// What the `package.json` of a folder on the Host offers as a Preset's command.
#[tauri::command]
pub async fn read_run_commands(
    hosts: State<'_, Hosts>,
    host_id: String,
    folder: String,
) -> Result<Vec<RunCommand>, RequestFailure> {
    match hosts
        .get(&host_id)?
        .ask(Request::RunCommands(RunCommandsRequest { folder }))
        .await?
    {
        Reply::RunCommands(commands) => Ok(commands),
        other => Err(RequestFailure::unexpected(&other)),
    }
}

/// Opens the settings window on the form for a new Preset, filled from `draft`; nothing is saved
/// until the user does.
#[tauri::command]
pub fn open_preset_form(
    app: AppHandle,
    handoff: State<'_, PresetHandoff>,
    draft: PresetDraft,
) -> Result<(), String> {
    handoff.put(draft);
    windows::open_settings(&app)
        .map_err(|error| format!("cannot open the settings window: {error}"))?;
    app.emit(PRESET_DRAFT_EVENT, ())
        .map_err(|error| format!("cannot tell the settings window about the Preset: {error}"))
}

#[tauri::command]
pub fn take_preset_draft(handoff: State<'_, PresetHandoff>) -> Option<PresetDraft> {
    handoff.take()
}

/// Sends the last `lines` lines, then each new batch, to `on_event` until the window closes,
/// calls `unfollow_log`, or follows another log.
#[tauri::command]
pub async fn follow_log(
    window: Window,
    hosts: State<'_, Hosts>,
    host_id: String,
    follows: State<'_, LogFollows>,
    name: String,
    lines: u32,
    on_event: Channel<LogEvent>,
) -> Result<(), RequestFailure> {
    let ticket = follows.begin(window.label());
    let (stream, first) = hosts.get(&host_id)?.open_log(name, lines).await?;
    on_event
        .send(LogEvent::Lines(first))
        .map_err(|error| RequestFailure {
            code: None,
            detail: format!("cannot send the log to the window: {error}"),
        })?;
    // A stale follow (the window moved on to another Preset meanwhile) just closes its stream.
    follows.start(window.label(), ticket, stream, on_event);
    Ok(())
}

#[tauri::command]
pub fn unfollow_log(window: Window, follows: State<'_, LogFollows>) {
    follows.stop(window.label());
}

/// Reads the last `lines` lines once, for a window that does not follow the log.
#[tauri::command]
pub async fn read_log_tail(
    hosts: State<'_, Hosts>,
    host_id: String,
    name: String,
    lines: u32,
) -> Result<Vec<String>, RequestFailure> {
    hosts.get(&host_id)?.read_log_tail(name, lines).await
}

/// Lists what a Sweep would stop and the memory it frees; stops nothing.
#[tauri::command]
pub async fn plan_sweep(
    hosts: State<'_, Hosts>,
    host_id: String,
    selection: SweepSelection,
) -> Result<SweepPlan, RequestFailure> {
    match hosts
        .get(&host_id)?
        .change(Request::SweepPlan(selection))
        .await?
    {
        Reply::SweepPlanned(plan) => Ok(plan),
        other => Err(RequestFailure::unexpected(&other)),
    }
}

/// Stops the targets the user confirmed from a plan.
#[tauri::command]
pub async fn sweep(
    hosts: State<'_, Hosts>,
    host_id: String,
    targets: Vec<StopRequest>,
) -> Result<SweepResult, RequestFailure> {
    match hosts
        .get(&host_id)?
        .change(Request::Sweep(SweepRequest { targets }))
        .await?
    {
        Reply::Swept(result) => Ok(result),
        other => Err(RequestFailure::unexpected(&other)),
    }
}

#[tauri::command]
pub fn open_table_window(app: AppHandle) -> Result<(), String> {
    windows::open_table(&app).map_err(|error| format!("cannot open the table window: {error}"))
}

#[tauri::command]
pub fn open_settings_window(app: AppHandle) -> Result<(), String> {
    windows::open_settings(&app)
        .map_err(|error| format!("cannot open the settings window: {error}"))
}

#[tauri::command]
pub fn open_log_window(app: AppHandle, host_id: String, name: String) -> Result<(), String> {
    windows::open_log(&app, &host_id, &name)
        .map_err(|error| format!("cannot open the log window: {error}"))
}

#[tauri::command]
pub fn login_item_enabled(app: AppHandle) -> Result<bool, String> {
    let home = app
        .path()
        .home_dir()
        .map_err(|error| format!("cannot find the home folder: {error}"))?;
    Ok(login_item::is_enabled(&home))
}

#[tauri::command]
pub fn set_login_item_enabled(app: AppHandle, is_enabled: bool) -> Result<(), String> {
    let home = app
        .path()
        .home_dir()
        .map_err(|error| format!("cannot find the home folder: {error}"))?;
    login_item::set_enabled(&home, is_enabled).map_err(|error| error.to_string())
}

/// Closes the table window and opens the popover in its place.
#[tauri::command]
pub fn back_to_popover(app: AppHandle) -> Result<(), String> {
    windows::close_table(&app)
        .map_err(|error| format!("cannot close the table window: {error}"))?;
    popover::show(&app);
    Ok(())
}

fn expect_start_result(reply: Reply) -> Result<PresetStartResult, RequestFailure> {
    match reply {
        Reply::PresetStarted(result) => Ok(result),
        other => Err(RequestFailure::unexpected(&other)),
    }
}

/// Opens a server in the default browser at its Host's address, so `localhost` never points at
/// the wrong machine.
#[tauri::command]
pub fn open_port(hosts: State<'_, Hosts>, host_id: String, port: u16) -> Result<(), String> {
    let host = hosts.get(&host_id).map_err(|failure| failure.detail)?;
    let address = match &host.remote {
        Some(remote) => remote.browser_address.clone(),
        None => LOCAL_BROWSER_ADDRESS.to_string(),
    };
    open_in_browser(&address, port)
}

/// Opens a remote Host's port through a tunnel to this Mac, for a server that listens inside its
/// Host only or a page that must be on `localhost`. A failure shows on the server's row and leaves
/// the browser alone.
#[tauri::command]
pub async fn open_port_on_localhost(
    hosts: State<'_, Hosts>,
    host_id: String,
    port: u16,
) -> Result<(), String> {
    match hosts.open_tunnel(&host_id, port).await? {
        Some(local_port) => open_in_browser(LOCAL_BROWSER_ADDRESS, local_port),
        None => Ok(()),
    }
}

#[tauri::command]
pub fn close_tunnel(hosts: State<'_, Hosts>, host_id: String, port: u16) -> Result<(), String> {
    hosts.close_tunnel(&host_id, port)
}

fn open_in_browser(address: &str, port: u16) -> Result<(), String> {
    let url = format!("http://{address}:{port}");
    let status = Command::new("open")
        .arg(&url)
        .status()
        .map_err(|error| format!("cannot run open for {url}: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("open {url} exited with {status}"))
    }
}

#[tauri::command]
pub fn system_locale() -> String {
    sys_locale::get_locale().unwrap_or_else(|| FALLBACK_LOCALE.to_string())
}

#[tauri::command]
pub fn quit_app(app: AppHandle) {
    app.exit(0);
}
