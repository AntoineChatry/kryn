//! Permission decision for tool calls (docs/DESIGN.md §4.7).
//!
//! `decide` is pure: it looks at what the action would do, never at what the model
//! says about it. Paths are validated before (see `paths.rs`): nothing outside the
//! project reaches this point.
//!
//! These are control points, not isolation: an allowed command runs with the user's
//! rights.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::sessions::json_col;
use crate::storage::Db;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Risk {
    Read,
    Write,
    Execute,
    /// Hard to undo or with effects beyond the files: commit, deletion, protected files.
    Critical,
}

impl Risk {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::Execute => "execute",
            Self::Critical => "critical",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PermissionLevel {
    ReadOnly,
    Confirm,
    /// Ordinary files change without asking, the rest is as in `Confirm`.
    Edits,
    /// As `Edits`, and a model answers for the ordinary commands (see `review.rs`).
    Auto,
    Autonomous,
}

impl PermissionLevel {
    /// As kept in the databases.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReadOnly => "readonly",
            Self::Confirm => "confirm",
            Self::Edits => "edits",
            Self::Auto => "auto",
            Self::Autonomous => "autonomous",
        }
    }

    /// Unknown value (newer version): the safest one.
    pub fn parse(s: &str) -> Self {
        match s {
            "confirm" => Self::Confirm,
            "edits" => Self::Edits,
            "auto" => Self::Auto,
            "autonomous" => Self::Autonomous,
            _ => Self::ReadOnly,
        }
    }
}

/// Permissions granted by the user for one project.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProjectPolicy {
    /// Allowed commands, split into words. The whole command must be the same: allowing
    /// `cargo test` by its beginning would allow `cargo test --config …`, which runs anything.
    pub allowed_commands: Vec<Vec<String>>,
    /// Folder of the Git hooks, if the repository keeps them among its files.
    pub hooks: Option<PathBuf>,
    /// Folders of `.kryn/project.toml` inside the project, placed first in PATH: a program
    /// written there would run in place of an allowed one.
    pub program_folders: Vec<PathBuf>,
}

impl ProjectPolicy {
    /// `root`: folder the session works in.
    pub fn load(db: &Db, project_id: i64, root: &Path) -> Result<Self> {
        Ok(Self {
            allowed_commands: allowed_commands(db, project_id)?.into_iter().map(|c| c.command).collect(),
            hooks: crate::git::hooks_folder(root),
            program_folders: crate::project_file::protected_folders(db, project_id)?,
        })
    }
}

/// A command the agents run without asking, at the Autonomous level only.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AllowedCommand {
    pub id: i64,
    pub command: Vec<String>,
}

pub fn allowed_commands(db: &Db, project_id: i64) -> Result<Vec<AllowedCommand>> {
    let conn = db.conn()?;
    let mut st = conn.prepare("SELECT id, command FROM allowed_commands WHERE project_id = ?1 ORDER BY id")?;
    let rows = st.query_map([project_id], |r| Ok(AllowedCommand { id: r.get(0)?, command: json_col(1, &r.get::<_, String>(1)?)? }))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn allow_command(db: &Db, project_id: i64, argv: &[String]) -> Result<()> {
    db.conn()?.execute(
        "INSERT OR IGNORE INTO allowed_commands (project_id, command) VALUES (?1, ?2)",
        (project_id, serde_json::to_string(argv)?),
    )?;
    Ok(())
}

pub fn forget_command(db: &Db, id: i64) -> Result<()> {
    db.conn()?.execute("DELETE FROM allowed_commands WHERE id = ?1", [id])?;
    Ok(())
}

/// What the action acts on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Target<'a> {
    /// A file or folder, as a canonical path relative to the project root, or whole in an added folder.
    Path(&'a Path),
    /// Same, for the content of a file that usually holds secrets (see `sensitive.rs`).
    Secret(&'a Path),
    /// A file that goes from the first path to the second.
    Move(&'a Path, &'a Path),
    /// Program and arguments, without a shell.
    Command(&'a [String]),
    /// A tool of an MCP server: what it really does is not known.
    External,
    /// An agent that works with another model server.
    Elsewhere,
    /// The page of the web preview.
    Page,
    /// Same, to act in it.
    PageAct,
    /// A page of the web.
    Web,
    /// The service that searches the web.
    Search,
    Other,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Decision {
    Allow,
    Ask { reason: String },
    Deny { reason: String },
}

/// Writing in these folders gives more than a file change: `.git` holds hooks that git
/// executes, `.kryn` holds the project's own permissions and instructions, those of the
/// editors and of other agents hold commands they run by themselves, `.cargo` the programs cargo uses. Some repositories keep their hooks among their files: the usual names, or `hooks`.
fn is_protected(rel: &Path, policy: &ProjectPolicy) -> bool {
    const NAMES: &[&str] = &[
        ".git", ".kryn", ".husky", ".githooks", ".vscode", ".vs", ".idea", ".zed", ".cursor", ".agents", ".claude", ".codex", ".gemini",
        ".mcp.json", ".cargo",
    ];
    let under = |folder: &Path| {
        let mut parts = rel.components();
        folder.components().all(|a| parts.next().is_some_and(|b| a.as_os_str().eq_ignore_ascii_case(b.as_os_str())))
    };
    policy.hooks.as_deref().is_some_and(under)
        || policy.program_folders.iter().any(|f| under(f))
        || rel.components().any(|c| NAMES.iter().any(|n| c.as_os_str().eq_ignore_ascii_case(n)))
}

/// In a folder that the user added to the project: Git does not follow it.
fn is_outside(target: Target<'_>) -> bool {
    match target {
        Target::Path(p) => p.is_absolute(),
        Target::Move(from, to) => from.is_absolute() || to.is_absolute(),
        _ => false,
    }
}

/// Risk of an action on its target: writing in a protected folder is critical.
pub fn effective_risk(policy: &ProjectPolicy, risk: Risk, target: Target<'_>) -> Risk {
    match (risk, target) {
        (Risk::Write, Target::Path(p) | Target::Secret(p)) if is_protected(p, policy) => Risk::Critical,
        (Risk::Write, Target::Move(from, to)) if is_protected(from, policy) || is_protected(to, policy) => Risk::Critical,
        _ => risk,
    }
}

pub fn decide(level: PermissionLevel, policy: &ProjectPolicy, risk: Risk, target: Target<'_>) -> Decision {
    use PermissionLevel::*;
    let ask = |r: &str| Decision::Ask { reason: r.into() };
    match (level, effective_risk(policy, risk, target)) {
        (_, Risk::Read) if matches!(target, Target::Secret(_)) => {
            ask("This file probably contains secrets.")
        }
        (_, Risk::Read) if target == Target::Elsewhere => ask("This agent works with another model server."),
        (_, Risk::Read) if target == Target::Page => ask("The page may show personal data."),
        (_, Risk::Read) if target == Target::Web => ask("The address is sent to its site, with all that it holds."),
        (_, Risk::Read) if target == Target::Search => ask("The search is sent to an outside service."),
        (_, Risk::Read) => Decision::Allow,
        (ReadOnly, _) => Decision::Deny { reason: "The session is read-only.".into() },
        (_, Risk::Write) if matches!(target, Target::Secret(_)) => {
            ask("Change to a file that probably contains secrets.")
        }
        (_, _) if target == Target::External => ask("Tool of an MCP server: Kryn does not know what it really does."),
        (_, _) if target == Target::PageAct => ask("An action in a page can have real effects."),
        (_, Risk::Critical) => ask("Critical action: always confirmed."),
        (_, Risk::Write) if is_outside(target) => ask("File outside the project: always confirmed."),
        (Confirm, Risk::Write) => ask("File change."),
        // At the Auto level, `review` then looks at the question.
        (Confirm | Edits | Auto, Risk::Execute) => ask("Runs with your own rights."),
        (Edits | Auto | Autonomous, Risk::Write) => match target {
            Target::Path(_) | Target::Move(..) => Decision::Allow,
            _ => ask("Write whose target is not a file of the project."),
        },
        (Autonomous, Risk::Execute) => match target {
            Target::Command(argv)
                if policy.allowed_commands.iter().any(|p| !p.is_empty() && argv == p.as_slice()) =>
            {
                Decision::Allow
            }
            _ => ask("Command not in the allowed list of the project."),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Clone, Copy, PartialEq)]
    enum D {
        Allow,
        Ask,
        Deny,
    }
    use PermissionLevel::*;
    use D::*;

    fn run(level: PermissionLevel, risk: Risk, target: Target<'_>) -> D {
        let policy = ProjectPolicy {
            allowed_commands: vec![vec!["cargo".into(), "test".into()], vec![]],
            hooks: Some("my/Hooks".into()),
            program_folders: vec!["tools/Bin".into()],
        };
        match decide(level, &policy, risk, target) {
            Decision::Allow => Allow,
            Decision::Ask { .. } => Ask,
            Decision::Deny { .. } => Deny,
        }
    }

    fn argv(s: &str) -> Vec<String> {
        s.split(' ').map(str::to_owned).collect()
    }

    #[test]
    fn writing_a_secret_file_says_so() {
        for level in [Confirm, Edits, Autonomous] {
            let d = decide(level, &ProjectPolicy::default(), Risk::Write, Target::Secret(Path::new(".env")));
            assert!(matches!(d, Decision::Ask { reason } if reason.contains("secrets")));
        }
    }

    #[test]
    fn acting_in_a_page_is_always_asked() {
        assert_eq!([ReadOnly, Confirm, Edits, Autonomous].map(|l| run(l, Risk::Execute, Target::PageAct)), [Deny, Ask, Ask, Ask]);
    }

    /// Every level × risk × kind of target.
    #[test]
    fn full_table() {
        let file = Target::Path(Path::new("src/a.rs"));
        let hook = Target::Path(Path::new("vendor/.GIT/hooks/pre-commit"));
        let rules = Target::Path(Path::new(".kryn/project.toml"));
        let (ok, ko) = (argv("cargo test"), argv("cargo publish"));
        let (ok, ko) = (Target::Command(&ok), Target::Command(&ko));
        let (a, b, git) = (Path::new("src/a.rs"), Path::new("b.rs"), Path::new(".git/hooks/pre-commit"));
        let (moved, into_git, out_of_git) = (Target::Move(a, b), Target::Move(a, git), Target::Move(git, b));
        let o = Target::Other;
        let env = Target::Secret(Path::new(".env"));
        let git_config = Target::Secret(Path::new(".git/config"));

        //                 target  ReadOnly Confirm Edits Autonomous
        let table = [
            (Risk::Read, file, [Allow, Allow, Allow, Allow]),
            (Risk::Read, hook, [Allow, Allow, Allow, Allow]),
            (Risk::Read, rules, [Allow, Allow, Allow, Allow]),
            (Risk::Read, ok, [Allow, Allow, Allow, Allow]),
            (Risk::Read, ko, [Allow, Allow, Allow, Allow]),
            (Risk::Read, o, [Allow, Allow, Allow, Allow]),
            (Risk::Read, Target::Elsewhere, [Ask, Ask, Ask, Ask]),
            (Risk::Read, Target::Web, [Ask, Ask, Ask, Ask]),
            (Risk::Read, Target::Search, [Ask, Ask, Ask, Ask]),
            (Risk::Read, env, [Ask, Ask, Ask, Ask]),
            (Risk::Read, git_config, [Ask, Ask, Ask, Ask]),
            (Risk::Write, env, [Deny, Ask, Ask, Ask]),
            (Risk::Write, git_config, [Deny, Ask, Ask, Ask]),
            (Risk::Execute, env, [Deny, Ask, Ask, Ask]),
            (Risk::Execute, git_config, [Deny, Ask, Ask, Ask]),
            (Risk::Critical, env, [Deny, Ask, Ask, Ask]),
            (Risk::Critical, git_config, [Deny, Ask, Ask, Ask]),
            (Risk::Write, file, [Deny, Ask, Allow, Allow]),
            (Risk::Write, hook, [Deny, Ask, Ask, Ask]),
            (Risk::Write, moved, [Deny, Ask, Allow, Allow]),
            (Risk::Write, into_git, [Deny, Ask, Ask, Ask]),
            (Risk::Write, out_of_git, [Deny, Ask, Ask, Ask]),
            (Risk::Write, rules, [Deny, Ask, Ask, Ask]),
            (Risk::Write, ok, [Deny, Ask, Ask, Ask]),
            (Risk::Write, ko, [Deny, Ask, Ask, Ask]),
            (Risk::Write, o, [Deny, Ask, Ask, Ask]),
            (Risk::Execute, file, [Deny, Ask, Ask, Ask]),
            (Risk::Execute, hook, [Deny, Ask, Ask, Ask]),
            (Risk::Execute, rules, [Deny, Ask, Ask, Ask]),
            (Risk::Execute, ok, [Deny, Ask, Ask, Allow]),
            (Risk::Execute, ko, [Deny, Ask, Ask, Ask]),
            (Risk::Execute, o, [Deny, Ask, Ask, Ask]),
            (Risk::Critical, file, [Deny, Ask, Ask, Ask]),
            (Risk::Critical, hook, [Deny, Ask, Ask, Ask]),
            (Risk::Critical, rules, [Deny, Ask, Ask, Ask]),
            (Risk::Critical, ok, [Deny, Ask, Ask, Ask]),
            (Risk::Critical, ko, [Deny, Ask, Ask, Ask]),
            (Risk::Critical, o, [Deny, Ask, Ask, Ask]),
        ];
        for (risk, target, expected) in table {
            for (level, want) in [ReadOnly, Confirm, Edits, Autonomous].into_iter().zip(expected) {
                assert_eq!(run(level, risk, target), want, "{level:?} {risk:?} {target:?}");
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_change_outside_the_project_is_always_asked() {
        let (inside, outside) = (Path::new("a.txt"), Path::new(r"\\NAS\file\a.txt"));
        for target in [Target::Path(outside), Target::Move(inside, outside), Target::Move(outside, inside)] {
            assert_eq!([ReadOnly, Confirm, Edits, Autonomous].map(|l| run(l, Risk::Write, target)), [Deny, Ask, Ask, Ask], "{target:?}");
        }
        assert_eq!([ReadOnly, Confirm, Edits, Autonomous].map(|l| run(l, Risk::Read, Target::Path(outside))), [Allow; 4]);
    }

    /// Its difference, the review of the commands, comes after the decision.
    #[test]
    fn auto_decides_as_edits() {
        let (inside, hook, allowed) = (Path::new("a.rs"), Path::new(".git/x"), argv("cargo test"));
        for risk in [Risk::Read, Risk::Write, Risk::Execute, Risk::Critical] {
            for target in [Target::Path(inside), Target::Path(hook), Target::Secret(inside), Target::Command(&allowed), Target::External, Target::Web, Target::PageAct, Target::Other] {
                assert_eq!(run(Auto, risk, target), run(Edits, risk, target), "{risk:?} {target:?}");
            }
        }
    }

    #[test]
    fn hooks_among_the_files_are_protected() {
        for (p, want) in [("my/hooks/pre-commit", Ask), ("my/hooks2/x", Allow), ("my/x", Allow), (".husky/pre-commit", Ask), ("a/.githooks/x", Ask), ("tools/bin/git.cmd", Ask), ("tools/bin2/x", Allow), (".vscode/tasks.json", Ask), (".claude/settings.json", Ask), (".mcp.json", Ask), (".cargo/config.toml", Ask), (".vscodes/x", Allow), ("a/.idea/x", Ask)] {
            for level in [Edits, Autonomous] {
                assert_eq!(run(level, Risk::Write, Target::Path(Path::new(p))), want, "{level:?} {p}");
            }
        }
    }

    #[test]
    fn allowlist_matches_the_whole_command() {
        let allowed = |s: &str| run(Autonomous, Risk::Execute, Target::Command(&argv(s))) == Allow;
        assert!(allowed("cargo test"));
        for s in ["cargo", "cargo tests", "cargo-evil test", "x cargo test", "CARGO test", "cargo test --lib"] {
            assert!(!allowed(s), "{s}");
        }
    }
}
