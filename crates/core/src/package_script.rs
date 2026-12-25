//! Turns the scripts of a `package.json` into the commands that run them.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::protocol::RunCommand;

/// Scripts that usually start a server, likeliest first. pnpm and yarn have no command of their
/// own by these names, so the short form `pnpm dev` runs the script.
const SERVER_SCRIPTS: [&str; 4] = ["dev", "start", "serve", "preview"];

/// Lock files and the tool that writes each. An npm one comes last: it is the one most often left
/// behind in a project that uses another tool.
const LOCK_FILES: [(&str, PackageManager); 6] = [
    ("pnpm-lock.yaml", PackageManager::Pnpm),
    ("yarn.lock", PackageManager::Yarn),
    ("bun.lock", PackageManager::Bun),
    ("bun.lockb", PackageManager::Bun),
    ("package-lock.json", PackageManager::Npm),
    ("npm-shrinkwrap.json", PackageManager::Npm),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageManager {
    Bun,
    Npm,
    Pnpm,
    Yarn,
}

#[derive(Deserialize)]
struct PackageFile {
    #[serde(default)]
    scripts: BTreeMap<String, String>,
}

impl PackageManager {
    /// The tool whose lock file is in a folder; `has_file` tells which files the folder holds.
    pub fn from_lock_file(has_file: impl Fn(&str) -> bool) -> Option<Self> {
        LOCK_FILES
            .iter()
            .find(|(file, _)| has_file(file))
            .map(|(_, manager)| *manager)
    }

    fn run_command(self, script: &str) -> String {
        let has_short_form = SERVER_SCRIPTS.contains(&script);
        match self {
            Self::Bun => format!("bun run {script}"),
            Self::Npm => format!("npm run {script}"),
            Self::Pnpm if has_short_form => format!("pnpm {script}"),
            Self::Pnpm => format!("pnpm run {script}"),
            Self::Yarn if has_short_form => format!("yarn {script}"),
            Self::Yarn => format!("yarn run {script}"),
        }
    }
}

/// One command per script, the ones that look like they start a server first. Scripts whose name
/// the shell would not take as one plain word are left out.
pub fn list_run_commands(
    package_json: &str,
    manager: PackageManager,
) -> serde_json::Result<Vec<RunCommand>> {
    let file: PackageFile = serde_json::from_str(package_json)?;
    let mut scripts: Vec<_> = file
        .scripts
        .into_keys()
        .filter(|script| is_plain_word(script))
        .collect();
    scripts.sort_by_key(|script| server_rank(script));
    Ok(scripts
        .into_iter()
        .map(|script| RunCommand {
            command: manager.run_command(&script),
            script,
        })
        .collect())
}

/// Lower for a likelier server: `dev`, then the other server scripts, then `dev:web` or
/// `web-dev`, then the rest.
fn server_rank(script: &str) -> usize {
    let exact = SERVER_SCRIPTS.iter().position(|name| *name == script);
    exact.unwrap_or_else(|| {
        let has_server_part = script
            .split([':', '-', '.'])
            .any(|part| SERVER_SCRIPTS.contains(&part));
        SERVER_SCRIPTS.len() + usize::from(!has_server_part)
    })
}

fn is_plain_word(script: &str) -> bool {
    !script.is_empty()
        && !script.starts_with('-')
        && script
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "-_.:/@".contains(character))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commands(package_json: &str, manager: PackageManager) -> Vec<String> {
        list_run_commands(package_json, manager)
            .unwrap()
            .into_iter()
            .map(|each| each.command)
            .collect()
    }

    #[test]
    fn lists_the_likeliest_server_scripts_first() {
        let package_json = r#"{"scripts": {
            "build": "vite build", "dev:web": "vite", "lint": "eslint", "start": "node .", "dev": "vite"
        }}"#;

        assert_eq!(
            commands(package_json, PackageManager::Pnpm),
            [
                "pnpm dev",
                "pnpm start",
                "pnpm run dev:web",
                "pnpm run build",
                "pnpm run lint"
            ]
        );
    }

    #[test]
    fn runs_a_script_with_the_projects_tool() {
        let package_json = r#"{"scripts": {"dev": "vite"}}"#;

        for (manager, command) in [
            (PackageManager::Bun, "bun run dev"),
            (PackageManager::Npm, "npm run dev"),
            (PackageManager::Pnpm, "pnpm dev"),
            (PackageManager::Yarn, "yarn dev"),
        ] {
            assert_eq!(commands(package_json, manager), [command]);
        }
    }

    #[test]
    fn leaves_out_a_script_name_the_shell_would_split_or_expand() {
        let package_json = r#"{"scripts": {
            "dev": "vite", "dev web": "vite", "$(whoami)": "vite", "a;b": "vite", "--help": "vite", "": "vite"
        }}"#;

        assert_eq!(commands(package_json, PackageManager::Npm), ["npm run dev"]);
    }

    #[test]
    fn has_no_commands_without_scripts_and_fails_on_a_broken_file() {
        assert!(commands(r#"{"name": "web"}"#, PackageManager::Npm).is_empty());
        assert!(list_run_commands(r#"{"scripts": {"#, PackageManager::Npm).is_err());
    }

    #[test]
    fn trusts_another_tools_lock_file_over_a_leftover_npm_one() {
        let files = ["package-lock.json", "yarn.lock"];

        assert_eq!(
            PackageManager::from_lock_file(|file| files.contains(&file)),
            Some(PackageManager::Yarn)
        );
        assert_eq!(PackageManager::from_lock_file(|_| false), None);
    }
}
