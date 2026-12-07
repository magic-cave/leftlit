//! Registers this Mac's Agent with launchd so it keeps running after the app quits.

use std::fs;
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

pub const LABEL: &str = "com.magiccave.leftlit.agent";
const AGENT_BINARY_NAME: &str = "leftlit-agent";
const AGENT_LOG_FILE_NAME: &str = "agent.log";
const STATE_DIR_MODE: u32 = 0o700;
const UNLOAD_TIMEOUT: Duration = Duration::from_secs(3);
const UNLOAD_POLL_INTERVAL: Duration = Duration::from_millis(50);

#[derive(Debug, thiserror::Error)]
pub enum LaunchAgentError {
    #[error("cannot find the app's own executable: {0}")]
    CurrentExe(io::Error),
    #[error("the Agent binary is missing next to the app at {0}")]
    MissingAgentBinary(PathBuf),
    #[error("cannot write {path}: {source}")]
    Write { path: PathBuf, source: io::Error },
    #[error("cannot run launchctl: {0}")]
    Spawn(io::Error),
    #[error("launchctl {action} failed: {stderr}")]
    Launchctl { action: String, stderr: String },
    #[error("launchd did not unload the old Agent within {0:?}")]
    UnloadTimeout(Duration),
}

/// Tauri copies the sidecar next to the app executable, both in the bundle and in dev builds.
pub fn bundled_agent_binary() -> Result<PathBuf, LaunchAgentError> {
    let app_exe = std::env::current_exe().map_err(LaunchAgentError::CurrentExe)?;
    let binary = app_exe.with_file_name(AGENT_BINARY_NAME);
    if binary.is_file() {
        Ok(binary)
    } else {
        Err(LaunchAgentError::MissingAgentBinary(binary))
    }
}

/// Writes the plist and (re)loads it only when its content changed or launchd lost it.
pub fn ensure_registered(
    agent_binary: &Path,
    home: &Path,
    state_dir: &Path,
) -> Result<(), LaunchAgentError> {
    create_state_dir(state_dir)?;
    let plist_path = plist_path(home);
    let desired = render_plist(agent_binary, &state_dir.join(AGENT_LOG_FILE_NAME));
    let is_current = fs::read_to_string(&plist_path).is_ok_and(|existing| existing == desired);
    let is_loaded = is_loaded()?;
    if is_current && is_loaded {
        return Ok(());
    }
    if !is_current {
        write_plist(&plist_path, &desired)?;
    }
    if is_loaded {
        bootout()?;
    }
    run_launchctl("bootstrap", &[&gui_domain(), &plist_path.to_string_lossy()])
}

pub fn restart() -> Result<(), LaunchAgentError> {
    run_launchctl("kickstart", &["-k", &service_target()])
}

fn create_state_dir(state_dir: &Path) -> Result<(), LaunchAgentError> {
    // The Agent tightens these permissions too; launchd needs the folder to exist for the log file.
    fs::DirBuilder::new()
        .recursive(true)
        .mode(STATE_DIR_MODE)
        .create(state_dir)
        .map_err(|source| LaunchAgentError::Write {
            path: state_dir.to_path_buf(),
            source,
        })
}

fn plist_path(home: &Path) -> PathBuf {
    launch_agents_dir(home).join(format!("{LABEL}.plist"))
}

pub fn launch_agents_dir(home: &Path) -> PathBuf {
    home.join("Library").join("LaunchAgents")
}

pub fn write_plist(path: &Path, content: &str) -> Result<(), LaunchAgentError> {
    let to_error = |source| LaunchAgentError::Write {
        path: path.to_path_buf(),
        source,
    };
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(to_error)?;
    }
    fs::write(path, content).map_err(to_error)
}

fn render_plist(agent_binary: &Path, log_path: &Path) -> String {
    let binary = escape_xml(&agent_binary.to_string_lossy());
    let log = escape_xml(&log_path.to_string_lossy());
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{LABEL}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{binary}</string>
    <string>serve</string>
  </array>
  <key>RunAtLoad</key>
  <true/>
  <key>KeepAlive</key>
  <true/>
  <key>StandardErrorPath</key>
  <string>{log}</string>
</dict>
</plist>
"#
    )
}

pub fn escape_xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn is_loaded() -> Result<bool, LaunchAgentError> {
    let status = Command::new("launchctl")
        .args(["print", &service_target()])
        .output()
        .map_err(LaunchAgentError::Spawn)?
        .status;
    Ok(status.success())
}

fn bootout() -> Result<(), LaunchAgentError> {
    run_launchctl("bootout", &[&service_target()])?;
    // bootout returns before launchd finishes unloading; bootstrapping too early fails with EIO.
    let deadline = Instant::now() + UNLOAD_TIMEOUT;
    while is_loaded()? {
        if Instant::now() >= deadline {
            return Err(LaunchAgentError::UnloadTimeout(UNLOAD_TIMEOUT));
        }
        thread::sleep(UNLOAD_POLL_INTERVAL);
    }
    Ok(())
}

fn run_launchctl(action: &str, args: &[&str]) -> Result<(), LaunchAgentError> {
    let output = Command::new("launchctl")
        .arg(action)
        .args(args)
        .output()
        .map_err(LaunchAgentError::Spawn)?;
    if output.status.success() {
        Ok(())
    } else {
        Err(LaunchAgentError::Launchctl {
            action: action.to_string(),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
        })
    }
}

fn gui_domain() -> String {
    // SAFETY: getuid has no preconditions and cannot fail.
    let uid = unsafe { libc::getuid() };
    format!("gui/{uid}")
}

fn service_target() -> String {
    format!("{}/{LABEL}", gui_domain())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plist_runs_the_agent_serve_command_and_escapes_paths() {
        let plist = render_plist(
            Path::new("/Applications/R&D/Leftlit.app/Contents/MacOS/leftlit-agent"),
            Path::new("/Users/me/.local/state/leftlit/agent.log"),
        );

        assert!(plist.contains("<string>/Applications/R&amp;D/Leftlit.app/Contents/MacOS/leftlit-agent</string>\n    <string>serve</string>"));
        assert!(plist.contains("<key>KeepAlive</key>\n  <true/>"));
        assert!(plist.contains(&format!("<string>{LABEL}</string>")));
    }
}
