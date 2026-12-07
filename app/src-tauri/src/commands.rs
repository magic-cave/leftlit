use std::process::Command;

use leftlit_core::preset::PresetDefinition;
use leftlit_core::protocol::{
    PresetName, PresetPutRequest, PresetStartRequest, PresetStartResult, PresetStopped, Reply,
    Request, StopRequest, Stopped, SweepPlan, SweepRequest, SweepResult, SweepSelection,
};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State, Window};

use crate::host::{HostView, LocalHost, LogEvent, RequestFailure};
use crate::log_follow::LogFollows;
use crate::{login_item, popover, windows};

const FALLBACK_LOCALE: &str = "en";

#[tauri::command]
pub fn host_view(host: State<'_, LocalHost>) -> HostView {
    host.view()
}

#[tauri::command]
pub fn refresh_host(host: State<'_, LocalHost>) {
    host.refresh_now();
}

/// Stops one Leftover; `started_at` comes from the sample the user saw, so a reused PID is refused.
#[tauri::command]
pub async fn stop_server(
    host: State<'_, LocalHost>,
    pid: u32,
    started_at: u64,
) -> Result<Stopped, RequestFailure> {
    match host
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
    host: State<'_, LocalHost>,
    name: String,
    is_port_conflict_accepted: bool,
) -> Result<PresetStartResult, RequestFailure> {
    let request = PresetStartRequest {
        name,
        is_port_conflict_accepted,
    };
    expect_start_result(host.change(Request::PresetStart(request)).await?)
}

#[tauri::command]
pub async fn restart_preset(
    host: State<'_, LocalHost>,
    name: String,
    is_port_conflict_accepted: bool,
) -> Result<PresetStartResult, RequestFailure> {
    let request = PresetStartRequest {
        name,
        is_port_conflict_accepted,
    };
    expect_start_result(host.change(Request::PresetRestart(request)).await?)
}

#[tauri::command]
pub async fn stop_preset(
    host: State<'_, LocalHost>,
    name: String,
) -> Result<PresetStopped, RequestFailure> {
    match host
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
    host: State<'_, LocalHost>,
    original_name: Option<String>,
    definition: PresetDefinition,
) -> Result<(), RequestFailure> {
    let request = PresetPutRequest {
        original_name,
        definition,
    };
    match host.change(Request::PresetPut(request)).await? {
        Reply::PresetSaved(_) => Ok(()),
        other => Err(RequestFailure::unexpected(&other)),
    }
}

#[tauri::command]
pub async fn delete_preset(host: State<'_, LocalHost>, name: String) -> Result<(), RequestFailure> {
    match host
        .change(Request::PresetDelete(PresetName { name }))
        .await?
    {
        Reply::PresetDeleted(_) => Ok(()),
        other => Err(RequestFailure::unexpected(&other)),
    }
}

/// Sends the last `lines` lines, then each new batch, to `on_event` until the window closes,
/// calls `unfollow_log`, or follows another log.
#[tauri::command]
pub async fn follow_log(
    window: Window,
    host: State<'_, LocalHost>,
    follows: State<'_, LogFollows>,
    name: String,
    lines: u32,
    on_event: Channel<LogEvent>,
) -> Result<(), RequestFailure> {
    let ticket = follows.begin(window.label());
    let (stream, first) = host.open_log(name, lines).await?;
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

/// Lists what a Sweep would stop and the memory it frees; stops nothing.
#[tauri::command]
pub async fn plan_sweep(
    host: State<'_, LocalHost>,
    selection: SweepSelection,
) -> Result<SweepPlan, RequestFailure> {
    match host.change(Request::SweepPlan(selection)).await? {
        Reply::SweepPlanned(plan) => Ok(plan),
        other => Err(RequestFailure::unexpected(&other)),
    }
}

/// Stops the targets the user confirmed from a plan.
#[tauri::command]
pub async fn sweep(
    host: State<'_, LocalHost>,
    targets: Vec<StopRequest>,
) -> Result<SweepResult, RequestFailure> {
    match host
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
pub fn open_log_window(app: AppHandle, name: String) -> Result<(), String> {
    windows::open_log(&app, &name).map_err(|error| format!("cannot open the log window: {error}"))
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

/// Opens a server of this Mac in the default browser.
#[tauri::command]
pub fn open_port(port: u16) -> Result<(), String> {
    let url = format!("http://localhost:{port}");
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
