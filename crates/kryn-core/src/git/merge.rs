//! Work of the copies: what each one changed, and its merge into the project, only once the
//! user has seen it and agreed.
//!
//! A merge that would conflict, or touch a file changed or created in the project meanwhile,
//! is not started. The commit is made and the hooks run before any file changes, then the
//! branch moves to it: the project is never left in the middle of a merge.

use std::collections::HashSet;
use std::io::Write;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;
use tempfile::NamedTempFile;

use super::read::{bad, pathspec, read, ChangeKind, ChangedFile, Repo};
use super::run_git_within;
use super::snapshot::{self, is_ancestor, line, merge_files};
use super::worktree::Worktree;
use super::write::{check_identity, check_idle, run, Committed};
use crate::error::Result;
use crate::projects;
use crate::sessions;
use crate::storage::{events, Db};

/// Changed files sent to the interface.
const MAX_FILES: usize = 1000;
/// Paths given to one command, whose line is limited by Windows.
const AT_ONCE: usize = 50;
/// Signing may ask the user for a password.
const SIGNATURE: Duration = Duration::from_secs(300);

/// All that was done in a copy since it was created, committed or not.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Work {
    /// Commit the copy started from, and commit with its content.
    pub from: String,
    pub to: String,
    pub files: Vec<ChangedFile>,
    /// More than `files` when there are too many to show.
    pub total: usize,
    /// The branch of the project has these commits. Never when nothing was done.
    pub merged: bool,
}

/// What a merge into the project would do.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub branch: String,
    /// Last commit of the project, and commit that would be merged into it.
    pub head: String,
    pub work: String,
    /// Files after the merge; `None` if there is a conflict.
    pub result: Option<String>,
    pub files: Vec<ChangedFile>,
    pub total: usize,
    /// Changed at the same place in the project and in the work.
    pub conflicts: Vec<String>,
    /// Files of the project, changed or not known to Git, that the merge would replace.
    pub in_the_way: Vec<String>,
    /// The project already has all of it.
    pub done: bool,
}

/// What the user agreed to.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Agreed {
    pub branch: String,
    pub head: String,
    pub work: String,
}

fn limited(mut files: Vec<ChangedFile>) -> (Vec<ChangedFile>, usize) {
    let total = files.len();
    if total > MAX_FILES {
        // The user is warned about these.
        files.sort_by_key(|f| !f.change.sensitive);
    }
    files.truncate(MAX_FILES);
    (files, total)
}

fn work(project: &Path, copy: &Worktree) -> Result<Work> {
    let repo = Repo::open(project)?;
    let to = snapshot::take(copy)?;
    let from = repo.resolve(&format!("{}^{{commit}}", copy.base))?.ok_or_else(|| bad("Git gave an unexpected answer.".into()))?;
    let (files, total) = limited(repo.counted(&from, &to)?);
    // On no branch, the project may only be looking at these commits.
    let head = if total > 0 && repo.branch()?.is_some() { repo.head()? } else { None };
    let merged = head.map_or(Ok(false), |head| is_ancestor(project, &to, &head))?;
    Ok(Work { from, to, files, total, merged })
}

fn preview(project: &Path, works: &[String]) -> Result<Preview> {
    let repo = Repo::open(project)?;
    check_idle(&repo)?;
    snapshot::can_merge(project)?;
    let Some(branch) = repo.branch()? else {
        return Err(bad("The project is on no branch: switch to the one that must receive the work first.".into()));
    };
    let head = repo.head()?.ok_or_else(|| bad("Git gave an unexpected answer.".into()))?;
    let work = snapshot::merge(project, works, "Work of several copies")?;
    let mut p = Preview {
        done: is_ancestor(project, &work, &head)?,
        branch,
        head,
        work,
        result: None,
        files: vec![],
        total: 0,
        conflicts: vec![],
        in_the_way: vec![],
    };
    if p.done {
        return Ok(p);
    }
    match merge_files(project, &p.head, &p.work)? {
        Err(conflicts) => p.conflicts = conflicts,
        Ok(result) => {
            check_possible(&entries(&repo, &p.head, &result)?)?;
            let files = repo.counted(&p.head, &result)?;
            p.in_the_way = in_the_way(&repo, &files)?;
            (p.files, p.total) = limited(files);
            p.result = Some(result);
        }
    }
    Ok(p)
}

/// Files of the project that a merge would replace without this being seen in the preview.
fn in_the_way(repo: &Repo, files: &[ChangedFile]) -> Result<Vec<String>> {
    let changes = Repo::open(&repo.top)?.all_changes()?;
    let changed: HashSet<&str> = changes.iter().flat_map(|c| c.paths()).collect();
    // What the merge takes away leaves its place. Windows ignores the case of the names.
    let gone: HashSet<String> = files
        .iter()
        .filter_map(|f| if f.change.kind == ChangeKind::Deleted { Some(&f.change.path) } else { f.change.old_path.as_ref() })
        .map(|p| p.to_lowercase())
        .collect();
    let on_disk = |p: &str| std::fs::symlink_metadata(repo.top.join(p)).ok().filter(|_| !gone.contains(&p.to_lowercase()));
    let mut found = vec![];
    for c in files.iter().map(|f| &f.change) {
        if c.paths().any(|p| changed.contains(p)) {
            found.push(c.path.clone());
        } else if matches!(c.kind, ChangeKind::Added | ChangeKind::Renamed) {
            // A folder is left to git, which refuses if something would be lost.
            let file = on_disk(&c.path).filter(|m| !m.is_dir()).map(|_| c.path.as_str());
            // A file where the merge needs a folder.
            let parents = c.path.match_indices('/').map(|(i, _)| &c.path[..i]);
            let above = parents.into_iter().find(|p| on_disk(p).is_some_and(|m| !m.is_dir()));
            found.extend(file.or(above).map(str::to_owned));
        }
    }
    // Git was told not to look at the changes of these files: it would not protect them.
    let paths: Vec<String> = files.iter().flat_map(|f| f.change.paths()).map(pathspec).collect();
    for some in paths.chunks(AT_ONCE) {
        let args: Vec<&str> = ["ls-files", "-v", "-z", "--"].into_iter().chain(some.iter().map(String::as_str)).collect();
        let listed = line(&read(&repo.top, &args)?)?;
        let hidden = listed.split('\0').filter(|l| l.starts_with(|c: char| c.is_ascii_lowercase()));
        found.extend(hidden.filter_map(|l| l.get(2..)).map(str::to_owned));
    }
    found.sort_unstable();
    found.dedup();
    Ok(found)
}

/// What the files of Windows, or this merge, cannot hold.
fn check_possible(entries: &[Entry]) -> Result<()> {
    if let Some(e) = entries.iter().find(|e| e.submodule) {
        return Err(bad(format!("This work changes a submodule, merge it in a terminal: {}", e.path)));
    }
    let mut seen = HashSet::new();
    match entries.iter().filter(|e| e.new.is_some()).find(|e| !seen.insert(e.path.to_lowercase())) {
        Some(e) => Err(bad(format!("Two files have the same name except for the case: {}", e.path))),
        None => Ok(()),
    }
}

/// A file that differs between two commits, with its content (id) in each.
struct Entry {
    path: String,
    old: Option<String>,
    new: Option<String>,
    submodule: bool,
}

fn entries(repo: &Repo, from: &str, to: &str) -> Result<Vec<Entry>> {
    let args = ["diff", "--raw", "--no-abbrev", "--no-renames", "--no-ext-diff", "--no-relative", "-z", from, to, "--"];
    let text = line(&read(&repo.top, &args)?)?;
    let mut parts = text.split('\0');
    let mut found = vec![];
    while let (Some(head), Some(path)) = (parts.next(), parts.next()) {
        let fields: Vec<&str> = head.trim_start_matches(':').split(' ').collect();
        let &[old_mode, new_mode, old, new, ..] = fields.as_slice() else { continue };
        let id = |id: &str| id.bytes().any(|b| b != b'0').then(|| id.to_owned());
        found.push(Entry {
            path: path.to_owned(),
            old: id(old),
            new: id(new),
            submodule: [old_mode, new_mode].contains(&"160000"),
        });
    }
    Ok(found)
}

/// Runs a hook of the user, if there is one, before any file changes.
fn hook(repo: &Repo, name: &str, args: &[&str]) -> Result<()> {
    let all: Vec<&str> = ["hook", "run", "--ignore-missing", name, "--"].iter().chain(args).copied().collect();
    run(repo, &all)
}

/// The commit of the merge, with exactly the files of the preview. It is on no branch yet.
fn prepare(repo: &Repo, p: &Preview, result: &str, message: &str) -> Result<String> {
    let mut text = NamedTempFile::new()?;
    writeln!(text, "{}", message.trim())?;
    text.flush()?;
    let text = text.into_temp_path();
    let path = text.to_string_lossy().into_owned();
    hook(repo, "pre-merge-commit", &[])?;
    // This one may change the message.
    hook(repo, "commit-msg", &[&path])?;
    let tree = format!("{result}^{{tree}}");
    let mut args = vec!["commit-tree", &tree, "-p", &p.head, "-p", &p.work, "-F", &path];
    // `commit-tree` does not read this setting.
    if read(&repo.top, &["config", "--type=bool", "commit.gpgsign"])?.text().trim() == "true" {
        args.push("-S");
    }
    line(&run_git_within(&repo.top, &args, &[], SIGNATURE).map_err(bad)?)
}

/// Brings the branch, its index and its files to a commit that follows its last one.
/// `git merge` with a strategy is not used: when it fails, it puts the whole project back to
/// its last commit, changes of the user included.
fn forward(repo: &Repo, branch: &str, commit: &str) -> Result<()> {
    // The settings of the user may choose a strategy that ignores the work.
    let options = format!("branch.{branch}.mergeOptions=");
    run(
        repo,
        &["-c", &options, "-c", "pull.twohead=ort", "merge", "--quiet", "--ff-only", "--no-squash", "--no-autostash", "--no-verify-signatures", "--no-overwrite-ignore", commit],
    )
}

/// After a failure in the middle (a file in use, a full disk), puts back the files already
/// replaced, and only them: those that hold what the merge wrote, or that it removed.
fn put_back(repo: &Repo, entries: &[Entry]) -> Result<()> {
    let (there, missing): (Vec<&Entry>, Vec<&Entry>) =
        entries.iter().partition(|e| std::fs::symlink_metadata(repo.top.join(&e.path)).is_ok_and(|m| !m.is_dir()));
    let mut replaced: Vec<&Entry> = missing.into_iter().filter(|e| e.old.is_some()).collect();
    for some in there.chunks(AT_ONCE) {
        let args: Vec<&str> = ["hash-object", "--"].into_iter().chain(some.iter().map(|e| e.path.as_str())).collect();
        let ids = line(&read(&repo.top, &args)?)?;
        replaced.extend(some.iter().zip(ids.lines()).filter(|(e, id)| e.new.as_deref() == Some(id)).map(|(e, _)| *e));
    }
    let (known, added): (Vec<&Entry>, Vec<&Entry>) = replaced.into_iter().partition(|e| e.old.is_some());
    let mut left = vec![];
    for e in added {
        let path = repo.top.join(&e.path);
        if std::fs::remove_file(&path).is_err() {
            left.push(e.path.clone());
        }
        // Folders made for it; one that is not empty stays.
        let folders = path.ancestors().skip(1).take_while(|d| *d != repo.top);
        folders.take_while(|d| std::fs::remove_dir(d).is_ok()).count();
    }
    // One at a time: a file still in use does not prevent the others.
    for e in known {
        if run(repo, &["restore", "--source=HEAD", "--worktree", "--", &pathspec(&e.path)]).is_err() {
            left.push(e.path.clone());
        }
    }
    match left.is_empty() {
        true => Ok(()),
        false => Err(bad(format!("The merge failed in the middle, and these files could not be put back as they were: {}", left.join(", ")))),
    }
}

fn merge(project: &Path, works: &[String], agreed: &Agreed, message: &str) -> Result<Committed> {
    if message.trim().is_empty() {
        return Err(bad("The commit message is empty.".into()));
    }
    let changed = || bad("The project or the work changed since it was shown: look at it again.".into());
    let p = preview(project, works)?;
    if (&p.branch, &p.head, &p.work) != (&agreed.branch, &agreed.head, &agreed.work) {
        return Err(changed());
    }
    if p.done {
        return Err(bad("The project already has all of this work.".into()));
    }
    if let Some(f) = p.conflicts.first().or(p.in_the_way.first()) {
        return Err(bad(format!("This file prevents the merge: {f}")));
    }
    let result = p.result.as_deref().ok_or_else(|| bad("Git gave an unexpected answer.".into()))?;
    let repo = Repo::open(project)?;
    check_identity(&repo)?;
    let commit = prepare(&repo, &p, result, message)?;
    // The hooks may have taken minutes, or changed files.
    if preview(project, works)? != p {
        return Err(changed());
    }
    let entries = entries(&repo, &p.head, &commit)?;
    let moved = forward(&repo, &p.branch, &commit);
    if repo.head()?.as_ref() != Some(&commit) {
        put_back(&repo, &entries)?;
        return moved.and_then(|()| Err(bad("Git made no commit.".into())));
    }
    Ok(Committed { head: commit.chars().take(7).collect(), files: p.total })
}

/// The copy goes on from its work that was merged, or given to another one: Git then knows
/// that what is done there later comes after it. Its files do not change.
pub(crate) fn advance(copy: &Worktree, work: &str) -> Result<()> {
    let repo = Repo::open(Path::new(&copy.top))?;
    let head = repo.head()?.unwrap_or_default();
    if head != work && is_ancestor(&repo.top, &head, work)? {
        run(&repo, &["reset", "--quiet", "--mixed", work])?;
    }
    Ok(())
}

/// The copy of a session of this project.
fn copy_of(db: &Db, project: i64, session: i64) -> Result<Worktree> {
    let s = sessions::get(db, session)?;
    sessions::folder(db, project, Some(session))?;
    s.worktree.ok_or_else(|| bad("This session works in the folder of the project: there is nothing to merge.".into()))
}

fn copies(db: &Db, project: i64, chosen: &[i64]) -> Result<Vec<Worktree>> {
    chosen
        .iter()
        .map(|&id| {
            if sessions::get(db, id)?.status == "running" {
                return Err(bad("An agent is still working in one of these copies: wait for the end of its answer, or stop it.".into()));
            }
            copy_of(db, project, id)
        })
        .collect()
}

fn take_all(copies: &[Worktree]) -> Result<Vec<String>> {
    copies.iter().map(snapshot::take).collect()
}

pub fn session_work(db: &Db, project: i64, session: i64) -> Result<Work> {
    work(Path::new(&projects::get(db, project)?.path), &copy_of(db, project, session)?)
}

/// Whether the branch of the project has the commits of a copy where something was done.
pub fn session_brought(db: &Db, project: i64, session: i64) -> Result<bool> {
    Ok(session_work(db, project, session)?.merged)
}

/// What bringing the work of these sessions into the project would do. Changes nothing.
pub fn preview_sessions(db: &Db, project: i64, chosen: &[i64]) -> Result<Preview> {
    let path = projects::get(db, project)?.path;
    preview(Path::new(&path), &take_all(&copies(db, project, chosen)?)?)
}

/// Merges it, if it is still what the user saw.
pub fn merge_sessions(db: &Db, project: i64, chosen: &[i64], agreed: &Agreed, message: &str) -> Result<Committed> {
    let project = projects::get(db, project)?;
    let copies = copies(db, project.id, chosen)?;
    let works = take_all(&copies)?;
    let done = merge(Path::new(&project.path), &works, agreed, message)?;
    for (copy, work) in copies.iter().zip(&works) {
        // The merge is made: nothing is lost if a copy stays behind.
        if let Err(e) = advance(copy, work) {
            eprintln!("copy {} not moved to its merged work: {e}", copy.branch);
        }
    }
    let seen = json!({ "id": project.id, "name": project.name, "head": done.head, "branch": agreed.branch });
    events::append(db, None, "git.merged", &seen)?;
    Ok(done)
}

#[cfg(all(test, windows))]
mod tests {
    use std::path::PathBuf;

    use super::super::tests::{commit, git, repo, write};
    use super::super::worktree::{create, plan, state};
    use super::*;
    use crate::projects::normalize_dir;

    fn setup() -> (tempfile::TempDir, PathBuf) {
        let (tmp, d) = repo();
        write(&d, "a.txt", "1\n2\n3\n4\n5\n6\n7\n8\n9\n");
        write(&d, "old name.txt", "long enough to be recognised\n");
        write(&d, ".gitignore", "target/\n*.log\n");
        git(&d, &["add", "."]);
        commit(&d, "init");
        (tmp, normalize_dir(&d).unwrap())
    }

    fn copy(d: &Path, id: i64) -> Worktree {
        create(d, &plan(d, id).unwrap()).unwrap()
    }

    fn text(d: &Path, args: &[&str]) -> String {
        read(d, args).unwrap().text().trim_end().to_owned()
    }

    fn look(d: &Path, copies: &[&Worktree]) -> Preview {
        preview(d, &works(copies)).unwrap()
    }

    fn works(copies: &[&Worktree]) -> Vec<String> {
        copies.iter().map(|c| snapshot::take(c).unwrap()).collect()
    }

    fn agree(p: &Preview) -> Agreed {
        Agreed { branch: p.branch.clone(), head: p.head.clone(), work: p.work.clone() }
    }

    fn refused(d: &Path, copies: &[&Worktree], why: &str) {
        let before = (text(d, &["rev-parse", "HEAD"]), text(d, &["status", "--porcelain"]));
        let p = look(d, copies);
        let e = merge(d, &works(copies), &agree(&p), "m").unwrap_err().to_string();
        assert!(e.contains(why), "{e}");
        assert_eq!((text(d, &["rev-parse", "HEAD"]), text(d, &["status", "--porcelain"])), before);
        assert_eq!(text(d, &["rev-parse", "-q", "--verify", "MERGE_HEAD"]), "");
    }

    #[test]
    fn works_are_shown_then_merged() {
        let (_tmp, d) = setup();
        let (one, two) = (copy(&d, 1), copy(&d, 2));
        write(Path::new(&one.path), "a.txt", "ONE\n2\n3\n4\n5\n6\n7\n8\n9\n");
        std::fs::rename(Path::new(&one.path).join("old name.txt"), Path::new(&one.path).join("é.txt")).unwrap();
        write(Path::new(&two.path), "a.txt", "1\n2\n3\n4\n5\n6\n7\n8\nTWO\nmore\n");
        std::fs::write(Path::new(&two.path).join("x.bin"), [0, 1, 2]).unwrap();

        let w = work(&d, &one).unwrap();
        let seen: Vec<_> = w.files.iter().map(|f| (f.change.path.as_str(), f.change.kind, f.added, f.removed)).collect();
        assert_eq!(seen, [("a.txt", ChangeKind::Modified, Some(1), Some(1)), ("é.txt", ChangeKind::Renamed, Some(0), Some(0))]);

        // The project goes on meanwhile, and has changes not committed elsewhere.
        write(&d, "notes.txt", "n\n");
        git(&d, &["add", "notes.txt"]);
        commit(&d, "notes");
        write(&d, "notes.txt", "not committed\n");
        git(&d, &["config", "branch.main.mergeOptions", "-s ours --squash"]);
        git(&d, &["config", "pull.twohead", "ours"]);
        git(&d, &["config", "merge.log", "true"]);
        git(&d, &["add", "-N", "notes.txt"]);
        let p = look(&d, &[&one, &two]);
        assert_eq!((p.branch.as_str(), p.total, p.done), ("main", 3, false));
        let bin = p.files.iter().find(|f| f.change.path == "x.bin").unwrap();
        assert_eq!((bin.added, bin.removed), (None, None));
        assert_eq!(text(&d, &["status", "--porcelain"]), "M notes.txt".replace('M', " M"));

        let old = Agreed { head: p.work.clone(), ..agree(&p) };
        assert!(merge(&d, &works(&[&one, &two]), &old, "m").unwrap_err().to_string().contains("look at it again"));
        assert!(merge(&d, &works(&[&one, &two]), &agree(&p), " ").unwrap_err().to_string().contains("empty"));
        let done = merge(&d, &works(&[&one, &two]), &agree(&p), "# Both\n\nbody").unwrap();
        assert!(text(&d, &["rev-parse", "HEAD"]).starts_with(&done.head));
        assert_eq!(text(&d, &["log", "-1", "--format=%B"]), "# Both\n\nbody");
        assert_eq!(text(&d, &["rev-parse", "HEAD^2", "HEAD^{tree}"]), format!("{}\n{}", p.work, p.result.unwrap()));
        assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "ONE\n2\n3\n4\n5\n6\n7\n8\nTWO\nmore\n");
        assert_eq!(std::fs::read_to_string(d.join("notes.txt")).unwrap(), "not committed\n");
        // Nothing but the user in their history.
        assert_eq!(text(&d, &["log", "--format=%an <%ae>"]).lines().collect::<HashSet<_>>(), HashSet::from(["t <t@t>"]));

        assert!(look(&d, &[&two]).done);
        assert!(work(&d, &two).unwrap().merged);
        assert!(merge(&d, &works(&[&two]), &agree(&look(&d, &[&two])), "m").unwrap_err().to_string().contains("already has"));
    }

    #[test]
    fn a_work_merged_by_hand_is_recognised() {
        let (_tmp, d) = setup();
        let (one, two, none) = (copy(&d, 1), copy(&d, 2), copy(&d, 3));
        write(Path::new(&one.path), "a.txt", "ONE\n2\n3\n4\n5\n6\n7\n8\n9\n");
        write(Path::new(&two.path), "a.txt", "TWO\n2\n3\n4\n5\n6\n7\n8\n9\n");
        let all = || [&one, &two, &none].map(|c| work(&d, c).unwrap().merged);
        assert_eq!(all(), [false; 3]);
        // The content alone does not tell where it comes from.
        git(&d, &["merge", "--squash", &look(&d, &[&one]).work]);
        commit(&d, "squashed");
        assert_eq!(all(), [false; 3]);
        git(&d, &["-c", "user.name=t", "-c", "user.email=t@t", "merge", "-q", "-s", "ours", "-m", "m", &look(&d, &[&two]).work]);
        assert_eq!(all(), [false, true, false]);
        git(&d, &["switch", "-q", "--detach"]);
        assert_eq!(all(), [false; 3]);
    }

    #[test]
    fn a_copy_goes_on_after_its_merge() {
        let (_tmp, d) = setup();
        let w = copy(&d, 1);
        for text in ["first\n", "second\n"] {
            write(Path::new(&w.path), "a.txt", text);
            let works = works(&[&w]);
            let p = look(&d, &[&w]);
            merge(&d, &works, &agree(&p), "m").unwrap();
            advance(&w, &works[0]).unwrap();
            assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), text);
            assert_eq!(std::fs::read_to_string(Path::new(&w.path).join("a.txt")).unwrap(), text);
            assert_eq!(state(&d, &w).unwrap(), Default::default());
        }
        // Moved by the user: left alone.
        git(Path::new(&w.path), &["switch", "-q", "--detach", "HEAD~1"]);
        let before = text(Path::new(&w.path), &["rev-parse", "HEAD"]);
        advance(&w, &text(&d, &["rev-list", "--max-parents=0", "HEAD"])).unwrap();
        assert_eq!(text(Path::new(&w.path), &["rev-parse", "HEAD"]), before);
    }

    #[test]
    fn what_would_lose_something_is_refused() {
        let (_tmp, d) = setup();
        let w = copy(&d, 1);
        write(Path::new(&w.path), "a.txt", "copy\n");
        write(Path::new(&w.path), "new.txt", "copy\n");

        // Changed in the project, or there without Git knowing it.
        write(&d, "a.txt", "mine\n");
        write(&d, "new.txt", "mine\n");
        assert_eq!(look(&d, &[&w]).in_the_way, ["a.txt", "new.txt"]);
        refused(&d, &[&w], "prevents the merge: a.txt");
        git(&d, &["checkout", "-q", "a.txt"]);
        std::fs::remove_file(d.join("new.txt")).unwrap();
        // Git would replace an ignored file without a word.
        git(Path::new(&w.path), &["config", "core.safecrlf", "false"]);
        write(Path::new(&w.path), "keep.log", "copy\n");
        git(Path::new(&w.path), &["add", "-f", "keep.log"]);
        write(&d, "keep.log", "precious\n");
        assert_eq!(look(&d, &[&w]).in_the_way, ["keep.log"]);
        refused(&d, &[&w], "keep.log");
        std::fs::remove_file(d.join("keep.log")).unwrap();

        // A hook refuses: no merge is left in progress, other changes stay.
        write(&d, "old name.txt", "mine\n");
        write(&d, ".git/hooks/pre-merge-commit", "#!/bin/sh\necho 'not today'\nexit 1\n");
        refused(&d, &[&w], "not today");
        assert_eq!(std::fs::read_to_string(d.join("old name.txt")).unwrap(), "mine\n");
        std::fs::remove_file(d.join(".git/hooks/pre-merge-commit")).unwrap();
        git(&d, &["checkout", "-q", "HEAD", "old name.txt"]);
        // Git does not look at the changes of this file.
        git(&d, &["update-index", "--assume-unchanged", "a.txt"]);
        write(&d, "a.txt", "hidden\n");
        assert_eq!(look(&d, &[&w]).in_the_way, ["a.txt"]);
        git(&d, &["update-index", "--no-assume-unchanged", "a.txt"]);
        git(&d, &["checkout", "-q", "a.txt"]);
        // An ignored file where the work has a folder.
        write(Path::new(&w.path), "deep/data/x.txt", "copy\n");
        write(&d, "deep/data", "precious\n");
        write(&d, ".git/info/exclude", "deep/data\n");
        git(Path::new(&w.path), &["add", "-f", "deep"]);
        assert_eq!(look(&d, &[&w]).in_the_way, ["deep/data"]);
        refused(&d, &[&w], "deep/data");
        assert_eq!(std::fs::read_to_string(d.join("deep/data")).unwrap(), "precious\n");
        std::fs::remove_dir_all(d.join("deep")).unwrap();
        write(&d, ".git/info/exclude", "");

        // The same lines changed on both sides.
        write(&d, "a.txt", "mine\n");
        git(&d, &["add", "a.txt"]);
        commit(&d, "mine");
        let p = look(&d, &[&w]);
        assert_eq!((p.conflicts.as_slice(), p.result), (["a.txt".to_owned()].as_slice(), None));
        refused(&d, &[&w], "prevents the merge: a.txt");

        git(&d, &["switch", "-q", "--detach"]);
        assert!(preview(&d, &works(&[&w])).unwrap_err().to_string().contains("on no branch"));
        git(&d, &["switch", "-q", "main"]);
        let _ = run(&Repo::open(&d).unwrap(), &["merge", "--no-edit", &works(&[&w])[0]]);
        assert!(preview(&d, &works(&[&w])).unwrap_err().to_string().contains("in progress"));
    }

    #[test]
    fn a_merge_that_fails_in_the_middle_changes_nothing() {
        use std::os::windows::fs::OpenOptionsExt;
        let (_tmp, d) = setup();
        write(&d, "z.txt", "z\n");
        write(&d, "both.txt", "b\n");
        write(&d, "hidden.txt", "h\n");
        git(&d, &["add", "."]);
        commit(&d, "more");
        let w = copy(&d, 1);
        let c = Path::new(&w.path);
        write(c, "a.txt", "copy\n");
        write(c, "new/deep/n.txt", "copy\n");
        write(c, "z.txt", "copy\n");
        std::fs::remove_file(c.join("old name.txt")).unwrap();

        // Changes that have nothing to do with the merge.
        write(&d, "both.txt", "mine\n");
        git(&d, &["update-index", "--assume-unchanged", "hidden.txt"]);
        write(&d, "hidden.txt", "mine\n");
        // Read but not deletable, as by a program that uses it.
        let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(d.join("z.txt")).unwrap();
        refused(&d, &[&w], "Git answered");
        let now = |f: &str| std::fs::read_to_string(d.join(f)).unwrap();
        assert_eq!((now("a.txt").lines().count(), now("z.txt").as_str()), (9, "z\n"));
        assert_eq!((now("both.txt"), now("hidden.txt")), ("mine\n".into(), "mine\n".into()));
        assert!(d.join("old name.txt").exists() && !d.join("new").exists());

        drop(held);
        merge(&d, &works(&[&w]), &agree(&look(&d, &[&w])), "m").unwrap();
        assert_eq!((now("a.txt"), now("z.txt")), ("copy\n".into(), "copy\n".into()));
        assert_eq!((now("both.txt"), now("hidden.txt")), ("mine\n".into(), "mine\n".into()));
        assert!(!d.join("old name.txt").exists());
    }

    #[test]
    fn hooks_names_and_special_files() {
        let (_tmp, d) = setup();
        let (one, two) = (copy(&d, 1), copy(&d, 2));
        write(Path::new(&one.path), "Utils.ts", "1\n");
        write(Path::new(&two.path), "utils.ts", "2\n");
        let e = preview(&d, &works(&[&one, &two])).unwrap_err().to_string();
        assert!(e.contains("except for the case"), "{e}");

        // A tracked folder becomes a file, and a name only changes its case.
        write(&d, "dir/x.txt", "x\n");
        git(&d, &["add", "."]);
        commit(&d, "dir");
        let w = copy(&d, 3);
        let c = Path::new(&w.path);
        std::fs::remove_dir_all(c.join("dir")).unwrap();
        write(c, "dir", "a file now\n");
        git(c, &["mv", "a.txt", "A.txt"]);
        // The message goes through the hook of the user, before any file changes.
        write(&d, ".git/hooks/commit-msg", "#!/bin/sh\ntest -d dir || exit 1\necho 'signed' >> \"$1\"\n");
        let p = look(&d, &[&w]);
        assert!(p.in_the_way.is_empty(), "{:?}", p.in_the_way);
        merge(&d, &works(&[&w]), &agree(&p), "m\n").unwrap();
        assert_eq!(text(&d, &["log", "-1", "--format=%B"]), "m\nsigned");
        assert_eq!(std::fs::read_to_string(d.join("dir")).unwrap(), "a file now\n");
        assert_eq!(text(&d, &["status", "--porcelain"]), "");

        // Its commit would only exist in the copy.
        let w = copy(&d, 4);
        let head = text(&d, &["rev-parse", "HEAD"]);
        git(Path::new(&w.path), &["update-index", "--add", "--cacheinfo", &format!("160000,{head},sub")]);
        git(Path::new(&w.path), &["commit", "-q", "--no-verify", "-m", "sub"]);
        let work = text(Path::new(&w.path), &["rev-parse", "HEAD"]);
        assert!(preview(&d, &[work]).unwrap_err().to_string().contains("submodule"));
    }
}
