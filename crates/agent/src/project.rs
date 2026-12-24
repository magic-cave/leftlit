//! Tells which Git repository and branch a working folder is in by reading Git's own files, so
//! sampling never starts a `git` process. A folder whose files are missing, unreadable or broken
//! simply has no project, and the app names its server after the folder.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use leftlit_core::protocol::Project;

const BRANCH_PREFIX: &str = "refs/heads/";
const ORIGIN_BRANCH_PREFIX: &str = "refs/remotes/origin/";
/// What `HEAD` names in a repository that keeps its refs in a reftable, where the branch cannot
/// be read from a plain file.
const REFTABLE_PLACEHOLDER: &str = ".invalid";
/// Taken as the default when the repository does not record its remote's default branch.
const USUAL_DEFAULT_BRANCHES: [&str; 2] = ["main", "master"];
const COMMIT_ID_LENGTHS: [usize; 2] = [40, 64];
const SHORT_COMMIT_ID_LENGTH: usize = 7;
// Constraint: bounds what a broken file can make the Agent read; these files hold one path or ref.
const MAX_GIT_FILE_BYTES: u64 = 8 * 1024;
/// On Apple silicon Homebrew's own checkout holds the working folders of the databases and other
/// services it runs, which are nobody's project.
const HOMEBREW_CHECKOUT: &str = "/opt/homebrew";
// Goal: reading takes milliseconds; this only stops a folder that does not answer from holding a sample.
const READ_TIMEOUT: Duration = Duration::from_secs(1);

/// Reads projects on a thread of its own. Opening a file can wait without end, as on a lost network
/// mount or while macOS asks the user whether the Agent may read Documents, and sampling must go on.
pub struct BackgroundProjects {
    requests: mpsc::Sender<HashSet<String>>,
    readings: mpsc::Receiver<HashMap<String, Project>>,
    /// A request is still unanswered, so sending another would only queue behind it.
    is_reading: bool,
}

impl BackgroundProjects {
    pub fn new(home: &str) -> Self {
        let mut reader = ProjectReader::new(home);
        Self::start(move |folders| reader.read_projects(folders))
    }

    fn start(
        mut read: impl FnMut(&HashSet<String>) -> HashMap<String, Project> + Send + 'static,
    ) -> Self {
        let (requests, pending) = mpsc::channel::<HashSet<String>>();
        let (sender, readings) = mpsc::channel();
        thread::spawn(move || {
            for folders in pending {
                if sender.send(read(&folders)).is_err() {
                    return;
                }
            }
        });
        Self {
            requests,
            readings,
            is_reading: false,
        }
    }

    /// The project of each folder that is in one; none at all while a folder does not answer.
    pub fn read(&mut self, folders: HashSet<String>) -> HashMap<String, Project> {
        // The answer to an earlier sample's request is outdated; it only shows the thread is free.
        if self.is_reading && self.readings.try_recv().is_err() {
            return HashMap::new();
        }
        self.is_reading = true;
        if self.requests.send(folders).is_err() {
            return HashMap::new();
        }
        match self.readings.recv_timeout(READ_TIMEOUT) {
            Ok(projects) => {
                self.is_reading = false;
                projects
            }
            Err(error) => {
                eprintln!(
                    "leftlit-agent: reading Git folders got no answer; naming servers by folder until it does: {error}"
                );
                HashMap::new()
            }
        }
    }
}

struct ProjectReader {
    home: PathBuf,
    /// Where each folder's checkout was found, so that later samples only read its `HEAD`.
    checkouts: HashMap<String, Checkout>,
}

/// A folder with a `.git`: a repository's main checkout, a linked worktree or a submodule.
#[derive(Clone)]
struct Checkout {
    root: PathBuf,
    /// Holds the checkout's own `HEAD`.
    git_dir: PathBuf,
    repository: String,
    default_branch: Option<String>,
    is_worktree: bool,
}

enum Head {
    Branch(String),
    Commit(String),
    UnreadableBranch,
}

impl ProjectReader {
    fn new(home: &str) -> Self {
        let home = PathBuf::from(home);
        Self {
            // Working folders come with symlinks resolved, and home is compared with them.
            home: home.canonicalize().unwrap_or(home),
            checkouts: HashMap::new(),
        }
    }

    /// The project of each folder that is in one. Checkouts of folders left out are forgotten.
    fn read_projects(&mut self, folders: &HashSet<String>) -> HashMap<String, Project> {
        let mut checkouts = HashMap::new();
        let mut projects = HashMap::new();
        for folder in folders {
            if let Some((checkout, project)) = self.read_project(folder) {
                checkouts.insert(folder.clone(), checkout);
                projects.insert(folder.clone(), project);
            }
        }
        self.checkouts = checkouts;
        projects
    }

    fn read_project(&self, folder: &str) -> Option<(Checkout, Project)> {
        let path = Path::new(folder);
        if let Some(known) = self.checkouts.get(folder)
            && let Some(project) = known.describe(path)
        {
            return Some((known.clone(), project));
        }
        let found = find_checkout(path, &self.home)?;
        let project = found.describe(path)?;
        Some((found, project))
    }
}

impl Checkout {
    fn open(root: &Path, git_dir: PathBuf) -> Option<Self> {
        // Only a linked worktree's folder has this file; it leads to the repository's shared one.
        let shared_dir = read_git_file(&git_dir.join("commondir"))
            .map(|path| git_dir.join(path).canonicalize())
            .transpose()
            .ok()?;
        let repository = match &shared_dir {
            Some(shared_dir) => repository_name(shared_dir)?,
            None => folder_name(root)?,
        };
        Some(Self {
            root: root.to_path_buf(),
            repository,
            default_branch: read_default_branch(shared_dir.as_ref().unwrap_or(&git_dir)),
            is_worktree: shared_dir.is_some(),
            git_dir,
        })
    }

    fn describe(&self, folder: &Path) -> Option<Project> {
        let path = folder.strip_prefix(&self.root).ok()?.to_string_lossy();
        let head = read_head(&self.git_dir)?;
        let is_default_branch = match &head {
            Head::Branch(branch) => self.is_default_branch(branch),
            Head::Commit(_) | Head::UnreadableBranch => false,
        };
        Some(Project {
            repository: self.repository.clone(),
            path: (!path.is_empty()).then(|| path.into_owned()),
            branch: match head {
                Head::Branch(name) | Head::Commit(name) => Some(name),
                Head::UnreadableBranch => None,
            },
            is_default_branch,
            is_worktree: self.is_worktree,
        })
    }

    fn is_default_branch(&self, branch: &str) -> bool {
        match &self.default_branch {
            Some(default_branch) => default_branch == branch,
            None => USUAL_DEFAULT_BRANCHES.contains(&branch),
        }
    }
}

/// The nearest folder with a `.git`, from `folder` upwards. The home folder and what is above it
/// do not count: a `.git` there keeps dotfiles, and every project would seem to be part of it.
/// Homebrew's checkout does not count either.
fn find_checkout(folder: &Path, home: &Path) -> Option<Checkout> {
    let homebrew = Path::new(HOMEBREW_CHECKOUT);
    for root in folder
        .ancestors()
        .take_while(|ancestor| *ancestor != home && *ancestor != homebrew)
    {
        let entry = root.join(".git");
        match entry.metadata() {
            Ok(kind) if kind.is_dir() => return Checkout::open(root, entry),
            Ok(_) => {
                let content = read_git_file(&entry)?;
                let git_dir = root.join(content.strip_prefix("gitdir:")?.trim());
                return Checkout::open(root, git_dir);
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            // An unreadable folder may hide a nearer `.git`, so one further up could be wrong.
            Err(_) => return None,
        }
    }
    None
}

/// The repository a worktree is linked to: `leftlit` for `leftlit/.git`, for a bare `leftlit.git`,
/// and for a bare `leftlit/.bare` whose worktrees sit beside it.
fn repository_name(shared_dir: &Path) -> Option<String> {
    let name = folder_name(shared_dir)?;
    if name.starts_with('.') {
        return folder_name(shared_dir.parent()?);
    }
    Some(name.strip_suffix(".git").unwrap_or(&name).to_string())
}

fn folder_name(path: &Path) -> Option<String> {
    Some(path.file_name()?.to_string_lossy().into_owned())
}

/// The default branch of `origin`, which `git clone` records.
fn read_default_branch(shared_dir: &Path) -> Option<String> {
    let content = read_git_file(&shared_dir.join(ORIGIN_BRANCH_PREFIX).join("HEAD"))?;
    let reference = content.strip_prefix("ref:")?.trim();
    Some(reference.strip_prefix(ORIGIN_BRANCH_PREFIX)?.to_string())
}

fn read_head(git_dir: &Path) -> Option<Head> {
    let content = read_git_file(&git_dir.join("HEAD"))?;
    if let Some(reference) = content.strip_prefix("ref:") {
        return match reference.trim().strip_prefix(BRANCH_PREFIX)? {
            "" => None,
            REFTABLE_PLACEHOLDER => Some(Head::UnreadableBranch),
            branch => Some(Head::Branch(branch.to_string())),
        };
    }
    let is_commit_id = COMMIT_ID_LENGTHS.contains(&content.len())
        && content.bytes().all(|byte| byte.is_ascii_hexdigit());
    is_commit_id.then(|| Head::Commit(content[..SHORT_COMMIT_ID_LENGTH].to_string()))
}

/// The trimmed content of one of Git's one-line files; `None` when it cannot be read.
fn read_git_file(path: &Path) -> Option<String> {
    // Constraint: opening a FIFO would hold the sampler until something writes to it.
    if !path.metadata().ok()?.is_file() {
        return None;
    }
    let mut content = String::new();
    File::open(path)
        .ok()?
        .take(MAX_GIT_FILE_BYTES)
        .read_to_string(&mut content)
        .ok()?;
    Some(content.trim().to_string())
}

#[cfg(test)]
mod tests {
    use std::fs::{self, Permissions};
    use std::os::unix::fs::PermissionsExt;
    use std::time::Instant;

    use super::*;

    const COMMIT: &str = "9fceb02d0ae598e95dc970b74767f19372d61af8";

    /// A home folder with repositories laid out the way Git does.
    struct Home {
        _folder: tempfile::TempDir,
        path: PathBuf,
    }

    impl Home {
        fn new() -> Self {
            let folder = tempfile::tempdir().unwrap();
            let path = folder.path().canonicalize().unwrap();
            Self {
                _folder: folder,
                path,
            }
        }

        fn folder(&self, path: &str) -> PathBuf {
            let folder = self.path.join(path);
            fs::create_dir_all(&folder).unwrap();
            folder
        }

        fn repository(&self, path: &str, head: &str) -> PathBuf {
            let root = self.folder(path);
            write(&root.join(".git/HEAD"), head);
            root
        }

        /// A worktree of the repository whose shared Git folder is `shared_dir`.
        fn worktree(&self, shared_dir: &Path, path: &str, branch: &str) -> PathBuf {
            let root = self.folder(path);
            let git_dir = shared_dir
                .join("worktrees")
                .join(folder_name(&root).unwrap());
            write(&git_dir.join("HEAD"), &on_branch(branch));
            write(&git_dir.join("commondir"), "../..\n");
            let link = format!("gitdir: {}\n", git_dir.display());
            write(&root.join(".git"), &link);
            root
        }

        fn reader(&self) -> ProjectReader {
            ProjectReader::new(self.path.to_str().unwrap())
        }

        fn project_of(&self, folder: &Path) -> Option<Project> {
            read(&mut self.reader(), folder)
        }
    }

    fn write(path: &Path, content: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn on_branch(branch: &str) -> String {
        format!("ref: refs/heads/{branch}\n")
    }

    fn read(reader: &mut ProjectReader, folder: &Path) -> Option<Project> {
        let folder = folder.to_str().unwrap();
        reader
            .read_projects(&HashSet::from([folder.to_string()]))
            .remove(folder)
    }

    fn leftlit_on_main() -> Project {
        Project {
            repository: "leftlit".to_string(),
            path: None,
            branch: Some("main".to_string()),
            is_default_branch: true,
            is_worktree: false,
        }
    }

    mod checkout {
        use super::*;

        #[test]
        fn at_its_root_is_named_after_the_repository_alone() {
            let home = Home::new();
            let root = home.repository("dev/leftlit", &on_branch("main"));

            assert_eq!(home.project_of(&root), Some(leftlit_on_main()));
        }

        #[test]
        fn below_its_root_adds_the_path_inside_the_repository() {
            let home = Home::new();
            home.repository("dev/leftlit", &on_branch("main"));
            let folder = home.folder("dev/leftlit/crates/agent");

            assert_eq!(
                home.project_of(&folder),
                Some(Project {
                    path: Some("crates/agent".to_string()),
                    ..leftlit_on_main()
                })
            );
        }

        #[test]
        fn of_a_worktree_keeps_the_repository_name_and_has_its_own_branch() {
            let home = Home::new();
            let shared_dir = home
                .repository("dev/leftlit", &on_branch("main"))
                .join(".git");
            let popover = home.worktree(&shared_dir, "dev/leftlit/.worktrees/one", "fix-popover");
            home.worktree(&shared_dir, "elsewhere/sweep", "feat/sweep");
            let app = home.folder("elsewhere/sweep/app");

            assert_eq!(
                home.project_of(&popover),
                Some(Project {
                    branch: Some("fix-popover".to_string()),
                    is_default_branch: false,
                    is_worktree: true,
                    ..leftlit_on_main()
                })
            );
            assert_eq!(
                home.project_of(&app),
                Some(Project {
                    path: Some("app".to_string()),
                    branch: Some("feat/sweep".to_string()),
                    is_default_branch: false,
                    is_worktree: true,
                    ..leftlit_on_main()
                })
            );
        }

        #[test]
        fn of_a_bare_repository_is_named_after_it() {
            let home = Home::new();
            for (shared_dir, worktree) in [
                ("srv/leftlit.git", "dev/from-bare"),
                ("dev/leftlit/.bare", "dev/leftlit/main"),
            ] {
                let root = home.worktree(&home.folder(shared_dir), worktree, "main");

                let project = home.project_of(&root).unwrap();

                assert_eq!(project.repository, "leftlit", "{shared_dir}");
            }
        }

        #[test]
        fn of_a_submodule_is_a_repository_of_its_own() {
            let home = Home::new();
            let parent = home.repository("dev/leftlit", &on_branch("main"));
            write(
                &parent.join(".git/modules/vendor/theme/HEAD"),
                &on_branch("main"),
            );
            write(
                &parent.join("vendor/theme/.git"),
                "gitdir: ../../.git/modules/vendor/theme\n",
            );

            assert_eq!(
                home.project_of(&parent.join("vendor/theme")),
                Some(Project {
                    repository: "theme".to_string(),
                    ..leftlit_on_main()
                })
            );
        }
    }

    mod branch {
        use super::*;

        #[test]
        fn is_the_first_seven_characters_of_the_commit_when_head_is_detached() {
            let home = Home::new();
            let root = home.repository("dev/leftlit", &format!("{COMMIT}\n"));

            assert_eq!(
                home.project_of(&root),
                Some(Project {
                    branch: Some("9fceb02".to_string()),
                    is_default_branch: false,
                    ..leftlit_on_main()
                })
            );
        }

        #[test]
        fn is_the_default_one_when_origin_says_so() {
            let home = Home::new();
            let root = home.repository("dev/leftlit", &on_branch("develop"));
            write(
                &root.join(".git/refs/remotes/origin/HEAD"),
                "ref: refs/remotes/origin/develop\n",
            );
            let mut reader = home.reader();

            let on_develop = read(&mut reader, &root).unwrap();
            write(&root.join(".git/HEAD"), &on_branch("main"));
            let on_main = read(&mut reader, &root).unwrap();

            assert!(on_develop.is_default_branch);
            assert!(!on_main.is_default_branch);
        }

        #[test]
        fn follows_a_switch_between_two_reads() {
            let home = Home::new();
            let root = home.repository("dev/leftlit", &on_branch("main"));
            let mut reader = home.reader();
            read(&mut reader, &root).unwrap();

            write(&root.join(".git/HEAD"), &on_branch("fix-popover"));
            let project = read(&mut reader, &root).unwrap();

            assert_eq!(project.branch.as_deref(), Some("fix-popover"));
            assert!(!project.is_default_branch);
        }

        #[test]
        fn is_left_out_when_the_repository_keeps_its_refs_in_a_reftable() {
            let home = Home::new();
            let root = home.repository("dev/leftlit", &on_branch(".invalid"));

            assert_eq!(
                home.project_of(&root),
                Some(Project {
                    branch: None,
                    is_default_branch: false,
                    ..leftlit_on_main()
                })
            );
        }
    }

    mod background {
        use super::*;

        #[test]
        fn leaves_projects_out_until_a_folder_that_does_not_answer_does() {
            const ANSWER_TIMEOUT: Duration = Duration::from_secs(10);
            let folders = HashSet::from(["/dev/leftlit".to_string()]);
            let (release, blocked) = mpsc::channel::<()>();
            let mut projects = BackgroundProjects::start(move |folders| {
                // Fails at once, and so stops blocking, when `release` is dropped.
                let _ = blocked.recv();
                folders
                    .iter()
                    .map(|folder| (folder.clone(), leftlit_on_main()))
                    .collect()
            });

            let first = projects.read(folders.clone());
            let asked_again_at = Instant::now();
            let second = projects.read(folders.clone());
            let second_wait = asked_again_at.elapsed();
            drop(release);

            assert!(first.is_empty());
            assert!(second.is_empty());
            assert!(second_wait < READ_TIMEOUT, "waited {second_wait:?} again");
            let deadline = Instant::now() + ANSWER_TIMEOUT;
            while projects.read(folders.clone()).is_empty() {
                assert!(Instant::now() < deadline, "never answered again");
                thread::sleep(Duration::from_millis(10));
            }
        }
    }

    mod no_project {
        use super::*;

        #[test]
        fn outside_any_repository() {
            let home = Home::new();

            assert_eq!(home.project_of(&home.folder("dev/notes")), None);
            assert_eq!(home.project_of(&home.path.join("dev/deleted")), None);
        }

        #[test]
        fn under_a_home_folder_that_keeps_dotfiles_in_git() {
            let home = Home::new();
            home.repository("", &on_branch("main"));

            assert_eq!(home.project_of(&home.path), None);
            assert_eq!(home.project_of(&home.folder("dev/notes")), None);
        }

        #[test]
        fn when_git_files_are_broken() {
            let home = Home::new();
            let broken_heads = ["", "ref: \n", "ref: refs/heads/\n", "not a commit\n"];
            for (index, head) in broken_heads.iter().enumerate() {
                let root = home.repository(&format!("dev/broken-{index}"), head);

                assert_eq!(home.project_of(&root), None, "{head:?}");
            }

            let without_head = home.folder("dev/without-head");
            fs::create_dir(without_head.join(".git")).unwrap();
            assert_eq!(home.project_of(&without_head), None);

            for (index, link) in ["", "gitdir: /nowhere\n", "/nowhere\n"].iter().enumerate() {
                let root = home.folder(&format!("dev/broken-link-{index}"));
                write(&root.join(".git"), link);

                assert_eq!(home.project_of(&root), None, "{link:?}");
            }
        }

        #[test]
        fn when_a_folder_on_the_way_up_is_unreadable() {
            let home = Home::new();
            home.repository("dev/leftlit", &on_branch("main"));
            let app = home.folder("dev/leftlit/private/app");
            let private = app.parent().unwrap();
            fs::set_permissions(private, Permissions::from_mode(0o000)).unwrap();

            let project = home.project_of(&app);

            // Restored first, so the temporary folder can be removed even when this fails.
            fs::set_permissions(private, Permissions::from_mode(0o700)).unwrap();
            assert_eq!(project, None);
        }

        #[test]
        fn once_a_known_repository_is_gone() {
            let home = Home::new();
            let root = home.repository("dev/leftlit", &on_branch("main"));
            let mut reader = home.reader();
            read(&mut reader, &root).unwrap();

            fs::remove_dir_all(root.join(".git")).unwrap();

            assert_eq!(read(&mut reader, &root), None);
        }
    }
}
