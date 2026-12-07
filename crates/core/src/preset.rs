//! Preset definitions as `presets.toml` stores them.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use toml_edit::{Array, ArrayOfTables, DocumentMut, InlineTable, Item, Table, value};
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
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

pub fn is_valid_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "-_.".contains(character))
}

/// Why an edit from the app was not written; the file is left as it was.
#[derive(Debug, thiserror::Error, PartialEq)]
pub enum PresetEditError {
    /// The file does not parse, or keeps its Presets in a form other than `[[preset]]` tables;
    /// rewriting it could lose what the user wrote by hand.
    #[error("presets.toml cannot be edited as it is: {0}")]
    UneditableFile(String),
    #[error(
        "Preset name {0:?} may only hold letters, digits, '-', '_' and '.', and may not start with '.'"
    )]
    InvalidName(String),
    #[error("another Preset is already named {0:?}")]
    NameTaken(String),
    #[error("the command is empty")]
    EmptyCommand,
    #[error("no Preset is named {0:?}")]
    NotFound(String),
}

const PRESET_KEY: &str = "preset";

/// Adds `definition`, or replaces the Preset named `original_name` in place. Everything else in
/// `text` — comments, order, other Presets — stays as the user wrote it.
pub fn put_preset(
    text: &str,
    original_name: Option<&str>,
    definition: &PresetDefinition,
) -> Result<String, PresetEditError> {
    if !is_valid_name(&definition.name) {
        return Err(PresetEditError::InvalidName(definition.name.clone()));
    }
    if definition.command.trim().is_empty() {
        return Err(PresetEditError::EmptyCommand);
    }
    let mut document = open_for_edit(text)?;
    let tables = preset_tables(&mut document)?;
    let replaced = original_name
        .map(|name| {
            position_of(tables, name).ok_or_else(|| PresetEditError::NotFound(name.to_string()))
        })
        .transpose()?;
    if let Some(holder) = position_of(tables, &definition.name)
        && Some(holder) != replaced
    {
        return Err(PresetEditError::NameTaken(definition.name.clone()));
    }
    match replaced.and_then(|index| tables.get_mut(index)) {
        Some(table) => write_fields(table, definition),
        None => {
            let mut table = Table::new();
            write_fields(&mut table, definition);
            tables.push(table);
        }
    }
    Ok(document.to_string())
}

pub fn delete_preset(text: &str, name: &str) -> Result<String, PresetEditError> {
    let mut document = open_for_edit(text)?;
    let tables = preset_tables(&mut document)?;
    let index =
        position_of(tables, name).ok_or_else(|| PresetEditError::NotFound(name.to_string()))?;
    tables.remove(index);
    Ok(document.to_string())
}

fn open_for_edit(text: &str) -> Result<DocumentMut, PresetEditError> {
    parse_presets(text).map_err(|error| PresetEditError::UneditableFile(error.to_string()))?;
    text.parse::<DocumentMut>()
        .map_err(|error| PresetEditError::UneditableFile(error.to_string()))
}

fn preset_tables(document: &mut DocumentMut) -> Result<&mut ArrayOfTables, PresetEditError> {
    document
        .as_table_mut()
        .entry(PRESET_KEY)
        .or_insert(Item::ArrayOfTables(ArrayOfTables::new()))
        .as_array_of_tables_mut()
        .ok_or_else(|| {
            PresetEditError::UneditableFile(
                "Presets are written as an inline array instead of [[preset]] tables".into(),
            )
        })
}

fn position_of(tables: &ArrayOfTables, name: &str) -> Option<usize> {
    tables
        .iter()
        .position(|table| table.get("name").and_then(Item::as_str) == Some(name))
}

/// Assigning through the index keeps each existing key where the user put it.
fn write_fields(table: &mut Table, definition: &PresetDefinition) {
    table["name"] = value(&definition.name);
    table["command"] = value(&definition.command);
    table["cwd"] = value(&definition.cwd);
    if definition.ports.is_empty() {
        table.remove("ports");
    } else {
        table["ports"] = value(
            definition
                .ports
                .iter()
                .map(|port| i64::from(*port))
                .collect::<Array>(),
        );
    }
    if definition.env.is_empty() {
        table.remove("env");
    } else {
        table["env"] = value(
            definition
                .env
                .iter()
                .map(|(key, entry)| (key.as_str(), entry.as_str()))
                .collect::<InlineTable>(),
        );
    }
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

    mod edit {
        use super::*;

        const HAND_WRITTEN: &str = r#"# Dev servers on this Mac
[[preset]]
name = "web"  # the main app
command = "pnpm dev"
cwd = "~/dev/web"
ports = [5173]

[[preset]]
name = "api"
command = "cargo run"
cwd = "~/dev/api"
"#;

        fn definition(name: &str, command: &str) -> PresetDefinition {
            PresetDefinition {
                name: name.into(),
                command: command.into(),
                cwd: "~/dev/x".into(),
                ports: Vec::new(),
                env: BTreeMap::new(),
            }
        }

        fn names(text: &str) -> Vec<String> {
            parse_presets(text)
                .unwrap()
                .into_iter()
                .map(|preset| preset.name)
                .collect()
        }

        #[test]
        fn adds_a_preset_to_a_missing_file() {
            let mut added = definition("web", "pnpm dev");
            added.ports = vec![5173, 5174];
            added.env = BTreeMap::from([("PORT".into(), "5173".into())]);

            let text = put_preset("", None, &added).unwrap();

            assert_eq!(parse_presets(&text), Ok(vec![added]));
        }

        #[test]
        fn appends_after_the_hand_written_presets_and_keeps_comments() {
            let text = put_preset(HAND_WRITTEN, None, &definition("docs", "mkdocs serve")).unwrap();

            assert_eq!(names(&text), ["web", "api", "docs"]);
            assert!(text.starts_with(HAND_WRITTEN));
        }

        #[test]
        fn replaces_a_preset_in_place_under_a_new_name() {
            let text = put_preset(HAND_WRITTEN, Some("web"), &definition("site", "vite")).unwrap();

            assert_eq!(names(&text), ["site", "api"]);
            assert_eq!(parse_presets(&text).unwrap()[0], definition("site", "vite"));
            assert!(text.starts_with("# Dev servers on this Mac\n[[preset]]\nname = \"site\""));
        }

        #[test]
        fn refuses_a_name_another_preset_holds() {
            let result = put_preset(HAND_WRITTEN, Some("web"), &definition("api", "x"));

            assert_eq!(result, Err(PresetEditError::NameTaken("api".into())));
        }

        #[test]
        fn keeps_the_name_when_saving_a_preset_unchanged() {
            let text = put_preset(HAND_WRITTEN, Some("api"), &definition("api", "x")).unwrap();

            assert_eq!(names(&text), ["web", "api"]);
        }

        #[test]
        fn refuses_an_empty_command_or_an_unsafe_name() {
            assert_eq!(
                put_preset("", None, &definition("web", "  ")),
                Err(PresetEditError::EmptyCommand)
            );
            assert_eq!(
                put_preset("", None, &definition("../web", "x")),
                Err(PresetEditError::InvalidName("../web".into()))
            );
        }

        #[test]
        fn refuses_to_replace_a_preset_that_is_gone() {
            let result = put_preset(HAND_WRITTEN, Some("old"), &definition("old", "x"));

            assert_eq!(result, Err(PresetEditError::NotFound("old".into())));
        }

        #[test]
        fn leaves_a_broken_file_alone() {
            let result = put_preset("[[preset]\n", None, &definition("web", "x"));

            assert!(matches!(result, Err(PresetEditError::UneditableFile(_))));
        }

        #[test]
        fn refuses_presets_written_as_an_inline_array() {
            let inline = "preset = [{ name = \"web\", command = \"x\", cwd = \"/\" }]\n";

            let result = put_preset(inline, None, &definition("api", "y"));

            assert!(matches!(result, Err(PresetEditError::UneditableFile(_))));
        }

        #[test]
        fn deletes_only_the_named_preset_with_the_comments_above_it() {
            let text = delete_preset(HAND_WRITTEN, "api").unwrap();

            assert_eq!(names(&text), ["web"]);
            assert!(text.starts_with(
                "# Dev servers on this Mac\n[[preset]]\nname = \"web\"  # the main app\n"
            ));
            assert_eq!(
                delete_preset(HAND_WRITTEN, "nope"),
                Err(PresetEditError::NotFound("nope".into()))
            );
        }
    }
}
