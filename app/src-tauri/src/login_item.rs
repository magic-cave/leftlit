//! "Open Leftlit at login": a LaunchAgent that starts the app once each time the user logs in.
//! The plist itself is the setting, so a file removed by hand turns it off too.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::launch_agent::{self, LaunchAgentError};

const LABEL: &str = "com.magiccave.leftlit.app";
const BUNDLE_EXTENSION: &str = "app";
/// Gatekeeper runs a quarantined app opened from Downloads or a disk image from a random
/// read-only copy under this folder, which is gone by the next login.
const TRANSLOCATION_MARKER: &str = "AppTranslocation";

#[derive(Debug, thiserror::Error)]
pub enum LoginItemError {
    #[error(
        "Leftlit is not running from an .app bundle ({0}), so there is nothing to open at login"
    )]
    NotInBundle(PathBuf),
    #[error(
        "macOS is running Leftlit from a temporary copy ({0}); move Leftlit.app to Applications and open it from there"
    )]
    Translocated(PathBuf),
    #[error(transparent)]
    LaunchAgent(#[from] LaunchAgentError),
}

pub fn is_enabled(home: &Path) -> bool {
    plist_path(home).is_file()
}

/// Only writes or removes the plist: launchd reads it at the next login, and loading it now
/// would start a second copy of the running app.
pub fn set_enabled(home: &Path, is_enabled: bool) -> Result<(), LoginItemError> {
    let path = plist_path(home);
    if !is_enabled {
        return match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(source) => Err(LaunchAgentError::Write { path, source }.into()),
        };
    }
    let executable = std::env::current_exe().map_err(LaunchAgentError::CurrentExe)?;
    let bundle = lasting_bundle_of(&executable)?;
    Ok(launch_agent::write_plist(&path, &render_plist(&bundle))?)
}

/// `/Applications/Leftlit.app/Contents/MacOS/leftlit` → `/Applications/Leftlit.app`, when that
/// bundle will still be there at the next login.
fn lasting_bundle_of(executable: &Path) -> Result<PathBuf, LoginItemError> {
    let bundle = executable
        .ancestors()
        .find(|ancestor| {
            ancestor
                .extension()
                .is_some_and(|extension| extension == BUNDLE_EXTENSION)
        })
        .ok_or_else(|| LoginItemError::NotInBundle(executable.to_path_buf()))?;
    if bundle
        .components()
        .any(|component| component.as_os_str() == TRANSLOCATION_MARKER)
    {
        return Err(LoginItemError::Translocated(bundle.to_path_buf()));
    }
    Ok(bundle.to_path_buf())
}

fn plist_path(home: &Path) -> PathBuf {
    launch_agent::launch_agents_dir(home).join(format!("{LABEL}.plist"))
}

/// `open` launches the bundle through Launch Services, as a double-click in Finder would.
fn render_plist(bundle: &Path) -> String {
    let bundle = launch_agent::escape_xml(&bundle.to_string_lossy());
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{LABEL}</string>
  <key>ProgramArguments</key>
  <array>
    <string>/usr/bin/open</string>
    <string>{bundle}</string>
  </array>
  <key>RunAtLoad</key>
  <true/>
  <key>LimitLoadToSessionType</key>
  <string>Aqua</string>
  <key>ProcessType</key>
  <string>Interactive</string>
</dict>
</plist>
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_the_installed_bundle_once_at_login() {
        let bundle = lasting_bundle_of(Path::new(
            "/Applications/Leftlit.app/Contents/MacOS/leftlit",
        ))
        .unwrap();
        let plist = render_plist(&bundle);

        assert_eq!(bundle, Path::new("/Applications/Leftlit.app"));
        assert!(plist.contains(
            "<string>/usr/bin/open</string>\n    <string>/Applications/Leftlit.app</string>"
        ));
        assert!(plist.contains("<key>RunAtLoad</key>\n  <true/>"));
        assert!(!plist.contains("KeepAlive"));
    }

    #[test]
    fn refuses_a_translocated_copy_and_a_bare_binary() {
        let translocated = Path::new(
            "/private/var/folders/xy/T/AppTranslocation/1234/d/Leftlit.app/Contents/MacOS/leftlit",
        );

        assert!(matches!(
            lasting_bundle_of(translocated),
            Err(LoginItemError::Translocated(_))
        ));
        assert!(matches!(
            lasting_bundle_of(Path::new("/Users/me/dev/leftlit/target/debug/leftlit-app")),
            Err(LoginItemError::NotInBundle(_))
        ));
    }

    #[test]
    fn turning_off_removes_the_plist_and_is_idempotent() {
        let home = tempfile::tempdir().unwrap();
        let path = plist_path(home.path());
        launch_agent::write_plist(&path, &render_plist(Path::new("/Applications/Leftlit.app")))
            .unwrap();
        let was_on = is_enabled(home.path());

        set_enabled(home.path(), false).unwrap();
        set_enabled(home.path(), false).unwrap();

        assert!(was_on);
        assert!(!is_enabled(home.path()));
    }
}
