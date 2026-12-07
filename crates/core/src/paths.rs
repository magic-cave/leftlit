use std::path::{Path, PathBuf};

pub const SOCKET_FILE_NAME: &str = "agent.sock";

/// The Agent keeps its socket, state file and Preset logs here on every Host,
/// so the app and `leftlit-agent bridge` find the socket without asking.
pub fn default_state_dir(home: &Path) -> PathBuf {
    home.join(".local").join("state").join("leftlit")
}

pub fn socket_path(state_dir: &Path) -> PathBuf {
    state_dir.join(SOCKET_FILE_NAME)
}
