#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agent_client;
mod commands;
mod launch_agent;
mod popover;

use std::path::PathBuf;

use leftlit_core::paths;
use tauri::Manager;

/// Where this Mac's Agent lives and whether registering it as a LaunchAgent worked.
pub struct LocalAgent {
    pub socket: PathBuf,
    pub registration: Result<(), String>,
    /// Goal: one hello at a time, so concurrent calls never restart the Agent twice.
    pub hello_lock: tokio::sync::Mutex<()>,
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_nspanel::init())
        .invoke_handler(tauri::generate_handler![
            commands::agent_hello,
            commands::system_locale,
            commands::quit_app,
        ])
        .setup(|app| {
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            let home = app.path().home_dir()?;
            let state_dir = paths::default_state_dir(&home);
            let registration = launch_agent::bundled_agent_binary()
                .and_then(|binary| launch_agent::ensure_registered(&binary, &home, &state_dir))
                .map_err(|error| {
                    eprintln!("leftlit: registering the Agent failed: {error}");
                    error.to_string()
                });
            app.manage(LocalAgent {
                socket: paths::socket_path(&state_dir),
                registration,
                hello_lock: tokio::sync::Mutex::new(()),
            });
            popover::install(app.handle())?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("Leftlit failed to start");
}
