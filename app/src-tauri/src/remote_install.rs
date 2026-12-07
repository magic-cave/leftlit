//! Installs or upgrades the Agent on a remote Linux Host over ssh: picks the bundled static
//! binary for the Host's CPU, uploads it to `~/.local/bin`, and runs it as a systemd user service.

use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use tokio::io::AsyncWriteExt;
use tokio::process::Command;

use crate::transport::ssh_options;

const BINARY_PREFIX: &str = "leftlit-agent-";
const UNIT_NAME: &str = "leftlit-agent.service";
const UPLOAD_COMMAND: &str =
    "sh -c 'mkdir -p \"$HOME/.local/bin\" && cat > \"$HOME/.local/bin/leftlit-agent.upload\"'";
/// Reads the script from stdin, so any login shell (bash, zsh, fish) passes it to sh untouched.
const SCRIPT_COMMAND: &str = "sh -s";
const USER_KEY: &str = "user=";
// Goal: a remote command that stops making progress (a stuck user bus, a login shell waiting
// for input) fails the install instead of holding the Host's polling forever.
const QUICK_STEP_TIMEOUT: Duration = Duration::from_secs(30);
const UPLOAD_TIMEOUT: Duration = Duration::from_secs(300);
const SETUP_TIMEOUT: Duration = Duration::from_secs(60);
const LINGER_KEY: &str = "linger=";

#[derive(Debug, thiserror::Error)]
pub enum InstallError {
    #[error("cannot run ssh: {0}")]
    Spawn(io::Error),
    #[error("ssh {step} failed with exit code {exit_code:?}: {stderr}")]
    Ssh {
        step: &'static str,
        exit_code: Option<i32>,
        stderr: String,
    },
    #[error("Leftlit has no Agent for {0}; it supports Linux on x86_64 and aarch64")]
    UnsupportedPlatform(String),
    #[error("the app bundle is missing the Linux Agent {0}")]
    MissingBinary(PathBuf),
    #[error("ssh {step} did not finish within {timeout:?}")]
    Timeout {
        step: &'static str,
        timeout: Duration,
    },
    #[error("cannot read the Linux Agent {path}: {source}")]
    ReadBinary { path: PathBuf, source: io::Error },
}

/// Who runs the Agent on the Host, and whether systemd keeps their services running after they
/// log out. `None` when the Host could not tell (no loginctl).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LingerReport {
    pub user: String,
    pub is_lingering: Option<bool>,
}

/// The Rust target the bundled binary for a Host was built for, from its `uname -sm`.
pub fn linux_target(uname: &str) -> Result<&'static str, InstallError> {
    let mut fields = uname.split_whitespace();
    match (fields.next(), fields.next()) {
        (Some("Linux"), Some("x86_64" | "amd64")) => Ok("x86_64-unknown-linux-musl"),
        (Some("Linux"), Some("aarch64" | "arm64")) => Ok("aarch64-unknown-linux-musl"),
        _ => Err(InstallError::UnsupportedPlatform(uname.trim().to_string())),
    }
}

pub fn bundled_binary(linux_agents_dir: &Path, target: &str) -> PathBuf {
    linux_agents_dir.join(format!("{BINARY_PREFIX}{target}"))
}

/// Uploads and (re)starts the Agent. The new binary replaces the old one by rename, so a running
/// Agent keeps its file until systemd restarts it; Preset servers outlive the restart.
pub async fn install(alias: &str, linux_agents_dir: &Path) -> Result<LingerReport, InstallError> {
    let uname = run_ssh(alias, "uname", "uname -sm", Vec::new(), QUICK_STEP_TIMEOUT).await?;
    let binary_path = bundled_binary(linux_agents_dir, linux_target(&uname)?);
    if !binary_path.is_file() {
        return Err(InstallError::MissingBinary(binary_path));
    }
    let binary =
        tokio::fs::read(&binary_path)
            .await
            .map_err(|source| InstallError::ReadBinary {
                path: binary_path.clone(),
                source,
            })?;
    run_ssh(alias, "upload", UPLOAD_COMMAND, binary, UPLOAD_TIMEOUT).await?;
    let report = run_ssh(
        alias,
        "service setup",
        SCRIPT_COMMAND,
        render_setup_script().into_bytes(),
        SETUP_TIMEOUT,
    )
    .await?;
    Ok(parse_linger_report(&report))
}

/// Whether ssh can log in to the Host and run a command.
pub async fn is_reachable(alias: &str) -> bool {
    run_ssh(
        alias,
        "reachability check",
        "true",
        Vec::new(),
        QUICK_STEP_TIMEOUT,
    )
    .await
    .inspect_err(|error| eprintln!("leftlit: {alias} is not reachable over ssh: {error}"))
    .is_ok()
}

pub async fn read_linger(alias: &str) -> Result<LingerReport, InstallError> {
    let report = run_ssh(
        alias,
        "linger check",
        SCRIPT_COMMAND,
        LINGER_REPORT_SCRIPT.as_bytes().to_vec(),
        QUICK_STEP_TIMEOUT,
    )
    .await?;
    Ok(parse_linger_report(&report))
}

/// The address ssh actually connects to for `alias` (its `HostName`), which is also where the
/// Host's servers open in the browser; `None` when ssh cannot resolve its own config.
pub async fn ssh_hostname(alias: &str) -> Option<String> {
    let output = Command::new("ssh")
        .args(["-G", alias])
        .stdin(Stdio::null())
        .output()
        .await
        .inspect_err(|error| eprintln!("leftlit: cannot run ssh -G {alias}: {error}"))
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .find_map(|line| line.strip_prefix("hostname "))
        .map(|hostname| hostname.trim().to_string())
        .filter(|hostname| !hostname.is_empty())
}

/// `KillMode=process`: stopping or restarting the Agent must leave the Preset servers it started
/// running; the Agent takes them back from its state file.
fn render_unit() -> String {
    "[Unit]
Description=Leftlit Agent

[Service]
ExecStart=%h/.local/bin/leftlit-agent serve
Restart=always
RestartSec=2
KillMode=process

[Install]
WantedBy=default.target
"
    .to_string()
}

const LINGER_REPORT_SCRIPT: &str = r#"user="$(id -un)"
printf 'user=%s\n' "$user"
printf 'linger=%s\n' "$(loginctl show-user "$user" --property=Linger --value 2>/dev/null || echo unknown)"
"#;

fn render_setup_script() -> String {
    format!(
        r#"set -eu
bin="$HOME/.local/bin/leftlit-agent"
chmod 755 "$bin.upload"
mv -f "$bin.upload" "$bin"
unit_dir="$HOME/.config/systemd/user"
mkdir -p "$unit_dir"
cat > "$unit_dir/{UNIT_NAME}" <<'LEFTLIT_UNIT'
{unit}LEFTLIT_UNIT
if [ -z "${{XDG_RUNTIME_DIR:-}}" ]; then
  XDG_RUNTIME_DIR="/run/user/$(id -u)"
  export XDG_RUNTIME_DIR
fi
systemctl --user daemon-reload
systemctl --user enable {UNIT_NAME}
systemctl --user restart {UNIT_NAME}
{LINGER_REPORT_SCRIPT}"#,
        unit = render_unit()
    )
}

fn parse_linger_report(output: &str) -> LingerReport {
    let value = |key: &str| {
        output
            .lines()
            .find_map(|line| line.strip_prefix(key))
            .map(str::trim)
    };
    LingerReport {
        user: value(USER_KEY).unwrap_or_default().to_string(),
        is_lingering: match value(LINGER_KEY) {
            Some("yes") => Some(true),
            Some("no") => Some(false),
            _ => None,
        },
    }
}

/// Runs one remote command, writing `input` to its stdin, and returns its stdout. Past
/// `timeout` the ssh process is killed.
async fn run_ssh(
    alias: &str,
    step: &'static str,
    remote_command: &str,
    input: Vec<u8>,
    timeout: Duration,
) -> Result<String, InstallError> {
    let mut child = Command::new("ssh")
        .args(ssh_options())
        .arg(alias)
        .arg(remote_command)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(InstallError::Spawn)?;
    let Some(mut stdin) = child.stdin.take() else {
        return Err(InstallError::Spawn(io::Error::other("ssh has no stdin")));
    };
    // Written beside the output read, so a chatty command cannot block on a full pipe.
    let writer = tokio::spawn(async move {
        let result = stdin.write_all(&input).await;
        drop(stdin);
        result
    });
    let output = tokio::time::timeout(timeout, child.wait_with_output())
        .await
        .map_err(|_| InstallError::Timeout { step, timeout })?
        .map_err(InstallError::Spawn)?;
    let write_result = writer
        .await
        .unwrap_or_else(|error| Err(io::Error::other(error)));
    if !output.status.success() {
        return Err(InstallError::Ssh {
            step,
            exit_code: output.status.code(),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
        });
    }
    write_result.map_err(InstallError::Spawn)?;
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_binary_for_the_hosts_cpu() {
        assert_eq!(
            linux_target("Linux x86_64\n").unwrap(),
            "x86_64-unknown-linux-musl"
        );
        assert_eq!(
            linux_target("Linux aarch64").unwrap(),
            "aarch64-unknown-linux-musl"
        );
    }

    #[test]
    fn refuses_a_host_it_has_no_agent_for() {
        assert!(matches!(
            linux_target("Darwin arm64"),
            Err(InstallError::UnsupportedPlatform(platform)) if platform == "Darwin arm64"
        ));
        assert!(linux_target("Linux riscv64").is_err());
    }

    #[test]
    fn the_unit_keeps_preset_servers_running_across_agent_restarts() {
        let unit = render_unit();

        assert!(unit.contains("KillMode=process"));
        assert!(unit.contains("ExecStart=%h/.local/bin/leftlit-agent serve"));
        assert!(unit.contains("WantedBy=default.target"));
        // default.target already orders itself after what it wants; After= on it would be a cycle.
        assert!(!unit.contains("After=default.target"));
    }

    fn write_executable(path: &Path, content: &str) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::write(path, content).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// Runs the setup script the way `ssh <alias> sh -s` does, against a fake home folder and
    /// stand-ins for systemctl and loginctl that log their arguments.
    #[test]
    fn the_setup_script_installs_the_upload_and_starts_the_service() {
        let home = tempfile::tempdir().unwrap();
        let fake_bin = tempfile::tempdir().unwrap();
        let calls = home.path().join("calls.log");
        let log_call = format!(
            "#!/bin/sh\necho \"$(basename \"$0\") $*\" >> '{}'\n",
            calls.display()
        );
        write_executable(&fake_bin.path().join("systemctl"), &log_call);
        write_executable(
            &fake_bin.path().join("loginctl"),
            &format!("{log_call}echo no\n"),
        );
        let local_bin = home.path().join(".local/bin");
        std::fs::create_dir_all(&local_bin).unwrap();
        std::fs::write(local_bin.join("leftlit-agent.upload"), "binary").unwrap();

        let mut child = std::process::Command::new("sh")
            .arg("-s")
            .env("HOME", home.path())
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", fake_bin.path().display()),
            )
            .env_remove("XDG_RUNTIME_DIR")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        std::io::Write::write_all(
            &mut child.stdin.take().unwrap(),
            render_setup_script().as_bytes(),
        )
        .unwrap();
        let output = child.wait_with_output().unwrap();

        assert!(output.status.success());
        let report = parse_linger_report(&String::from_utf8_lossy(&output.stdout));
        assert_eq!(report.is_lingering, Some(false));
        assert!(!report.user.is_empty());
        assert_eq!(
            std::fs::read_to_string(local_bin.join("leftlit-agent")).unwrap(),
            "binary"
        );
        assert!(!local_bin.join("leftlit-agent.upload").exists());
        let unit = home
            .path()
            .join(".config/systemd/user/leftlit-agent.service");
        assert_eq!(std::fs::read_to_string(unit).unwrap(), render_unit());
        let calls = std::fs::read_to_string(calls).unwrap();
        assert!(calls.contains(
            "systemctl --user daemon-reload\nsystemctl --user enable leftlit-agent.service\nsystemctl --user restart leftlit-agent.service\n"
        ));
    }

    #[test]
    fn reads_the_linger_report() {
        assert_eq!(
            parse_linger_report("Created symlink\nuser=shlee\nlinger=no\n"),
            LingerReport {
                user: "shlee".into(),
                is_lingering: Some(false),
            }
        );
        assert_eq!(
            parse_linger_report("user=shlee\nlinger=unknown\n").is_lingering,
            None
        );
    }
}
