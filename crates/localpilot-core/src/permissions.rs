//! Permission decision for tool calls (docs/DESIGN.md §4.7).
//!
//! `decide` is pure: it looks at what the action would do, never at what the model
//! says about it. Paths are validated before (see `paths.rs`): nothing outside the
//! project reaches this point.
//!
//! These are control points, not isolation: an allowed command runs with the user's
//! rights.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};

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
    Autonomous,
}

impl PermissionLevel {
    /// As kept in the databases, for the levels that can be chosen.
    pub fn stored(self) -> Result<&'static str> {
        match self {
            Self::ReadOnly => Ok("readonly"),
            Self::Confirm => Ok("confirm"),
            Self::Autonomous => Err(CoreError::InvalidInput("The Autonomous level is not available yet.".into())),
        }
    }

    /// Unknown value (newer version): the safest one.
    pub fn parse(s: &str) -> Self {
        match s {
            "confirm" => Self::Confirm,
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
}

/// What the action acts on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Target<'a> {
    /// A file or folder, as a canonical path relative to the project root.
    Path(&'a Path),
    /// Same, for the content of a file that usually holds secrets (see `sensitive.rs`).
    Secret(&'a Path),
    /// Program and arguments, without a shell.
    Command(&'a [String]),
    Other,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Decision {
    Allow,
    Ask { reason: String },
    Deny { reason: String },
}

/// Writing in these folders gives more than a file change: `.git` holds hooks that git
/// executes, `.localpilot` holds the project's own permissions and instructions.
fn is_protected(rel: &Path) -> bool {
    rel.components().any(|c| {
        let n = c.as_os_str();
        n.eq_ignore_ascii_case(".git") || n.eq_ignore_ascii_case(".localpilot")
    })
}

/// Risk of an action on its target: writing in a protected folder is critical.
pub fn effective_risk(risk: Risk, target: Target<'_>) -> Risk {
    match (risk, target) {
        (Risk::Write, Target::Path(p) | Target::Secret(p)) if is_protected(p) => Risk::Critical,
        _ => risk,
    }
}

pub fn decide(level: PermissionLevel, policy: &ProjectPolicy, risk: Risk, target: Target<'_>) -> Decision {
    use PermissionLevel::*;
    let ask = |r: &str| Decision::Ask { reason: r.into() };
    match (level, effective_risk(risk, target)) {
        (_, Risk::Read) if matches!(target, Target::Secret(_)) => {
            ask("This file probably contains secrets.")
        }
        (_, Risk::Read) => Decision::Allow,
        (ReadOnly, _) => Decision::Deny { reason: "The session is read-only.".into() },
        (_, Risk::Write) if matches!(target, Target::Secret(_)) => {
            ask("Change to a file that probably contains secrets.")
        }
        (_, Risk::Critical) => ask("Critical action: always confirmed."),
        (Confirm, Risk::Write) => ask("File change."),
        (Confirm, Risk::Execute) => ask("Runs with your own rights."),
        (Autonomous, Risk::Write) => match target {
            Target::Path(_) => Decision::Allow,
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

    #[derive(Debug, PartialEq)]
    enum D {
        Allow,
        Ask,
        Deny,
    }
    use PermissionLevel::*;
    use D::*;

    fn run(level: PermissionLevel, risk: Risk, target: Target<'_>) -> D {
        let policy = ProjectPolicy { allowed_commands: vec![vec!["cargo".into(), "test".into()], vec![]] };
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
        for level in [Confirm, Autonomous] {
            let d = decide(level, &ProjectPolicy::default(), Risk::Write, Target::Secret(Path::new(".env")));
            assert!(matches!(d, Decision::Ask { reason } if reason.contains("secrets")));
        }
    }

    /// Every level × risk × kind of target.
    #[test]
    fn full_table() {
        let file = Target::Path(Path::new("src/a.rs"));
        let hook = Target::Path(Path::new("vendor/.GIT/hooks/pre-commit"));
        let rules = Target::Path(Path::new(".localpilot/project.toml"));
        let (ok, ko) = (argv("cargo test"), argv("cargo publish"));
        let (ok, ko) = (Target::Command(&ok), Target::Command(&ko));
        let o = Target::Other;
        let env = Target::Secret(Path::new(".env"));
        let git_config = Target::Secret(Path::new(".git/config"));

        //                 target  ReadOnly Confirm Autonomous
        let table = [
            (Risk::Read, file, [Allow, Allow, Allow]),
            (Risk::Read, hook, [Allow, Allow, Allow]),
            (Risk::Read, rules, [Allow, Allow, Allow]),
            (Risk::Read, ok, [Allow, Allow, Allow]),
            (Risk::Read, ko, [Allow, Allow, Allow]),
            (Risk::Read, o, [Allow, Allow, Allow]),
            (Risk::Read, env, [Ask, Ask, Ask]),
            (Risk::Read, git_config, [Ask, Ask, Ask]),
            (Risk::Write, env, [Deny, Ask, Ask]),
            (Risk::Write, git_config, [Deny, Ask, Ask]),
            (Risk::Execute, env, [Deny, Ask, Ask]),
            (Risk::Execute, git_config, [Deny, Ask, Ask]),
            (Risk::Critical, env, [Deny, Ask, Ask]),
            (Risk::Critical, git_config, [Deny, Ask, Ask]),
            (Risk::Write, file, [Deny, Ask, Allow]),
            (Risk::Write, hook, [Deny, Ask, Ask]),
            (Risk::Write, rules, [Deny, Ask, Ask]),
            (Risk::Write, ok, [Deny, Ask, Ask]),
            (Risk::Write, ko, [Deny, Ask, Ask]),
            (Risk::Write, o, [Deny, Ask, Ask]),
            (Risk::Execute, file, [Deny, Ask, Ask]),
            (Risk::Execute, hook, [Deny, Ask, Ask]),
            (Risk::Execute, rules, [Deny, Ask, Ask]),
            (Risk::Execute, ok, [Deny, Ask, Allow]),
            (Risk::Execute, ko, [Deny, Ask, Ask]),
            (Risk::Execute, o, [Deny, Ask, Ask]),
            (Risk::Critical, file, [Deny, Ask, Ask]),
            (Risk::Critical, hook, [Deny, Ask, Ask]),
            (Risk::Critical, rules, [Deny, Ask, Ask]),
            (Risk::Critical, ok, [Deny, Ask, Ask]),
            (Risk::Critical, ko, [Deny, Ask, Ask]),
            (Risk::Critical, o, [Deny, Ask, Ask]),
        ];
        for (risk, target, expected) in table {
            for (level, want) in [ReadOnly, Confirm, Autonomous].into_iter().zip(expected) {
                assert_eq!(run(level, risk, target), want, "{level:?} {risk:?} {target:?}");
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
