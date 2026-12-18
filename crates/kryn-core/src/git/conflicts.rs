//! A merge in conflict: one side or the other for each file, or the file corrected by the
//! user, then the end of the merge or its cancellation. A rebase, a cherry-pick or a revert
//! in conflict stays in a terminal.

use std::path::Path;

use serde::Deserialize;
use serde_json::json;

use super::read::{bad, pathspec, read_ok, Repo};
use super::write::{check_identity, no_agent_working, run, Committed};
use crate::error::Result;
use crate::projects;
use crate::sessions::{self, folder};
use crate::storage::{events, Db};

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Side {
    /// The branch being merged into.
    Ours,
    /// The branch brought in.
    Theirs,
}

/// First line of the message git prepared, during a merge.
pub fn merging(repo: &Repo) -> Result<Option<String>> {
    if repo.resolve("MERGE_HEAD")?.is_none() {
        return Ok(None);
    }
    let path = read_ok(&repo.top, &["rev-parse", "--git-path", "MERGE_MSG"])?;
    let text = std::fs::read_to_string(repo.top.join(path.trim())).unwrap_or_default();
    Ok(Some(text.lines().next().unwrap_or_default().trim().to_owned()))
}

fn check_merging(repo: &Repo) -> Result<()> {
    if merging(repo)?.is_none() {
        return Err(bad("No merge is in progress.".into()));
    }
    Ok(())
}

/// Files in conflict, with the versions git has of each: 1 the common one, 2 ours, 3 theirs.
/// A submodule is refused: taking a side would not move it.
fn unmerged(repo: &Repo, path: Option<&str>) -> Result<Vec<(String, u8)>> {
    Ok(unmerged_modes(repo, path)?.into_iter().map(|(p, _, s)| (p, s)).collect())
}

fn unmerged_modes(repo: &Repo, path: Option<&str>) -> Result<Vec<(String, String, u8)>> {
    let spec = path.map(pathspec);
    let mut args = vec!["ls-files", "-u", "-z"];
    if let Some(s) = &spec {
        args.extend(["--", s]);
    }
    let text = read_ok(&repo.top, &args)?;
    Ok(text
        .split('\0')
        .filter_map(|entry| {
            let (info, name) = entry.split_once('\t')?;
            let mode = info.split(' ').next()?.to_owned();
            let stage = info.rsplit(' ').next()?.parse().ok()?;
            Some((name.to_owned(), mode, stage))
        })
        .collect())
}

/// The versions of this file in conflict.
fn stages(repo: &Repo, path: &str) -> Result<Vec<u8>> {
    let entries: Vec<_> = unmerged_modes(repo, Some(path))?.into_iter().filter(|(p, _, _)| p == path).collect();
    if entries.is_empty() {
        return Err(bad(format!("This file is not in conflict any more: {path}")));
    }
    if entries.iter().any(|(_, mode, _)| mode == "160000") {
        return Err(bad(format!("This conflict is on a submodule: resolve it in a terminal: {path}")));
    }
    Ok(entries.into_iter().map(|(_, _, s)| s).collect())
}

/// The lines git adds around the two versions.
fn has_markers(bytes: &[u8]) -> bool {
    bytes.split(|&b| b == b'\n').any(|l| l.starts_with(b"<<<<<<<") || l.starts_with(b">>>>>>>"))
}

/// The whole file as one side has it. If this side deleted it, it is deleted.
pub fn take(repo: &Repo, path: &str, side: Side) -> Result<()> {
    check_merging(repo)?;
    let (stage, flag) = match side {
        Side::Ours => (2, "--ours"),
        Side::Theirs => (3, "--theirs"),
    };
    let spec = pathspec(path);
    if stages(repo, path)?.contains(&stage) {
        run(repo, &["checkout", flag, "--", &spec])?;
        run(repo, &["add", "--", &spec])
    } else {
        run(repo, &["rm", "--quiet", "--", &spec])
    }
}

/// The file as the user corrected it on the disk, or its deletion if it is no longer there.
pub fn resolved(repo: &Repo, path: &str) -> Result<()> {
    check_merging(repo)?;
    stages(repo, path)?;
    let spec = pathspec(path);
    let file = repo.top.join(path);
    // A link is taken as it is, even if what it designates does not exist.
    if std::fs::symlink_metadata(&file).is_ok_and(|m| m.file_type().is_symlink()) {
        return run(repo, &["add", "--", &spec]);
    }
    match std::fs::read(&file) {
        Ok(bytes) if has_markers(&bytes) => {
            Err(bad(format!("This file still has conflict markers (<<<<<<< or >>>>>>>): correct it first: {path}")))
        }
        Ok(_) => run(repo, &["add", "--", &spec]),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => run(repo, &["rm", "--quiet", "--", &spec]),
        Err(e) => Err(e.into()),
    }
}

/// The merge commit, with the message git prepared. The hooks run.
pub fn finish(repo: &Repo) -> Result<Committed> {
    check_merging(repo)?;
    // Also those out of the project folder: the commit takes the whole repository.
    if let Some((path, _)) = unmerged(repo, None)?.into_iter().next() {
        return Err(bad(format!("A file is still in conflict: {path}")));
    }
    check_identity(repo)?;
    let before = repo.head()?;
    let done = run(repo, &["commit", "--quiet", "--no-edit"]);
    match repo.head()? {
        Some(h) if before.as_ref() != Some(&h) => Ok(Committed { head: h.chars().take(7).collect(), files: 0 }),
        _ => done.and_then(|()| Err(bad("Git made no commit.".into()))),
    }
}

/// Back to the state before the merge (`git merge --abort`).
pub fn abort(repo: &Repo) -> Result<()> {
    check_merging(repo)?;
    run(repo, &["merge", "--abort"])
}

/// The folder of the session, while no agent works in it.
fn idle_folder(db: &Db, project: i64, session: Option<i64>) -> Result<std::path::PathBuf> {
    match session {
        None => no_agent_working(db, project)?,
        Some(s) if sessions::get(db, s)?.status == "running" => {
            return Err(bad("The agent of this session is working: wait for the end of its answer, or stop it.".into()));
        }
        Some(_) => {}
    }
    folder(db, project, session)
}

fn open(db: &Db, project: i64, session: Option<i64>) -> Result<Repo> {
    Repo::open(Path::new(&idle_folder(db, project, session)?))
}

pub fn take_in(db: &Db, project: i64, session: Option<i64>, path: &str, side: Side) -> Result<()> {
    take(&open(db, project, session)?, path, side)
}

pub fn resolved_in(db: &Db, project: i64, session: Option<i64>, path: &str) -> Result<()> {
    resolved(&open(db, project, session)?, path)
}

pub fn finish_in(db: &Db, project: i64, session: Option<i64>) -> Result<Committed> {
    let p = projects::get(db, project)?;
    let done = finish(&open(db, project, session)?)?;
    events::append(db, None, "git.committed", &json!({ "id": p.id, "name": p.name, "head": done.head }))?;
    Ok(done)
}

pub fn abort_in(db: &Db, project: i64, session: Option<i64>) -> Result<()> {
    abort(&open(db, project, session)?)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{commit, git, repo, write};
    use super::*;
    use crate::git::read::ChangeKind;

    /// `main` and `side` change the same lines of a.txt and b.txt; `side` deletes d.txt,
    /// which `main` changes.
    fn conflict() -> (tempfile::TempDir, std::path::PathBuf) {
        let (t, d) = repo();
        for f in ["a.txt", "b.txt", "d.txt"] {
            write(&d, f, "base\n");
        }
        git(&d, &["add", "."]);
        commit(&d, "base");
        git(&d, &["switch", "-q", "-c", "side"]);
        write(&d, "a.txt", "theirs\n");
        write(&d, "b.txt", "theirs\n");
        git(&d, &["rm", "-q", "d.txt"]);
        git(&d, &["add", "."]);
        commit(&d, "side");
        git(&d, &["switch", "-q", "main"]);
        write(&d, "a.txt", "ours\n");
        write(&d, "b.txt", "ours\n");
        write(&d, "d.txt", "ours\n");
        git(&d, &["add", "."]);
        commit(&d, "main");
        let out = super::super::run_git_env(&d, &["merge", "side"], &[]).unwrap();
        assert!(!out.status.success());
        (t, d)
    }

    #[test]
    fn each_file_then_the_merge() {
        let (_t, d) = conflict();
        let r = Repo::open(&d).unwrap();
        let changes = r.changes().unwrap();
        assert_eq!(changes.merging.as_deref(), Some("Merge branch 'side'"));
        assert_eq!(changes.files.iter().filter(|c| c.kind == ChangeKind::Conflicted).count(), 3);
        assert!(finish(&r).unwrap_err().to_string().contains("still in conflict"));

        // Corrected by the user.
        assert!(resolved(&r, "a.txt").unwrap_err().to_string().contains("conflict markers"));
        write(&d, "a.txt", "both\n");
        resolved(&r, "a.txt").unwrap();
        assert!(resolved(&r, "a.txt").unwrap_err().to_string().contains("not in conflict any more"));
        // One side, or the other.
        take(&r, "b.txt", Side::Theirs).unwrap();
        assert_eq!(std::fs::read_to_string(d.join("b.txt")).unwrap(), "theirs\n");
        take(&r, "d.txt", Side::Theirs).unwrap();
        assert!(!d.join("d.txt").exists());

        let done = finish(&r).unwrap();
        assert_eq!(done.head.len(), 7);
        assert!(r.changes().unwrap().merging.is_none());
        let show = |rev: &str| super::super::run_git_env(&d, &["show", rev], &[]).unwrap().text();
        assert_eq!(show("HEAD:a.txt"), "both\n");
        assert_eq!(show("HEAD:b.txt"), "theirs\n");
        assert!(r.resolve("HEAD^2").unwrap().is_some());
        assert!(finish(&r).unwrap_err().to_string().contains("No merge is in progress"));
    }

    #[test]
    fn ours_and_cancel() {
        let (_t, d) = conflict();
        let r = Repo::open(&d).unwrap();
        take(&r, "a.txt", Side::Ours).unwrap();
        assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "ours\n");
        // Kept by ours.
        take(&r, "d.txt", Side::Ours).unwrap();
        assert_eq!(std::fs::read_to_string(d.join("d.txt")).unwrap(), "ours\n");
        abort(&r).unwrap();
        assert!(r.changes().unwrap().merging.is_none());
        assert!(r.changes().unwrap().files.is_empty());
        assert_eq!(std::fs::read_to_string(d.join("b.txt")).unwrap(), "ours\n");
    }
}
