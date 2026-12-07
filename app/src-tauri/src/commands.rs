use std::process::Command;

use leftlit_core::protocol::{
    PresetName, PresetStartRequest, PresetStartResult, PresetStopped, Reply, Request, StopRequest,
    Stopped, SweepPlan, SweepRequest, SweepResult, SweepSelection,
};
use tauri::{AppHandle, State};

use crate::host::{HostView, LocalHost, RequestFailure};
use crate::{popover, table_window};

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
    table_window::open(&app).map_err(|error| format!("cannot open the table window: {error}"))
}

/// Closes the table window and opens the popover in its place.
#[tauri::command]
pub fn back_to_popover(app: AppHandle) -> Result<(), String> {
    table_window::close(&app).map_err(|error| format!("cannot close the table window: {error}"))?;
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
