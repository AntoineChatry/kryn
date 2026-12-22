//! What the Git screen shows. Nothing here changes the repository, nor runs the programs
//! that its configuration names (external diff, text conversion, signature check).

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{run_git_env, Output};
use crate::diff::{DiffLine, FileDiff, LineKind};
use crate::error::{CoreError, Result};
use crate::sensitive::is_sensitive;

/// Changed files sent to the interface.
const MAX_FILES: usize = 1000;

pub struct Repo {
    /// Root of the repository: the project folder, or one of its parents.
    pub top: PathBuf,
    /// Project folder relative to the root, empty or ending with `/`.
    pub prefix: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    Renamed,
    Untracked,
    Conflicted,
}

/// A file that differs from the last commit. Paths are relative to the repository root.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub path: String,
    /// Name before a rename.
    pub old_path: Option<String>,
    pub kind: ChangeKind,
    /// Probably holds secrets, see `sensitive.rs`.
    pub sensitive: bool,
}

impl Change {
    pub(super) fn new(path: &str, old_path: Option<&str>, kind: ChangeKind) -> Self {
        let sensitive = [Some(path), old_path].into_iter().flatten().any(|p| is_sensitive(Path::new(p)));
        Self { path: path.to_owned(), old_path: old_path.map(str::to_owned), kind, sensitive }
    }

    /// Both names of a renamed file.
    pub fn paths(&self) -> impl Iterator<Item = &str> {
        [Some(self.path.as_str()), self.old_path.as_deref()].into_iter().flatten()
    }

    /// Git lists a repository inside this one as a folder.
    pub fn is_repository(&self) -> bool {
        self.path.ends_with('/')
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Changes {
    pub files: Vec<Change>,
    /// More than `files` when there are too many to show.
    pub total: usize,
    /// During a merge: the first line of its message.
    pub merging: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Commit {
    pub hash: String,
    pub short: String,
    pub author: String,
    pub date: String,
    /// Branches and tags, as written by git: "HEAD -> main", "tag: v1".
    pub refs: Vec<String>,
    pub subject: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitDetail {
    pub message: String,
    pub files: Vec<Change>,
    pub total: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Branch {
    pub name: String,
    pub current: bool,
    pub upstream: Option<String>,
    pub date: String,
    pub subject: String,
}

/// Which change of a file to show.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffQuery {
    pub path: String,
    pub old_path: Option<String>,
    /// The file is not known to git.
    pub untracked: bool,
    /// Changes made by this commit, instead of those since the last one.
    pub commit: Option<String>,
    /// Compares `commit` with this one instead of its parent.
    #[serde(default)]
    pub from: Option<String>,
}

/// A file that differs between two commits.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangedFile {
    #[serde(flatten)]
    pub change: Change,
    /// Lines; `None` if it is not text.
    pub added: Option<usize>,
    pub removed: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitDiff {
    pub diff: FileDiff,
    pub deleted: bool,
    /// Git considers that it is not text: no line to show.
    pub binary: bool,
    /// "100644 → 100755", when the mode of the file changes.
    pub mode: Option<String>,
    /// Blocks of changes, which a commit may take one by one.
    pub hunks: Vec<Hunk>,
}

/// A block of changes as git gives it: lines `start..end` of `FileDiff::lines`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hunk {
    /// Changes with the text of the block: a block chosen and then changed is not taken.
    pub id: String,
    pub start: usize,
    pub end: usize,
}

/// FNV-1a: the same in every version of Kryn.
fn fingerprint(text: &str) -> String {
    let hash = text.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100000001b3));
    format!("{hash:016x}")
}

/// Header of the patch of one file, and its blocks with their id. A second file (a rename
/// with many changes) is left out.
pub(super) fn split_hunks(patch: &str) -> (String, Vec<(String, String)>) {
    let (mut header, mut hunks) = (String::new(), Vec::<(String, String)>::new());
    for line in patch.split_inclusive('\n') {
        // Lines of a block start with " ", "+", "-" or "\\": never "@@" nor "diff".
        if line.starts_with("diff --git ") && !hunks.is_empty() {
            break;
        }
        if line.starts_with("@@ ") {
            hunks.push((String::new(), String::new()));
        }
        match hunks.last_mut() {
            Some((_, text)) => text.push_str(line),
            None => header.push_str(line),
        }
    }
    for (id, text) in &mut hunks {
        *id = fingerprint(text);
    }
    (header, hunks)
}

pub(super) fn bad(message: String) -> CoreError {
    CoreError::InvalidInput(message)
}

/// Text of a git message, for the user.
pub(super) fn refusal(stderr: &str) -> CoreError {
    bad(format!("Git answered: {}", stderr.trim()))
}

pub(super) fn read(dir: &Path, args: &[&str]) -> Result<Output> {
    let out = run_git_env(dir, args, &[]).map_err(bad)?;
    if out.too_long {
        return Err(bad("This is too large to be shown here.".into()));
    }
    Ok(out)
}

pub(super) fn read_ok(dir: &Path, args: &[&str]) -> Result<String> {
    let out = read(dir, args)?;
    if out.status.success() { Ok(out.text()) } else { Err(refusal(&out.stderr)) }
}

/// Exactly this path from the root of the repository: no pattern.
pub(super) fn pathspec(path: &str) -> String {
    format!(":(top,literal){path}")
}

impl Repo {
    pub fn open(dir: &Path) -> Result<Self> {
        let out = read(dir, &["rev-parse", "--show-toplevel", "--show-prefix"])?;
        if !out.status.success() {
            if out.stderr.contains("not a git repository") {
                return Err(CoreError::NotFound("This project is not in a Git repository.".into()));
            }
            return Err(refusal(&out.stderr));
        }
        let text = out.text();
        let mut lines = text.lines();
        let top = PathBuf::from(lines.next().unwrap_or_default());
        // The configuration of a repository can designate the files of another folder.
        if !std::fs::canonicalize(dir)?.starts_with(std::fs::canonicalize(&top)?) {
            return Err(bad(format!("The files of this repository are in another folder: {}", top.display())));
        }
        Ok(Self {
            top,
            prefix: lines.next().unwrap_or_default().to_owned(),
        })
    }

    /// Limits a command to the project folder. Not given at the root: the history would
    /// lose the merges and the empty commits.
    fn scope(&self) -> Option<String> {
        (!self.prefix.is_empty()).then(|| pathspec(&self.prefix))
    }

    /// Every file of the project folder that differs from the last commit.
    pub(crate) fn all_changes(&self) -> Result<Vec<Change>> {
        let scope = self.scope();
        // Each new file is named, not only its folder: the user sees all that they commit.
        let mut args = vec!["status", "--porcelain=v2", "-z", "--untracked-files=all", "--renames"];
        if let Some(s) = &scope {
            args.extend(["--", s]);
        }
        Ok(parse_status(&read_ok(&self.top, &args)?))
    }

    pub fn changes(&self) -> Result<Changes> {
        Ok(Changes { merging: super::conflicts::merging(self)?, ..limited(self.all_changes()?) })
    }

    /// Most recent first.
    pub fn log(&self, skip: u32, count: u32) -> Result<Vec<Commit>> {
        if self.head()?.is_none() {
            return Ok(vec![]);
        }
        let (skip, count) = (format!("--skip={skip}"), format!("--max-count={count}"));
        let scope = self.scope();
        let format = "--format=%H%x00%h%x00%an%x00%aI%x00%D%x00%s";
        let mut args = vec!["log", "-z", "--no-color", "--no-show-signature", "--decorate=short", &skip, &count, format];
        if let Some(s) = &scope {
            args.extend(["--", s]);
        }
        let out = read_ok(&self.top, &args)?;
        let fields: Vec<&str> = out.split('\0').collect();
        let commit = |c: &[&str; 6]| Commit {
            hash: c[0].to_owned(),
            short: c[1].to_owned(),
            author: c[2].to_owned(),
            date: c[3].to_owned(),
            refs: c[4].split(", ").filter(|r| !r.is_empty()).map(str::to_owned).collect(),
            subject: c[5].to_owned(),
        };
        Ok(fields.as_chunks::<6>().0.iter().map(commit).collect())
    }

    pub fn commit_detail(&self, hash: &str) -> Result<CommitDetail> {
        let hash = check_hash(hash)?;
        let message = read_ok(&self.top, &["show", "-s", "--no-color", "--no-show-signature", "--format=%B", hash])?;
        let Changes { files, total, .. } = limited(self.between(&self.parent(hash)?, hash)?);
        Ok(CommitDetail { message: message.trim_end().to_owned(), files, total })
    }

    /// Files that differ between two commits, in the whole repository.
    pub(crate) fn between(&self, from: &str, to: &str) -> Result<Vec<Change>> {
        Ok(parse_name_status(&self.compare("--name-status", from, to)?))
    }

    /// Same, with the number of lines.
    pub(super) fn counted(&self, from: &str, to: &str) -> Result<Vec<ChangedFile>> {
        let counts = parse_numstat(&self.compare("--numstat", from, to)?);
        let with = |change: Change| {
            let (added, removed) = counts.get(&change.path).copied().unwrap_or_default();
            ChangedFile { change, added, removed }
        };
        Ok(self.between(from, to)?.into_iter().map(with).collect())
    }

    fn compare(&self, what: &str, from: &str, to: &str) -> Result<String> {
        let (from, to) = (check_hash(from)?, check_hash(to)?);
        read_ok(&self.top, &["diff", "--no-ext-diff", "--no-textconv", "--no-relative", what, "-z", "-M", from, to, "--"])
    }

    /// Most recently used first.
    pub fn branches(&self) -> Result<Vec<Branch>> {
        let format = "--format=%(HEAD)%00%(refname:lstrip=2)%00%(upstream:short)%00%(committerdate:iso-strict)%00%(subject)";
        let out = read_ok(&self.top, &["for-each-ref", "--sort=-committerdate", format, "refs/heads"])?;
        Ok(out
            .lines()
            .filter_map(|l| <[&str; 5]>::try_from(l.split('\0').collect::<Vec<_>>()).ok())
            .map(|[head, name, upstream, date, subject]| Branch {
                name: name.to_owned(),
                current: head == "*",
                upstream: (!upstream.is_empty()).then(|| upstream.to_owned()),
                date: date.to_owned(),
                subject: subject.to_owned(),
            })
            .collect())
    }

    /// The patch as git writes it.
    pub(super) fn patch(&self, q: &DiffQuery) -> Result<String> {
        for p in [Some(&q.path), q.old_path.as_ref()].into_iter().flatten() {
            let inside = Path::new(p).components().all(|c| matches!(c, Component::Normal(_)));
            if p.is_empty() || !inside || p.contains('\0') {
                return Err(bad(format!("This path is not in the repository: {p}")));
            }
        }
        // The prefixes are fixed: `diff.noprefix` would make the blocks impossible to apply.
        let mut args = vec![
            "diff", "--no-ext-diff", "--no-textconv", "--no-color", "--no-relative", "--submodule=short", "-M", "-U3",
            "--src-prefix=a/", "--dst-prefix=b/",
        ];
        // The name of a file also designates all that a folder of the same name holds, when
        // one replaced the other.
        let specs: Vec<String> = [Some(q.path.as_str()), q.old_path.as_deref()]
            .into_iter()
            .flatten()
            .flat_map(|p| [pathspec(p), format!(":(top,exclude,literal){p}/")])
            .collect();
        let base;
        if q.untracked {
            args.extend(["--no-index", "--", "/dev/null", &q.path]);
        } else {
            match &q.commit {
                Some(c) => {
                    let c = check_hash(c)?;
                    base = match &q.from {
                        Some(f) => check_hash(f)?.to_owned(),
                        None => self.parent(c)?,
                    };
                    args.extend([base.as_str(), c, "--"]);
                }
                None => {
                    base = match self.head()? {
                        Some(h) => h,
                        None => self.empty_tree()?,
                    };
                    args.extend([base.as_str(), "--"]);
                }
            }
            args.extend(specs.iter().map(String::as_str));
        }
        let out = read(&self.top, &args)?;
        // `--no-index` answers 1 when the files differ.
        if !out.status.success() && !(q.untracked && out.status.code() == Some(1)) {
            return Err(refusal(&out.stderr));
        }
        Ok(out.text())
    }

    pub fn diff(&self, q: &DiffQuery) -> Result<GitDiff> {
        Ok(parse_patch(&q.path, &self.patch(q)?))
    }

    /// `None` on no branch.
    pub fn branch(&self) -> Result<Option<String>> {
        let name = read_ok(&self.top, &["branch", "--show-current"])?;
        Ok(Some(name.trim().to_owned()).filter(|n| !n.is_empty()))
    }

    pub(crate) fn has_commit(&self) -> Result<bool> {
        Ok(self.head()?.is_some())
    }

    /// `None` before the first commit.
    pub(super) fn head(&self) -> Result<Option<String>> {
        self.resolve("HEAD")
    }

    pub(crate) fn resolve(&self, rev: &str) -> Result<Option<String>> {
        let out = read(&self.top, &["rev-parse", "--verify", "--quiet", rev])?;
        Ok(out.status.success().then(|| out.text().trim().to_owned()))
    }

    /// First parent of a commit: a merge shows what it brings to its branch.
    fn parent(&self, hash: &str) -> Result<String> {
        match self.resolve(&format!("{hash}^1"))? {
            Some(p) => Ok(p),
            None => self.empty_tree(),
        }
    }

    /// Its id depends on the hash function of the repository.
    fn empty_tree(&self) -> Result<String> {
        Ok(read_ok(&self.top, &["hash-object", "-t", "tree", "--stdin"])?.trim().to_owned())
    }
}

/// A revision could otherwise be taken for an option.
fn check_hash(hash: &str) -> Result<&str> {
    if (4..=64).contains(&hash.len()) && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(hash)
    } else {
        Err(bad(format!("Invalid commit: {hash}")))
    }
}

fn limited(mut files: Vec<Change>) -> Changes {
    let total = files.len();
    files.truncate(MAX_FILES);
    Changes { files, total, merging: None }
}

/// Parses `git status --porcelain=v2 -z`.
fn parse_status(out: &str) -> Vec<Change> {
    use ChangeKind::*;
    let mut files: Vec<Change> = Vec::new();
    let mut known: HashMap<String, usize> = HashMap::new();
    let mut it = out.split('\0');
    while let Some(entry) = it.next() {
        let Some((sort, rest)) = entry.split_once(' ') else { continue };
        // What follows `n` fields.
        let path = |n: usize| rest.splitn(n + 1, ' ').nth(n).unwrap_or_default();
        let state = rest.get(..2).unwrap_or("..");
        let change = match sort {
            "1" if state.contains('D') => Change::new(path(7), None, Deleted),
            "1" if state.contains('A') => Change::new(path(7), None, Added),
            "1" => Change::new(path(7), None, Modified),
            "2" => {
                let old = it.next();
                if state.contains('C') {
                    Change::new(path(8), None, Added)
                } else if state.ends_with('D') {
                    Change::new(old.unwrap_or_default(), None, Deleted)
                } else {
                    Change::new(path(8), old, Renamed)
                }
            }
            "u" => Change::new(path(9), None, Conflicted),
            "?" => {
                // Removed from the index but still on the disk: listed twice by git.
                if let Some(&i) = known.get(rest) {
                    files[i].kind = Modified;
                    continue;
                }
                Change::new(rest, None, Untracked)
            }
            _ => continue,
        };
        known.insert(change.path.clone(), files.len());
        files.push(change);
    }
    files
}

/// Parses `git diff --name-status -z`.
fn parse_name_status(out: &str) -> Vec<Change> {
    let mut files = Vec::new();
    let mut it = out.split('\0');
    while let Some(status) = it.next().filter(|s| !s.is_empty()) {
        let Some(path) = it.next() else { break };
        files.push(match status.as_bytes()[0] {
            b'R' => Change::new(it.next().unwrap_or_default(), Some(path), ChangeKind::Renamed),
            b'A' => Change::new(path, None, ChangeKind::Added),
            b'D' => Change::new(path, None, ChangeKind::Deleted),
            _ => Change::new(path, None, ChangeKind::Modified),
        });
    }
    files
}

/// Parses `git diff --numstat -z`: lines added and removed, by path.
fn parse_numstat(out: &str) -> HashMap<String, (Option<usize>, Option<usize>)> {
    let mut counts = HashMap::new();
    let mut it = out.split('\0');
    while let Some(entry) = it.next().filter(|e| !e.is_empty()) {
        let mut fields = entry.splitn(3, '\t');
        let mut number = || fields.next().and_then(|n| n.parse().ok());
        let lines = (number(), number());
        let path = match fields.next() {
            // Renamed: both names follow.
            None | Some("") => it.nth(1),
            p => p,
        };
        counts.insert(path.unwrap_or_default().to_owned(), lines);
    }
    counts
}

/// "@@ -12,3 +14,4 @@ …": first line and number of lines, before and after.
pub(super) fn parse_hunk(line: &str) -> Option<[usize; 4]> {
    let mut ranges = line.strip_prefix("@@ ")?.split(' ');
    let range = |r: &str| -> Option<(usize, usize)> {
        match r.split_once(',') {
            Some((a, n)) => Some((a.parse().ok()?, n.parse().ok()?)),
            None => Some((r.parse().ok()?, 1)),
        }
    };
    let (a, n) = range(ranges.next()?.strip_prefix('-')?)?;
    let (b, m) = range(ranges.next()?.strip_prefix('+')?)?;
    Some([a, n, b, m])
}

/// Parses the patch of one file. A rename with many changes is made of two parts, the new
/// file and the deleted one, shown one after the other.
pub(super) fn parse_patch(path: &str, patch: &str) -> GitDiff {
    let mut lines: Vec<DiffLine> = Vec::new();
    let (mut created, mut deleted, mut binary) = (false, false, false);
    let (mut old_mode, mut mode) = ("", None);
    // Lines left in the current hunk: their number is known, so that no line of the file
    // can be taken for a header.
    let (mut old_left, mut new_left) = (0, 0);
    let (mut old, mut new, mut next) = (0, 0, 1);
    // Lines of each block, in order.
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for line in patch.split_terminator('\n') {
        // "\ No newline at end of file", about the line before.
        if line.starts_with('\\') {
            if let Some(l) = lines.last_mut() {
                l.ending = "none";
            }
            continue;
        }
        if old_left == 0 && new_left == 0 {
            if line.starts_with("diff --git ") {
                next = 1;
            } else if let Some([a, n, b, m]) = parse_hunk(line) {
                (old_left, new_left) = (n, m);
                // A range without lines gives the line before it.
                old = if n == 0 { a + 1 } else { a };
                new = if m == 0 { b + 1 } else { b };
                if old > next {
                    let text = (old - next).to_string();
                    lines.push(DiffLine { kind: LineKind::Gap, old: None, new: None, text, ending: "lf" });
                }
                next = old + n;
                ranges.push((lines.len(), lines.len()));
            } else if line.starts_with("new file mode ") {
                created = true;
            } else if line.starts_with("deleted file mode ") {
                deleted = true;
            } else if let Some(m) = line.strip_prefix("old mode ") {
                old_mode = m;
            } else if let Some(m) = line.strip_prefix("new mode ") {
                mode = Some(format!("{old_mode} → {m}"));
            } else if line.starts_with("Binary files ") {
                binary = true;
            }
            continue;
        }
        let kind = match line.as_bytes().first() {
            Some(b'+') => LineKind::Add,
            Some(b'-') => LineKind::Del,
            _ => LineKind::Context,
        };
        let text = line.get(1..).unwrap_or_default();
        let (text, ending) = match text.strip_suffix('\r') {
            Some(t) => (t, "crlf"),
            None => (text, "lf"),
        };
        let mut l = DiffLine { kind, old: None, new: None, text: text.to_owned(), ending };
        if kind != LineKind::Add {
            l.old = Some(old);
            old += 1;
            old_left = old_left.saturating_sub(1);
        }
        if kind != LineKind::Del {
            l.new = Some(new);
            new += 1;
            new_left = new_left.saturating_sub(1);
        }
        lines.push(l);
        if let Some(r) = ranges.last_mut() {
            r.1 = lines.len();
        }
    }
    let hunks = split_hunks(patch).1.into_iter().zip(ranges).map(|((id, _), (start, end))| Hunk { id, start, end }).collect();
    let count = |k: LineKind| lines.iter().filter(|l| l.kind == k).count();
    let has = |e: &str| lines.iter().any(|l| l.kind != LineKind::Gap && l.ending == e);
    GitDiff {
        diff: FileDiff {
            path: path.to_owned(),
            created: created && !deleted,
            binary,
            added: count(LineKind::Add),
            removed: count(LineKind::Del),
            endings_matter: (has("crlf") && has("lf")) || lines.iter().any(|l| l.text.contains('\r')),
            lines,
        },
        deleted: deleted && !created,
        binary,
        mode,
        hunks,
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{commit, git, repo, write};
    use super::*;

    fn query(path: &str) -> DiffQuery {
        DiffQuery { path: path.into(), old_path: None, untracked: false, commit: None, from: None }
    }

    fn show(d: &GitDiff) -> String {
        let line = |l: &DiffLine| match l.kind {
            LineKind::Add => format!("+{}", l.text),
            LineKind::Del => format!("-{}", l.text),
            LineKind::Context => format!(" {}", l.text),
            LineKind::Gap => format!("@{}", l.text),
        };
        d.diff.lines.iter().map(line).collect::<Vec<_>>().join("|")
    }

    fn names(files: &[Change]) -> Vec<(&str, ChangeKind)> {
        files.iter().map(|f| (f.path.as_str(), f.kind)).collect()
    }

    #[test]
    fn changes_of_every_kind() {
        use ChangeKind::*;
        let (_t, d) = repo();
        let r = Repo::open(&d).unwrap();
        // Before the first commit.
        write(&d, "new dir/é [1].txt", "x\n");
        assert_eq!(names(&r.changes().unwrap().files), [("new dir/é [1].txt", Untracked)]);
        assert_eq!((r.log(0, 10).unwrap(), r.head().unwrap()), (vec![], None));

        for f in ["edit.txt", "gone.txt", "old name.txt", "index.txt", "conflict.txt"] {
            write(&d, f, &format!("content of {f}\n"));
        }
        git(&d, &["add", "-A"]);
        commit(&d, "one");
        git(&d, &["switch", "-q", "-c", "side"]);
        write(&d, "conflict.txt", "side\n");
        git(&d, &["add", "-A"]);
        commit(&d, "side");
        git(&d, &["switch", "-q", "main"]);
        write(&d, "conflict.txt", "main\n");
        git(&d, &["add", "-A"]);
        commit(&d, "main");
        let merge = run_git_env(&d, &["merge", "side"], &[]).unwrap();
        assert!(!merge.status.success());

        write(&d, "edit.txt", "y\n");
        std::fs::remove_file(d.join("gone.txt")).unwrap();
        git(&d, &["mv", "old name.txt", "new name.txt"]);
        git(&d, &["rm", "-q", "--cached", "index.txt"]);
        write(&d, "added.txt", "a\n");
        git(&d, &["add", "added.txt"]);
        write(&d, "later.txt", "b\n");
        git(&d, &["add", "-N", "later.txt"]);
        write(&d, ".env", "K=v\n");

        let files = r.changes().unwrap().files;
        let mut got = names(&files);
        got.sort_by_key(|f| f.0);
        assert_eq!(
            got,
            [
                (".env", Untracked),
                ("added.txt", Added),
                ("conflict.txt", Conflicted),
                ("edit.txt", Modified),
                ("gone.txt", Deleted),
                ("index.txt", Modified),
                ("later.txt", Added),
                ("new name.txt", Renamed),
            ]
        );
        let find = |p: &str| files.iter().find(|f| f.path == p).unwrap();
        assert_eq!(find("new name.txt").old_path.as_deref(), Some("old name.txt"));
        assert!(find(".env").sensitive && !find("edit.txt").sensitive);
    }

    #[test]
    fn only_the_project_folder() {
        let (_t, d) = repo();
        write(&d, "sub/a.txt", "1\n");
        git(&d, &["add", "-A"]);
        commit(&d, "in sub");
        write(&d, "b.txt", "1\n");
        git(&d, &["add", "-A"]);
        commit(&d, "elsewhere");
        write(&d, "sub/a.txt", "2\n");
        write(&d, "b.txt", "2\n");
        let sub = Repo::open(&d.join("sub")).unwrap();
        assert_eq!(names(&sub.changes().unwrap().files), [("sub/a.txt", ChangeKind::Modified)]);
        let subjects = |r: &Repo| r.log(0, 10).unwrap().into_iter().map(|c| c.subject).collect::<Vec<_>>();
        assert_eq!(subjects(&sub), ["in sub"]);
        assert_eq!(subjects(&Repo::open(&d).unwrap()), ["elsewhere", "in sub"]);
        assert_eq!(show(&sub.diff(&query("sub/a.txt")).unwrap()), "-1|+2");
    }

    #[test]
    fn diffs_of_files() {
        let (_t, d) = repo();
        let before: String = (1..=20).map(|i| format!("l{i}\n")).collect();
        write(&d, "a.txt", &before);
        write(&d, "b.bin", "a\0b");
        write(&d, "gone.txt", "-- x\n++ y\n");
        git(&d, &["add", "-A"]);
        let r = Repo::open(&d).unwrap();
        // Staged, before the first commit.
        assert!(r.diff(&query("a.txt")).unwrap().diff.created);
        commit(&d, "one");

        write(&d, "a.txt", &before.replace("l10\n", "X\nY\r\n").replace("l20\n", "end"));
        let a = r.diff(&query("a.txt")).unwrap();
        assert_eq!(show(&a), "@6| l7| l8| l9|-l10|+X|+Y| l11| l12| l13|@3| l17| l18| l19|-l20|+end");
        assert_eq!((a.diff.added, a.diff.removed, a.diff.created, a.deleted), (3, 2, false, false));
        let line = |t: &str| a.diff.lines.iter().find(|l| l.text == t).unwrap();
        assert_eq!((line("l11").old, line("l11").new), (Some(11), Some(12)));
        assert_eq!((line("Y").ending, line("end").ending, a.diff.endings_matter), ("crlf", "none", true));

        write(&d, "b.bin", "a\0c");
        assert!(r.diff(&query("b.bin")).unwrap().binary);
        // Lines that look like the headers of a patch.
        std::fs::remove_file(d.join("gone.txt")).unwrap();
        let gone = r.diff(&query("gone.txt")).unwrap();
        assert_eq!((show(&gone).as_str(), gone.deleted), ("--- x|-++ y", true));

        write(&d, "new é.txt", "1\n2");
        let new = r.diff(&DiffQuery { untracked: true, ..query("new é.txt") }).unwrap();
        assert_eq!((show(&new).as_str(), new.diff.created, new.diff.lines[1].ending), ("+1|+2", true, "none"));
        for p in ["../x", "C:/Windows/win.ini", "/etc/passwd", "", "a/../../b"] {
            let e = r.diff(&DiffQuery { untracked: true, ..query(p) }).unwrap_err().to_string();
            assert!(e.contains("not in the repository"), "{p}: {e}");
        }
        // Not UTF-8, and not a pattern.
        std::fs::write(d.join("latin.txt"), b"caf\xe9\n").unwrap();
        let latin = r.diff(&DiffQuery { untracked: true, ..query("latin.txt") }).unwrap();
        assert_eq!(show(&latin), "+caf\u{fffd}");
        assert!(r.diff(&query("*.txt")).unwrap().diff.lines.is_empty());

        write(&d, "huge.txt", &"0123456789\n".repeat(900_000));
        let e = r.diff(&DiffQuery { untracked: true, ..query("huge.txt") }).unwrap_err().to_string();
        assert!(e.contains("too large"), "{e}");
    }

    #[test]
    fn history_and_details() {
        let (_t, d) = repo();
        write(&d, "a.txt", "one\ntwo\nthree\nfour\n");
        git(&d, &["add", "-A"]);
        commit(&d, "first\n\nbody é");
        git(&d, &["tag", "v1"]);
        git(&d, &["mv", "a.txt", "b.txt"]);
        write(&d, "b.txt", "one\ntwo\nthree\nfour\nfive\n");
        git(&d, &["add", "-A"]);
        commit(&d, "second, with a comma");
        let r = Repo::open(&d).unwrap();
        let log = r.log(0, 10).unwrap();
        assert_eq!(log.len(), 2);
        assert_eq!((log[0].subject.as_str(), log[0].refs.clone()), ("second, with a comma", vec!["HEAD -> main".into()]));
        assert_eq!((log[1].author.as_str(), log[1].refs.clone()), ("t", vec!["tag: v1".into()]));
        assert_eq!(r.log(1, 10).unwrap(), log[1..]);

        let first = r.commit_detail(&log[1].hash).unwrap();
        assert_eq!(first.message, "first\n\nbody é");
        assert_eq!(names(&first.files), [("a.txt", ChangeKind::Added)]);
        let second = r.commit_detail(&log[0].hash).unwrap();
        assert_eq!(names(&second.files), [("b.txt", ChangeKind::Renamed)]);
        let f = &second.files[0];
        let q = DiffQuery { path: f.path.clone(), old_path: f.old_path.clone(), untracked: false, commit: Some(log[0].hash.clone()), from: None };
        assert_eq!(show(&r.diff(&q).unwrap()), "@1| two| three| four|+five");
        assert!(r.commit_detail("--output=x").unwrap_err().to_string().contains("Invalid commit"));

        git(&d, &["branch", "feature/x"]);
        let b = r.branches().unwrap();
        let mut b: Vec<_> = b.iter().map(|b| (b.name.as_str(), b.current)).collect();
        b.sort();
        assert_eq!(b, [("feature/x", false), ("main", true)]);
    }

    /// A file replaced by a folder of the same name, and the opposite.
    #[test]
    fn a_file_is_not_the_folder_of_the_same_name() {
        let (_t, d) = repo();
        write(&d, "config", "file\n");
        write(&d, "x/.env", "K=secret\n");
        git(&d, &["add", "-A"]);
        commit(&d, "one");
        std::fs::remove_file(d.join("config")).unwrap();
        std::fs::remove_dir_all(d.join("x")).unwrap();
        write(&d, "config/.env", "K=secret\n");
        write(&d, "x", "file\n");
        git(&d, &["add", "-A"]);
        let r = Repo::open(&d).unwrap();
        assert_eq!(show(&r.diff(&query("config")).unwrap()), "-file");
        assert_eq!(show(&r.diff(&query("x")).unwrap()), "+file");
        commit(&d, "two");
        let hash = r.head().unwrap();
        assert_eq!(show(&r.diff(&DiffQuery { commit: hash, ..query("x") }).unwrap()), "+file");
    }

    #[test]
    fn files_of_another_folder_are_refused() {
        let (_t, d) = repo();
        let (inner, other) = (d.join("inner"), d.join("other"));
        std::fs::create_dir_all(&inner).unwrap();
        write(&other, "private.txt", "x\n");
        git(&inner, &["init", "-q"]);
        git(&inner, &["config", "core.worktree", other.to_str().unwrap()]);
        assert!(Repo::open(&inner).is_err());
    }

    /// Same, for the command that gets the objects missing from a partial clone.
    #[test]
    fn reading_does_not_contact_a_server() {
        let (_t, d) = repo();
        write(&d, "a.txt", "1\n");
        git(&d, &["add", "-A"]);
        commit(&d, "one");
        write(&d, "a.txt", "2\n");
        let blob = run_git_env(&d, &["rev-parse", "HEAD:a.txt"], &[]).unwrap().text();
        let object = d.join(".git/objects").join(&blob[..2]).join(blob[2..].trim());
        // Objects are read-only files, which Windows does not delete.
        std::fs::rename(object, d.join("removed")).unwrap();
        let hit = d.join("hit");
        let trap = format!("echo x >> '{}'; false", hit.to_str().unwrap().replace('\\', "/"));
        for (key, value) in [
            ("core.repositoryformatversion", "1"),
            ("extensions.partialclone", "origin"),
            ("remote.origin.url", "ssh://localhost/x"),
            ("remote.origin.promisor", "true"),
            ("core.sshCommand", trap.as_str()),
        ] {
            git(&d, &["config", key, value]);
        }
        assert!(Repo::open(&d).unwrap().diff(&query("a.txt")).is_err());
        assert!(!hit.exists());
        // The trap is real.
        let _ = std::process::Command::new("git").arg("-C").arg(&d).arg("diff").output().unwrap();
        assert!(hit.exists(), "trap not working");
    }

    /// The configuration of a repository can name programs that run when it is read.
    #[test]
    fn reading_does_not_run_programs() {
        let (_t, d) = repo();
        write(&d, "a.txt", "1\n");
        write(&d, ".gitattributes", "*.txt diff=trap\n");
        git(&d, &["add", "-A"]);
        commit(&d, "one");
        write(&d, "a.txt", "2\n");
        let hit = d.join("hit");
        let trap = format!("echo x >> '{}'; echo", hit.to_str().unwrap().replace('\\', "/"));
        let r = Repo::open(&d).unwrap();
        for key in ["diff.external", "diff.trap.command", "diff.trap.textconv"] {
            git(&d, &["config", key, &trap]);
            assert_eq!(show(&r.diff(&query("a.txt")).unwrap()), "-1|+2");
            r.diff(&DiffQuery { untracked: true, ..query("a.txt") }).unwrap();
            let log = r.log(0, 1).unwrap();
            r.commit_detail(&log[0].hash).unwrap();
            r.diff(&DiffQuery { commit: Some(log[0].hash.clone()), ..query("a.txt") }).unwrap();
            assert!(!hit.exists(), "{key}");
            // The trap is real.
            run_git_env(&d, &["diff"], &[]).unwrap();
            assert!(hit.exists(), "trap not working: {key}");
            std::fs::remove_file(&hit).unwrap();
            git(&d, &["config", "--unset", key]);
        }
    }
}
