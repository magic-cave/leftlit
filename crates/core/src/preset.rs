//! Preset definitions as `presets.toml` stores them.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PresetDefinition {
    /// Also names the Preset's log and exit files, so it is limited to letters, digits, `-`, `_` and `.`.
    pub name: String,
    /// Run as `$SHELL -lc "<command>"`, so the user's login environment (nvm, PATH) applies.
    pub command: String,
    /// `~/` is the Host user's home folder.
    pub cwd: String,
    /// Ports the server should open; the Preset is `running` once they all listen.
    #[serde(default)]
    pub ports: Vec<u16>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PresetFile {
    #[serde(default, rename = "preset")]
    presets: Vec<PresetDefinition>,
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum PresetConfigError {
    #[error("presets.toml is not valid: {0}")]
    Syntax(String),
    #[error(
        "Preset name {0:?} may only hold letters, digits, '-', '_' and '.', and may not start with '.'"
    )]
    InvalidName(String),
    #[error("two Presets are named {0:?}")]
    DuplicateName(String),
    #[error("Preset {0:?} has an empty command")]
    EmptyCommand(String),
}

pub fn parse_presets(text: &str) -> Result<Vec<PresetDefinition>, PresetConfigError> {
    let file: PresetFile =
        toml::from_str(text).map_err(|error| PresetConfigError::Syntax(error.to_string()))?;
    let mut names = BTreeSet::new();
    for preset in &file.presets {
        if !is_valid_name(&preset.name) {
            return Err(PresetConfigError::InvalidName(preset.name.clone()));
        }
        if !names.insert(preset.name.as_str()) {
            return Err(PresetConfigError::DuplicateName(preset.name.clone()));
        }
        if preset.command.trim().is_empty() {
            return Err(PresetConfigError::EmptyCommand(preset.name.clone()));
        }
    }
    Ok(file.presets)
}

fn is_valid_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "-_.".contains(character))
}

/// `~/dev/web` → `/Users/me/dev/web`.
pub fn expand_home(path: &str, home: &str) -> String {
    match path.strip_prefix("~/") {
        Some(rest) => format!("{home}/{rest}"),
        None if path == "~" => home.to_string(),
        None => path.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_every_field_of_a_preset() {
        let presets = parse_presets(
            r#"
            [[preset]]
            name = "web-console"
            command = ". \"$HOME/.nvm/nvm.sh\" && exec pnpm dev"
            cwd = "~/dev/web-console"
            ports = [7004]
            env = { NODE_ENV = "development" }
            "#,
        )
        .unwrap();

        assert_eq!(
            presets,
            vec![PresetDefinition {
                name: "web-console".into(),
                command: ". \"$HOME/.nvm/nvm.sh\" && exec pnpm dev".into(),
                cwd: "~/dev/web-console".into(),
                ports: vec![7004],
                env: BTreeMap::from([("NODE_ENV".into(), "development".into())]),
            }]
        );
    }

    #[test]
    fn an_empty_file_has_no_presets() {
        assert_eq!(parse_presets(""), Ok(Vec::new()));
    }

    #[test]
    fn rejects_a_name_that_could_escape_the_log_folder() {
        let result =
            parse_presets("[[preset]]\nname = \"../x\"\ncommand = \"true\"\ncwd = \"/\"\n");

        assert_eq!(result, Err(PresetConfigError::InvalidName("../x".into())));
    }

    #[test]
    fn rejects_duplicate_names_and_empty_commands() {
        let duplicate = "[[preset]]\nname = \"a\"\ncommand = \"x\"\ncwd = \"/\"\n[[preset]]\nname = \"a\"\ncommand = \"y\"\ncwd = \"/\"\n";
        let empty = "[[preset]]\nname = \"a\"\ncommand = \" \"\ncwd = \"/\"\n";

        assert_eq!(
            parse_presets(duplicate),
            Err(PresetConfigError::DuplicateName("a".into()))
        );
        assert_eq!(
            parse_presets(empty),
            Err(PresetConfigError::EmptyCommand("a".into()))
        );
    }

    #[test]
    fn expands_only_a_leading_tilde() {
        assert_eq!(expand_home("~/dev/web", "/Users/me"), "/Users/me/dev/web");
        assert_eq!(expand_home("/srv/~/x", "/Users/me"), "/srv/~/x");
    }
}
