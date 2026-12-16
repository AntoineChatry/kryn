//! `git_diff` and `git_commit`. The history, branches and the rest go through `run_command`.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::json;

use super::ToolSpec;
use crate::diff::LineKind;
use crate::error::{CoreError, Result};
use crate::git::read::{Change, ChangeKind, DiffQuery, GitDiff, Repo};
use crate::git::write;
use crate::paths::resolve_existing;
use crate::permissions::Risk;
use crate::sensitive::is_sensitive;

/// Same as `read_file`: local models have a short context.
const MAX_DIFF_BYTES: usize = 24 * 1024;
const MAX_FILES: usize = 200;
const MAX_MESSAGE: usize = 4000;

pub const GIT_DIFF: ToolSpec = ToolSpec {
    name: "git_diff",
    description: "Show what changed since the last commit, or between two commits: the changed files without path, or the changes of one file.",
    risk: Risk::Read,
    parameters: || {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "A changed file, relative to the project root." },
                "commits": { "type": "string", "description": "Two commits given to you, as \"1a2b3c4d..5e6f7a8b\". Leave out for the changes not committed." }
            },
            "required": [],
            "additionalProperties": false
        })
    },
};

pub const GIT_COMMIT: ToolSpec = ToolSpec {
    name: "git_commit",
    description: "Commit whole changed files, new and deleted ones included. Only when the user asks for a commit.",
    risk: Risk::Critical,
    parameters: || {
        json!({
            "type": "object",
            "properties": {
                "message": { "type": "string" },
                "paths": { "type": "array", "items": { "type": "string" }, "description": "Changed files, relative to the project root." }
            },
            "required": ["message", "paths"],
            "additionalProperties": false
        })
    },
};

fn bad(message: String) -> CoreError {
    CoreError::InvalidInput(message)
}

/// The project in its repository: the model only knows paths relative to the project.
struct Scope {
    repo: Repo,
    changes: Vec<Change>,
    /// Both commits compared; `None`: the last one and the files on the disk.
    commits: Option<[String; 2]>,
}

impl Scope {
    fn open(root: &Path) -> Result<Self> {
        let repo = Repo::open(root)?;
        let changes = repo.all_changes()?;
        Ok(Self { repo, changes, commits: None })
    }

    fn between(root: &Path, commits: &[String; 2]) -> Result<Self> {
        let repo = Repo::open(root)?;
        // Not a folder or a file: their names would lack what tells that they are secret.
        for c in commits {
            if repo.resolve(&format!("{c}^{{commit}}"))?.is_none() {
                return Err(bad(format!("“{c}” is not a commit of this repository.")));
            }
        }
        let [from, to] = commits;
        let mut changes = repo.between(from, to)?;
        // Nothing of the repository outside the project.
        changes.retain(|c| c.paths().all(|p| p.starts_with(&repo.prefix)));
        Ok(Self { repo, changes, commits: Some(commits.clone()) })
    }

    fn of(root: &Path, commits: Option<&[String; 2]>) -> Result<Self> {
        commits.map_or_else(|| Self::open(root), |c| Self::between(root, c))
    }

    fn shown<'a>(&self, path: &'a str) -> &'a str {
        path.strip_prefix(&self.repo.prefix).unwrap_or(path)
    }

    /// Only a path listed by git is accepted: nothing else can be read or committed. Also
    /// tells whether it holds secrets. Git follows the links to other folders, not the tools.
    fn find(&self, root: &Path, input: &str) -> Result<(&Change, bool)> {
        let path = input.replace('\\', "/");
        let path = path.trim_start_matches("./");
        let c = self.changes.iter().find(|c| self.shown(&c.path) == path).ok_or_else(|| {
            let place = if self.commits.is_some() { "between these commits" } else { "since the last commit" };
            bad(format!("“{input}” is not a file changed {place}: call git_diff without path to get their list."))
        })?;
        let mut secret = c.sensitive;
        // Between two commits, nothing is read on the disk.
        if self.commits.is_none() && std::fs::symlink_metadata(self.repo.top.join(&c.path)).is_ok() {
            secret |= is_sensitive(&resolve_existing(root, path)?.rel);
        }
        Ok((c, secret))
    }

    fn describe(&self, c: &Change) -> String {
        let kind = match c.kind {
            ChangeKind::Added | ChangeKind::Untracked => "new",
            ChangeKind::Modified => "modified",
            ChangeKind::Deleted => "deleted",
            ChangeKind::Renamed => "renamed",
            ChangeKind::Conflicted => "in conflict",
        };
        match &c.old_path {
            Some(old) => format!("{kind}: {} → {}", self.shown(old), self.shown(&c.path)),
            None => format!("{kind}: {}", self.shown(&c.path)),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiffArgs {
    path: Option<String>,
    commits: Option<String>,
}

fn parse_commits(text: &str) -> Result<[String; 2]> {
    let hash = |h: &str| (7..=64).contains(&h.len()) && h.bytes().all(|b| b.is_ascii_hexdigit());
    match text.trim().split_once("..") {
        Some((from, to)) if hash(from) && hash(to) => Ok([from.to_owned(), to.to_owned()]),
        _ => Err(bad(format!("“commits” must be two commits, as \"1a2b3c4d..5e6f7a8b\", not “{text}”."))),
    }
}

#[derive(Debug)]
pub struct Diff {
    root: PathBuf,
    /// Relative to the project, "." for the list.
    pub rel: PathBuf,
    /// The file, or its former name, usually holds secrets.
    pub secret: bool,
    commits: Option<[String; 2]>,
}

impl Diff {
    pub fn prepare(a: DiffArgs, root: &Path) -> Result<Self> {
        // Some models fill in every argument.
        let path = a.path.filter(|p| !matches!(p.trim(), "" | "." | "./"));
        let commits = a.commits.filter(|c| !c.trim().is_empty()).map(|c| parse_commits(&c)).transpose()?;
        let (rel, secret) = match &path {
            None => {
                Repo::open(root)?;
                (PathBuf::from("."), false)
            }
            Some(p) => {
                let scope = Scope::of(root, commits.as_ref())?;
                let (c, secret) = scope.find(root, p)?;
                (PathBuf::from(scope.shown(&c.path)), secret)
            }
        };
        Ok(Self { root: root.to_path_buf(), rel, secret, commits })
    }

    pub fn execute(&self) -> Result<String> {
        let scope = Scope::of(&self.root, self.commits.as_ref())?;
        if self.rel == Path::new(".") {
            let place = match &self.commits {
                Some([from, to]) => format!("{from}..{to}"),
                None => scope.repo.branch()?.map_or("on no branch".into(), |b| format!("branch {b}")),
            };
            if scope.changes.is_empty() {
                let since = if self.commits.is_some() { "between these commits" } else { "since the last commit" };
                return Ok(format!("No change {since} ({place})."));
            }
            let mut out = format!("{} changed file(s) ({place}):", scope.changes.len());
            for c in scope.changes.iter().take(MAX_FILES) {
                out.push_str(&format!("\n{}", scope.describe(c)));
            }
            if scope.changes.len() > MAX_FILES {
                out.push_str(&format!("\n… only the first {MAX_FILES} are listed."));
            }
            return Ok(out);
        }
        let (c, secret) = scope.find(&self.root, &self.rel.to_string_lossy())?;
        if secret && !self.secret {
            return Err(bad("This file has changed, ask again.".into()));
        }
        let query = DiffQuery {
            path: c.path.clone(),
            old_path: c.old_path.clone(),
            untracked: c.kind == ChangeKind::Untracked,
            commit: self.commits.as_ref().map(|[_, to]| to.clone()),
            from: self.commits.as_ref().map(|[from, _]| from.clone()),
        };
        Ok(format!("{}{}", scope.describe(c), render(&scope.repo.diff(&query)?)))
    }
}

fn render(d: &GitDiff) -> String {
    if d.binary {
        return "\n(binary file)".into();
    }
    let mut out = String::new();
    for l in &d.diff.lines {
        let line = match l.kind {
            LineKind::Add => format!("+{}", l.text),
            LineKind::Del => format!("-{}", l.text),
            LineKind::Context => format!(" {}", l.text),
            LineKind::Gap => format!("@@ {} unchanged lines @@", l.text),
        };
        if out.len() + line.len() > MAX_DIFF_BYTES {
            out.push_str(&format!("\n… cut at {} KB (+{} -{} lines in all). Use read_file for the current content.", MAX_DIFF_BYTES / 1024, d.diff.added, d.diff.removed));
            return out;
        }
        out.push('\n');
        out.push_str(&line);
    }
    if out.is_empty() { "\n(no line changes)".into() } else { out }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommitArgs {
    message: String,
    paths: Vec<String>,
}

#[derive(Debug)]
pub struct Commit {
    root: PathBuf,
    message: String,
    /// `None`: on no branch.
    branch: Option<String>,
    files: Vec<Change>,
    /// Of the content the user agrees to.
    stamp: u64,
}

impl Commit {
    pub fn prepare(a: CommitArgs, root: &Path) -> Result<Self> {
        let message = a.message.trim().to_owned();
        if message.is_empty() || message.chars().count() > MAX_MESSAGE {
            return Err(bad(format!("“message” must hold 1 to {MAX_MESSAGE} characters.")));
        }
        if a.paths.is_empty() {
            return Err(bad("“paths” is empty: list the files to commit.".into()));
        }
        let scope = Scope::open(root)?;
        let mut files: Vec<Change> = Vec::new();
        for p in &a.paths {
            let (c, _) = scope.find(root, p)?;
            if !files.contains(c) {
                files.push(c.clone());
            }
        }
        let stamp = stamp(&scope.repo, &files);
        Ok(Self { root: root.to_path_buf(), message, branch: scope.repo.branch()?, files, stamp })
    }

    /// Everything the user is asked about. Paths are relative to the repository.
    pub fn target(&self) -> String {
        json!({ "message": self.message, "branch": self.branch, "files": self.files }).to_string()
    }

    pub fn execute(&self) -> Result<String> {
        let Scope { repo, changes, .. } = Scope::open(&self.root)?;
        let same = self.files.iter().all(|f| changes.contains(f));
        if !same || stamp(&repo, &self.files) != self.stamp || repo.branch()? != self.branch {
            return Err(bad("The files or the branch changed since the user was asked: nothing was committed.".into()));
        }
        let paths: Vec<String> = self.files.iter().map(|f| f.path.clone()).collect();
        let done = write::commit(&repo, &paths, &self.message)?;
        Ok(format!("Commit {} made with {} file(s).", done.head, done.files))
    }
}

/// To notice that a file changed between the question and the commit.
fn stamp(repo: &Repo, files: &[Change]) -> u64 {
    let mut h = DefaultHasher::new();
    for p in files.iter().flat_map(Change::paths) {
        p.hash(&mut h);
        std::fs::read(repo.top.join(p)).ok().hash(&mut h);
    }
    h.finish()
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::git::tests::{commit, git, repo, write};

    fn diff(root: &Path, path: Option<&str>) -> Result<Diff> {
        Diff::prepare(DiffArgs { path: path.map(str::to_owned), commits: None }, root)
    }

    fn prepare(root: &Path, paths: &[&str]) -> Result<Commit> {
        let paths = paths.iter().map(|&p| p.to_owned()).collect();
        Commit::prepare(CommitArgs { message: " add x ".into(), paths }, root)
    }

    #[test]
    fn diffs_for_the_model() {
        let (_t, d) = repo();
        write(&d, "app/a.txt", "1\n2\n3\n4\n5\n6\n");
        write(&d, "app/.env", "K=1\n");
        write(&d, "other.txt", "1\n");
        git(&d, &["add", "-A"]);
        commit(&d, "one");
        let root = d.join("app");
        assert_eq!(diff(&root, None).unwrap().execute().unwrap(), "No change since the last commit (branch main).");
        write(&d, "app/a.txt", "1\n2\n3\n4\n5\nsix\n");
        write(&d, "app/new/b.txt", &"0123456789\n".repeat(5000));
        write(&d, "app/.env", "K=2\n");
        write(&d, "other.txt", "2\n");

        let list = diff(&root, Some(".")).unwrap().execute().unwrap();
        assert_eq!(list, "3 changed file(s) (branch main):\nmodified: .env\nmodified: a.txt\nnew: new/b.txt");
        let one = diff(&root, Some(r".\a.txt")).unwrap();
        assert_eq!((one.rel.as_path(), one.secret), (Path::new("a.txt"), false));
        assert_eq!(one.execute().unwrap(), "modified: a.txt\n@@ 2 unchanged lines @@\n 3\n 4\n 5\n-6\n+six");
        let long = diff(&root, Some("new/b.txt")).unwrap().execute().unwrap();
        assert!(long.len() < 25 * 1024 && long.contains("cut at 24 KB (+5000 -0"), "{}", long.len());
        assert!(diff(&root, Some(".env")).unwrap().secret);
        for p in ["../other.txt", "other.txt", "nothing", "C:/Windows/win.ini"] {
            assert!(diff(&root, Some(p)).unwrap_err().to_string().contains("not a file changed"), "{p}");
        }
    }

    #[test]
    fn diffs_between_two_commits() {
        let (_t, d) = repo();
        write(&d, "app/a.txt", "1\n");
        write(&d, "other.txt", "1\n");
        git(&d, &["add", "-A"]);
        commit(&d, "one");
        let head = || Repo::open(&d).unwrap().log(0, 1).unwrap()[0].hash.clone();
        let from = head();
        write(&d, "app/a.txt", "2\n");
        write(&d, "app/.env", "K=1\n");
        write(&d, "other.txt", "2\n");
        git(&d, &["add", "-A"]);
        commit(&d, "two");
        let range = format!("{}..{}", &from[..10], &head()[..10]);
        write(&d, "app/a.txt", "on the disk\n");
        let root = d.join("app");
        let ask = |path: Option<&str>, commits: &str| {
            Diff::prepare(DiffArgs { path: path.map(str::to_owned), commits: Some(commits.into()) }, &root)
        };
        let list = ask(None, &range).unwrap().execute().unwrap();
        assert_eq!(list, format!("2 changed file(s) ({range}):\nnew: .env\nmodified: a.txt"));
        assert_eq!(ask(Some("a.txt"), &range).unwrap().execute().unwrap(), "modified: a.txt\n-1\n+2");
        assert!(ask(Some(".env"), &range).unwrap().secret);
        assert!(ask(Some("other.txt"), &range).unwrap_err().to_string().contains("between these commits"));
        assert_eq!(ask(Some("a.txt"), " ").unwrap().execute().unwrap(), "modified: a.txt\n-2\n+on the disk");
        for wrong in ["HEAD~1..HEAD", "--output=x..1234567", "1234567"] {
            assert!(ask(None, wrong).unwrap_err().to_string().contains("two commits"), "{wrong}");
        }
        let tree = Repo::open(&d).unwrap().resolve("HEAD^{tree}").unwrap().unwrap();
        for wrong in ["1234567..7654321".to_owned(), format!("{from}..{tree}")] {
            assert!(ask(None, &wrong).unwrap().execute().unwrap_err().to_string().contains("is not a commit"));
        }
    }

    #[test]
    fn links_to_other_folders_are_refused() {
        let (_t, d) = repo();
        let outside = tempfile::tempdir().unwrap();
        write(outside.path(), "plain.txt", "private\n");
        let done = std::process::Command::new("cmd").arg("/C").arg("mklink").arg("/J").arg(d.join("link")).arg(outside.path()).output().unwrap();
        assert!(done.status.success());
        let e = diff(&d, Some("link/plain.txt")).unwrap_err().to_string();
        assert!(e.contains("outside the project") || e.contains("not a file changed"), "{e}");
        // Another name for a secret file.
        write(&d, ".ssh/notes.txt", "x\n");
        assert!(diff(&d, Some(".ssh/notes.txt")).unwrap().secret);
    }

    #[test]
    fn commits_what_the_user_saw() {
        let (_t, d) = repo();
        write(&d, "app/a.txt", "1\n");
        write(&d, "app/b.txt", "1\n");
        let root = d.join("app");
        let c = prepare(&root, &["a.txt", "./a.txt"]).unwrap();
        let target: serde_json::Value = serde_json::from_str(&c.target()).unwrap();
        assert_eq!((&target["message"], &target["branch"]), (&json!("add x"), &json!("main")));
        assert_eq!(target["files"], json!([{"path": "app/a.txt", "oldPath": null, "kind": "untracked", "sensitive": false}]));

        write(&d, "app/a.txt", "2\n");
        assert!(c.execute().unwrap_err().to_string().contains("nothing was committed"));
        let done = prepare(&root, &["a.txt"]).unwrap().execute().unwrap();
        assert!(done.starts_with("Commit ") && done.ends_with(" made with 1 file(s)."), "{done}");
        assert_eq!(diff(&root, None).unwrap().execute().unwrap(), "1 changed file(s) (branch main):\nnew: b.txt");

        let c = prepare(&root, &["b.txt"]).unwrap();
        git(&d, &["switch", "-q", "-c", "x"]);
        assert!(c.execute().unwrap_err().to_string().contains("nothing was committed"));
        assert!(prepare(&root, &[]).unwrap_err().to_string().contains("empty"));
        assert!(prepare(&root, &["a.txt"]).unwrap_err().to_string().contains("not a file changed"));
    }
}
