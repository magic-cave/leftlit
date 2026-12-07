//! The remote Hosts the user added, kept in the app's config folder. This Mac is always a Host
//! and is not stored.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use ts_rs::TS;

const FILE_NAME: &str = "hosts.json";
// Constraint: ssh would read a leading `-` as an option, so an alias never starts with one.
const ALIAS_EXTRA_CHARACTERS: &[char] = &['.', '_', '-', '@'];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../host/")]
pub struct RemoteHostConfig {
    /// What `ssh` connects to: an alias from `~/.ssh/config` or `user@host`.
    pub alias: String,
    pub name: String,
    /// What the browser opens a server's port on, such as a tailnet name.
    pub browser_address: String,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostsFile {
    pub remote_hosts: Vec<RemoteHostConfig>,
}

#[derive(Debug, thiserror::Error)]
pub enum HostConfigError {
    #[error("cannot read {path}: {source}")]
    Read { path: PathBuf, source: io::Error },
    #[error("cannot parse {path}: {source}")]
    Parse {
        path: PathBuf,
        source: serde_json::Error,
    },
    #[error("cannot write {path}: {source}")]
    Write { path: PathBuf, source: io::Error },
}

pub fn file_path(config_dir: &Path) -> PathBuf {
    config_dir.join(FILE_NAME)
}

/// A missing file means no remote Hosts yet.
pub fn load(path: &Path) -> Result<HostsFile, HostConfigError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(HostsFile::default()),
        Err(source) => {
            return Err(HostConfigError::Read {
                path: path.to_path_buf(),
                source,
            });
        }
    };
    serde_json::from_str(&text).map_err(|source| HostConfigError::Parse {
        path: path.to_path_buf(),
        source,
    })
}

/// Writes a temporary file and renames it, so a crash never leaves half a file.
pub fn save(path: &Path, hosts: &HostsFile) -> Result<(), HostConfigError> {
    let to_error = |source| HostConfigError::Write {
        path: path.to_path_buf(),
        source,
    };
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(to_error)?;
    }
    let text = serde_json::to_string_pretty(hosts).map_err(|error| to_error(error.into()))?;
    let temporary = path.with_extension("json.tmp");
    fs::write(&temporary, text).map_err(to_error)?;
    fs::rename(&temporary, path).map_err(to_error)
}

pub fn is_valid_alias(alias: &str) -> bool {
    !alias.is_empty()
        && !alias.starts_with('-')
        && alias.chars().all(|character| {
            character.is_ascii_alphanumeric() || ALIAS_EXTRA_CHARACTERS.contains(&character)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n97() -> RemoteHostConfig {
        RemoteHostConfig {
            alias: "n97".into(),
            name: "N97".into(),
            browser_address: "n97.tail0.ts.net".into(),
        }
    }

    #[test]
    fn a_missing_file_has_no_remote_hosts() {
        let folder = tempfile::tempdir().unwrap();

        assert_eq!(
            load(&file_path(folder.path())).unwrap(),
            HostsFile::default()
        );
    }

    #[test]
    fn saved_hosts_load_back() {
        let folder = tempfile::tempdir().unwrap();
        let path = file_path(&folder.path().join("nested"));
        let hosts = HostsFile {
            remote_hosts: vec![n97()],
        };

        save(&path, &hosts).unwrap();

        assert_eq!(load(&path).unwrap(), hosts);
    }

    #[test]
    fn a_broken_file_is_reported_not_replaced() {
        let folder = tempfile::tempdir().unwrap();
        let path = file_path(folder.path());
        fs::write(&path, "{").unwrap();

        assert!(matches!(load(&path), Err(HostConfigError::Parse { .. })));
        assert_eq!(fs::read_to_string(&path).unwrap(), "{");
    }

    #[test]
    fn an_alias_cannot_smuggle_ssh_options_or_shell_words() {
        assert!(is_valid_alias("n97"));
        assert!(is_valid_alias("me@n97.tail0.ts.net"));
        assert!(!is_valid_alias(""));
        assert!(!is_valid_alias("-oProxyCommand=sh"));
        assert!(!is_valid_alias("n97 rm"));
        assert!(!is_valid_alias("n97;rm"));
    }
}
