use std::process::Command;

use tauri::{AppHandle, State};

use crate::host::{HostView, LocalHost};

const FALLBACK_LOCALE: &str = "en";

#[tauri::command]
pub fn host_view(host: State<'_, LocalHost>) -> HostView {
    host.view()
}

#[tauri::command]
pub fn refresh_host(host: State<'_, LocalHost>) {
    host.refresh_now();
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
