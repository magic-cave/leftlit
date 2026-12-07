#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agent_client;
mod commands;
mod host;
mod launch_agent;
mod popover;
mod table_window;

use leftlit_core::paths;
use tauri::Manager;

use crate::host::LocalHost;

fn main() {
    tauri::Builder::default()
        .plugin(tauri_nspanel::init())
        .invoke_handler(tauri::generate_handler![
            commands::host_view,
            commands::refresh_host,
            commands::stop_server,
            commands::start_preset,
            commands::restart_preset,
            commands::stop_preset,
            commands::plan_sweep,
            commands::sweep,
            commands::open_table_window,
            commands::back_to_popover,
            commands::open_port,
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
            app.manage(LocalHost::new(paths::socket_path(&state_dir), registration));
            popover::install(app.handle())?;
            host::start_polling(app.handle().clone());
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("Leftlit failed to start");
}
