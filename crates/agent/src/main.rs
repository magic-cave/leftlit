#![forbid(unsafe_code)]

mod bridge;
mod logs;
mod observe;
mod presets;
mod project;
mod run_commands;
mod server;
mod stop;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use leftlit_core::paths;

#[derive(Parser)]
#[command(name = "leftlit-agent", version, about)]
struct Cli {
    /// Folder for the socket and state; defaults to ~/.local/state/leftlit.
    #[arg(long, global = true, value_name = "DIR")]
    state_dir: Option<PathBuf>,

    /// Folder holding presets.toml; defaults to ~/.config/leftlit.
    #[arg(long, global = true, value_name = "DIR")]
    config_dir: Option<PathBuf>,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Answer requests on the Agent socket (the default).
    Serve,
    /// Pipe stdin and stdout to the Agent socket, for `ssh <host> leftlit-agent bridge`.
    Bridge,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let home = std::env::var("HOME").unwrap_or_default();
    let dirs = cli
        .state_dir
        .map_or_else(
            || home_dir().map(|home| paths::default_state_dir(&home)),
            Ok,
        )
        .and_then(|state_dir| {
            let config_dir = cli.config_dir.map_or_else(
                || home_dir().map(|home| paths::default_config_dir(&home)),
                Ok,
            )?;
            Ok((state_dir, config_dir))
        });
    let (state_dir, config_dir) = match dirs {
        Ok(dirs) => dirs,
        Err(message) => {
            eprintln!("leftlit-agent: {message}");
            return ExitCode::FAILURE;
        }
    };
    let socket = paths::socket_path(&state_dir);

    let result = match cli.command.unwrap_or(Command::Serve) {
        Command::Serve => {
            server::run(&state_dir, &config_dir, &socket, home).map_err(|error| error.to_string())
        }
        Command::Bridge => bridge::run(&socket).map_err(|error| error.to_string()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("leftlit-agent: {message}");
            ExitCode::FAILURE
        }
    }
}

fn home_dir() -> Result<PathBuf, String> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| "HOME is not set; pass --state-dir and --config-dir".to_string())
}
