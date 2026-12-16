//! Work of a copy given to another one, without changing the first: neither its files, its
//! index nor its branch. The commits made here are only reachable from the branch of the
//! copy that starts from them.
//!
//! The same content always gives the same commit: two tasks that start from the work of a
//! third one have it as a common ancestor, and Git can merge them.
//!
//! They carry the name of the user, if Git knows it: merged, they are part of their history.

use std::path::Path;
use std::time::Duration;

use super::read::{bad, read, refusal, Change, ChangeKind, Repo};
use super::worktree::{git_dir, is_linked, Worktree};
use super::write::{check_idle, knows_user};
use super::{run_git_env, run_git_within, Output};
use crate::error::Result;

/// Files named when two works conflict.
const MAX_NAMED: usize = 10;
/// All the new files of a copy are read.
const TIMEOUT: Duration = Duration::from_secs(600);

pub(super) fn line(out: &Output) -> Result<String> {
    if !out.status.success() {
        return Err(refusal(&out.stderr));
    }
    Ok(out.text().trim().to_owned())
}

/// `parents`: full ids, the first one gives the date.
fn commit_tree(dir: &Path, tree: &str, parents: &[&str], message: &str) -> Result<String> {
    let date = line(&read(dir, &["show", "-s", "--no-show-signature", "--format=%cI", parents[0]])?)?;
    let mut args = vec!["commit-tree", tree, "-m", message];
    for p in parents {
        args.extend(["-p", p]);
    }
    let mut env = vec![("GIT_AUTHOR_DATE", date.as_str()), ("GIT_COMMITTER_DATE", date.as_str())];
    if !knows_user(dir)? {
        env.extend([
            ("GIT_AUTHOR_NAME", "Kryn"),
            ("GIT_AUTHOR_EMAIL", "kryn@localhost"),
            ("GIT_COMMITTER_NAME", "Kryn"),
            ("GIT_COMMITTER_EMAIL", "kryn@localhost"),
        ]);
    }
    line(&run_git_env(dir, &args, &env).map_err(bad)?)
}

/// Commit with all that a copy holds, except what Git ignores. Its own last commit if
/// nothing changed since. Files that may hold secrets are left to the user.
pub fn take(w: &Worktree) -> Result<String> {
    let top = Path::new(&w.top);
    if !is_linked(w) {
        return Err(bad(format!("The copy of this session is no longer there: {}", w.top)));
    }
    let repo = Repo::open(top)?;
    // The end of a merge would be lost.
    check_idle(&repo)?;
    let head = repo.head()?.ok_or_else(|| bad("Git gave an unexpected answer.".into()))?;
    let changes = repo.all_changes()?;
    if changes.is_empty() {
        return Ok(head);
    }
    if let Some(c) = changes.iter().find(|c| c.kind == ChangeKind::Conflicted) {
        return Err(bad(format!("This file is in conflict: {}", c.path)));
    }
    if let Some(c) = changes.iter().find(|c| c.is_repository()) {
        return Err(bad(format!("This folder is another Git repository: {}", c.path)));
    }
    let secret = |c: &&Change| c.sensitive && c.kind != ChangeKind::Deleted;
    let secrets: Vec<_> = changes.iter().filter(secret).take(MAX_NAMED).map(|c| c.path.as_str()).collect();
    if !secrets.is_empty() {
        return Err(bad(format!(
            "These files may hold secrets, Kryn does not commit them by itself. In {}, delete them, add them to .gitignore or commit them yourself, then try again: {}",
            w.top,
            secrets.join(", ")
        )));
    }
    // A copy of the index: git only reads again the files that changed.
    let index = tempfile::NamedTempFile::new()?.into_temp_path();
    std::fs::copy(git_dir(top)?.join("index"), &index)?;
    let path = index.to_string_lossy().into_owned();
    let env = [("GIT_INDEX_FILE", path.as_str())];
    line(&run_git_within(top, &["add", "--all"], &env, TIMEOUT).map_err(bad)?)?;
    let tree = line(&run_git_env(top, &["write-tree"], &env).map_err(bad)?)?;
    commit_tree(top, &tree, &[&head], &format!("Work of {}", w.branch))
}

/// `merge-tree` writes a commit since Git 2.38.
pub fn can_merge(project: &Path) -> Result<()> {
    if read(project, &["merge-tree", "--write-tree", "HEAD", "HEAD"])?.status.success() {
        return Ok(());
    }
    Err(bad("Putting several works together needs Git 2.38 or later.".into()))
}

pub(super) fn is_ancestor(dir: &Path, old: &str, new: &str) -> Result<bool> {
    Ok(read(dir, &["merge-base", "--is-ancestor", old, new])?.status.success())
}

/// Files with both works, or the names of those that conflict. Nothing is written in a folder.
pub(super) fn merge_files(project: &Path, a: &str, b: &str) -> Result<std::result::Result<String, Vec<String>>> {
    let args = ["merge-tree", "--write-tree", "-z", "--name-only", "--no-messages", a, b];
    let out = run_git_within(project, &args, &[], TIMEOUT).map_err(bad)?;
    let text = out.text();
    let mut parts = text.split('\0').filter(|p| !p.is_empty());
    let tree = parts.next().ok_or_else(|| bad("Git gave an unexpected answer.".into()));
    match out.status.code() {
        Some(0) => Ok(Ok(tree?.to_owned())),
        Some(1) => Ok(Err(parts.map(str::to_owned).collect())),
        _ => Err(refusal(&out.stderr)),
    }
}

/// One commit with the work of all of these. Nothing is written in a folder.
pub fn merge(project: &Path, commits: &[String], message: &str) -> Result<String> {
    let (first, others) = commits.split_first().ok_or_else(|| bad("Git gave an unexpected answer.".into()))?;
    let mut merged = first.clone();
    for c in others {
        if is_ancestor(project, c, &merged)? {
            continue;
        }
        if is_ancestor(project, &merged, c)? {
            merged.clone_from(c);
            continue;
        }
        match merge_files(project, &merged, c)? {
            Ok(tree) => merged = commit_tree(project, &tree, &[&merged, c], message)?,
            Err(mut files) => {
                files.truncate(MAX_NAMED);
                return Err(bad(format!("These tasks changed the same lines, their work cannot be put together: {}", files.join(", "))));
            }
        }
    }
    Ok(merged)
}

/// Files that differ between two commits, from the root of the repository.
pub fn changed_files(project: &Path, from: &str, to: &str) -> Result<Vec<String>> {
    let out = read(project, &["diff", "--name-only", "--no-renames", "-z", from, to, "--"])?;
    if !out.status.success() {
        return Err(refusal(&out.stderr));
    }
    Ok(out.text().split('\0').filter(|p| !p.is_empty()).map(str::to_owned).collect())
}

#[cfg(all(test, windows))]
mod tests {
    use std::path::PathBuf;

    use super::super::tests::{commit, git, repo, write};
    use super::super::worktree::{create, create_from, plan, remove, state};
    use super::*;
    use crate::projects::normalize_dir;

    fn setup() -> (tempfile::TempDir, PathBuf) {
        let (tmp, d) = repo();
        write(&d, "a.txt", "1\n2\n3\n4\n5\n6\n7\n8\n9\n");
        write(&d, "gone.txt", "x");
        write(&d, ".gitignore", "target/\n");
        git(&d, &["add", "."]);
        commit(&d, "init");
        (tmp, normalize_dir(&d).unwrap())
    }

    fn read_file(w: &Worktree, name: &str) -> String {
        std::fs::read_to_string(Path::new(&w.path).join(name)).unwrap()
    }

    fn status(dir: &str) -> String {
        read(Path::new(dir), &["status", "--porcelain"]).unwrap().text()
    }

    #[test]
    fn the_work_of_a_copy_goes_to_another_and_the_first_is_untouched() {
        let (_tmp, d) = setup();
        let w = create(&d, &plan(&d, 1).unwrap()).unwrap();
        let head = Repo::open(&d).unwrap().head().unwrap().unwrap();
        assert_eq!(take(&w).unwrap(), head, "nothing changed");

        let copy = Path::new(&w.path);
        write(copy, "a.txt", "staged\n");
        git(copy, &["add", "a.txt"]);
        write(copy, "a.txt", "final\n");
        write(copy, "new/é.txt", "n");
        write(copy, "target/out", "ignored");
        std::fs::remove_file(copy.join("gone.txt")).unwrap();
        let before = (status(&w.top), state(&d, &w).unwrap());
        let s = take(&w).unwrap();
        assert_eq!((status(&w.top), state(&d, &w).unwrap()), before);
        assert_eq!(take(&w).unwrap(), s, "same content, same commit");
        assert_eq!(changed_files(&d, &head, &s).unwrap(), ["a.txt", "gone.txt", "new/é.txt"]);

        let next = create_from(&d, &plan(&d, 2).unwrap(), Some(&s)).unwrap();
        assert_eq!((read_file(&next, "a.txt").as_str(), read_file(&next, "new/é.txt").as_str()), ("final\n", "n"));
        assert!(!Path::new(&next.path).join("gone.txt").exists() && !Path::new(&next.path).join("target").exists());
        assert!(s.starts_with(&next.base));
        // The work is kept with the branch, even once both copies are deleted.
        assert_eq!((state(&d, &next).unwrap().changes, state(&d, &next).unwrap().commits), (0, 1));
        remove(&d, &w, true).unwrap();
        remove(&d, &next, false).unwrap();
        assert!(Repo::open(&d).unwrap().resolve("refs/heads/agent/s2").unwrap().is_some());
        assert_eq!(std::fs::read_to_string(d.join("gone.txt")).unwrap(), "x");
    }

    #[test]
    fn secrets_and_other_repositories_are_left_to_the_user() {
        let (_tmp, d) = setup();
        let w = create(&d, &plan(&d, 1).unwrap()).unwrap();
        let copy = Path::new(&w.path);
        write(copy, "a.txt", "x");
        write(copy, "conf/.env", "KEY=1");
        let e = take(&w).unwrap_err().to_string();
        assert!(e.contains("may hold secrets") && e.ends_with("conf/.env"), "{e}");
        write(copy, ".gitignore", "target/\n.env\n");
        take(&w).unwrap();

        std::fs::create_dir(copy.join("inner")).unwrap();
        git(&copy.join("inner"), &["init", "-q"]);
        write(copy, "inner/a.txt", "1");
        commit_in(&copy.join("inner"));
        assert!(take(&w).unwrap_err().to_string().contains("another Git repository: inner/"));
        can_merge(&d).unwrap();
    }

    fn commit_in(d: &Path) {
        git(d, &["add", "."]);
        commit(d, "x");
    }

    #[test]
    fn works_are_merged_or_their_conflict_is_told() {
        let (_tmp, d) = setup();
        let one = create(&d, &plan(&d, 1).unwrap()).unwrap();
        write(Path::new(&one.path), "a.txt", "ONE\n2\n3\n4\n5\n6\n7\n8\n9\n");
        // Two tasks go on from the first one, which is asked for its work each time.
        let after = |id: i64, text: &str| {
            let w = create_from(&d, &plan(&d, id).unwrap(), Some(&take(&one).unwrap())).unwrap();
            write(Path::new(&w.path), "a.txt", text);
            w
        };
        // The second one changes again the line of the first.
        let two = after(2, "TWO\n2\n3\n4\n5\n6\n7\n8\n9\n");
        let three = after(3, "ONE\n2\n3\n4\n5\n6\n7\n8\nTHREE\n");
        let works: Vec<String> = [&one, &two, &three].map(|w| take(w).unwrap()).to_vec();
        let works = [take(&one).unwrap(), works[1].clone(), works[2].clone()];
        let all = merge(&d, &works, "all").unwrap();
        let four = create_from(&d, &plan(&d, 4).unwrap(), Some(&all)).unwrap();
        assert_eq!(read_file(&four, "a.txt"), "TWO\n2\n3\n4\n5\n6\n7\n8\nTHREE\n");

        let five = after(5, "FIVE\n2\n3\n4\n5\n6\n7\n8\n9\n");
        let e = merge(&d, &[works[1].clone(), take(&five).unwrap()], "all").unwrap_err().to_string();
        assert!(e.ends_with("cannot be put together: a.txt"), "{e}");
        assert_eq!(read(&d, &["status", "--porcelain"]).unwrap().text(), "");
    }
}
