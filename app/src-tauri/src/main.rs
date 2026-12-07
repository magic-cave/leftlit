#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agent_client;
mod commands;
mod host;
mod launch_agent;
mod log_follow;
mod login_item;
mod popover;
mod windows;

use leftlit_core::paths;
use tauri::Manager;

use crate::host::LocalHost;
use crate::log_follow::LogFollows;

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
            commands::save_preset,
            commands::delete_preset,
            commands::follow_log,
            commands::unfollow_log,
            commands::plan_sweep,
            commands::sweep,
            commands::open_table_window,
            commands::open_settings_window,
            commands::open_log_window,
            commands::login_item_enabled,
            commands::set_login_item_enabled,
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
            app.manage(LogFollows::default());
            popover::install(app.handle())?;
            host::start_polling(app.handle().clone());
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("Leftlit failed to start");
}
