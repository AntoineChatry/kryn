//! Tools offered to the model (docs/DESIGN.md §4.7).
//!
//! A call goes through three steps, so that nothing runs before it is decided:
//! 1. `prepare`: the tool exists, its arguments match its type, its paths are valid;
//! 2. `permissions::decide` on the prepared action;
//! 3. `Action::execute`.
//!
//! Arguments are never repaired: an invalid call is an error given back to the model
//! and shown to the user.

mod command;
pub(crate) mod fs;
mod git;
pub(crate) mod outside;
pub(crate) mod relocate;
mod search;
pub use search::{list_files, ProjectFiles};
pub(crate) use search::walker;
pub(crate) mod text_edit;
mod web_page;
mod web_search;
pub(crate) mod write;

use std::borrow::Cow;
use std::path::Path;

use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use crate::error::{CoreError, Result};
use crate::mcp::client::{Call, Offered};
use crate::permissions::{PermissionLevel, Risk, Target};
use crate::delegation::{Ask, ASK_AGENT};
use crate::paths::Reach;
use crate::plans::PROPOSE_PLAN;
use crate::sensitive::{is_env_file, is_sensitive};
use crate::skills::{Use, USE_SKILL};
use crate::web_preview::{Act, Look, WEB_PREVIEW, WEB_PREVIEW_ACT};

pub(crate) use command::chosen_program;
pub use command::{installed_program, RunCommand};
pub(crate) use web_page::{ReadPage, READ_WEB_PAGE};
pub(crate) use web_search::{SearchWeb, SEARCH_WEB};

pub struct ToolSpec {
    pub name: &'static str,
    /// For the model.
    pub description: &'static str,
    pub risk: Risk,
    /// JSON Schema of the arguments.
    pub parameters: fn() -> Value,
}

pub const SPECS: &[ToolSpec] = &[fs::LIST_DIR, fs::READ_FILE, search::SEARCH_CODE, write::EDIT_FILE, write::WRITE_FILE, relocate::MOVE_FILE, relocate::DELETE_FILE, command::RUN_COMMAND, git::GIT_DIFF, git::GIT_COMMIT, ASK_AGENT, WEB_PREVIEW, WEB_PREVIEW_ACT, READ_WEB_PAGE, SEARCH_WEB, USE_SKILL];

/// Whether this tool needs the folder of a project.
pub fn needs_project(name: &str) -> bool {
    ![USE_SKILL.name, READ_WEB_PAGE.name, SEARCH_WEB.name].contains(&name)
}

/// Tools worth declaring for a project: each one takes room in every request.
/// `root`: `None` for a conversation without a project.
/// `has`: whether the agent has this tool.
pub fn offered<F: Fn(&str) -> bool>(root: Option<&Path>, level: PermissionLevel, has: F) -> impl Iterator<Item = &'static ToolSpec> + use<F> {
    let repository = root.is_some_and(|r| r.ancestors().any(|d| d.join(".git").exists()));
    let project = root.is_some();
    SPECS
        .iter()
        .filter(move |s| project || !needs_project(s.name))
        .filter(move |s| repository || !matches!(s.name, "git_diff" | "git_commit"))
        .filter(move |s| level != PermissionLevel::ReadOnly || s.risk == Risk::Read)
        .filter(move |s| has(s.name))
}

/// Every tool of Kryn an agent can have, for the user.
pub fn all() -> Vec<ToolInfo> {
    SPECS.iter().map(ToolSpec::info).collect()
}

/// A tool the agent has in a session, for the user.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ToolInfo {
    pub name: Cow<'static, str>,
    pub risk: &'static str,
    /// Only for a tool of an MCP server, as it describes it.
    pub description: Option<String>,
}

impl From<Offered> for ToolInfo {
    fn from(o: Offered) -> Self {
        Self { name: o.tool.name.into(), risk: Risk::Execute.as_str(), description: Some(o.tool.description) }
    }
}

impl ToolSpec {
    pub fn info(&self) -> ToolInfo {
        ToolInfo { name: self.name.into(), risk: self.risk.as_str(), description: None }
    }

    /// Declaration in the format shared by Ollama and OpenAI-compatible servers.
    pub fn declaration(&self) -> Value {
        json!({
            "type": "function",
            "function": { "name": self.name, "description": self.description, "parameters": (self.parameters)() }
        })
    }
}

/// A validated call, ready to be decided then executed.
#[derive(Debug)]
pub struct Prepared {
    pub risk: Risk,
    pub action: Action,
}

#[derive(Debug)]
pub enum Action {
    ListDir(fs::ListDir),
    ReadFile(fs::ReadFile),
    SearchCode(search::SearchCode),
    Change(write::Change),
    Relocate(relocate::Relocation),
    Command(command::RunCommand),
    GitDiff(git::Diff),
    GitCommit(git::Commit),
    /// Tool of an MCP server. Not from `prepare`: see `tool_calls::run`.
    External(Call),
    /// Another agent. Not from `prepare` either, and run by `delegation::run`.
    Agent(Ask),
    /// The page of the web preview. Not from `prepare` either.
    Page(Look),
    /// Not from `prepare` either.
    PageAct(Box<Act>),
    /// A page of the web. Not from `prepare` either: it needs no folder.
    Web(ReadPage),
    /// Not from `prepare` either.
    Search(SearchWeb),
    /// Not from `prepare` either.
    Skill(Use),
}

impl Action {
    pub fn target(&self) -> Target<'_> {
        match self {
            Self::ListDir(a) => Target::Path(&a.dir.rel),
            Self::ReadFile(a) if is_sensitive(&a.file.rel) => Target::Secret(&a.file.rel),
            Self::ReadFile(a) => Target::Path(&a.file.rel),
            // Skips the files that hold secrets.
            Self::SearchCode(a) => Target::Path(&a.start.rel),
            Self::Change(c) if is_sensitive(&c.file.rel) => Target::Secret(&c.file.rel),
            Self::Change(c) => Target::Path(&c.file.rel),
            // A secret file is refused before.
            Self::Relocate(r) => match &r.to {
                Some(to) => Target::Move(&r.file.rel, &to.rel),
                None => Target::Path(&r.file.rel),
            },
            // The list of the project is for its root: elsewhere the same words may run something else.
            Self::Command(c) if !c.at_root() => Target::Other,
            Self::Command(c) => Target::Command(&c.argv),
            Self::GitDiff(d) if d.secret => Target::Secret(&d.rel),
            Self::GitDiff(d) => Target::Path(&d.rel),
            Self::GitCommit(_) => Target::Other,
            Self::External(_) => Target::External,
            Self::Agent(a) if a.elsewhere() => Target::Elsewhere,
            Self::Agent(_) => Target::Other,
            Self::Page(_) => Target::Page,
            Self::PageAct(_) => Target::PageAct,
            Self::Web(_) => Target::Web,
            Self::Search(_) => Target::Search,
            Self::Skill(_) => Target::Other,
        }
    }

    pub fn command(&self) -> Option<&command::RunCommand> {
        match self {
            Self::Command(c) => Some(c),
            _ => None,
        }
    }

    /// What identifies an action that is not about one file, as JSON.
    pub fn description(&self) -> Option<String> {
        match self {
            Self::Command(c) => Some(c.target()),
            Self::GitCommit(c) => Some(c.target()),
            Self::Relocate(r) => r.target(),
            Self::External(c) => Some(c.target()),
            Self::Agent(a) => Some(a.target()),
            Self::Page(p) => Some(p.target()),
            Self::PageAct(a) => Some(a.target()),
            Self::Web(w) => Some(w.target()),
            Self::Search(s) => Some(s.target()),
            _ => None,
        }
    }

    /// What an agreement for the session is about, if it is wider than the target.
    pub(crate) fn site(&self) -> Option<String> {
        match self {
            Self::Web(w) => Some(w.site()),
            Self::PageAct(a) => Some(a.site()),
            Self::Search(s) => Some(s.site()),
            _ => None,
        }
    }

    /// Whether the history must say how it ended, even when the user stops.
    pub fn must_end(&self) -> bool {
        matches!(self, Self::Change(_) | Self::Relocate(_) | Self::Command(_) | Self::GitCommit(_) | Self::External(_))
    }

    pub fn change(&self) -> Option<&write::Change> {
        match self {
            Self::Change(c) => Some(c),
            _ => None,
        }
    }

    pub fn relocation(&self) -> Option<&relocate::Relocation> {
        match self {
            Self::Relocate(r) => Some(r),
            _ => None,
        }
    }

    /// Whether `execute` can hide the values and give the names only.
    pub fn maskable(&self) -> bool {
        matches!(self, Self::ReadFile(a) if is_env_file(&a.file.rel))
    }

    /// Blocking: call it from a blocking thread. `masked`: see `maskable`. `stop` ends
    /// the actions that can be long. `live` gets the output of a command in progress.
    pub fn execute(&self, masked: bool, stop: &CancellationToken, live: &dyn Fn(String)) -> Result<String> {
        if masked && !self.maskable() {
            return Err(CoreError::Internal("this action cannot hide values".into()));
        }
        match self {
            Self::ListDir(a) => a.execute(),
            Self::ReadFile(a) => a.execute(masked, stop),
            Self::SearchCode(a) => a.execute(stop),
            Self::Change(c) => c.execute(),
            Self::Relocate(r) => r.execute(),
            Self::Command(c) => c.execute(stop, live),
            Self::GitDiff(d) => d.execute(),
            Self::GitCommit(c) => c.execute(),
            Self::External(c) => c.execute(stop).map(|r| r.text),
            Self::Agent(_) => Err(CoreError::Internal("an agent is not run here".into())),
            Self::Page(p) => p.execute().map(|(text, _)| text),
            Self::PageAct(a) => a.execute(),
            Self::Web(w) => w.execute(stop),
            Self::Search(s) => s.execute(stop),
            Self::Skill(s) => s.execute(),
        }
    }
}

/// `propose_plan` included, which `prepare` does not know: see `tool_calls::run`.
pub fn spec(name: &str) -> Option<&'static ToolSpec> {
    SPECS.iter().chain([&PROPOSE_PLAN]).find(|s| s.name == name)
}

/// `reach`: the folder of the session, enough for commands and Git, and the folders added to the project.
/// `env`: that of `.kryn/project.toml`, for `run_command`.
pub fn prepare(name: &str, args: &Value, reach: impl Into<Reach>, env: &crate::project_file::Applied) -> Result<Prepared> {
    let Some(spec) = SPECS.iter().find(|s| s.name == name) else {
        let known: Vec<&str> = SPECS.iter().map(|s| s.name).collect();
        return Err(CoreError::InvalidInput(format!(
            "Unknown tool “{name}”. Available tools: {}.",
            known.join(", ")
        )));
    };
    let reach = reach.into();
    let root = reach.root.as_path();
    let action = match spec.name {
        "list_dir" => Action::ListDir(fs::ListDir::prepare(parse(args)?, &reach)?),
        "read_file" => Action::ReadFile(fs::ReadFile::prepare(parse(args)?, &reach)?),
        "search_code" => Action::SearchCode(search::SearchCode::prepare(parse(args)?, &reach)?),
        "edit_file" => Action::Change(write::Change::edit(parse(args)?, &reach)?),
        "write_file" => Action::Change(write::Change::write(parse(args)?, &reach)?),
        "move_file" => Action::Relocate(relocate::Relocation::rename(parse(args)?, &reach)?),
        "delete_file" => Action::Relocate(relocate::Relocation::delete(parse(args)?, &reach)?),
        "run_command" => Action::Command(command::RunCommand::prepare(parse(args)?, root, env)?),
        "git_diff" => Action::GitDiff(git::Diff::prepare(parse(args)?, root)?),
        "git_commit" => Action::GitCommit(git::Commit::prepare(parse(args)?, root)?),
        other => return Err(CoreError::Internal(format!("tool {other} has no implementation"))),
    };
    let risk = match &action {
        Action::Change(c) => c.risk(),
        Action::Relocate(r) => r.risk(),
        Action::Command(c) => c.risk(),
        _ => spec.risk,
    };
    Ok(Prepared { risk, action })
}

pub(crate) fn parse<T: DeserializeOwned>(args: &Value) -> Result<T> {
    if !args.is_object() {
        return Err(CoreError::InvalidInput("Invalid arguments: a JSON object is expected.".into()));
    }
    T::deserialize(args).map_err(|e| CoreError::InvalidInput(format!("Invalid arguments: {e}.")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn err(name: &str, args: Value) -> String {
        prepare(name, &args, Path::new("."), &Default::default()).unwrap_err().to_string()
    }

    #[test]
    fn invalid_calls_are_refused_with_a_reason() {
        assert!(err("rm_rf", json!({})).contains("Unknown tool “rm_rf”. Available tools: list_dir"));
        assert!(err("list_dir", json!({})).contains("missing field `path`"));
        assert!(err("list_dir", json!({"path": 3})).contains("invalid type"));
        assert!(err("list_dir", json!({"path": ".", "recursive": true})).contains("unknown field `recursive`"));
        // Arguments that were not valid JSON are kept as a string by the chat client.
        assert!(err("list_dir", json!("{\"path\": ")).contains("JSON object is expected"));
    }

    /// Each declared tool is implemented, and the arguments its schema declares are the
    /// ones it accepts.
    #[test]
    fn schemas_match_implementations() {
        let (_tmp, repo) = crate::git::tests::repo();
        crate::git::tests::write(&repo, "Cargo.toml", "x");
        // Those are prepared by `delegation`, `web_preview`, `web_page`, `web_search` and `skills`.
        for s in SPECS.iter().filter(|s| ![ASK_AGENT.name, WEB_PREVIEW.name, WEB_PREVIEW_ACT.name, READ_WEB_PAGE.name, SEARCH_WEB.name, USE_SKILL.name].contains(&s.name)) {
            let schema = (s.parameters)();
            assert_eq!(schema["additionalProperties"], false, "{}", s.name);
            let props = schema["properties"].as_object().unwrap();
            let args: Value = props
                .iter()
                .map(|(k, p)| {
                    let v = match p["type"].as_str().unwrap() {
                        "string" if k == "old_text" => json!("[package]"),
                        "string" if k == "program" => json!("git"),
                        "string" if k == "cwd" => json!("."),
                        "string" if k == "to" => json!("Moved.toml"),
                        "string" if k == "commits" => json!(""),
                        "array" if k == "paths" => json!(["Cargo.toml"]),
                        "array" => json!(["--version"]),
                        "string" => json!("Cargo.toml"),
                        "integer" => json!(1),
                        "boolean" => json!(false),
                        other => panic!("{}.{k}: {other}", s.name),
                    };
                    (k.clone(), if s.name == "list_dir" { json!(".") } else { v })
                })
                .collect::<serde_json::Map<_, _>>()
                .into();
            let root = if s.name.starts_with("git_") { &repo } else { Path::new(".") };
            prepare(s.name, &args, root, &Default::default()).unwrap_or_else(|e| panic!("{}: {e}", s.name));
            for r in schema["required"].as_array().unwrap() {
                let mut without = args.clone();
                without.as_object_mut().unwrap().remove(r.as_str().unwrap());
                assert!(err(s.name, without).contains("missing field"), "{} {r}", s.name);
            }
        }
    }
}
