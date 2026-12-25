//! Reads which commands a working folder's `package.json` offers for running its server. Nothing
//! is run.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use leftlit_core::package_script::{PackageManager, list_run_commands};
use leftlit_core::protocol::RunCommand;

// Constraint: bounds what a broken file can make the Agent read.
const MAX_PACKAGE_FILE_BYTES: u64 = 1024 * 1024;
/// Runs the scripts of a project without a lock file; Node.js always brings it along.
const FALLBACK_MANAGER: PackageManager = PackageManager::Npm;

/// Empty when the folder has no `package.json` or it cannot be read: the user is still typing the
/// folder, and can write the command without this.
pub fn read_run_commands(folder: &Path, home: &Path) -> Vec<RunCommand> {
    // A relative path would be looked up from the Agent's own folder.
    if !folder.is_absolute() {
        return Vec::new();
    }
    // Symlinks are resolved so that the folders above are the project's real ones.
    let (Ok(folder), Ok(home)) = (folder.canonicalize(), home.canonicalize()) else {
        return Vec::new();
    };
    let Some(package_json) = read_package_file(&folder.join("package.json")) else {
        return Vec::new();
    };
    list_run_commands(&package_json, find_package_manager(&folder, &home)).unwrap_or_default()
}

fn read_package_file(path: &Path) -> Option<String> {
    // Constraint: opening a FIFO would hold the request until something writes to it.
    if !path.metadata().ok()?.is_file() {
        return None;
    }
    let mut content = String::new();
    File::open(path)
        .ok()?
        .take(MAX_PACKAGE_FILE_BYTES)
        .read_to_string(&mut content)
        .ok()?;
    Some(content)
}

/// Goes by the nearest lock file, which a monorepo keeps above its packages. The search ends at
/// the checkout's root, and a lock file in the home folder belongs to no project below it.
fn find_package_manager(folder: &Path, home: &Path) -> PackageManager {
    for ancestor in folder
        .ancestors()
        .take_while(|ancestor| *ancestor == folder || *ancestor != home)
    {
        if let Some(manager) = PackageManager::from_lock_file(|file| ancestor.join(file).is_file())
        {
            return manager;
        }
        if ancestor == home || ancestor.join(".git").exists() {
            break;
        }
    }
    FALLBACK_MANAGER
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::*;

    const PACKAGE_JSON: &str = r#"{"scripts": {"dev": "vite"}}"#;

    struct Home(tempfile::TempDir);

    impl Home {
        /// A home folder with these files, given by their path and content.
        fn with(files: &[(&str, &str)]) -> Self {
            let home = Self(tempfile::tempdir().unwrap());
            for (path, content) in files {
                let file = home.path(path);
                fs::create_dir_all(file.parent().unwrap()).unwrap();
                fs::write(file, content).unwrap();
            }
            home
        }

        fn path(&self, path: &str) -> PathBuf {
            self.0.path().join(path)
        }

        fn commands_in(&self, folder: &str) -> Vec<String> {
            read_run_commands(&self.path(folder), self.0.path())
                .into_iter()
                .map(|each| each.command)
                .collect()
        }
    }

    #[test]
    fn uses_the_tool_of_the_lock_file_beside_the_package() {
        let home = Home::with(&[("web/package.json", PACKAGE_JSON), ("web/yarn.lock", "")]);

        assert_eq!(home.commands_in("web"), ["yarn dev"]);
    }

    #[test]
    fn finds_the_lock_file_a_monorepo_keeps_above() {
        let home = Home::with(&[
            ("market/.git/HEAD", ""),
            ("market/pnpm-lock.yaml", ""),
            ("market/apps/web/package.json", PACKAGE_JSON),
        ]);

        assert_eq!(home.commands_in("market/apps/web"), ["pnpm dev"]);
    }

    #[test]
    fn ignores_a_lock_file_outside_the_checkout_or_in_the_home_folder() {
        let home = Home::with(&[
            ("yarn.lock", ""),
            ("dev/pnpm-lock.yaml", ""),
            ("dev/web/.git/HEAD", ""),
            ("dev/web/package.json", PACKAGE_JSON),
            ("notes/package.json", PACKAGE_JSON),
        ]);

        assert_eq!(home.commands_in("dev/web"), ["npm run dev"]);
        assert_eq!(home.commands_in("notes"), ["npm run dev"]);
    }

    #[test]
    fn has_no_commands_for_a_missing_or_broken_package() {
        let home = Home::with(&[("broken/package.json", "{\"scripts\": {"), ("empty/x", "")]);

        assert!(home.commands_in("broken").is_empty());
        assert!(home.commands_in("empty").is_empty());
        assert!(home.commands_in("missing").is_empty());
        assert!(read_run_commands(Path::new("."), home.0.path()).is_empty());
    }
}
