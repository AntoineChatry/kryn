//! Changes to the repository, only made once the user has agreed. Git runs here as in a
//! terminal: hooks, filters and signature of the user included.

use std::ffi::OsStr;
use std::io::Write;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;
use tempfile::NamedTempFile;
use tokio_util::sync::CancellationToken;

use super::read::{bad, parse_hunk, pathspec, read, read_ok, refusal, split_hunks, Change, ChangeKind, DiffQuery, Repo};
use crate::error::Result;
use crate::process::{self, End};
use crate::projects;
use crate::sessions::{self, folder};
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
    run_env::<&str, &str>(repo, args, &[])
}

/// `run`, with these variables added.
fn run_env<K: AsRef<OsStr>, V: AsRef<OsStr>>(repo: &Repo, args: &[&str], env: &[(K, V)]) -> Result<()> {
    let args: Vec<String> = ["-c", "core.longpaths=true"].iter().chain(args).map(|&a| a.to_owned()).collect();
    let o = process::run_with(Path::new("git"), &args, &repo.top, env, TIMEOUT, &CancellationToken::new(), &|_| {})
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

/// As for a commit: a `pre-push` hook may run the tests. A sign-in window of the credential
/// manager waits as long.
const REMOTE_TIMEOUT: Duration = TIMEOUT;

/// Exchanges with a server: its credentials are those of git (credential manager, ssh-agent),
/// as in a terminal. Nothing can be typed in: git does not wait for a password in a console.
fn run_remote(repo: &Repo, args: &[&str]) -> Result<()> {
    let args: Vec<String> = ["-c", "core.longpaths=true"].iter().chain(args).map(|&a| a.to_owned()).collect();
    let env = [("GIT_TERMINAL_PROMPT", "0")];
    let o = process::run_with(Path::new("git"), &args, &repo.top, &env, REMOTE_TIMEOUT, &CancellationToken::new(), &|_| {})
        .map_err(|e| bad(format!("could not run git: {e}")))?;
    match o.end {
        End::Exited(0) => Ok(()),
        End::Exited(_) => Err(refusal(&o.output)),
        End::TimedOut | End::Stopped => Err(bad(format!(
            "Git did not finish within {} minutes: the server may not answer, a sign-in may be waiting in another window, or a hook may be too long.",
            REMOTE_TIMEOUT.as_secs() / 60
        ))),
    }
}

/// Text of a git command that reads, if it succeeds.
fn value(repo: &Repo, args: &[&str]) -> Result<Option<String>> {
    let out = read(&repo.top, args)?;
    let text = out.text().trim().to_owned();
    Ok((out.status.success() && !text.is_empty()).then_some(text))
}

/// The current branch. Its full name: a tag of the same name would make the short one
/// ambiguous.
pub(super) fn current_branch(repo: &Repo) -> Result<String> {
    value(repo, &["symbolic-ref", "--quiet", "HEAD"])?
        .and_then(|r| r.strip_prefix("refs/heads/").map(str::to_owned))
        .ok_or_else(|| bad("You are on no branch (a commit is checked out): switch to a branch first.".into()))
}

/// What git itself resolves for the branch: `@{upstream}` (where it brings from) or `@{push}`
/// (where it sends to, after `push.default`, `remote.pushDefault` and `branch.<name>.pushRemote`).
/// `Err` with the message of git when the branch follows a branch but git refuses to say.
pub(super) fn resolved(repo: &Repo, branch: &str, which: &str) -> Result<Option<String>> {
    let config = format!("push.default={}", push_mode(repo)?);
    // A branch name (never starts with "-"): with a tag of the same name, `@{…}` still means
    // the branch.
    let end = format!("{branch}@{{{which}}}");
    let out = read(&repo.top, &["-c", &config, "rev-parse", "--abbrev-ref", &end])?;
    if out.status.success() {
        return Ok(Some(out.text().trim().to_owned()));
    }
    // No branch followed: the usual case of a branch never sent.
    if value(repo, &["config", "--get", &format!("branch.{branch}.merge")])?.is_none() {
        return Ok(None);
    }
    Err(refusal(&out.stderr))
}

/// `push.default` of the user, except "matching", which would send every branch, and
/// "nothing": only this branch is sent, where `simple` would send it.
fn push_mode(repo: &Repo) -> Result<String> {
    Ok(match value(repo, &["config", "--get", "push.default"])?.as_deref() {
        Some(m @ ("simple" | "upstream" | "current" | "tracking")) => m.to_owned(),
        _ => "simple".to_owned(),
    })
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Exchanged {
    pub branch: String,
    /// "origin/main".
    pub upstream: String,
    /// Commits sent or brought.
    pub commits: u32,
    pub merge: Merge,
}

/// What bringing commits did, when the branch also had its own.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Merge {
    /// The branch moved forward, or nothing was brought.
    None,
    /// Both sides have new commits: nothing was done, the user is asked to merge.
    Proposed,
    /// A merge commit was made.
    Done,
    /// The merge waits for its conflicts to be resolved.
    Conflicts,
}

/// Commits in `to` that `from` does not have.
pub(super) fn count(repo: &Repo, from: &str, to: &str) -> Result<u32> {
    Ok(value(repo, &["rev-list", "--count", &format!("{from}..{to}"), "--"])?.and_then(|n| n.parse().ok()).unwrap_or(0))
}

/// Reads what the server has, without changing the files.
pub fn fetch(repo: &Repo) -> Result<()> {
    let branch = current_branch(repo)?;
    if resolved(repo, &branch, "upstream")?.is_some() {
        // The remote of the branch, as git chooses it.
        run_remote(repo, &["fetch", "--quiet"])
    } else {
        run_remote(repo, &["fetch", "--quiet", "--all"])
    }
}

/// Sends the commits of the current branch where git would send them with `git push`. The
/// first time, to `origin` (or the only remote) under the same name. Never forced: the server
/// refuses if it has commits that are not here.
pub fn push(repo: &Repo) -> Result<Exchanged> {
    let branch = current_branch(repo)?;
    let local = format!("refs/heads/{branch}");
    let config = format!("push.default={}", push_mode(repo)?);
    let sent = match resolved(repo, &branch, "push") {
        Ok(Some(destination)) => {
            let commits = count(repo, &destination, &local)?;
            run_remote(repo, &["-c", &config, "push", "--quiet"]).map(|()| Exchanged { branch: branch.clone(), upstream: destination, commits, merge: Merge::None })
        }
        // Git cannot name the destination before it exists (another remote for sending, not
        // read yet): `git push` chooses, and refuses what it must.
        Err(_) => {
            let mut remote = None;
            for key in [format!("branch.{branch}.pushRemote"), "remote.pushDefault".to_owned(), format!("branch.{branch}.remote")] {
                remote = value(repo, &["config", "--get", &key])?;
                if remote.is_some() {
                    break;
                }
            }
            let remote = remote.unwrap_or_else(|| "origin".to_owned());
            let commits = value(repo, &["rev-list", "--count", &local, "--not", &format!("--remotes={remote}"), "--"])?
                .and_then(|n| n.parse().ok())
                .unwrap_or(0);
            run_remote(repo, &["-c", &config, "push", "--quiet"])
                .map(|()| Exchanged { branch: branch.clone(), upstream: format!("{remote}/{branch}"), commits, merge: Merge::None })
        }
        Ok(None) => {
            let remotes = value(repo, &["remote"])?.unwrap_or_default();
            let remotes: Vec<&str> = remotes.lines().collect();
            let chosen = value(repo, &["config", "--get", "remote.pushDefault"])?;
            let remote = match remotes.as_slice() {
                _ if chosen.as_deref().is_some_and(|c| remotes.contains(&c)) => chosen.as_deref().unwrap_or_default(),
                [] => return Err(bad("This repository has no remote server: add one in a terminal (git remote add).".into())),
                [one] => *one,
                _ if remotes.contains(&"origin") => "origin",
                _ => return Err(bad("This repository has several remote servers, none called origin: send this branch once in a terminal (git push -u).".into())),
            };
            // Those the server does not have on any of its branches, as last read.
            let commits = value(repo, &["rev-list", "--count", &local, "--not", &format!("--remotes={remote}"), "--"])?
                .and_then(|n| n.parse().ok())
                .unwrap_or(0);
            let refspec = format!("{local}:{local}");
            run_remote(repo, &["push", "--quiet", "--set-upstream", "--", remote, &refspec])
                .map(|()| Exchanged { branch: branch.clone(), upstream: format!("{remote}/{branch}"), commits, merge: Merge::None })
        }
    };
    sent.map_err(|e| {
        let why = e.to_string();
        // Words of git that are not translated.
        if why.contains("[rejected]") && (why.contains("non-fast-forward") || why.contains("fetch first")) {
            bad("The server has commits that are not here: bring them first. If this branch also has new commits, merge them in a terminal.".into())
        } else {
            e
        }
    })
}

/// Brings the commits of the branch it follows. If this branch has its own since, they are
/// merged only with `merge` (the user agreed); otherwise both are left as they are.
pub fn pull(repo: &Repo, merge: bool) -> Result<Exchanged> {
    check_idle(repo)?;
    let branch = current_branch(repo)?;
    if resolved(repo, &branch, "upstream")?.is_none() {
        return Err(bad(format!("The branch {} is not on a server yet: send it first.", branch)));
    }
    run_remote(repo, &["fetch", "--quiet"])?;
    // Read again: the branch followed may have just appeared.
    let upstream = resolved(repo, &branch, "upstream")?
        .ok_or_else(|| bad(format!("The branch {} is not on a server yet: send it first.", branch)))?;
    let local = format!("refs/heads/{branch}");
    let theirs = format!("{branch}@{{upstream}}");
    let (behind, ahead) = (count(repo, &local, &theirs)?, count(repo, &theirs, &local)?);
    if behind == 0 {
        return Ok(Exchanged { branch, upstream, commits: 0, merge: Merge::None });
    }
    if ahead == 0 {
        // Git refuses if changes not committed would be lost.
        run(repo, &["merge", "--ff-only", "--quiet", &theirs])?;
        return Ok(Exchanged { branch, upstream, commits: behind, merge: Merge::None });
    }
    // Cancelling a merge does not always give back changes not committed.
    if !read_ok(&repo.top, &["status", "--porcelain", "-z", "--untracked-files=no"])?.is_empty() {
        return Err(bad(format!(
            "{branch} and {upstream} both have new commits: commit your changes first, then bring them again to merge them."
        )));
    }
    if !merge {
        return Ok(Exchanged { branch, upstream, commits: behind, merge: Merge::Proposed });
    }
    check_identity(repo)?;
    // With the message git proposes. Never a rebase. Git refuses if changes not committed
    // would be lost.
    let done = run(repo, &["merge", "--no-edit", "--quiet", &theirs]);
    if super::conflicts::merging(repo)?.is_some() {
        return Ok(Exchanged { branch, upstream, commits: behind, merge: Merge::Conflicts });
    }
    done?;
    Ok(Exchanged { branch, upstream, commits: behind, merge: Merge::Done })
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

/// Some blocks of changes of a modified file, by their id (see `read::Hunk`).
#[derive(Debug, Clone, Deserialize)]
pub struct Partial {
    pub path: String,
    pub hunks: Vec<String>,
}

/// The files chosen whole, checked.
fn whole<'a>(changes: &'a [Change], paths: &[String]) -> Result<Vec<&'a Change>> {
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
    Ok(files)
}

/// Commits the whole content of these files as they are on the disk, and nothing else:
/// what is staged for other files stays staged.
pub fn commit(repo: &Repo, paths: &[String], message: &str) -> Result<Committed> {
    commit_parts(repo, paths, &[], message)
}

/// `commit`, with only some blocks of changes of the files of `partial`.
pub fn commit_parts(repo: &Repo, paths: &[String], partial: &[Partial], message: &str) -> Result<Committed> {
    if message.trim().is_empty() {
        return Err(bad("The commit message is empty.".into()));
    }
    if paths.is_empty() && partial.is_empty() {
        return Err(bad("No file to commit.".into()));
    }
    // Only a whole commit could conclude them.
    check_idle(repo)?;
    let changes = repo.all_changes()?;
    let files = whole(&changes, paths)?;
    if !partial.is_empty() {
        return commit_blocks(repo, &changes, &files, partial, message);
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

/// What `commit_parts` would commit, as a patch, for the small model to describe it. The
/// content of a file that may hold secrets is left out: only its name is given.
pub fn commit_patch(repo: &Repo, paths: &[String], partial: &[Partial]) -> Result<String> {
    let changes = repo.all_changes()?;
    let mut out = String::new();
    for c in whole(&changes, paths)? {
        if c.sensitive {
            out.push_str(&format!("(changes of {} left out: it may hold secrets)\n", c.path));
            continue;
        }
        let query = DiffQuery {
            path: c.path.clone(),
            old_path: c.old_path.clone(),
            untracked: c.kind == ChangeKind::Untracked,
            commit: None,
            from: None,
        };
        out.push_str(&repo.patch(&query)?);
    }
    for p in partial {
        match changes.iter().find(|c| c.path == p.path) {
            Some(c) if c.sensitive => out.push_str(&format!("(changes of {} left out: it may hold secrets)\n", c.path)),
            _ => out.push_str(&chosen_blocks(repo, &changes, p)?),
        }
    }
    Ok(out)
}

/// The patch of the chosen blocks of a file, against the last commit. The blocks left out
/// move the lines of the following ones.
fn chosen_blocks(repo: &Repo, changes: &[Change], p: &Partial) -> Result<String> {
    let path = &p.path;
    let Some(c) = changes.iter().find(|c| c.path == *path) else {
        return Err(bad(format!("This file has no change to commit any more: {path}")));
    };
    if c.kind != ChangeKind::Modified || c.old_path.is_some() {
        return Err(bad(format!("Only blocks of a modified file can be chosen, commit this one whole: {path}")));
    }
    if p.hunks.is_empty() {
        return Err(bad(format!("No block is chosen in this file: {path}")));
    }
    // A version staged in a terminal, other than the last commit and the disk, would be lost.
    let spec = pathspec(path);
    let differs = |cached: bool| -> Result<bool> {
        let mut args = vec!["diff", "--quiet", "--no-ext-diff"];
        if cached {
            args.push("--cached");
        }
        args.extend(["--", &spec]);
        Ok(read(&repo.top, &args)?.status.code() == Some(1))
    };
    if differs(true)? && differs(false)? {
        return Err(bad(format!(
            "This file has a version staged in a terminal that is neither the last commit nor the disk: commit it whole, or unstage it first: {path}"
        )));
    }
    let query = DiffQuery { path: path.clone(), old_path: None, untracked: false, commit: None, from: None };
    let text = repo.patch(&query)?;
    let (header, hunks) = split_hunks(&text);
    // Read with replacement characters: the patch would not be the file.
    if text.contains('\u{fffd}') || header.contains("\nBinary files ") || header.contains("\nold mode ") || hunks.is_empty() {
        return Err(bad(format!("Commit this file whole: its blocks cannot be taken one by one: {path}")));
    }
    // A block the user did not see is never taken.
    if let Some(id) = p.hunks.iter().find(|id| !hunks.iter().any(|(h, _)| h == *id)) {
        return Err(bad(format!("This file has changed since it was shown, look at it again: {path} ({id})")));
    }
    let mut out = header;
    let mut shift: i64 = 0;
    for (id, block) in &hunks {
        let (first, rest) = block.split_once('\n').unwrap_or((block, ""));
        let [a, n, b, m] = parse_hunk(first).ok_or_else(|| bad(format!("Git gave an unexpected patch: {first}")))?;
        if !p.hunks.contains(id) {
            shift += m as i64 - n as i64;
            continue;
        }
        // "@@ -a,n +b,m @@ function": the end of the line is kept.
        let tail = first.get(3..).and_then(|s| s.find(" @@").map(|i| &s[i + 3..])).unwrap_or_default();
        out.push_str(&format!("@@ -{a},{n} +{},{m} @@{tail}\n{rest}", b as i64 - shift));
    }
    Ok(out)
}

/// Commit from an index of its own: the last commit, the whole files, then the blocks. The
/// index of the user then follows the commit for these files only.
fn commit_blocks(repo: &Repo, changes: &[Change], files: &[&Change], partial: &[Partial], message: &str) -> Result<Committed> {
    let mut patch = String::new();
    for (i, p) in partial.iter().enumerate() {
        if files.iter().any(|c| c.path == p.path) || partial[..i].iter().any(|o| o.path == p.path) {
            return Err(bad(format!("This file is chosen twice: {}", p.path)));
        }
        patch.push_str(&chosen_blocks(repo, changes, p)?);
    }
    check_exact(repo, changes, files)?;
    check_identity(repo)?;
    let before = repo.head()?;
    let dir = tempfile::tempdir()?;
    let index = dir.path().join("index");
    let env = [("GIT_INDEX_FILE", index.as_os_str())];
    let patch_path = dir.path().join("blocks.patch");
    std::fs::write(&patch_path, &patch)?;
    let text_path = dir.path().join("message.txt");
    std::fs::write(&text_path, message.trim())?;
    let list = path_list(files.iter().flat_map(|c| c.paths()))?;
    let from = format!("--pathspec-from-file={}", list.path().display());
    let all = path_list(files.iter().flat_map(|c| c.paths()).chain(partial.iter().map(|p| p.path.as_str())))?;
    let from_all = format!("--pathspec-from-file={}", all.path().display());

    run_env(repo, &["read-tree", "HEAD"], &env)?;
    if !files.is_empty() {
        run_env(repo, &["add", "-A", &from, "--pathspec-file-nul"], &env)?;
    }
    run_env(repo, &["apply", "--cached", "--whitespace=nowarn", &patch_path.to_string_lossy()], &env)?;
    // The message is kept as it was shown, "#" lines included.
    let done = run_env(repo, &["commit", "--quiet", "--cleanup=whitespace", "-F", &text_path.to_string_lossy()], &env);
    match repo.head()? {
        Some(h) if before.as_ref() != Some(&h) => {
            // As `commit --only`: these files of the index are those of the commit.
            let head: String = h.chars().take(7).collect();
            if let Err(e) = run(repo, &["reset", "--quiet", &from_all, "--pathspec-file-nul"]) {
                // Otherwise a commit made later in a terminal would undo this one.
                return Err(bad(format!(
                    "The commit {head} is made, but the index of Git did not follow ({e}): run git reset -- with these files in a terminal before committing there."
                )));
            }
            Ok(Committed { head, files: files.len() + partial.len() })
        }
        _ => done.and_then(|()| Err(bad("Git made no commit.".into()))),
    }
}

pub(super) fn check_idle(repo: &Repo) -> Result<()> {
    for state in ["MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD"] {
        if repo.resolve(state)?.is_some() {
            return Err(bad("A merge, a cherry-pick or a revert is in progress: finish it first (a merge in the Git screen, the others in a terminal).".into()));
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
/// Refused while an agent works in the folder of the project: what is sent would not be what
/// was shown.
pub(super) fn no_agent_working(db: &Db, project_id: i64) -> Result<()> {
    if sessions::list(db, project_id)?.iter().any(|s| s.worktree.is_none() && s.status == "running") {
        return Err(bad("An agent is working in the folder of the project: wait for the end of its answer, or stop it.".into()));
    }
    Ok(())
}

pub fn push_project(db: &Db, project_id: i64) -> Result<Exchanged> {
    let project = projects::get(db, project_id)?;
    no_agent_working(db, project_id)?;
    let done = push(&Repo::open(Path::new(&project.path))?)?;
    events::append(db, None, "git.pushed", &json!({ "id": project.id, "name": project.name, "upstream": done.upstream, "commits": done.commits }))?;
    Ok(done)
}

/// `merge`: the user agreed to merge if both sides have new commits.
pub fn pull_project(db: &Db, project_id: i64, merge: bool) -> Result<Exchanged> {
    let project = projects::get(db, project_id)?;
    no_agent_working(db, project_id)?;
    let done = pull(&Repo::open(Path::new(&project.path))?, merge)?;
    if done.commits > 0 {
        events::append(db, None, "git.pulled", &json!({ "id": project.id, "name": project.name, "upstream": done.upstream, "commits": done.commits }))?;
    }
    Ok(done)
}

pub fn fetch_project(db: &Db, project_id: i64) -> Result<()> {
    fetch(&Repo::open(Path::new(&projects::get(db, project_id)?.path))?)
}

/// `partial`: files of which only some blocks are committed.
pub fn commit_project(db: &Db, project_id: i64, session: Option<i64>, paths: &[String], partial: &[Partial], message: &str) -> Result<Committed> {
    let project = projects::get(db, project_id)?;
    let done = commit_parts(&Repo::open(&folder(db, project_id, session)?)?, paths, partial, message)?;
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

    /// What the small model reads: the chosen blocks, new files, never the content of a secret.
    #[test]
    fn patch_of_a_commit() {
        let (_t, d) = repo();
        let r = Repo::open(&d).unwrap();
        let lines: Vec<String> = (1..=30).map(|i| format!("line {i}")).collect();
        write(&d, "a.txt", &(lines.join("\n") + "\n"));
        git(&d, &["add", "."]);
        super::super::tests::commit(&d, "one");
        let mut changed = lines.clone();
        changed[1] = "first change".into();
        changed[27] = "second change".into();
        write(&d, "a.txt", &(changed.join("\n") + "\n"));
        write(&d, "new.txt", "brand new\n");
        write(&d, ".env", "TOKEN=hidden\n");
        let q = DiffQuery { path: "a.txt".into(), old_path: None, untracked: false, commit: None, from: None };
        let second = r.diff(&q).unwrap().hunks[1].id.clone();

        let p = commit_patch(&r, &paths(&["new.txt", ".env"]), &[Partial { path: "a.txt".into(), hunks: vec![second] }]).unwrap();
        assert!(p.contains("+brand new") && p.contains("+second change"), "{p}");
        assert!(!p.contains("first change") && !p.contains("hidden"), "{p}");
        assert!(p.contains("changes of .env left out"), "{p}");
    }

    /// Some blocks only: the others stay on the disk, the index follows the commit.
    #[test]
    fn commits_the_chosen_blocks() {
        let (_t, d) = repo();
        let r = Repo::open(&d).unwrap();
        let lines: Vec<String> = (1..=30).map(|i| format!("line {i}")).collect();
        write(&d, "a.txt", &(lines.join("\n") + "\n"));
        write(&d, "b.txt", "b\n");
        git(&d, &["add", "."]);
        super::super::tests::commit(&d, "one");

        let mut changed = lines.clone();
        changed.splice(1..1, ["new 1".to_owned(), "new 2".to_owned()]);
        let last = changed.len() - 3;
        changed[last] = "changed".into();
        write(&d, "a.txt", &(changed.join("\n") + "\n"));
        write(&d, "b.txt", "b2\n");
        write(&d, "c.txt", "c\n");
        git(&d, &["add", "c.txt"]);
        let q = |p: &str| DiffQuery { path: p.into(), old_path: None, untracked: false, commit: None, from: None };
        let diff = r.diff(&q("a.txt")).unwrap();
        assert_eq!(diff.hunks.len(), 2);
        let h = &diff.hunks[1];
        assert!(diff.diff.lines[h.start..h.end].iter().any(|l| l.text == "changed"));

        let second = vec![Partial { path: "a.txt".into(), hunks: vec![h.id.clone()] }];
        // A version staged in a terminal, other than the commit and the disk, is not lost.
        write(&d, "a.txt", "staged\n");
        git(&d, &["add", "a.txt"]);
        write(&d, "a.txt", &(changed.join("\n") + "\n"));
        assert!(commit_parts(&r, &[], &second, "x").unwrap_err().to_string().contains("staged in a terminal"));
        git(&d, &["reset", "-q", "--", "a.txt"]);
        // The prefixes of the user are ignored.
        git(&d, &["config", "diff.noprefix", "true"]);
        // Stale or doubled choices are refused.
        let stale = vec![Partial { path: "a.txt".into(), hunks: vec!["0".into()] }];
        assert!(commit_parts(&r, &[], &stale, "x").unwrap_err().to_string().contains("changed since it was shown"));
        assert!(commit_parts(&r, &paths(&["a.txt"]), &second, "x").unwrap_err().to_string().contains("chosen twice"));
        let only_b = vec![Partial { path: "b.txt".into(), hunks: vec!["0".into()] }];
        assert!(commit_parts(&r, &[], &only_b, "x").unwrap_err().to_string().contains("changed since it was shown"));

        let c = commit_parts(&r, &paths(&["b.txt"]), &second, "blocks").unwrap();
        assert_eq!(c.files, 2);
        let mut expected = lines.clone();
        expected[27] = "changed".into();
        assert_eq!(out(&d, &["show", "HEAD:a.txt"]), expected.join("\n"));
        assert_eq!(out(&d, &["show", "HEAD:b.txt"]), "b2");
        // The rest is still there, and what was staged for another file stays staged.
        assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), changed.join("\n") + "\n");
        assert_eq!(out(&d, &["diff", "--cached", "--name-only"]), "c.txt");
        let left = r.diff(&q("a.txt")).unwrap();
        assert_eq!(left.hunks.len(), 1);
        assert!(left.diff.lines.iter().any(|l| l.text == "new 1"));
    }

    /// With a local server: sent, brought forward, never merged nor forced.
    #[test]
    fn push_and_pull_with_a_server() {
        let (_t, d) = repo();
        let r = Repo::open(&d).unwrap();
        write(&d, "a.txt", "1\n");
        git(&d, &["add", "a.txt"]);
        super::super::tests::commit(&d, "one");
        assert!(push(&r).unwrap_err().to_string().contains("no remote server"));

        let server = tempfile::tempdir().unwrap();
        git(server.path(), &["init", "--bare", "-q", "-b", "main"]);
        git(&d, &["remote", "add", "origin", &server.path().to_string_lossy()]);
        assert!(pull(&r, false).unwrap_err().to_string().contains("not on a server yet"));
        let sent = push(&r).unwrap();
        assert_eq!(sent, Exchanged { branch: "main".into(), upstream: "origin/main".into(), commits: 1, merge: Merge::None });
        assert_eq!(push(&r).unwrap().commits, 0);
        assert_eq!(out(&d, &["rev-parse", "--abbrev-ref", "main@{upstream}"]), "origin/main");

        // Someone else sends a commit.
        let other = tempfile::tempdir().unwrap();
        git(other.path(), &["clone", "-q", &server.path().to_string_lossy(), "c"]);
        let c = other.path().join("c");
        write(&c, "b.txt", "2\n");
        git(&c, &["add", "b.txt"]);
        super::super::tests::commit(&c, "two");
        git(&c, &["push", "-q"]);
        fetch(&r).unwrap();
        assert!(matches!(super::super::status(&d), super::super::GitStatus::Repo(s) if s.behind == Some(1)));
        assert_eq!(pull(&r, false).unwrap().commits, 1);
        assert_eq!(std::fs::read_to_string(d.join("b.txt")).unwrap(), "2\n");
        assert_eq!(pull(&r, false).unwrap().commits, 0);

        // Both sides have new commits: nothing is merged, nothing is forced.
        write(&c, "b.txt", "3\n");
        git(&c, &["add", "b.txt"]);
        super::super::tests::commit(&c, "three");
        git(&c, &["push", "-q"]);
        write(&d, "a.txt", "local\n");
        git(&d, &["add", "a.txt"]);
        super::super::tests::commit(&d, "local");
        assert_eq!(pull(&r, false).unwrap().merge, Merge::Proposed);
        assert_eq!(std::fs::read_to_string(d.join("b.txt")).unwrap(), "2\n");
        let e = push(&r).unwrap_err().to_string();
        assert!(e.contains("The server has commits that are not here"), "{e}");
        assert_eq!(out(&c, &["log", "-1", "--format=%s"]), "three");

        // Once the user agreed: merged, with the message git proposes.
        let merged = pull(&r, true).unwrap();
        assert_eq!((merged.commits, merged.merge), (1, Merge::Done));
        assert_eq!(std::fs::read_to_string(d.join("b.txt")).unwrap(), "3\n");
        assert!(out(&d, &["log", "-1", "--format=%s"]).starts_with("Merge"));
        assert!(r.resolve("HEAD^2").unwrap().is_some());
        push(&r).unwrap();

        // Changes not committed: a cancelled merge might not give them back.
        git(&c, &["pull", "-q"]);
        write(&c, "c.txt", "server\n");
        git(&c, &["add", "c.txt"]);
        git(&c, &["commit", "-qm", "server"]);
        git(&c, &["push", "-q"]);
        git(&d, &["commit", "-q", "--allow-empty", "-m", "own"]);
        write(&d, "b.txt", "dirty\n");
        assert!(pull(&r, true).unwrap_err().to_string().contains("commit your changes first"));
        git(&d, &["checkout", "-q", "--", "b.txt"]);
        pull(&r, true).unwrap();
        push(&r).unwrap();

        // Same lines on both sides: the merge waits for its conflicts.
        git(&c, &["pull", "-q"]);
        write(&c, "a.txt", "theirs\n");
        git(&c, &["commit", "-qam", "theirs"]);
        git(&c, &["push", "-q"]);
        write(&d, "a.txt", "mine\n");
        git(&d, &["commit", "-qam", "mine"]);
        assert_eq!(pull(&r, true).unwrap().merge, Merge::Conflicts);
        assert!(super::super::conflicts::merging(&r).unwrap().is_some());
        assert!(pull(&r, true).unwrap_err().to_string().contains("in progress"));
        super::super::conflicts::abort(&r).unwrap();

        git(&d, &["checkout", "-q", "--detach"]);
        assert!(push(&r).unwrap_err().to_string().contains("on no branch"));
    }

    /// Where the commits go is what git itself would choose.
    #[test]
    fn push_goes_where_git_would() {
        let (_t, d) = repo();
        let r = Repo::open(&d).unwrap();
        write(&d, "a.txt", "1\n");
        git(&d, &["add", "a.txt"]);
        super::super::tests::commit(&d, "one");
        let server = tempfile::tempdir().unwrap();
        let fork = tempfile::tempdir().unwrap();
        for s in [server.path(), fork.path()] {
            git(s, &["init", "--bare", "-q", "-b", "main"]);
        }
        git(&d, &["remote", "add", "origin", &server.path().to_string_lossy()]);
        git(&d, &["remote", "add", "fork", &fork.path().to_string_lossy()]);
        push(&r).unwrap();
        let tip = |s: &Path, b: &str| out(s, &["--git-dir=.", "rev-parse", "--verify", "--quiet", b]);

        // A branch that follows main under another name is not sent into main.
        git(&d, &["checkout", "-q", "-b", "feature", "--track", "origin/main"]);
        write(&d, "b.txt", "2\n");
        git(&d, &["add", "b.txt"]);
        super::super::tests::commit(&d, "feature");
        let e = push(&r).unwrap_err().to_string();
        assert!(e.contains("Git answered"), "{e}");
        assert_eq!(tip(server.path(), "main"), out(&d, &["rev-parse", "main"]));
        assert!(pull(&r, false).unwrap().commits == 0);

        // A branch that is sent to another remote than the one it brings from.
        git(&d, &["checkout", "-q", "main"]);
        git(&d, &["config", "branch.main.pushRemote", "fork"]);
        let sent = push(&r).unwrap();
        assert_eq!((sent.upstream.as_str(), sent.commits), ("fork/main", 1));
        assert_eq!(tip(fork.path(), "main"), out(&d, &["rev-parse", "main"]));

        // A tag of the same name as the branch.
        git(&d, &["config", "--unset", "branch.main.pushRemote"]);
        git(&d, &["tag", "main"]);
        assert_eq!(push(&r).unwrap().upstream, "origin/main");
        assert_eq!(pull(&r, false).unwrap().upstream, "origin/main");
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
