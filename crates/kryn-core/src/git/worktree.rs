//! Copies of a project for one session: Git worktrees in `.kryn-wt`, at the root of the
//! repository, each on its own branch.
//!
//! They keep the changes of an agent apart, not its commands: these still run with the
//! rights of the user.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::read::{bad, read, refusal, Repo};
use super::write::run;
use crate::error::Result;
use crate::projects::normalize_dir;

/// Holds a `.gitignore` that hides all of it, as build folders do.
pub(crate) const FOLDER: &str = ".kryn-wt";
const REMOVED: &str = ".removed";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Worktree {
    /// Folder of the project in the copy: not its root if the project is a sub-folder of
    /// its repository.
    pub path: String,
    pub top: String,
    pub branch: String,
    /// Commit it starts from, abbreviated.
    pub base: String,
}

/// What deleting the copy would lose, or leave.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeState {
    /// The folder was deleted or moved.
    pub missing: bool,
    /// Files changed and not committed.
    pub changes: usize,
    /// Files and folders ignored by Git, which only exist here.
    pub ignored: Vec<String>,
    /// Commits that only its branch has.
    pub commits: usize,
    /// Commits made on no branch.
    pub loose: usize,
    /// It has submodules: the commits made in them are kept nowhere else.
    pub submodules: bool,
    /// The repository of the project cannot be read: nothing can be checked nor deleted.
    pub unreachable: bool,
}

impl WorktreeState {
    fn loses_files(&self) -> bool {
        self.changes > 0 || !self.ignored.is_empty() || self.submodules
    }
}

fn count(dir: &Path, args: &[&str]) -> Result<usize> {
    let mut all = vec!["rev-list", "--count"];
    all.extend(args);
    let out = read(dir, &all)?;
    if !out.status.success() {
        return Err(refusal(&out.stderr));
    }
    out.text().trim().parse().map_err(|_| bad("Git gave an unexpected answer.".into()))
}

impl Worktree {
    /// Its creation was not finished: nobody worked in it.
    pub fn is_planned(&self) -> bool {
        self.path.is_empty()
    }
}

/// Chooses the folder and the branch of a copy for session `id`, not created yet. To store
/// before `create`, so that a sudden stop does not leave a session in the project folder.
pub fn plan(project: &Path, id: i64) -> Result<Worktree> {
    let repo = Repo::open(project)?;
    let Some(head) = repo.head()? else {
        return Err(bad("This repository has no commit yet: make one first, the copy starts from it.".into()));
    };
    let folder = repo.top.join(FOLDER);
    std::fs::create_dir_all(&folder)?;
    // A link would put the copy elsewhere.
    if !std::fs::symlink_metadata(&folder)?.is_dir() {
        return Err(bad(format!("This is not an ordinary folder: {}", folder.display())));
    }
    sweep(&folder);
    let ignore = folder.join(".gitignore");
    if !ignore.exists() {
        std::fs::write(&ignore, "*\n")?;
    }
    // Names may remain from sessions whose commits were kept.
    let (mut name, mut n) = (format!("s{id}"), 1);
    while folder.join(&name).exists() || repo.resolve(&format!("refs/heads/agent/{name}"))?.is_some() {
        n += 1;
        name = format!("s{id}-{n}");
    }
    Ok(Worktree {
        path: String::new(),
        top: folder.join(&name).to_string_lossy().into_owned(),
        branch: format!("agent/{name}"),
        base: head.chars().take(7).collect(),
    })
}

/// Creates a planned copy, from the last commit. What is not committed is not in it.
pub fn create(project: &Path, planned: &Worktree) -> Result<Worktree> {
    create_from(project, planned, None)
}

/// Same, from a given commit (see `snapshot`).
pub fn create_from(project: &Path, planned: &Worktree, start: Option<&str>) -> Result<Worktree> {
    let repo = Repo::open(project)?;
    let top = Path::new(&planned.top);
    let made = run(&repo, &["worktree", "add", "--quiet", "--no-track", "-b", &planned.branch, &planned.top, start.unwrap_or("HEAD")])
        .and_then(|()| {
            normalize_dir(&top.join(&repo.prefix))
                .map_err(|_| bad("The folder of the project is not in the last commit of its repository.".into()))
        })
        .and_then(|path| Ok((path, normalize_dir(top)?)));
    match made {
        Ok((path, top)) => Ok(Worktree {
            path: path.to_string_lossy().into_owned(),
            top: top.to_string_lossy().into_owned(),
            base: start.map_or_else(|| planned.base.clone(), |s| s.chars().take(7).collect()),
            ..planned.clone()
        }),
        Err(e) => {
            abandon(project, planned);
            Err(e)
        }
    }
}

/// Repository a copy was made in. If the one of the project is gone, git may answer for
/// another one, in a folder above.
fn origin(project: &Path, w: &Worktree) -> Option<Repo> {
    let repo = Repo::open(project).ok()?;
    let place = Path::new(&w.top).parent()?;
    let same = place == repo.top.join(FOLDER) || place == normalize_dir(&repo.top).ok()?.join(FOLDER);
    same.then_some(repo)
}

/// The copies that git knows in `.kryn-wt` of the repository of `project`, whoever made them.
pub fn listed(project: &Path) -> Result<Vec<Worktree>> {
    let repo = Repo::open(project)?;
    let out = read(&repo.top, &["worktree", "list", "--porcelain"])?;
    if !out.status.success() {
        return Err(refusal(&out.stderr));
    }
    let mut all = Vec::new();
    for entry in out.text().split("\n\n") {
        let Some(top) = entry.lines().find_map(|l| l.strip_prefix("worktree ")) else { continue };
        let branch = entry.lines().find_map(|l| l.strip_prefix("branch refs/heads/")).unwrap_or_default();
        let top = PathBuf::from(top).to_string_lossy().replace('/', std::path::MAIN_SEPARATOR_STR);
        let w = Worktree { path: top.clone(), top, branch: branch.to_owned(), base: String::new() };
        if origin(project, &w).is_some() {
            all.push(w);
        }
    }
    Ok(all)
}

/// Deletes what exists of a copy whose creation was not finished.
pub fn abandon(project: &Path, planned: &Worktree) {
    if let Some(repo) = origin(project, planned) {
        let _ = discard(&repo, Path::new(&planned.top));
        let _ = run(&repo, &["branch", "--quiet", "-D", &planned.branch]);
    }
}

/// The folder still belongs to its worktree. Without the file that links it, git would
/// answer for the project.
pub fn is_linked(w: &Worktree) -> bool {
    Path::new(&w.top).join(".git").is_file()
}

pub fn state(project: &Path, w: &Worktree) -> Result<WorktreeState> {
    let Some(repo) = origin(project, w) else {
        return Ok(WorktreeState { unreachable: true, missing: !Path::new(&w.top).exists(), ..Default::default() });
    };
    let branch = format!("refs/heads/{}", w.branch);
    let commits = match repo.resolve(&branch)? {
        // Not compared with HEAD: it may be detached on this very branch.
        Some(_) => {
            let others = format!("--exclude={}", w.branch);
            count(&repo.top, &[&branch, "--not", &others, "--branches", "--remotes"])?
        }
        None => 0,
    };
    let top = Path::new(&w.top);
    if !top.exists() {
        return Ok(WorktreeState { missing: true, commits, ..Default::default() });
    }
    if !is_linked(w) {
        return Err(bad(format!("This folder is no longer a Git worktree: {}", w.top)));
    }
    let copy = Repo::open(top)?;
    Ok(WorktreeState {
        missing: false,
        changes: copy.all_changes()?.len(),
        ignored: ignored(top)?,
        submodules: git_dir(top)?.join("modules").exists(),
        unreachable: false,
        commits,
        loose: count(top, &["HEAD", "--not", "--branches", "--remotes"])?,
    })
}

pub(super) fn git_dir(top: &Path) -> Result<PathBuf> {
    let out = read(top, &["rev-parse", "--absolute-git-dir"])?;
    if !out.status.success() {
        return Err(refusal(&out.stderr));
    }
    Ok(PathBuf::from(out.text().trim()))
}

fn ignored(top: &Path) -> Result<Vec<String>> {
    let out = read(top, &["status", "--porcelain", "-z", "--ignored", "--untracked-files=normal"])?;
    if !out.status.success() {
        return Err(refusal(&out.stderr));
    }
    Ok(out.text().split('\0').filter_map(|l| l.strip_prefix("!! ")).map(str::to_owned).collect())
}

/// Deletes the copy, and its branch unless it has commits of its own.
/// `lose_changes`: the user agreed to lose what no commit holds. If the repository cannot be
/// reached, the files are left where they are.
pub fn remove(project: &Path, w: &Worktree, lose_changes: bool) -> Result<()> {
    let s = state(project, w)?;
    if s.unreachable {
        return Ok(());
    }
    if s.loose > 0 {
        return Err(bad("The copy of this session has commits that are on no branch: create a branch for them first.".into()));
    }
    if s.loses_files() && !lose_changes {
        return Err(bad("The copy of this session has files that are in no commit.".into()));
    }
    if !s.missing && git_dir(Path::new(&w.top))?.join("locked").exists() {
        return Err(bad("The copy of this session is locked: run “git worktree unlock” first.".into()));
    }
    let Some(repo) = origin(project, w) else { return Ok(()) };
    discard(&repo, Path::new(&w.top))?;
    if s.commits == 0 && repo.resolve(&format!("refs/heads/{}", w.branch))?.is_some() {
        // Refused if another folder is on this branch: it stays, nothing is lost.
        let _ = run(&repo, &["branch", "--quiet", "-D", &w.branch]);
    }
    Ok(())
}

/// The folder is renamed first: Windows refuses if one of its files is in use, and then
/// nothing is lost.
fn discard(repo: &Repo, top: &Path) -> Result<()> {
    if top.exists() {
        let mut away = top.as_os_str().to_owned();
        away.push(REMOVED);
        let away = PathBuf::from(away);
        let _ = std::fs::remove_dir_all(&away);
        std::fs::rename(top, &away)
            .map_err(|e| bad(format!("A program uses the copy of this session, close it and try again: {} ({e})", top.display())))?;
    }
    // Its entry in the repository. Not `prune`, which would also forget the worktrees of the
    // user on a drive that is not connected.
    // Twice: an unfinished creation leaves a lock.
    let forgotten = run(repo, &["worktree", "remove", "--force", "--force", &top.to_string_lossy()]);
    let folder = repo.top.join(FOLDER);
    sweep(&folder);
    let only_ignore = std::fs::read_dir(&folder).is_ok_and(|d| d.flatten().all(|e| e.file_name() == ".gitignore"));
    if only_ignore {
        let _ = std::fs::remove_file(folder.join(".gitignore"));
        let _ = std::fs::remove_dir(&folder);
    }
    // Already forgotten by git, for example with "git worktree prune".
    let known = read(&repo.top, &["worktree", "list", "--porcelain"])?.text().replace('\\', "/").to_lowercase();
    let name = format!("{}\n", top.to_string_lossy().replace('\\', "/").to_lowercase());
    if known.contains(&name) { forgotten } else { Ok(()) }
}

/// Deletes what is left of removed copies.
fn sweep(folder: &Path) {
    for e in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().ends_with(REMOVED) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::super::tests::{commit, git, repo, write};
    use super::super::write::commit as commit_files;
    use super::*;

    fn add(project: &Path, id: i64) -> Result<Worktree> {
        create(project, &plan(project, id)?)
    }

    fn setup() -> (tempfile::TempDir, PathBuf) {
        let (tmp, d) = repo();
        write(&d, "app/a.txt", "1\n");
        write(&d, ".gitignore", "target/\n");
        git(&d, &["add", "."]);
        commit(&d, "init");
        (tmp, normalize_dir(&d).unwrap())
    }

    #[test]
    fn a_copy_is_apart_and_leaves_nothing() {
        let (_tmp, d) = setup();
        write(&d, "app/a.txt", "not committed\n");
        let w = add(&d, 7).unwrap();
        assert_eq!((w.branch.as_str(), w.path.as_str()), ("agent/s7", w.top.as_str()));
        assert_eq!(std::fs::read_to_string(Path::new(&w.path).join("app/a.txt")).unwrap(), "1\n");
        assert_eq!(state(&d, &w).unwrap(), WorktreeState::default());
        // The project does not see it.
        let seen: Vec<_> = Repo::open(&d).unwrap().all_changes().unwrap().into_iter().map(|c| c.path).collect();
        assert_eq!(seen, ["app/a.txt"]);

        write(Path::new(&w.path), "new.txt", "x");
        assert_eq!(state(&d, &w).unwrap().changes, 1);
        assert!(!d.join("new.txt").exists());
        assert!(remove(&d, &w, false).unwrap_err().to_string().contains("in no commit"));
        assert!(Path::new(&w.path).join("new.txt").exists());
        remove(&d, &w, true).unwrap();
        assert!(!d.join(FOLDER).exists());
        let r = Repo::open(&d).unwrap();
        assert_eq!(r.resolve("refs/heads/agent/s7").unwrap(), None);
        assert!(!read(&d, &["worktree", "list"]).unwrap().text().contains("s7"));
        assert_eq!(std::fs::read_to_string(d.join("app/a.txt")).unwrap(), "not committed\n");
    }

    #[test]
    fn commits_are_kept() {
        let (_tmp, d) = setup();
        let w = add(&d, 1).unwrap();
        let copy = Path::new(&w.path);
        write(copy, "b.txt", "b");
        commit_files(&Repo::open(copy).unwrap(), &["b.txt".into()], "work").unwrap();
        assert_eq!(state(&d, &w).unwrap(), WorktreeState { commits: 1, ..Default::default() });
        remove(&d, &w, false).unwrap();
        assert!(Repo::open(&d).unwrap().resolve("refs/heads/agent/s1").unwrap().is_some());
        // Its name is not used again.
        let again = add(&d, 1).unwrap();
        assert_eq!(again.branch, "agent/s1-2");

        // On no branch: nothing would keep them.
        let copy = Path::new(&again.path);
        git(copy, &["checkout", "-q", "--detach"]);
        write(copy, "c.txt", "c");
        commit_files(&Repo::open(copy).unwrap(), &["c.txt".into()], "lost").unwrap();
        assert_eq!(state(&d, &again).unwrap().loose, 1);
        assert!(remove(&d, &again, true).unwrap_err().to_string().contains("no branch"));
        git(copy, &["switch", "-q", "-c", "mine"]);
        remove(&d, &again, true).unwrap();
        assert!(Repo::open(&d).unwrap().resolve("refs/heads/mine").unwrap().is_some());
    }

    #[test]
    fn a_branch_shown_in_the_project_is_kept() {
        let (_tmp, d) = setup();
        let w = add(&d, 1).unwrap();
        write(Path::new(&w.path), "b.txt", "b");
        commit_files(&Repo::open(Path::new(&w.path)).unwrap(), &["b.txt".into()], "work").unwrap();
        git(&d, &["switch", "-q", "--detach", "agent/s1"]);
        assert_eq!(state(&d, &w).unwrap().commits, 1);
        remove(&d, &w, false).unwrap();
        assert!(Repo::open(&d).unwrap().resolve("refs/heads/agent/s1").unwrap().is_some());

        // Merged: the branch is not needed any more. Shown in the project: git keeps it.
        git(&d, &["switch", "-q", "main"]);
        let w = add(&d, 2).unwrap();
        git(Path::new(&w.path), &["switch", "-q", "-c", "other"]);
        git(&d, &["switch", "-q", "agent/s2"]);
        remove(&d, &w, false).unwrap();
        assert!(!Path::new(&w.top).exists());
    }

    #[test]
    fn ignored_files_are_not_lost_silently() {
        let (_tmp, d) = setup();
        let w = add(&d, 1).unwrap();
        write(Path::new(&w.path), "target/notes.md", "x");
        assert_eq!(state(&d, &w).unwrap().ignored, ["target/"]);
        assert!(remove(&d, &w, false).is_err());
        remove(&d, &w, true).unwrap();
    }

    #[test]
    fn locked_moved_unfinished_and_unreachable() {
        let (_tmp, source) = setup();
        // In a folder of its own: this test also writes in the folder above.
        let outer = tempfile::tempdir().unwrap();
        let d = normalize_dir(outer.path()).unwrap().join("proj");
        git(&source, &["clone", "-q", ".", &d.to_string_lossy()]);
        let w = add(&d, 1).unwrap();
        git(&d, &["worktree", "lock", &w.top]);
        assert!(remove(&d, &w, true).unwrap_err().to_string().contains("unlock"));
        assert!(Path::new(&w.path).join("app/a.txt").exists());
        git(&d, &["worktree", "unlock", &w.top]);
        let moved = d.parent().unwrap().join("moved");
        git(&d, &["worktree", "move", &w.top, &moved.to_string_lossy()]);
        remove(&d, &w, false).unwrap();
        assert!(moved.join("app/a.txt").exists());

        // Stopped in the middle of the creation.
        let p = plan(&d, 2).unwrap();
        assert!(p.is_planned());
        create(&d, &p).unwrap();
        git(&d, &["worktree", "lock", &p.top]);
        abandon(&d, &p);
        assert!(!Path::new(&p.top).exists());
        assert_eq!(Repo::open(&d).unwrap().resolve("refs/heads/agent/s2").unwrap(), None);

        let w = add(&d, 3).unwrap();
        std::fs::rename(d.join(".git"), d.join("git-away")).unwrap();
        // Another repository above must not be taken for that of the project.
        git(d.parent().unwrap(), &["init", "-q"]);
        assert!(state(&d, &w).unwrap().unreachable);
        remove(&d, &w, false).unwrap();
        assert!(Path::new(&w.path).exists());
        assert!(state(&d.join("gone"), &w).unwrap().unreachable);
    }

    #[test]
    fn a_file_in_use_loses_nothing() {
        let (_tmp, d) = setup();
        let w = add(&d, 2).unwrap();
        write(Path::new(&w.path), "new.txt", "x");
        let held = std::fs::File::open(Path::new(&w.path).join("app/a.txt")).unwrap();
        assert!(remove(&d, &w, true).unwrap_err().to_string().contains("A program uses"));
        assert_eq!(state(&d, &w).unwrap().changes, 1);
        drop(held);
        remove(&d, &w, true).unwrap();
    }

    #[test]
    fn missing_copies_sub_folders_and_refusals() {
        let (_tmp, d) = setup();
        let w = add(&d, 3).unwrap();
        std::fs::remove_dir_all(&w.top).unwrap();
        assert!(state(&d, &w).unwrap().missing);
        remove(&d, &w, false).unwrap();
        assert!(!read(&d, &["worktree", "list"]).unwrap().text().contains("s3"));

        // Without its link, the folder would answer for the project.
        let w = add(&d, 4).unwrap();
        std::fs::remove_file(Path::new(&w.top).join(".git")).unwrap();
        assert!(remove(&d, &w, true).unwrap_err().to_string().contains("no longer a Git worktree"));
        std::fs::remove_dir_all(&w.top).unwrap();
        remove(&d, &w, false).unwrap();

        // The copy is that of the repository, the agent works in the folder of the project.
        let w = add(&d.join("app"), 5).unwrap();
        assert_eq!(Path::new(&w.path), Path::new(&w.top).join("app"));
        remove(&d.join("app"), &w, false).unwrap();
        std::fs::create_dir(d.join("fresh")).unwrap();
        assert!(add(&d.join("fresh"), 6).unwrap_err().to_string().contains("not in the last commit"));
        assert!(!d.join(FOLDER).exists());

        let (_tmp, empty) = repo();
        assert!(add(&empty, 1).unwrap_err().to_string().contains("no commit yet"));
        assert!(!empty.join(FOLDER).exists());
    }
}
