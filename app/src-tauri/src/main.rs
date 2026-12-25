#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agent_client;
mod commands;
mod host;
mod host_config;
mod hosts;
mod launch_agent;
mod log_follow;
mod login_item;
mod placement;
mod popover;
mod preset_handoff;
mod remote_install;
mod transport;
mod tunnel;
mod windows;

use std::sync::Arc;

use leftlit_core::paths;
use tauri::path::BaseDirectory;
use tauri::{AppHandle, Emitter, Manager};

use crate::host::{AgentSetup, HOSTS_VIEW_EVENT, Host, LOCAL_HOST_ID};
use crate::hosts::Hosts;
use crate::log_follow::LogFollows;
use crate::preset_handoff::PresetHandoff;
use crate::transport::LocalSocket;

// Constraint: matches the target folder of bundle.resources in tauri.conf.json.
const LINUX_AGENTS_RESOURCE: &str = "linux-agents";

fn main() {
    tauri::Builder::default()
        .plugin(tauri_nspanel::init())
        .invoke_handler(tauri::generate_handler![
            commands::hosts_view,
            commands::refresh_host,
            commands::add_remote_host,
            commands::remove_remote_host,
            commands::reinstall_agent,
            commands::stop_server,
            commands::start_preset,
            commands::restart_preset,
            commands::stop_preset,
            commands::save_preset,
            commands::delete_preset,
            commands::read_run_commands,
            commands::open_preset_form,
            commands::take_preset_draft,
            commands::follow_log,
            commands::unfollow_log,
            commands::read_log_tail,
            commands::plan_sweep,
            commands::sweep,
            commands::open_table_window,
            commands::open_settings_window,
            commands::open_log_window,
            commands::login_item_enabled,
            commands::set_login_item_enabled,
            commands::back_to_popover,
            commands::open_port,
            commands::open_port_on_localhost,
            commands::close_tunnel,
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
            let local = Host::new(
                LOCAL_HOST_ID.to_string(),
                None,
                Box::new(LocalSocket {
                    socket: paths::socket_path(&state_dir),
                }),
                AgentSetup::LaunchAgent { registration },
            );
            let linux_agents_dir = app
                .path()
                .resolve(LINUX_AGENTS_RESOURCE, BaseDirectory::Resource)?;
            let config_path = hosts::config_path(&app.path().app_config_dir()?);
            let publisher = app.handle().clone();
            let hosts = Hosts::start(
                local,
                config_path,
                linux_agents_dir,
                Arc::new(move |_| publish(&publisher)),
            );
            app.manage(hosts);
            app.manage(LogFollows::default());
            app.manage(PresetHandoff::default());
            popover::install(app.handle())?;
            publish(app.handle());
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("Leftlit failed to start");
}

/// Sends every Host's view to the UI and the server count to the menu bar.
fn publish(app: &AppHandle) {
    // Polling starts before the registry is managed; the setup publishes once it is.
    let Some(hosts) = app.try_state::<Hosts>() else {
        return;
    };
    let entries = hosts.entries();
    popover::show_server_count(app, hosts::server_count(&entries));
    if let Err(error) = app.emit(HOSTS_VIEW_EVENT, &entries) {
        eprintln!("leftlit: sending the Host views to the UI failed: {error}");
    }
}
