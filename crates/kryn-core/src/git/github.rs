//! Pull requests and issues of GitHub, through its own command line (`gh`) and the account
//! signed in there: Kryn never reads, asks for or shows a token. Everything here answers a
//! click of the user; the only thing written on GitHub is a new pull request.
//!
//! What comes back was written by anyone: it is only passed on as text.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::read::{bad, parse_patch, read, read_ok, Change, ChangeKind, GitDiff, Repo};
use super::write::{count, current_branch, resolved};
use crate::error::{CoreError, Result};
use crate::process::{Job, GRACE};

const HOST: &str = "github.com";
const TIMEOUT: Duration = Duration::from_secs(60);
const MAX_OUTPUT: u64 = 8 * 1024 * 1024;
/// Text of an error of `gh` shown to the user.
const MAX_ERROR: usize = 2000;
/// Pull requests or issues listed.
const LISTED: usize = 50;
/// Comments and reviews shown, the last ones.
const REMARKS: usize = 100;
/// What the API gives in one page.
const PAGE: usize = 100;
/// Limits of GitHub.
const MAX_TITLE: usize = 256;
const MAX_BODY: usize = 65_536;

// --- The program ---

/// The command line of GitHub.
pub struct Gh {
    program: PathBuf,
}

impl Gh {
    /// The one of `PATH`, or where its installer puts it: `PATH` is only read again by the
    /// programs started after an installation.
    pub fn find() -> Result<Self> {
        let name = if cfg!(windows) { "gh.exe" } else { "gh" };
        let path = std::env::var_os("PATH").unwrap_or_default();
        let installed = std::env::var_os("ProgramFiles").map(|p| PathBuf::from(p).join("GitHub CLI"));
        std::env::split_paths(&path)
            .chain(installed)
            // A relative entry would depend on the current folder.
            .filter(|d| d.is_absolute())
            .map(|d| d.join(name))
            .find(|p| p.is_file())
            .map(|program| Self { program })
            .ok_or_else(|| {
                CoreError::NotFound(
                    "GitHub CLI (gh) is not installed: install it from cli.github.com, sign in with gh auth login in a terminal, then refresh.".into(),
                )
            })
    }

    /// Standard output, if it succeeded. `input` goes to its standard input.
    fn run(&self, args: &[String], input: &str) -> Result<String> {
        let mut cmd = Command::new(&self.program);
        cmd.args(args)
            // Not the project: the repository is always named, nothing of the folder is used.
            .current_dir(std::env::temp_dir())
            .env("GH_PROMPT_DISABLED", "1")
            .env("GH_NO_UPDATE_NOTIFIER", "1")
            .env("GH_SPINNER_DISABLED", "1")
            .env("NO_COLOR", "1")
            // Those that change where it goes or what it writes (debugging shows requests).
            .env_remove("GH_HOST")
            .env_remove("GH_REPO")
            .env_remove("GH_FORCE_TTY")
            .env_remove("CLICOLOR_FORCE")
            .env_remove("GH_DEBUG")
            .env_remove("DEBUG")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let failed = |e: std::io::Error| bad(format!("GitHub CLI (gh) could not be run: {e}"));
        let job = Job::new().map_err(failed)?;
        let mut child = job.spawn(&mut cmd).map_err(failed)?;
        // In threads: a full pipe would block the program.
        let mut stdin = child.stdin.take().expect("piped");
        let input = input.to_owned();
        std::thread::spawn(move || stdin.write_all(input.as_bytes()));
        let out = collect(child.stdout.take().expect("piped"));
        let err = collect(child.stderr.take().expect("piped"));

        let start = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if start.elapsed() > TIMEOUT => {
                    job.end(GRACE);
                    return Err(bad(format!("GitHub did not answer within {} s.", TIMEOUT.as_secs())));
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(15)),
                Err(e) => return Err(failed(e)),
            }
        };
        // What it would have left running keeps the pipes open.
        job.end(GRACE);
        let (out, err) = (out.join().unwrap_or_default(), err.join().unwrap_or_default());
        if out.len() as u64 > MAX_OUTPUT {
            return Err(bad("This is too large to be shown here.".into()));
        }
        if status.success() {
            Ok(String::from_utf8_lossy(&out).into_owned())
        } else {
            Err(explain(status.code(), &String::from_utf8_lossy(&err)))
        }
    }

    fn json<T: DeserializeOwned>(&self, args: &[String]) -> Result<T> {
        let text = self.run(args, "")?;
        serde_json::from_str(&text).map_err(|e| bad(format!("GitHub CLI (gh) gave an unexpected answer: {e}")))
    }
}

fn collect(from: impl Read + Send + 'static) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        // Past the limit the pipe is closed, which ends the program.
        let _ = from.take(MAX_OUTPUT + 1).read_to_end(&mut bytes);
        bytes
    })
}

/// An error of `gh`, with what to do when it is known.
fn explain(code: Option<i32>, stderr: &str) -> CoreError {
    let text = stderr.trim();
    // 4: "requires authentication".
    if code == Some(4) || text.contains("gh auth login") || text.contains("HTTP 401") {
        return bad("GitHub CLI (gh) is not signed in, or its sign-in is no longer valid: run gh auth login in a terminal, then refresh.".into());
    }
    if text.contains("Could not resolve to a Repository") {
        return bad("GitHub does not know this repository, or the account signed in to gh cannot see it: check with gh auth status in a terminal.".into());
    }
    let short: String = text.chars().take(MAX_ERROR).collect();
    bad(format!("GitHub answered: {short}"))
}

fn args<const N: usize>(list: [&str; N]) -> Vec<String> {
    list.map(str::to_owned).to_vec()
}

// --- The repositories of a project ---

/// "owner/name" on github.com, from the address of a remote. `None` for another server.
fn repository(url: &str) -> Option<String> {
    let rest = match url.split_once("://") {
        Some((scheme, rest)) => {
            if !["https", "http", "ssh", "git"].contains(&scheme) {
                return None;
            }
            let (server, path) = rest.split_once('/')?;
            let server = server.rsplit_once('@').map_or(server, |(_, s)| s);
            (server.split(':').next()?, path)
        }
        // git@github.com:owner/name
        None => {
            let (server, path) = url.split_once(':')?;
            (server.rsplit_once('@').map_or(server, |(_, s)| s), path)
        }
    };
    let (server, path) = rest;
    if !["github.com", "www.github.com", "ssh.github.com"].contains(&server.to_ascii_lowercase().as_str()) {
        return None;
    }
    let path = path.trim_matches('/');
    let (owner, name) = path.strip_suffix(".git").unwrap_or(path).split_once('/')?;
    // They end up in an argument and in the address of a request.
    let valid = |s: &str| {
        !s.is_empty() && s != "." && s != ".." && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    };
    (valid(owner) && valid(name)).then(|| format!("{owner}/{name}"))
}

struct Remote {
    name: String,
    /// Repositories of GitHub it brings from and sends to.
    fetch: Option<String>,
    push: Option<String>,
}

/// In the order in which `gh` looks for the main repository: a fork is usually `origin`.
fn remotes(repo: &Repo) -> Result<Vec<Remote>> {
    let mut list: Vec<Remote> = Vec::new();
    for line in read_ok(&repo.top, &["remote", "-v"])?.lines() {
        // "origin\thttps://github.com/a/b.git (fetch)", then "[blob:none]" in a partial clone.
        let Some((name, rest)) = line.split_once('\t') else { continue };
        let mut words = rest.split(' ');
        let found = words.next().and_then(repository);
        let push = words.next() == Some("(push)");
        let i = list.iter().position(|r| r.name == name).unwrap_or_else(|| {
            list.push(Remote { name: name.to_owned(), fetch: None, push: None });
            list.len() - 1
        });
        if push {
            // The first of several addresses.
            list[i].push = list[i].push.take().or(found);
        } else {
            list[i].fetch = found;
        }
    }
    let rank = |r: &Remote| ["upstream", "github", "origin"].iter().position(|n| *n == r.name).unwrap_or(3);
    list.sort_by_key(rank);
    Ok(list)
}

/// "owner/name" of the repositories of GitHub this one brings from, the most likely first.
pub fn repositories(repo: &Repo) -> Result<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for r in remotes(repo)?.into_iter().filter_map(|r| r.fetch) {
        if !out.iter().any(|o| o.eq_ignore_ascii_case(&r)) {
            out.push(r);
        }
    }
    if out.is_empty() {
        return Err(CoreError::NotFound(
            "This project has no remote on github.com: its pull requests and issues cannot be read.".into(),
        ));
    }
    Ok(out)
}

/// A repository of GitHub, among those of the project.
pub struct Github<'a> {
    gh: Gh,
    repo: &'a Repo,
    /// "owner/name".
    name: String,
}

impl<'a> Github<'a> {
    pub fn new(gh: Gh, repo: &'a Repo, name: &str) -> Result<Self> {
        match repositories(repo)?.into_iter().find(|r| r == name) {
            Some(name) => Ok(Self { gh, repo, name }),
            None => Err(bad(format!("The project has no remote for {name} any more: refresh."))),
        }
    }

    fn target(&self) -> String {
        format!("--repo={HOST}/{}", self.name)
    }

    // --- Pull requests ---

    /// Open ones, the most recent first.
    pub fn pulls(&self) -> Result<Listed<Pull>> {
        let limit = format!("--limit={}", LISTED + 1);
        let fields = "--json=number,title,author,headRefName,headRepositoryOwner,baseRefName,isCrossRepository,isDraft,updatedAt,statusCheckRollup";
        let list: Vec<RawPull> = self.gh.json(&args(["pr", "list", &self.target(), "--state=open", &limit, fields]))?;
        Ok(Listed::new(list.into_iter().map(Pull::from).collect()))
    }

    pub fn pull(&self, number: u64) -> Result<PullDetail> {
        let fields = "--json=number,title,author,headRefName,headRepositoryOwner,baseRefName,isCrossRepository,isDraft,updatedAt,statusCheckRollup,body,state,url,createdAt,changedFiles,files,comments,reviews";
        let mut raw: RawPull = self.gh.json(&args(["pr", "view", &number.to_string(), &self.target(), fields]))?;
        let mut remarks: Vec<Remark> = raw.comments.drain(..).map(Remark::from).collect();
        remarks.extend(raw.reviews.drain(..).filter_map(RawReview::remark));
        // `gh pr view` does not give the comments made on lines.
        let (lines, lines_error) = match self.line_comments(number) {
            Ok(l) => (l, None),
            Err(e) => (vec![], Some(e.to_string())),
        };
        let lines_cut = lines.len() >= PAGE;
        remarks.extend(lines);
        let (remarks, older) = last(remarks);
        let checks = raw.status_check_rollup.iter().flatten().map(Check::from).collect();
        let files = std::mem::take(&mut raw.files).into_iter().map(PullFile::from).collect();
        Ok(PullDetail {
            body: std::mem::take(&mut raw.body),
            state: std::mem::take(&mut raw.state),
            url: self.address("pull", number),
            created_at: std::mem::take(&mut raw.created_at),
            changed_files: raw.changed_files,
            pull: raw.into(),
            checks,
            files,
            remarks,
            older,
            lines_cut,
            lines_error,
        })
    }

    fn line_comments(&self, number: u64) -> Result<Vec<Remark>> {
        #[derive(Deserialize)]
        struct Line {
            author: Option<String>,
            body: Option<String>,
            date: Option<String>,
            path: Option<String>,
            line: Option<u64>,
        }
        let endpoint = format!("repos/{}/pulls/{number}/comments?per_page={PAGE}&sort=created&direction=desc", self.name);
        let host = format!("--hostname={HOST}");
        let fields = "--jq=[.[] | {author: .user.login, body, date: .created_at, path, line: (.line // .original_line)}]";
        let list: Vec<Line> = self.gh.json(&args(["api", "--method=GET", &host, &endpoint, fields]))?;
        Ok(list
            .into_iter()
            .map(|l| Remark {
                kind: RemarkKind::Line,
                author: l.author.unwrap_or_else(ghost),
                date: l.date.unwrap_or_default(),
                body: l.body.unwrap_or_default(),
                state: None,
                path: l.path,
                line: l.line,
            })
            .collect())
    }

    /// The changes of each file.
    pub fn pull_diff(&self, number: u64) -> Result<Vec<PullDiff>> {
        let patch = self.gh.run(&args(["pr", "diff", &number.to_string(), &self.target(), "--color=never"]), "")?;
        Ok(split_files(&patch))
    }

    /// What a pull request from the current branch would hold.
    pub fn proposal(&self) -> Result<Proposal> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Raw {
            default_branch_ref: Option<Name>,
        }
        #[derive(Deserialize)]
        struct Name {
            name: String,
        }
        let head = self.head()?;
        let existing = match &head.sent {
            Some(sent) => self.existing(sent)?,
            None => None,
        };
        let raw: Raw = self.gh.json(&args(["repo", "view", &format!("{HOST}/{}", self.name), "--json=defaultBranchRef"]))?;
        Ok(Proposal {
            base: raw.default_branch_ref.map(|b| b.name).unwrap_or_default(),
            branch: head.branch,
            head: head.sent.as_ref().map(|s| s.label(&self.name)),
            from: head.sent.map(|s| s.repo),
            unsent: head.unsent,
            existing,
        })
    }

    /// The current branch, and where it was last sent as far as the last exchange tells.
    fn head(&self) -> Result<Head> {
        let branch = current_branch(self.repo)?;
        let remotes = remotes(self.repo)?;
        let mut found = None;
        // An error: git cannot name the destination, see `write::push`.
        if let Ok(Some(destination)) = resolved(self.repo, &branch, "push") {
            found = remotes.iter().find_map(|r| {
                let name = destination.strip_prefix(&r.name)?.strip_prefix('/')?;
                Some((r, name.to_owned()))
            });
        }
        // Sent without being followed (`git push origin branch`).
        for r in &remotes {
            if found.is_none() && self.repo.resolve(&format!("refs/remotes/{}/{branch}", r.name))?.is_some() {
                found = Some((r, branch.clone()));
            }
        }
        let local = format!("refs/heads/{branch}");
        Ok(match found {
            Some((remote, name)) => {
                let Some(repo) = remote.push.clone() else {
                    return Err(bad(format!("The branch {branch} is sent to {}, which is not on github.com.", remote.name)));
                };
                let unsent = count(self.repo, &format!("refs/remotes/{}/{name}", remote.name), &local)?;
                Head { branch, sent: Some(Sent { repo, branch: name }), unsent }
            }
            None => {
                let out = read(&self.repo.top, &["rev-list", "--count", &local, "--not", "--remotes", "--"])?;
                Head { branch, sent: None, unsent: out.text().trim().parse().unwrap_or(0) }
            }
        })
    }

    /// The open pull request of this branch.
    fn existing(&self, sent: &Sent) -> Result<Option<u64>> {
        let head = format!("--head={}", sent.branch);
        let list: Vec<RawPull> =
            self.gh.json(&args(["pr", "list", &self.target(), "--state=open", &head, "--json=number,headRepositoryOwner"]))?;
        // Forks can have a branch of the same name.
        let ours = |p: &RawPull| p.head_repository_owner.as_ref().is_some_and(|o| o.login.eq_ignore_ascii_case(sent.owner()));
        Ok(list.iter().find(|p| ours(p)).map(|p| p.number))
    }

    /// Asks for a pull request from the current branch. Nothing is sent by git: the branch must
    /// already be there.
    pub fn create(&self, new: &NewPull) -> Result<Created> {
        let (title, base) = (new.title.trim(), new.base.trim());
        if title.is_empty() || title.chars().count() > MAX_TITLE || title.chars().any(char::is_control) {
            return Err(bad(format!("The title must be one line of 1 to {MAX_TITLE} characters.")));
        }
        if new.body.chars().count() > MAX_BODY {
            return Err(bad(format!("The description is longer than {MAX_BODY} characters.")));
        }
        if base.is_empty() || base.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err(bad("The target branch is not valid.".into()));
        }
        let head = self.head()?;
        let Some(sent) = head.sent else {
            return Err(bad(format!("The branch {} is not on GitHub yet: send it first.", head.branch)));
        };
        // What the user agreed to.
        if sent.label(&self.name) != new.head || head.unsent != new.unsent {
            return Err(bad("The branch has changed since it was shown: look at it again.".into()));
        }
        if sent.repo.eq_ignore_ascii_case(&self.name) && sent.branch == base {
            return Err(bad(format!("A pull request needs two branches: {base} cannot be asked into itself.")));
        }
        if let Some(number) = self.existing(&sent)? {
            return Ok(Created { number, existed: true });
        }
        let mut list = args([
            "pr",
            "create",
            &self.target(),
            // With it, gh neither sends the branch nor makes a fork.
            &format!("--head={}", new.head),
            &format!("--base={base}"),
            &format!("--title={title}"),
            "--body-file=-",
        ]);
        if new.draft {
            list.push("--draft".into());
        }
        let done = self.gh.run(&list, &new.body);
        let address = format!("https://{HOST}/{}/pull/", self.name).to_lowercase();
        if let Ok(out) = &done {
            let number = out.lines().rev().find_map(|l| l.trim().to_lowercase().strip_prefix(&address)?.parse().ok());
            if let Some(number) = number {
                return Ok(Created { number, existed: false });
            }
        }
        // It may have been made all the same (no answer in time), or its address be another
        // one (repository renamed).
        match (self.existing(&sent), done) {
            (Ok(Some(number)), _) => Ok(Created { number, existed: false }),
            (_, Err(e)) => Err(e),
            (_, Ok(_)) => Err(bad("GitHub CLI (gh) did not say which pull request it made: look on GitHub before trying again.".into())),
        }
    }

    // --- Issues ---

    /// Open ones, the most recent first.
    pub fn issues(&self) -> Result<Listed<Issue>> {
        let limit = format!("--limit={}", LISTED + 1);
        let list: Vec<RawIssue> = self.gh.json(&args([
            "issue",
            "list",
            &self.target(),
            "--state=open",
            &limit,
            "--json=number,title,author,labels,updatedAt",
        ]))?;
        Ok(Listed::new(list.into_iter().map(Issue::from).collect()))
    }

    pub fn issue(&self, number: u64) -> Result<IssueDetail> {
        let fields = "--json=number,title,author,labels,updatedAt,body,state,createdAt,comments";
        let mut raw: RawIssue = self.gh.json(&args(["issue", "view", &number.to_string(), &self.target(), fields]))?;
        let (remarks, older) = last(raw.comments.drain(..).map(Remark::from).collect());
        Ok(IssueDetail {
            body: std::mem::take(&mut raw.body),
            state: std::mem::take(&mut raw.state),
            created_at: std::mem::take(&mut raw.created_at),
            url: self.address("issues", number),
            issue: raw.into(),
            remarks,
            older,
        })
    }

    /// Made here rather than read: it is opened in the browser.
    fn address(&self, what: &str, number: u64) -> String {
        format!("https://{HOST}/{}/{what}/{number}", self.name)
    }
}

// --- What the interface gets ---

#[derive(Debug, PartialEq, Serialize)]
pub struct Listed<T> {
    pub items: Vec<T>,
    /// There are others.
    pub more: bool,
}

impl<T> Listed<T> {
    fn new(mut items: Vec<T>) -> Self {
        let more = items.len() > LISTED;
        items.truncate(LISTED);
        Self { items, more }
    }
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pull {
    pub number: u64,
    pub title: String,
    pub author: String,
    /// "branch", or "owner:branch" from a fork.
    pub head: String,
    pub base: String,
    pub draft: bool,
    pub updated_at: String,
    /// All the checks together, `None` when there is none.
    pub checks: Option<CheckState>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckState {
    Passed,
    Pending,
    Failed,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Check {
    pub name: String,
    pub state: CheckState,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PullDetail {
    #[serde(flatten)]
    pub pull: Pull,
    pub body: String,
    /// "OPEN", "CLOSED" or "MERGED".
    pub state: String,
    pub url: String,
    pub created_at: String,
    pub changed_files: u64,
    #[serde(rename = "checkList")]
    pub checks: Vec<Check>,
    /// At most the first 100, when the changes themselves cannot be read.
    pub files: Vec<PullFile>,
    pub remarks: Vec<Remark>,
    /// Older ones left out.
    pub older: usize,
    /// Only the last comments on lines were read.
    pub lines_cut: bool,
    /// Why the comments on lines could not be read.
    pub lines_error: Option<String>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct PullFile {
    pub path: String,
    pub added: u64,
    pub removed: u64,
}

/// The changes of one file.
#[derive(Debug, PartialEq, Serialize)]
pub struct PullDiff {
    pub file: Change,
    pub changes: GitDiff,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RemarkKind {
    Comment,
    Review,
    /// On a line of the changes.
    Line,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Remark {
    pub kind: RemarkKind,
    pub author: String,
    pub date: String,
    pub body: String,
    /// Of a review: "APPROVED", "CHANGES_REQUESTED", "COMMENTED", "DISMISSED".
    pub state: Option<String>,
    pub path: Option<String>,
    pub line: Option<u64>,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Issue {
    pub number: u64,
    pub title: String,
    pub author: String,
    pub labels: Vec<String>,
    pub updated_at: String,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueDetail {
    #[serde(flatten)]
    pub issue: Issue,
    pub body: String,
    /// "OPEN" or "CLOSED".
    pub state: String,
    pub url: String,
    pub created_at: String,
    pub remarks: Vec<Remark>,
    pub older: usize,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Proposal {
    /// The current branch.
    pub branch: String,
    /// What GitHub calls it, `None` if it was never sent.
    pub head: Option<String>,
    /// The repository it was sent to.
    pub from: Option<String>,
    /// Main branch of the repository.
    pub base: String,
    /// Commits that are only here.
    pub unsent: u32,
    /// Number of the open pull request of this branch.
    pub existing: Option<u64>,
}

#[derive(Debug, Deserialize)]
pub struct NewPull {
    pub title: String,
    pub body: String,
    pub base: String,
    pub draft: bool,
    /// As shown to the user, see `Proposal`.
    pub head: String,
    pub unsent: u32,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Created {
    pub number: u64,
    /// It was already there: nothing was created.
    pub existed: bool,
}

struct Head {
    branch: String,
    sent: Option<Sent>,
    unsent: u32,
}

/// Where a branch was sent.
struct Sent {
    repo: String,
    branch: String,
}

impl Sent {
    fn owner(&self) -> &str {
        self.repo.split('/').next().unwrap_or_default()
    }

    fn label(&self, target: &str) -> String {
        if self.repo.eq_ignore_ascii_case(target) {
            self.branch.clone()
        } else {
            format!("{}:{}", self.owner(), self.branch)
        }
    }
}

// --- What gh answers ---

/// A deleted account, as GitHub shows it.
fn ghost() -> String {
    "ghost".into()
}

#[derive(Deserialize)]
struct Login {
    #[serde(default)]
    login: String,
}

fn login(l: Option<Login>) -> String {
    l.map(|l| l.login).filter(|l| !l.is_empty()).unwrap_or_else(ghost)
}

/// Fields not asked for are missing.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPull {
    number: u64,
    #[serde(default)]
    title: String,
    author: Option<Login>,
    #[serde(default)]
    head_ref_name: String,
    head_repository_owner: Option<Login>,
    #[serde(default)]
    base_ref_name: String,
    #[serde(default)]
    is_cross_repository: bool,
    #[serde(default)]
    is_draft: bool,
    #[serde(default)]
    updated_at: String,
    status_check_rollup: Option<Vec<RawCheck>>,
    #[serde(default)]
    body: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    created_at: String,
    #[serde(default)]
    changed_files: u64,
    #[serde(default)]
    files: Vec<RawFile>,
    #[serde(default)]
    comments: Vec<RawComment>,
    #[serde(default)]
    reviews: Vec<RawReview>,
}

impl From<RawPull> for Pull {
    fn from(p: RawPull) -> Self {
        let states: Vec<CheckState> = p.status_check_rollup.iter().flatten().map(RawCheck::state).collect();
        let worst = [CheckState::Failed, CheckState::Pending, CheckState::Passed].into_iter().find(|s| states.contains(s));
        Self {
            number: p.number,
            title: p.title,
            author: login(p.author),
            head: if p.is_cross_repository { format!("{}:{}", login(p.head_repository_owner), p.head_ref_name) } else { p.head_ref_name },
            base: p.base_ref_name,
            draft: p.is_draft,
            updated_at: p.updated_at,
            checks: worst,
        }
    }
}

/// Of GitHub Actions and applications (`name`, `status`, `conclusion`), or of the older
/// commit statuses (`context`, `state`).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawCheck {
    name: Option<String>,
    workflow_name: Option<String>,
    status: Option<String>,
    conclusion: Option<String>,
    context: Option<String>,
    state: Option<String>,
}

impl RawCheck {
    /// Sorted as `gh pr checks` does.
    fn state(&self) -> CheckState {
        let result = match (&self.state, self.status.as_deref()) {
            (Some(s), _) => s.as_str(),
            (None, Some("COMPLETED")) => self.conclusion.as_deref().unwrap_or_default(),
            _ => "",
        };
        match result {
            "SUCCESS" | "NEUTRAL" | "SKIPPED" => CheckState::Passed,
            "FAILURE" | "ERROR" | "CANCELLED" | "TIMED_OUT" | "ACTION_REQUIRED" | "STARTUP_FAILURE" => CheckState::Failed,
            _ => CheckState::Pending,
        }
    }
}

impl From<&RawCheck> for Check {
    fn from(c: &RawCheck) -> Self {
        let name = c.name.clone().or_else(|| c.context.clone()).unwrap_or_default();
        let name = match c.workflow_name.as_deref() {
            Some(w) if !w.is_empty() => format!("{w} / {name}"),
            _ => name,
        };
        Self { name, state: c.state() }
    }
}

#[derive(Deserialize)]
struct RawFile {
    path: String,
    #[serde(default)]
    additions: u64,
    #[serde(default)]
    deletions: u64,
}

impl From<RawFile> for PullFile {
    fn from(f: RawFile) -> Self {
        Self { path: f.path, added: f.additions, removed: f.deletions }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawComment {
    author: Option<Login>,
    #[serde(default)]
    body: String,
    #[serde(default)]
    created_at: String,
}

impl From<RawComment> for Remark {
    fn from(c: RawComment) -> Self {
        let (kind, author) = (RemarkKind::Comment, login(c.author));
        Self { kind, author, date: c.created_at, body: c.body, state: None, path: None, line: None }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawReview {
    author: Option<Login>,
    #[serde(default)]
    body: String,
    submitted_at: Option<String>,
    #[serde(default)]
    state: String,
}

impl RawReview {
    fn remark(self) -> Option<Remark> {
        // Only holds comments on lines, or is not sent yet.
        if (self.state == "COMMENTED" && self.body.is_empty()) || self.state == "PENDING" {
            return None;
        }
        Some(Remark {
            kind: RemarkKind::Review,
            author: login(self.author),
            date: self.submitted_at.unwrap_or_default(),
            body: self.body,
            state: Some(self.state),
            path: None,
            line: None,
        })
    }
}

#[derive(Deserialize)]
struct RawLabel {
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawIssue {
    number: u64,
    title: String,
    author: Option<Login>,
    #[serde(default)]
    labels: Vec<RawLabel>,
    #[serde(default)]
    updated_at: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    created_at: String,
    #[serde(default)]
    comments: Vec<RawComment>,
}

impl From<RawIssue> for Issue {
    fn from(i: RawIssue) -> Self {
        Self {
            number: i.number,
            title: i.title,
            author: login(i.author),
            labels: i.labels.into_iter().map(|l| l.name).collect(),
            updated_at: i.updated_at,
        }
    }
}

/// The last ones, oldest first, and how many are left out.
fn last(mut remarks: Vec<Remark>) -> (Vec<Remark>, usize) {
    // All in UTC, written the same way.
    remarks.sort_by(|a, b| a.date.cmp(&b.date));
    let older = remarks.len().saturating_sub(REMARKS);
    remarks.drain(..older);
    (remarks, older)
}

// --- Patches ---

fn split_files(patch: &str) -> Vec<PullDiff> {
    let mut parts: Vec<String> = Vec::new();
    for line in patch.split_inclusive('\n') {
        // Lines of a file start with " ", "+", "-" or "\\".
        if line.starts_with("diff --git ") {
            parts.push(String::new());
        }
        if let Some(p) = parts.last_mut() {
            p.push_str(line);
        }
    }
    parts.iter().filter_map(|p| file_changes(p)).collect()
}

/// The patch of one file. Its names are on several lines, some of them missing: the first
/// one cannot be cut for sure when a name holds " b/".
fn file_changes(patch: &str) -> Option<PullDiff> {
    let (mut from, mut to, mut renamed) = (None, None, false);
    let side = |name: &str, prefix: &str| unquoted(name.strip_suffix('\t').unwrap_or(name)).strip_prefix(prefix).map(str::to_owned);
    let mut lines = patch.lines();
    let first = lines.next()?.strip_prefix("diff --git ")?;
    for line in lines.take_while(|l| !l.starts_with("@@ ")) {
        if let Some(n) = line.strip_prefix("rename from ") {
            (from, renamed) = (Some(unquoted(n)), true);
        } else if let Some(n) = line.strip_prefix("rename to ") {
            to = Some(unquoted(n));
        } else if let Some(n) = line.strip_prefix("--- ") {
            from = from.or_else(|| side(n, "a/"));
        } else if let Some(n) = line.strip_prefix("+++ ") {
            to = to.or_else(|| side(n, "b/"));
        }
    }
    let path = to.or_else(|| from.clone()).or_else(|| {
        // Binary or empty: both names are the same, "a/x b/x".
        let second = first.get(first.len() / 2 + 1..)?;
        side(second, "b/")
    })?;
    let changes = parse_patch(&path, patch);
    let kind = match () {
        () if renamed => ChangeKind::Renamed,
        () if changes.diff.created => ChangeKind::Added,
        () if changes.deleted => ChangeKind::Deleted,
        () => ChangeKind::Modified,
    };
    let old = from.filter(|_| renamed);
    Some(PullDiff { file: Change::new(&path, old.as_deref(), kind), changes })
}

/// Git writes the names that are not plain ASCII between quotes, as in C.
fn unquoted(name: &str) -> String {
    let Some(inner) = name.strip_prefix('"').and_then(|n| n.strip_suffix('"')) else { return name.to_owned() };
    let mut out: Vec<u8> = Vec::new();
    let mut bytes = inner.bytes().peekable();
    while let Some(b) = bytes.next() {
        if b != b'\\' {
            out.push(b);
            continue;
        }
        match bytes.next() {
            Some(d @ b'0'..=b'7') => {
                let mut n = u32::from(d - b'0');
                for _ in 0..2 {
                    if let Some(d) = bytes.next_if(|b| (b'0'..=b'7').contains(b)) {
                        n = n * 8 + u32::from(d - b'0');
                    }
                }
                out.push(n as u8);
            }
            Some(b't') => out.push(b'\t'),
            Some(b'n') => out.push(b'\n'),
            Some(b'r') => out.push(b'\r'),
            Some(b'a') => out.push(7),
            Some(b'b') => out.push(8),
            Some(b'v') => out.push(11),
            Some(b'f') => out.push(12),
            Some(c) => out.push(c),
            None => {}
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::OnceLock;

    use super::super::tests::{commit, git, repo, write};
    use super::*;

    /// A program that stands for `gh` (fake_gh.rs), made once: the tests never reach GitHub.
    fn fake() -> &'static Path {
        static EXE: OnceLock<PathBuf> = OnceLock::new();
        EXE.get_or_init(|| {
            let dir = std::env::temp_dir().join("kryn-fake-gh");
            std::fs::create_dir_all(&dir).unwrap();
            let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/git/github/fake_gh.rs");
            let exe = dir.join("gh.exe");
            let out = Command::new("rustc").arg("--edition=2021").arg("-o").arg(&exe).arg(source).output().unwrap();
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            exe
        })
    }

    /// A project whose `origin` is on GitHub, and the folder of its own fake `gh`.
    struct Setup {
        _tmp: [tempfile::TempDir; 2],
        gh: PathBuf,
        repo: Repo,
    }

    impl Setup {
        fn new() -> Self {
            let (tmp, d) = repo();
            write(&d, "a.txt", "1\n");
            git(&d, &["add", "-A"]);
            commit(&d, "init");
            git(&d, &["remote", "add", "origin", "https://github.com/me/app.git"]);
            let bin = tempfile::tempdir().unwrap();
            let gh = bin.path().to_owned();
            std::fs::copy(fake(), gh.join("gh.exe")).unwrap();
            Self { _tmp: [tmp, bin], gh, repo: Repo::open(&d).unwrap() }
        }

        fn answer(&self, name: &str, text: &str) {
            std::fs::write(self.gh.join(name), text).unwrap();
        }

        fn github(&self) -> Github<'_> {
            self.on("me/app")
        }

        fn on(&self, name: &str) -> Github<'_> {
            Github::new(Gh { program: self.gh.join("gh.exe") }, &self.repo, name).unwrap()
        }

        /// Each call: its arguments, one by line, then its standard input.
        fn calls(&self) -> Vec<String> {
            let log = std::fs::read_to_string(self.gh.join("calls.log")).unwrap_or_default();
            log.split_terminator('\0').map(str::to_owned).collect()
        }

        /// As after a `git push` of this branch.
        fn sent(&self, remote: &str, branch: &str) {
            git(&self.repo.top, &["update-ref", &format!("refs/remotes/{remote}/{branch}"), "HEAD"]);
        }

        fn change(&self, text: &str) {
            write(&self.repo.top, "a.txt", text);
            git(&self.repo.top, &["add", "-A"]);
            commit(&self.repo.top, text);
        }
    }

    #[test]
    fn github_addresses() {
        for url in [
            "https://github.com/me/app.git",
            "https://user:secret@github.com/me/app",
            "https://www.GitHub.com/me/app/",
            "git@github.com:me/app.git",
            "github.com:me/app",
            "ssh://git@github.com/me/app.git",
            "ssh://git@ssh.github.com:443/me/app.git",
        ] {
            assert_eq!(repository(url).as_deref(), Some("me/app"), "{url}");
        }
        for url in [
            "https://gitlab.com/me/app.git",
            "https://github.com.evil.org/me/app",
            "https://evil.org/github.com/me/app",
            "file:///github.com/me/app",
            "C:/repos/app",
            "../app",
            "https://github.com/me",
            "https://github.com/me/app/pulls",
            "https://github.com/me/..",
            "https://github.com/me/a?b=1",
        ] {
            assert_eq!(repository(url), None, "{url}");
        }
    }

    #[test]
    fn github_repositories_of_a_project() {
        let s = Setup::new();
        let d = &s.repo.top;
        git(d, &["remote", "add", "backup", "https://gitlab.com/me/app.git"]);
        git(d, &["remote", "add", "upstream", "git@github.com:team/app.git"]);
        git(d, &["remote", "add", "again", "https://github.com/Me/App"]);
        assert_eq!(repositories(&s.repo).unwrap(), ["team/app", "me/app"]);
        let gh = || Gh { program: s.gh.join("gh.exe") };
        // Only those of the project can be asked.
        assert!(Github::new(gh(), &s.repo, "other/app").is_err());
        for name in ["origin", "upstream", "again"] {
            git(d, &["remote", "remove", name]);
        }
        assert!(repositories(&s.repo).unwrap_err().to_string().contains("no remote on github.com"));
        assert!(s.calls().is_empty());
    }

    const PULL: &str = r#"{"number":7,"title":"-x <b>","author":{"login":"ann","is_bot":false},"headRefName":"fix","headRepositoryOwner":{"login":"ann"},
        "baseRefName":"main","isCrossRepository":true,"isDraft":true,"updatedAt":"2026-12-20T10:00:00Z","statusCheckRollup":CHECKS}"#;

    #[test]
    fn github_lists_pull_requests() {
        let s = Setup::new();
        let ok = r#"{"__typename":"CheckRun","name":"build","workflowName":"CI","status":"COMPLETED","conclusion":"SUCCESS"}"#;
        let skipped = r#"{"__typename":"CheckRun","name":"docs","workflowName":"","status":"COMPLETED","conclusion":"SKIPPED"}"#;
        let running = r#"{"__typename":"CheckRun","name":"test","workflowName":"CI","status":"IN_PROGRESS","conclusion":""}"#;
        let old = r#"{"__typename":"StatusContext","context":"ci/old","state":"FAILURE"}"#;
        let with = |checks: &str| PULL.replace("CHECKS", checks);
        let list = [
            with("[]"),
            with("null"),
            with(&format!("[{ok},{skipped}]")),
            with(&format!("[{ok},{running}]")),
            with(&format!("[{running},{old}]")),
        ];
        s.answer("pr-list", &format!("[{}]", list.join(",")));
        let got = s.github().pulls().unwrap();
        assert!(!got.more);
        let checks: Vec<_> = got.items.iter().map(|p| p.checks).collect();
        assert_eq!(checks, [None, None, Some(CheckState::Passed), Some(CheckState::Pending), Some(CheckState::Failed)]);
        let p = &got.items[0];
        assert_eq!((p.number, p.title.as_str(), p.author.as_str(), p.head.as_str(), p.draft), (7, "-x <b>", "ann", "ann:fix", true));
        assert!(s.calls()[0].starts_with("pr\nlist\n--repo=github.com/me/app\n--state=open\n--limit=51\n--json="), "{:?}", s.calls());

        s.answer("pr-list", &format!("[{}]", vec![with("[]"); 51].join(",")));
        let got = s.github().pulls().unwrap();
        assert_eq!((got.items.len(), got.more), (50, true));
    }

    #[test]
    fn github_pull_request_in_detail() {
        let s = Setup::new();
        let more = r#","body":"Hello","state":"OPEN","url":"https://evil.org","createdAt":"2026-12-01T00:00:00Z","changedFiles":1,
            "files":[{"path":"a.txt","additions":2,"deletions":1}],
            "comments":[{"author":{"login":"bob"},"body":"third","createdAt":"2026-12-05T00:00:00Z"}],
            "reviews":[{"author":{"login":"eve"},"body":"first","submittedAt":"2026-12-03T00:00:00Z","state":"CHANGES_REQUESTED"},
                       {"author":null,"body":"","submittedAt":"2026-12-03T00:00:01Z","state":"COMMENTED"},
                       {"author":null,"body":"","submittedAt":"2026-12-06T00:00:01Z","state":"APPROVED"},
                       {"author":{"login":"me"},"body":"draft","submittedAt":null,"state":"PENDING"}]}"#;
        let check = r#"[{"name":"build","workflowName":"CI","status":"COMPLETED","conclusion":"FAILURE"}]"#;
        s.answer("pr-view", &format!("{}{more}", PULL.replace("CHECKS", check).trim_end_matches('}')));
        s.answer("api", r#"[{"author":"eve","body":"second","date":"2026-12-04T00:00:00Z","path":"a.txt","line":3},
                            {"author":null,"body":"zero","date":"2026-12-02T00:00:00Z","path":"a.txt","line":null}]"#);
        let d = s.github().pull(7).unwrap();
        let said: Vec<_> = d.remarks.iter().map(|r| (r.author.as_str(), r.body.as_str(), r.kind)).collect();
        use RemarkKind::*;
        assert_eq!(
            said,
            [("ghost", "zero", Line), ("eve", "first", Review), ("eve", "second", Line), ("bob", "third", Comment), ("ghost", "", Review)]
        );
        assert_eq!((d.older, d.lines_cut, d.lines_error.as_deref()), (0, false, None));
        assert_eq!(d.checks, [Check { name: "CI / build".into(), state: CheckState::Failed }]);
        // Not the address in the answer.
        assert_eq!(d.url, "https://github.com/me/app/pull/7");
        assert_eq!(d.files, [PullFile { path: "a.txt".into(), added: 2, removed: 1 }]);
        assert!(s.calls()[1].starts_with("api\n--method=GET\n--hostname=github.com\nrepos/me/app/pulls/7/comments?"));

        // The rest is shown, and the failure is said.
        s.answer("api.err", "1\nHTTP 502");
        let d = s.github().pull(7).unwrap();
        assert_eq!(d.remarks.len(), 3);
        assert!(d.lines_error.unwrap().contains("HTTP 502"));
    }

    #[test]
    fn github_keeps_the_last_comments() {
        let remark = |i: usize| Remark {
            kind: RemarkKind::Comment,
            author: "a".into(),
            date: format!("2026-01-01T00:{i:03}"),
            body: i.to_string(),
            state: None,
            path: None,
            line: None,
        };
        let (kept, older) = last((0..130).rev().map(remark).collect());
        assert_eq!((kept.len(), older, kept[0].body.as_str(), kept[99].body.as_str()), (100, 30, "30", "129"));
    }

    #[test]
    fn github_changes_of_each_file() {
        let patch = "diff --git a/a b/x.txt b/a b/x.txt\nindex 1..2 100644\n--- a/a b/x.txt\t\n+++ b/a b/x.txt\t\n@@ -1,2 +1,3 @@\n one\n---- old\n++++ new\n+diff --git a/no b/no\n\
            diff --git a/old.rs b/new.rs\nsimilarity index 90%\nrename from old.rs\nrename to new.rs\n--- a/old.rs\n+++ b/new.rs\n@@ -5 +5 @@ fn x\n-a\n+b\n\
            diff --git \"a/\\303\\251.txt\" \"b/\\303\\251.txt\"\nnew file mode 100644\n--- /dev/null\n+++ \"b/\\303\\251.txt\"\n@@ -0,0 +1 @@\n+x\n\\ No newline at end of file\n\
            diff --git a/gone b/gone\ndeleted file mode 100644\n--- a/gone\n+++ /dev/null\n@@ -1 +0,0 @@\n-x\n\
            diff --git a/i.png b/i.png\nindex 1..2 100644\nBinary files a/i.png and b/i.png differ\n\
            diff --git a/run.sh b/run.sh\nold mode 100644\nnew mode 100755\n";
        let s = Setup::new();
        s.answer("pr-diff", patch);
        let files = s.github().pull_diff(7).unwrap();
        let seen: Vec<_> = files
            .iter()
            .map(|f| (f.file.path.as_str(), f.file.kind, f.changes.diff.added, f.changes.diff.removed, f.changes.binary))
            .collect();
        use ChangeKind::*;
        assert_eq!(
            seen,
            [
                ("a b/x.txt", Modified, 2, 1, false),
                ("new.rs", Renamed, 1, 1, false),
                ("é.txt", Added, 1, 0, false),
                ("gone", Deleted, 0, 1, false),
                ("i.png", Modified, 0, 0, true),
                ("run.sh", Modified, 0, 0, false),
            ]
        );
        assert_eq!(files[1].file.old_path.as_deref(), Some("old.rs"));
        assert_eq!(files[5].changes.mode.as_deref(), Some("100644 → 100755"));
    }

    fn new_pull(head: &str, unsent: u32) -> NewPull {
        NewPull { title: "--web $(x) \"é\"".into(), body: "--draft\nligne é".into(), base: "main".into(), draft: true, head: head.into(), unsent }
    }

    #[test]
    fn github_creates_a_pull_request_once_the_branch_is_sent() {
        let s = Setup::new();
        s.answer("repo-view", r#"{"defaultBranchRef":{"name":"main"}}"#);
        s.answer("pr-list-head", "[]");
        s.answer("pr-create", "https://github.com/me/app/pull/12\n");
        s.sent("origin", "main");
        git(&s.repo.top, &["switch", "-q", "-c", "work"]);
        s.change("2");
        let g = s.github();

        // Never sent: refused, and nothing is asked to gh.
        let p = g.proposal().unwrap();
        assert_eq!((p.branch.as_str(), p.head, p.base.as_str(), p.unsent, p.existing), ("work", None, "main", 1, None));
        assert!(g.create(&new_pull("work", 1)).unwrap_err().to_string().contains("not on GitHub yet"));

        s.sent("origin", "work");
        s.change("3");
        let p = g.proposal().unwrap();
        assert_eq!((p.head.as_deref(), p.from.as_deref(), p.unsent), (Some("work"), Some("me/app"), 1));
        // Not what was shown.
        for wrong in [new_pull("work", 0), new_pull("other", 1)] {
            assert!(g.create(&wrong).unwrap_err().to_string().contains("has changed since"));
        }
        for (title, base) in [("", "main"), ("a\nb", "main"), ("a", ""), ("a", "work"), ("a", "x y")] {
            assert!(g.create(&NewPull { title: title.into(), base: base.into(), ..new_pull("work", 1) }).is_err(), "{title} {base}");
        }
        assert!(!s.calls().iter().any(|c| c.starts_with("pr\ncreate")));

        assert_eq!(g.create(&new_pull("work", 1)).unwrap(), Created { number: 12, existed: false });
        // Each value stays in its argument, the description goes through the standard input.
        assert_eq!(
            s.calls().last().unwrap(),
            "pr\ncreate\n--repo=github.com/me/app\n--head=work\n--base=main\n--title=--web $(x) \"é\"\n--body-file=-\n--draft\n<<\n--draft\nligne é"
        );

        // One is there: it is given instead.
        s.answer("pr-list-head", r#"[{"number":3,"headRepositoryOwner":{"login":"someone"}},{"number":9,"headRepositoryOwner":{"login":"Me"}}]"#);
        let before = s.calls().iter().filter(|c| c.starts_with("pr\ncreate")).count();
        assert_eq!(g.proposal().unwrap().existing, Some(9));
        assert_eq!(g.create(&new_pull("work", 1)).unwrap(), Created { number: 9, existed: true });
        assert_eq!(s.calls().iter().filter(|c| c.starts_with("pr\ncreate")).count(), before);
    }

    #[test]
    fn github_pull_request_from_a_fork() {
        let s = Setup::new();
        let d = &s.repo.top;
        git(d, &["remote", "add", "upstream", "https://github.com/team/app"]);
        git(d, &["switch", "-q", "-c", "work"]);
        // Followed under another name.
        s.sent("origin", "their-name");
        for (key, value) in [("branch.work.remote", "origin"), ("branch.work.merge", "refs/heads/their-name"), ("push.default", "upstream")] {
            git(d, &["config", key, value]);
        }
        s.answer("repo-view", r#"{"defaultBranchRef":{"name":"trunk"}}"#);
        s.answer("pr-list-head", "[]");
        let p = s.on("team/app").proposal().unwrap();
        assert_eq!((p.head.as_deref(), p.from.as_deref(), p.base.as_str(), p.unsent), (Some("me:their-name"), Some("me/app"), "trunk", 0));
        assert!(s.calls()[0].contains("\n--head=their-name\n"), "{:?}", s.calls());
    }

    #[test]
    fn github_issues() {
        let s = Setup::new();
        let issue = r#"{"number":4,"title":"Crash","author":{"login":"ann"},"labels":[{"name":"bug","color":"f00"}],"updatedAt":"2026-12-20T10:00:00Z"MORE}"#;
        s.answer("issue-list", &format!("[{}]", issue.replace("MORE", "")));
        s.answer(
            "issue-view",
            &issue.replace("MORE", r#","body":"It crashes","state":"OPEN","createdAt":"2026-12-01T00:00:00Z","comments":[{"author":{"login":"bob"},"body":"Same","createdAt":"2026-12-02T00:00:00Z"}]"#),
        );
        let list = s.github().issues().unwrap();
        assert_eq!((list.items[0].title.as_str(), &list.items[0].labels), ("Crash", &vec!["bug".to_owned()]));
        let d = s.github().issue(4).unwrap();
        assert_eq!((d.body.as_str(), d.remarks[0].body.as_str(), d.url.as_str()), ("It crashes", "Same", "https://github.com/me/app/issues/4"));
    }

    #[test]
    fn github_errors_say_what_to_do() {
        let s = Setup::new();
        for (answer, expected) in [
            ("4\nTo get started with GitHub CLI, please run:  gh auth login", "run gh auth login in a terminal"),
            ("1\nHTTP 401: Bad credentials (https://api.github.com/graphql)", "run gh auth login in a terminal"),
            ("1\nGraphQL: Could not resolve to a Repository with the name 'me/app'. (repository)", "cannot see it"),
            ("1\nerror connecting to api.github.com", "GitHub answered: error connecting to api.github.com"),
        ] {
            s.answer("pr-list.err", answer);
            let e = s.github().pulls().unwrap_err().to_string();
            assert!(e.contains(expected), "{e}");
        }
        s.answer("issue-list", "not json");
        assert!(s.github().issues().unwrap_err().to_string().contains("unexpected answer"));
        let missing = Github::new(Gh { program: s.gh.join("none.exe") }, &s.repo, "me/app").unwrap();
        assert!(missing.pulls().unwrap_err().to_string().contains("could not be run"));
    }

    #[test]
    fn github_answers_are_limited() {
        let s = Setup::new();
        s.answer("pr-diff", &"x".repeat(MAX_OUTPUT as usize + 10));
        assert!(s.github().pull_diff(1).unwrap_err().to_string().contains("too large"));
    }
}
