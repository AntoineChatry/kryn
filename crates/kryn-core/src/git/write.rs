//! Changes to the repository, only made once the user has agreed. Git runs here as in a
//! terminal: hooks, filters and signature of the user included.

use std::io::Write;
use std::path::Path;
use std::time::Duration;

use serde::Serialize;
use serde_json::json;
use tempfile::NamedTempFile;
use tokio_util::sync::CancellationToken;

use super::read::{bad, pathspec, read, refusal, Change, ChangeKind, Repo};
use crate::error::Result;
use crate::process::{self, End};
use crate::projects;
use crate::sessions::folder;
use crate::storage::{events, Db};

/// Hooks may run the tests of the project.
const TIMEOUT: Duration = Duration::from_secs(600);

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Committed {
    /// Abbreviated id.
    pub head: String,
    /// Number of files.
    pub files: usize,
}

/// What git and the hooks wrote, if it succeeded.
pub(super) fn run(repo: &Repo, args: &[&str]) -> Result<()> {
    let args: Vec<String> = ["-c", "core.longpaths=true"].iter().chain(args).map(|&a| a.to_owned()).collect();
    let o = process::run(Path::new("git"), &args, &repo.top, TIMEOUT, &CancellationToken::new(), &|_| {})
        .map_err(|e| bad(format!("could not run git: {e}")))?;
    match o.end {
        End::Exited(0) => Ok(()),
        End::Exited(_) => Err(refusal(&o.output)),
        End::TimedOut | End::Stopped => Err(bad(format!(
            "Git was stopped after {} minutes, probably because of a hook. If it then says that index.lock exists, delete this file in .git.",
            TIMEOUT.as_secs() / 60
        ))),
    }
}

/// Paths go through a file: a command line is limited to 32,767 characters.
fn path_list<'a>(paths: impl Iterator<Item = &'a str>) -> Result<NamedTempFile> {
    let mut f = NamedTempFile::new()?;
    for p in paths {
        f.write_all(pathspec(p).as_bytes())?;
        f.write_all(&[0])?;
    }
    f.flush()?;
    Ok(f)
}

/// Commits the whole content of these files as they are on the disk, and nothing else:
/// what is staged for other files stays staged.
pub fn commit(repo: &Repo, paths: &[String], message: &str) -> Result<Committed> {
    if message.trim().is_empty() {
        return Err(bad("The commit message is empty.".into()));
    }
    if paths.is_empty() {
        return Err(bad("No file to commit.".into()));
    }
    // Only a whole commit could conclude them.
    check_idle(repo)?;
    let changes = repo.all_changes()?;
    let mut files: Vec<&Change> = Vec::new();
    for p in paths {
        let Some(c) = changes.iter().find(|c| c.path == *p) else {
            return Err(bad(format!("This file has no change to commit any more: {p}")));
        };
        if c.kind == ChangeKind::Conflicted {
            return Err(bad(format!("This file is in conflict: {p}")));
        }
        if c.is_repository() {
            return Err(bad(format!("This folder is another Git repository: {p}")));
        }
        if !files.contains(&c) {
            files.push(c);
        }
    }
    check_exact(repo, &changes, &files)?;
    check_identity(repo)?;

    let before = repo.head()?;
    let mut text = NamedTempFile::new()?;
    text.write_all(message.trim().as_bytes())?;
    text.flush()?;
    let text_path = text.path().to_string_lossy().into_owned();
    let list = path_list(files.iter().flat_map(|c| c.paths()))?;
    let from = format!("--pathspec-from-file={}", list.path().display());

    // `commit` only takes files known to git.
    let new = path_list(files.iter().filter(|c| c.kind == ChangeKind::Untracked).map(|c| c.path.as_str()))?;
    let from_new = format!("--pathspec-from-file={}", new.path().display());
    let has_new = files.iter().any(|c| c.kind == ChangeKind::Untracked);
    let done = if has_new { run(repo, &["add", &from_new, "--pathspec-file-nul"]) } else { Ok(()) }.and_then(|()| {
        // The message is kept as it was shown, "#" lines included.
        run(repo, &["commit", "--quiet", "--only", "--cleanup=whitespace", "-F", &text_path, &from, "--pathspec-file-nul"])
    });

    let after = repo.head()?;
    match after {
        // Even if a hook that runs after the commit did not end.
        Some(h) if before.as_ref() != Some(&h) => {
            Ok(Committed { head: h.chars().take(7).collect(), files: files.len() })
        }
        _ => {
            if has_new {
                // As they were before.
                let _ = run(repo, &["reset", "--quiet", &from_new, "--pathspec-file-nul"]);
            }
            done.and_then(|()| Err(bad("Git made no commit.".into())))
        }
    }
}

pub(super) fn check_idle(repo: &Repo) -> Result<()> {
    for state in ["MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD"] {
        if repo.resolve(state)?.is_some() {
            return Err(bad("A merge, a cherry-pick or a revert is in progress: finish it in a terminal.".into()));
        }
    }
    Ok(())
}

pub(super) fn knows_user(dir: &Path) -> Result<bool> {
    for who in ["GIT_AUTHOR_IDENT", "GIT_COMMITTER_IDENT"] {
        if !read(dir, &["var", who])?.status.success() {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(super) fn check_identity(repo: &Repo) -> Result<()> {
    if knows_user(&repo.top)? {
        return Ok(());
    }
    Err(bad("Git does not know your name and email: set user.name and user.email with git config in a terminal.".into()))
}

/// Git commits what is on the disk under the names it is given: refuses the cases where
/// this is not what these changes show.
fn check_exact(repo: &Repo, changes: &[Change], files: &[&Change]) -> Result<()> {
    for c in files {
        if c.old_path.as_ref().is_some_and(|old| old.to_lowercase() == c.path.to_lowercase()) {
            return Err(bad(format!("Only the case of this name changes, commit it in a terminal: {}", c.path)));
        }
        // Names that the commit must remove.
        let gone = if c.kind == ChangeKind::Deleted { Some(&c.path) } else { c.old_path.as_ref() };
        if let Some(p) = gone
            && std::fs::symlink_metadata(repo.top.join(p)).is_ok_and(|m| !m.is_dir())
        {
            return Err(bad(format!("Git no longer follows this file but it is still on the disk, commit it in a terminal: {p}")));
        }
        for other in changes.iter().filter(|o| !files.contains(o)) {
            let inside = |p: &str, of: &str| p.strip_prefix(of).is_some_and(|rest| rest.starts_with('/'));
            if let Some(p) = other.paths().find(|p| c.paths().any(|of| inside(p, of))) {
                return Err(bad(format!("This file replaces a folder, or the opposite: also choose {p}")));
            }
        }
    }
    Ok(())
}

/// Commit asked by the user for a project, with its trace in the journal.
///
/// `session`: commits in the copy of this session.
pub fn commit_project(db: &Db, project_id: i64, session: Option<i64>, paths: &[String], message: &str) -> Result<Committed> {
    let project = projects::get(db, project_id)?;
    let done = commit(&Repo::open(&folder(db, project_id, session)?)?, paths, message)?;
    events::append(db, None, "git.committed", &json!({ "id": project.id, "name": project.name, "head": done.head }))?;
    Ok(done)
}

/// Creates a branch from the current commit and switches to it: no file changes.
pub fn create_branch(repo: &Repo, name: &str) -> Result<()> {
    let checked = read(&repo.top, &["check-ref-format", "--branch", name])?;
    // "@{-1}" is valid, but is the name of another branch.
    if !checked.status.success() || checked.text().trim_end() != name {
        return Err(bad(format!("Invalid branch name: {name}")));
    }
    run(repo, &["switch", "--quiet", "--no-track", "-c", name])
}

/// Git refuses if changes not committed would be lost.
pub fn switch_branch(repo: &Repo, name: &str) -> Result<()> {
    if !repo.branches()?.iter().any(|b| b.name == name) {
        return Err(bad(format!("Branch not found: {name}")));
    }
    // By default, files ignored here but known to the other branch are replaced.
    run(repo, &["switch", "--quiet", "--no-guess", "--no-overwrite-ignore", name])
}

#[cfg(all(test, windows))]
mod tests {
    use super::super::tests::{git, repo, write};
    use super::super::{run_git_env, read::DiffQuery};
    use super::*;

    fn out(d: &Path, args: &[&str]) -> String {
        run_git_env(d, args, &[]).unwrap().text().trim_end().to_owned()
    }

    fn paths(p: &[&str]) -> Vec<String> {
        p.iter().map(|&p| p.to_owned()).collect()
    }

    fn refused(r: &Repo, p: &[&str], message: &str, why: &str) {
        let e = commit(r, &paths(p), message).unwrap_err().to_string();
        assert!(e.contains(why), "{e}");
    }

    #[test]
    fn commits_the_chosen_files_only() {
        let (_t, d) = repo();
        let r = Repo::open(&d).unwrap();
        write(&d, "a [1].txt", "1\n");
        write(&d, "a 1.txt", "would match a pattern\n");
        write(&d, "staged.txt", "1\n");
        git(&d, &["add", "staged.txt"]);
        refused(&r, &["a [1].txt"], " \n", "message is empty");
        refused(&r, &[], "x", "No file");
        refused(&r, &["nothing.txt"], "x", "no change to commit");

        // First commit of the repository.
        let c = commit(&r, &paths(&["a [1].txt", "a [1].txt"]), "# title é\n\n# body\n").unwrap();
        assert_eq!(c.files, 1);
        assert!(out(&d, &["rev-parse", "HEAD"]).starts_with(&c.head));
        assert_eq!(out(&d, &["log", "-1", "--format=%B"]), "# title é\n\n# body");
        assert_eq!(out(&d, &["ls-tree", "-r", "--name-only", "HEAD"]), "a [1].txt");
        assert_eq!(out(&d, &["status", "--porcelain"]), "A  staged.txt\n?? \"a 1.txt\"");

        // Rename with a change, deletion, and a file staged then changed again.
        commit(&r, &paths(&["staged.txt", "a 1.txt"]), "two").unwrap();
        git(&d, &["mv", "staged.txt", "moved.txt"]);
        write(&d, "a 1.txt", "staged\n");
        git(&d, &["add", "a 1.txt"]);
        write(&d, "a 1.txt", "on the disk\n");
        std::fs::remove_file(d.join("a [1].txt")).unwrap();
        commit(&r, &paths(&["moved.txt", "a 1.txt", "a [1].txt"]), "three").unwrap();
        assert_eq!(out(&d, &["ls-tree", "-r", "--name-only", "HEAD"]), "a 1.txt\nmoved.txt");
        assert_eq!(out(&d, &["show", "HEAD:a 1.txt"]), "on the disk");
        assert_eq!(out(&d, &["status", "--porcelain"]), "");
    }

    #[test]
    fn hooks_run_and_a_refusal_changes_nothing() {
        let (_t, d) = repo();
        let r = Repo::open(&d).unwrap();
        write(&d, "new.txt", "1\n");
        write(&d, "known.txt", "1\n");
        git(&d, &["add", "known.txt"]);
        write(&d, ".git/hooks/pre-commit", "#!/bin/sh\necho 'not today é'\nexit 1\n");
        refused(&r, &["new.txt", "known.txt"], "x", "not today é");
        assert_eq!(out(&d, &["status", "--porcelain"]), "A  known.txt\n?? new.txt");
        assert_eq!(r.head().unwrap(), None);
        std::fs::remove_file(d.join(".git/hooks/pre-commit")).unwrap();
        commit(&r, &paths(&["new.txt"]), "x").unwrap();

        git(&d, &["config", "user.useConfigOnly", "true"]);
        git(&d, &["config", "user.name", ""]);
        refused(&r, &["known.txt"], "x", "does not know your name");
    }

    #[test]
    fn merges_are_left_to_the_terminal() {
        let (_t, d) = repo();
        let r = Repo::open(&d).unwrap();
        write(&d, "a.txt", "1\n");
        commit(&r, &paths(&["a.txt"]), "one").unwrap();
        create_branch(&r, "side").unwrap();
        write(&d, "a.txt", "side\n");
        commit(&r, &paths(&["a.txt"]), "side").unwrap();
        switch_branch(&r, "main").unwrap();
        write(&d, "a.txt", "main\n");
        commit(&r, &paths(&["a.txt"]), "main").unwrap();
        run(&r, &["merge", "side"]).unwrap_err();
        refused(&r, &["a.txt"], "x", "in progress");
    }

    /// What git would commit under these names is not what their changes show.
    #[test]
    fn surprises_are_refused() {
        let (_t, d) = repo();
        let r = Repo::open(&d).unwrap();
        for f in ["git.rs", ".env", "readme.txt", "x/a.txt", "x/b.txt", "kept.txt"] {
            write(&d, f, &format!("content of {f}, long enough to be recognised\n"));
        }
        git(&d, &["add", "-A"]);
        git(&d, &["commit", "-q", "-m", "one"]);
        let head = r.head().unwrap();

        // The old name of a renamed file is used again.
        git(&d, &["mv", "git.rs", "mod.rs"]);
        write(&d, "git.rs", "new content\n");
        refused(&r, &["mod.rs"], "x", "still on the disk");
        git(&d, &["mv", "readme.txt", "README.txt"]);
        refused(&r, &["README.txt"], "x", "Only the case");
        // Ignored from now on.
        write(&d, ".gitignore", ".env\n");
        git(&d, &["rm", "-q", "--cached", ".env"]);
        write(&d, ".env", "changed\n");
        refused(&r, &[".env"], "x", "still on the disk");
        std::fs::remove_dir_all(d.join("x")).unwrap();
        write(&d, "x", "now a file\n");
        git(&d, &["add", "-A", "x"]);
        refused(&r, &["x"], "x", "also choose x/");
        assert_eq!(r.head().unwrap(), head);

        commit(&r, &paths(&["x", "x/a.txt", "x/b.txt"]), "folder to file").unwrap();
        assert_eq!(out(&d, &["show", "--no-renames", "--name-status", "--format="]), "A\tx\nD\tx/a.txt\nD\tx/b.txt");
        // Out of the index but on the disk and not ignored: a change like another.
        git(&d, &["rm", "-q", "--cached", "kept.txt"]);
        write(&d, "kept.txt", "other\n");
        commit(&r, &paths(&["kept.txt"]), "kept").unwrap();
        assert_eq!(out(&d, &["show", "HEAD:kept.txt"]), "other");
    }

    #[test]
    fn a_switch_keeps_ignored_files() {
        let (_t, d) = repo();
        let r = Repo::open(&d).unwrap();
        write(&d, ".env", "old\n");
        commit(&r, &paths(&[".env"]), "one").unwrap();
        create_branch(&r, "now").unwrap();
        git(&d, &["rm", "-q", ".env"]);
        write(&d, ".gitignore", ".env\n");
        commit(&r, &paths(&[".env", ".gitignore"]), "ignored").unwrap();
        write(&d, ".env", "local values\n");
        assert!(switch_branch(&r, "main").unwrap_err().to_string().contains(".env"));
        assert_eq!(std::fs::read_to_string(d.join(".env")).unwrap(), "local values\n");
    }

    #[test]
    fn repositories_inside_are_refused() {
        let (_t, d) = repo();
        std::fs::create_dir(d.join("inner")).unwrap();
        git(&d.join("inner"), &["init", "-q"]);
        write(&d, "inner/a.txt", "1\n");
        let r = Repo::open(&d).unwrap();
        assert!(r.changes().unwrap().files[0].is_repository());
        refused(&r, &["inner/"], "x", "another Git repository");
    }

    #[test]
    fn branches_are_created_and_switched() {
        let (_t, d) = repo();
        let r = Repo::open(&d).unwrap();
        write(&d, "a.txt", "1\n");
        commit(&r, &paths(&["a.txt"]), "one").unwrap();
        write(&d, "a.txt", "2\n");
        create_branch(&r, "feature/é").unwrap();
        assert_eq!(out(&d, &["branch", "--show-current"]), "feature/é");
        // The change follows.
        let q = DiffQuery { path: "a.txt".into(), old_path: None, untracked: false, commit: None, from: None };
        assert_eq!(r.diff(&q).unwrap().diff.added, 1);
        commit(&r, &paths(&["a.txt"]), "two").unwrap();
        for bad in ["", "-x", "a b", "a..b", "@{-1}", "x~1"] {
            let e = create_branch(&r, bad).unwrap_err().to_string();
            assert!(e.contains("Invalid branch name"), "{bad}: {e}");
        }
        assert!(create_branch(&r, "main").unwrap_err().to_string().contains("exists"));

        write(&d, "a.txt", "3\n");
        let e = switch_branch(&r, "main").unwrap_err().to_string();
        assert!(e.contains("a.txt"), "{e}");
        assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "3\n");
        for unknown in ["-", "--detach", "HEAD"] {
            assert!(switch_branch(&r, unknown).unwrap_err().to_string().contains("not found"), "{unknown}");
        }
        commit(&r, &paths(&["a.txt"]), "three").unwrap();
        switch_branch(&r, "main").unwrap();
        assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "1\n");
    }
}
