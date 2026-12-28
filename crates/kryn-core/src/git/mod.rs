//! Git integration through the `git` CLI (docs/DESIGN.md D2).
//!
//! Here: repository detection, branch and change counts. `read`: changes, differences,
//! history, branches. `write`: commit and branches, only when the user asks. `merge`: the work
//! of the copies, shown then brought into the project. `github`: pull requests and issues.

pub mod conflicts;
pub mod github;
pub mod merge;
pub mod read;
pub mod snapshot;
pub mod worktree;
pub mod write;

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::Serialize;

const TIMEOUT: Duration = Duration::from_secs(10);
const MAX_OUTPUT: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", tag = "state")]
pub enum GitStatus {
    /// `git` could not be run (not installed, timeout…).
    Unavailable { reason: String },
    NotARepo,
    Repo(RepoStatus),
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoStatus {
    /// Repository root. May be a parent of the project folder: shown to the user so a
    /// folder inside another repository (e.g. a home directory under git) is not confusing.
    pub toplevel: String,
    /// Branch name, `None` when HEAD is detached.
    pub branch: Option<String>,
    /// Abbreviated commit id, `None` before the first commit.
    pub head: Option<String>,
    pub upstream: Option<String>,
    pub ahead: Option<u32>,
    pub behind: Option<u32>,
    /// Tracked entries with staged and/or unstaged changes (incl. renames).
    pub changed: u32,
    /// Entries with merge conflicts.
    pub conflicted: u32,
    pub untracked: u32,
}

struct Output {
    status: std::process::ExitStatus,
    stdout: Vec<u8>,
    stderr: String,
    /// The output was longer than the limit: it is cut, and git was stopped.
    too_long: bool,
}

impl Output {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }
}

/// Runs `git` to read: with a timeout, without a console window, without optional locks.
fn run_git_env(
    dir: &Path,
    args: &[&str],
    extra_env: &[(&str, &str)],
) -> std::result::Result<Output, String> {
    run_git_within(dir, args, extra_env, TIMEOUT)
}

fn run_git_within(
    dir: &Path,
    args: &[&str],
    extra_env: &[(&str, &str)],
    timeout: Duration,
) -> std::result::Result<Output, String> {
    let mut cmd = Command::new("git");
    cmd.arg("-C")
        .arg(dir)
        .args(["-c", "core.quotepath=off", "-c", "core.longpaths=true"])
        // A folder from elsewhere must not run commands when its status is read: no
        // fsmonitor from its configuration, and no repository made of plain files
        // (`HEAD`, `config`…) at its root.
        .args(["-c", "core.fsmonitor=false", "-c", "safe.bareRepository=explicit"])
        .args(args)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        // In a partial clone, what is missing would be asked to the server with the
        // command of its configuration.
        .env("GIT_NO_LAZY_FETCH", "1")
        // Untranslated messages: error detection must not depend on the system language.
        .env("LC_ALL", "C")
        .env("LANGUAGE", "C")
        .envs(extra_env.iter().copied())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = cmd.spawn().map_err(|e| format!("could not run git: {e}"))?;
    // Drain pipes in threads so a large output cannot block the child.
    let read = |pipe: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            // Past the limit the pipe is closed, which ends git.
            let _ = pipe.take(MAX_OUTPUT + 1).read_to_end(&mut bytes);
            bytes
        })
    };
    let out_t = read(Box::new(child.stdout.take().expect("piped")));
    let err_t = read(Box::new(child.stderr.take().expect("piped")));

    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) if start.elapsed() > timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("git did not answer within {} s", timeout.as_secs()));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(15)),
            Err(e) => return Err(format!("error while waiting for git: {e}")),
        }
    };
    let stdout = out_t.join().unwrap_or_default();
    let stderr = err_t.join().unwrap_or_default();
    Ok(Output {
        status,
        too_long: stdout.len() as u64 > MAX_OUTPUT,
        stdout,
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
    })
}

/// Folder of the hooks (`core.hooksPath`) relative to `root`, if it is inside.
pub(crate) fn hooks_folder(root: &Path) -> Option<PathBuf> {
    let out = run_git_env(root, &["rev-parse", "--git-path", "hooks"], &[]).ok()?;
    if !out.status.success() {
        return None;
    }
    let folder = std::path::absolute(root.join(out.text().trim())).ok()?;
    let root = std::path::absolute(root).ok()?;
    Some(folder.strip_prefix(root).ok()?.to_owned()).filter(|p| !p.as_os_str().is_empty())
}

/// Text of a file under `root` in the last commit.
pub(crate) fn committed(root: &Path, file: &Path) -> Option<String> {
    let rel = file.strip_prefix(root).ok()?.to_string_lossy().replace('\\', "/");
    let out = run_git_env(root, &["show", &format!("HEAD:./{rel}")], &[]).ok()?;
    (out.status.success() && !out.too_long).then(|| out.text())
}

pub fn status(dir: &Path) -> GitStatus {
    status_env(dir, &[])
}

fn status_env(dir: &Path, env: &[(&str, &str)]) -> GitStatus {
    let top = match run_git_env(dir, &["rev-parse", "--show-toplevel"], env) {
        Ok(o) => o,
        Err(reason) => return GitStatus::Unavailable { reason },
    };
    if !top.status.success() {
        if top.stderr.contains("not a git repository") {
            return GitStatus::NotARepo;
        }
        return GitStatus::Unavailable { reason: top.stderr.trim().to_owned() };
    }
    // "-- ." limits counts to the project folder: when the project is a subfolder of a
    // larger repository, changes elsewhere in that repository are not counted.
    let out = match run_git_env(dir, &["status", "--porcelain=v2", "--branch", "--", "."], env) {
        Ok(o) => o,
        Err(reason) => return GitStatus::Unavailable { reason },
    };
    if !out.status.success() {
        return GitStatus::Unavailable { reason: out.stderr.trim().to_owned() };
    }
    let mut r = parse_porcelain_v2(&out.text());
    // git prints forward slashes on Windows; show the native form.
    r.toplevel = top.text().trim().replace('/', std::path::MAIN_SEPARATOR_STR);
    GitStatus::Repo(r)
}

/// Parses `git status --porcelain=v2 --branch` output.
pub fn parse_porcelain_v2(s: &str) -> RepoStatus {
    let mut r = RepoStatus::default();
    for line in s.lines() {
        if let Some(h) = line.strip_prefix("# branch.head ") {
            r.branch = (h != "(detached)").then(|| h.to_owned());
        } else if let Some(o) = line.strip_prefix("# branch.oid ") {
            r.head = (o != "(initial)").then(|| o.chars().take(7).collect());
        } else if let Some(u) = line.strip_prefix("# branch.upstream ") {
            r.upstream = Some(u.to_owned());
        } else if let Some(ab) = line.strip_prefix("# branch.ab ") {
            let mut it = ab.split_whitespace();
            r.ahead = it.next().and_then(|a| a.trim_start_matches('+').parse().ok());
            r.behind = it.next().and_then(|b| b.trim_start_matches('-').parse().ok());
        } else if line.starts_with("1 ") || line.starts_with("2 ") {
            r.changed += 1;
        } else if line.starts_with("u ") {
            r.conflicted += 1;
        } else if line.starts_with("? ") {
            r.untracked += 1;
        }
    }
    r
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn parses_branch_counts_and_upstream() {
        let s = "\
# branch.oid 4cb5a64e1c0ffee00000000000000000000000000
# branch.head main
# branch.upstream origin/main
# branch.ab +2 -1
1 .M N... 100644 100644 100644 aaa bbb src/a.rs
1 A. N... 000000 100644 100644 000 ccc src/b.rs
2 R. N... 100644 100644 100644 ddd ddd R100 new.rs\told.rs
u UU N... 100644 100644 100644 100644 e f g conflict.rs
? notes.txt
? tmp/
";
        let r = parse_porcelain_v2(s);
        assert_eq!(r.branch.as_deref(), Some("main"));
        assert_eq!(r.head.as_deref(), Some("4cb5a64"));
        assert_eq!(r.upstream.as_deref(), Some("origin/main"));
        assert_eq!((r.ahead, r.behind), (Some(2), Some(1)));
        assert_eq!((r.changed, r.conflicted, r.untracked), (3, 1, 2));
    }

    #[test]
    fn parses_detached_and_initial() {
        let r = parse_porcelain_v2("# branch.oid (initial)\n# branch.head (detached)\n");
        assert_eq!(r.branch, None);
        assert_eq!(r.head, None);
        assert_eq!(r.upstream, None);
        assert_eq!(r.ahead, None);
    }

    // --- Integration tests with the real git CLI (required by the project, D2). ---

    pub(crate) fn git(dir: &Path, args: &[&str]) {
        let out = run_git_env(dir, args, &[]).expect("git runs");
        assert!(out.status.success(), "git {args:?} failed: {}", out.stderr);
    }

    pub(crate) fn repo() -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path().to_path_buf();
        git(&d, &["init", "-q", "-b", "main"]);
        // Nothing here may depend on the settings of the machine.
        for (key, value) in [("core.autocrlf", "false"), ("user.name", "t"), ("user.email", "t@t"), ("commit.gpgsign", "false")] {
            git(&d, &["config", key, value]);
        }
        (tmp, d)
    }

    pub(crate) fn write(d: &Path, name: &str, text: &str) {
        let p = d.join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    pub(crate) fn show(dir: &Path, object: &str) -> String {
        run_git_env(dir, &["show", object], &[]).expect("git runs").text()
    }

    pub(crate) fn commit(dir: &Path, msg: &str) {
        git(dir, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-m", msg]);
    }

    #[test]
    fn plain_folder_is_not_a_repo() {
        // A parent of the temp dir may itself be a repository on a dev machine:
        // stop discovery at the temp dir parent.
        let tmp = tempfile::tempdir().unwrap();
        let ceiling = tmp.path().parent().unwrap().to_string_lossy().into_owned();
        let st = status_env(tmp.path(), &[("GIT_CEILING_DIRECTORIES", &ceiling)]);
        assert_eq!(st, GitStatus::NotARepo);
    }

    #[test]
    fn folder_inside_a_repo_reports_the_parent_root() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        git(root, &["init", "-q"]);
        let inner = root.join("not-versioned-alone");
        std::fs::create_dir(&inner).unwrap();
        std::fs::write(inner.join("in.txt"), "x").unwrap();
        std::fs::write(root.join("outside-1.txt"), "x").unwrap();
        std::fs::write(root.join("outside-2.txt"), "x").unwrap();
        let GitStatus::Repo(r) = status(&inner) else { panic!("expected repo") };
        let expected = std::fs::canonicalize(root).unwrap();
        let got = std::fs::canonicalize(&r.toplevel).unwrap();
        assert_eq!(got, expected);
        // Only the project folder is counted (the untracked folder itself), not the
        // two untracked files elsewhere in the repository.
        assert_eq!(r.untracked, 1);
        let GitStatus::Repo(whole) = status(root) else { panic!("expected repo") };
        assert_eq!(whole.untracked, 3);
    }

    #[test]
    fn real_repository_status() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        git(d, &["init", "-q", "-b", "feature/x"]);

        // Empty repo: branch known, no commit yet.
        let GitStatus::Repo(r) = status(d) else { panic!("expected repo") };
        assert_eq!(r.branch.as_deref(), Some("feature/x"));
        assert_eq!(r.head, None);

        std::fs::write(d.join("a.txt"), "1").unwrap();
        git(d, &["add", "a.txt"]);
        commit(d, "init");
        std::fs::write(d.join("a.txt"), "2").unwrap(); // modified
        std::fs::write(d.join("b.txt"), "new").unwrap(); // untracked

        let GitStatus::Repo(r) = status(d) else { panic!("expected repo") };
        assert_eq!(r.branch.as_deref(), Some("feature/x"));
        assert_eq!(r.head.as_ref().map(String::len), Some(7));
        assert_eq!((r.changed, r.untracked, r.conflicted), (1, 1, 0));
        assert_eq!(r.upstream, None);

        // Subdirectory of a repo is still the repo.
        std::fs::create_dir(d.join("sub")).unwrap();
        assert!(matches!(status(&d.join("sub")), GitStatus::Repo(_)));

        // Detached HEAD.
        git(d, &["checkout", "-q", "--detach"]);
        let GitStatus::Repo(r) = status(d) else { panic!("expected repo") };
        assert_eq!(r.branch, None);
    }

    #[test]
    fn status_does_not_run_commands_from_the_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let hit = tmp.path().join("hit");
        let hook = format!("echo x >> '{}'; false", hit.to_str().unwrap().replace('\\', "/"));
        let plain_git = |dir: &Path| Command::new("git").arg("-C").arg(dir).arg("status").output().unwrap();

        let repo = tmp.path().join("repo");
        std::fs::create_dir(&repo).unwrap();
        git(&repo, &["init", "-q"]);
        git(&repo, &["config", "core.fsmonitor", &hook]);
        // A repository made of plain files, without .git.
        let bare = tmp.path().join("bare");
        std::fs::create_dir_all(bare.join("objects")).unwrap();
        std::fs::create_dir(bare.join("refs")).unwrap();
        std::fs::write(bare.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        let config = format!("[core]\nrepositoryformatversion = 0\nworktree = .\nfsmonitor = \"{hook}\"\n");
        std::fs::write(bare.join("config"), config).unwrap();

        for dir in [&repo, &bare] {
            status(dir);
            assert!(!hit.exists(), "command run from {}", dir.display());
            // The trap is real: git without our options does run it.
            plain_git(dir);
            assert!(hit.exists(), "trap not working in {}", dir.display());
            std::fs::remove_file(&hit).unwrap();
        }
    }

    #[test]
    fn status_does_not_lock_the_index() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        git(d, &["init", "-q"]);
        let _ = status(d);
        assert!(!d.join(".git").join("index.lock").exists());
    }
}
