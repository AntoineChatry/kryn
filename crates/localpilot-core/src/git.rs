//! Git integration through the `git` CLI (docs/DESIGN.md D2).
//!
//! Read-only for now: repository detection, branch and change counts.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::Serialize;

const TIMEOUT: Duration = Duration::from_secs(10);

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
    stdout: String,
    stderr: String,
}

/// Runs `git` with a timeout, without a console window, without optional locks.
fn run_git_env(
    dir: &Path,
    args: &[&str],
    extra_env: &[(&str, &str)],
) -> std::result::Result<Output, String> {
    let mut cmd = Command::new("git");
    cmd.arg("-C")
        .arg(dir)
        .args(["-c", "core.quotepath=off"])
        // A folder from elsewhere must not run commands when its status is read: no
        // fsmonitor from its configuration, and no repository made of plain files
        // (`HEAD`, `config`…) at its root.
        .args(["-c", "core.fsmonitor=false", "-c", "safe.bareRepository=explicit"])
        .args(args)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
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
    let mut out_pipe = child.stdout.take().expect("piped");
    let mut err_pipe = child.stderr.take().expect("piped");
    let out_t = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = out_pipe.read_to_string(&mut s);
        s
    });
    let err_t = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = err_pipe.read_to_string(&mut s);
        s
    });

    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) if start.elapsed() > TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("git did not answer within {} s", TIMEOUT.as_secs()));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(15)),
            Err(e) => return Err(format!("error while waiting for git: {e}")),
        }
    };
    Ok(Output {
        status,
        stdout: out_t.join().unwrap_or_default(),
        stderr: err_t.join().unwrap_or_default(),
    })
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
    let mut r = parse_porcelain_v2(&out.stdout);
    // git prints forward slashes on Windows; show the native form.
    r.toplevel = top.stdout.trim().replace('/', std::path::MAIN_SEPARATOR_STR);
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
mod tests {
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

    fn git(dir: &Path, args: &[&str]) {
        let out = run_git_env(dir, args, &[]).expect("git runs");
        assert!(out.status.success(), "git {args:?} failed: {}", out.stderr);
    }

    fn commit(dir: &Path, msg: &str) {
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
