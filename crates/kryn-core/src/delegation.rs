//! An agent asks another one, with the tool `ask_agent`.
//!
//! The other agent works in a session of its own (`sessions.parent_id`), so that its tools,
//! confirmations and history follow the rules of every session. It works in the folder of the
//! session that asked, never with more rights. Only its last answer goes back. It may ask
//! others in turn if it has the tool, within `MAX_DEPTH` and `MAX_ASKED`.

use std::future::Future;
use std::path::Path;
use std::pin::Pin;

use serde::Deserialize;
use serde_json::{json, Value};

use crate::agents::{self, Agent};
use crate::error::{CoreError, Result};
use crate::llm::repeat::{close_block, keep_one, limit_of, IN_TEXT, REPEATED};
use crate::llm::Endpoint;
use crate::model_params::{self, ModelParams};
use crate::permissions::{PermissionLevel, Risk};
use crate::providers::{self, ProviderConfig};
use crate::sensitive::is_sensitive;
use crate::sessions::{self, Session};
use crate::storage::{settings, Db, Storage};
use crate::tool_calls::{self, Runner, ToolCallRecord};
use crate::tools::{self, ToolSpec};
use crate::{mcp, projects, routing};

/// Characters of the task, and of the answer given back.
const MAX_TASK: usize = 20_000;
const MAX_ANSWER: usize = 12_000;
/// Agents that work for one another at most, without counting the one of the session.
const MAX_DEPTH: usize = 3;
/// Agents asked for one message of the user at most, whoever asks: each one may ask several.
const MAX_ASKED: i64 = 30;

/// Declared with the list of the agents: see `declaration`.
pub const ASK_AGENT: ToolSpec = ToolSpec {
    name: "ask_agent",
    description: "Give a task to another agent, which does it in its own conversation and in the same folder, and get \
                  its answer. It does not see this conversation: write all it needs to know. Only for work that gains \
                  from it, such as a review or a search through many files: do the rest yourself. Agents that only \
                  read work at the same time if you call them in the same answer.",
    risk: Risk::Read,
    parameters: || {
        json!({
            "type": "object",
            "properties": {
                "agent": { "type": "string", "description": "Name of an agent of the list." },
                "task": { "type": "string", "description": "What to do, on which files, and what to answer." }
            },
            "required": ["agent", "task"],
            "additionalProperties": false
        })
    },
};

/// An agent that can be asked.
pub(crate) struct Helper {
    agent: Agent,
    /// Its provider and its model; `None`: those of the session that asks.
    own: Option<(ProviderConfig, String)>,
}

impl Helper {
    /// Nothing it does, nor the agents it may ask, changes the project.
    fn only_reads(&self) -> bool {
        self.agent.spec.permission_level == PermissionLevel::ReadOnly || (self.has_only_reads() && !self.asks())
    }

    fn has_only_reads(&self) -> bool {
        self.agent.spec.tools.iter().all(|t| !mcp::is_external(t) && tools::spec(t).is_none_or(|s| s.risk == Risk::Read))
    }

    fn asks(&self) -> bool {
        self.agent.spec.tools.iter().any(|t| t == ASK_AGENT.name)
    }
}

/// Whether the general assistant can ask the agents. The others need the tool.
const ASSISTANT_SETTING: &str = "agents.assistantAsks";

/// The agents `session` can ask. One whose provider is missing, turned off, or remote in a project
/// that only uses local models, is left out, and
/// so is one that already waits for this answer: they would ask each other forever.
pub(crate) fn team(st: &Storage, session: &Session) -> Result<Vec<Helper>> {
    if session.agent.is_none() && settings::get(&st.config, ASSISTANT_SETTING)?.and_then(|v| v.as_bool()) == Some(false) {
        return Ok(vec![]);
    }
    let above = sessions::asked_by(&st.data, session.id)?;
    if above.len() >= MAX_DEPTH {
        return Ok(vec![]);
    }
    let routes = routing::list(&st.config)?;
    let mut team = vec![];
    for agent in agents::list(&st.config)? {
        if session.agent.as_ref().is_some_and(|a| a.id == agent.id) || above.iter().any(|(_, a)| *a == Some(agent.id)) {
            continue;
        }
        let own = match routing::model_of(&agent, &routes) {
            None => None,
            Some((id, model)) if id == session.provider_id && model == session.model => None,
            Some((id, model)) => match providers::get(&st.config, id) {
                Ok(p) if p.enabled && projects::check_provider(&st.data, session.project_id, &p).is_ok() => Some((p, model)),
                Ok(_) | Err(CoreError::NotFound(_)) => continue,
                Err(e) => return Err(e),
            },
        };
        team.push(Helper { agent, own });
    }
    Ok(team)
}

pub(crate) fn declaration(team: &[Helper]) -> Value {
    let mut declared = ASK_AGENT.declaration();
    let mut text = format!("{}\n\nAgents:", ASK_AGENT.description);
    for h in team {
        let spec = &h.agent.spec;
        let does = match h.only_reads() {
            true => "only reads the project",
            false if h.has_only_reads() => "only reads the project, but can ask other agents",
            false => "can change the project",
        };
        text.push_str(&format!("\n- {} ({}, {does})", spec.name, spec.role.as_str()));
        if !spec.description.is_empty() {
            text.push_str(&format!(": {}", spec.description));
        }
    }
    declared["function"]["description"] = text.into();
    declared["function"]["parameters"]["properties"]["agent"]["enum"] =
        team.iter().map(|h| h.agent.spec.name.as_str()).collect();
    declared
}

/// How many of the next calls can run at the same time: those to agents that only read.
/// The others follow each other, since they work in the same folder.
pub(crate) fn together(team: &[Helper], read_only: bool, calls: &[ToolCallRecord]) -> usize {
    let reads = |c: &&ToolCallRecord| {
        c.tool == ASK_AGENT.name
            && c.args["agent"].as_str().and_then(|n| find(team, n)).is_some_and(|i| read_only || team[i].only_reads())
    };
    calls.iter().take_while(reads).count().max(1)
}

fn find(team: &[Helper], name: &str) -> Option<usize> {
    team.iter().position(|h| h.agent.spec.name.eq_ignore_ascii_case(name.trim()))
}

/// A validated call.
#[derive(Debug)]
pub struct Ask {
    /// In the team of the session.
    helper: usize,
    task: String,
    address: String,
    /// It works with another model server: what the user is asked about.
    elsewhere: bool,
    /// For the user, as JSON.
    target: String,
}

impl Ask {
    pub(crate) fn prepare(cx: &Runner<'_>, args: &Value) -> Result<Self> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            agent: String,
            task: String,
        }
        let Args { agent, task } = tools::parse(args)?;
        let bad = |m: String| Err(CoreError::InvalidInput(m));
        if cx.team.is_empty() {
            return bad("No agent can be asked from here.".into());
        }
        let Some(helper) = find(cx.team, &agent) else {
            let known: Vec<_> = cx.team.iter().map(|h| h.agent.spec.name.as_str()).collect();
            return bad(format!("Unknown agent “{agent}”. Agents: {}.", known.join(", ")));
        };
        check_number(cx)?;
        let task = task.trim().to_owned();
        if task.is_empty() {
            return bad("The task is empty.".into());
        }
        if task.chars().count() > MAX_TASK {
            return bad(format!("This task is too long (maximum {MAX_TASK} characters)."));
        }
        let Helper { agent, own } = &cx.team[helper];
        let (address, model) = match own {
            Some((p, model)) => (p.base_url.as_str(), model.as_str()),
            None => (cx.destination, cx.session.model.as_str()),
        };
        let target = json!({ "agent": agent.spec.name, "model": model, "address": address }).to_string();
        Ok(Self { helper, task, address: address.to_owned(), elsewhere: address != cx.destination, target })
    }

    pub(crate) fn elsewhere(&self) -> bool {
        self.elsewhere
    }

    /// Whether the conversation that asks holds what the server of the agent must not get: the
    /// task may repeat it. What this agent answered before came from that server. The task that
    /// the one that asks got itself may also repeat what the conversations above hold.
    pub(crate) fn may_repeat(&self, cx: &Runner<'_>) -> Result<bool> {
        let above = sessions::asked_by(cx.db, cx.session_id)?;
        for id in std::iter::once(cx.session_id).chain(above.into_iter().map(|(id, _)| id)) {
            let private = |c: &ToolCallRecord| {
                c.started_at.is_some() && c.target.as_ref() != Some(&self.target) && c.is_private(&self.address)
            };
            if sessions::messages(cx.db, id)?.iter().flat_map(|m| &m.tool_calls).any(private) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(crate) fn target(&self) -> String {
        self.target.clone()
    }
}

/// Session of the agent that is asked, and what its requests need.
fn start(cx: &Runner<'_>, call_id: i64, ask: &Ask) -> Result<(Session, Endpoint, ModelParams)> {
    let db = &cx.st.data;
    // Again: several may have waited for the user together.
    check_number(cx)?;
    let Helper { agent, own } = &cx.team[ask.helper];
    let (provider, name, model, ep, params) = match own {
        Some((shown, model)) => {
            // Read again: it may have been turned off since the turn started.
            let p = providers::get(&cx.st.config, shown.id)?;
            providers::check_enabled(&p)?;
            // The user agreed to the address shown.
            if p.base_url != shown.base_url {
                return Err(CoreError::InvalidInput(format!("The provider “{}” was changed meanwhile: ask again.", p.name)));
            }
            cx.slots.set_limit(p.id, p.parallel());
            let params = model_params::get(&cx.st.config, p.id, model)?;
            let key = providers::key(&p)?;
            (p.id, p.name.clone(), model, Endpoint::new(&p, key), params)
        }
        None if cx.slots.version(cx.session.provider_id) != cx.provider_version => {
            // As for the next answer of this session: its address or its key may be out of date.
            return Err(CoreError::InvalidInput(format!("The provider “{}” was changed meanwhile.", cx.session.provider_name)));
        }
        None => (cx.session.provider_id, cx.session.provider_name.clone(), &cx.session.model, cx.ep.clone(), cx.params.clone()),
    };
    let child = sessions::create_asked(db, cx.session, call_id, provider, &name, model, agent)?;
    Ok((child, ep, params))
}

fn calls_of(db: &Db, session: i64) -> Result<Vec<ToolCallRecord>> {
    Ok(sessions::messages(db, session)?.into_iter().flat_map(|m| m.tool_calls).collect())
}

/// Whether this conversation holds a secret file that `destination` must not get, read by its
/// agent or told by one it asked. The answer of the latter was withheld if its own server was
/// not to get it either.
fn holds_secret(db: &Db, session: i64, destination: &str) -> Result<bool> {
    for c in calls_of(db, session)? {
        if gave_secret(db, &c, destination)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether what this conversation writes may repeat a secret file: read here or attached by the
/// user, or in one of those that asked for it.
pub(crate) fn knows_secret(db: &Db, session: i64) -> Result<bool> {
    let above = sessions::asked_by(db, session)?;
    for id in std::iter::once(session).chain(above.into_iter().map(|(id, _)| id)) {
        let attached = sessions::messages(db, id)?.iter().flat_map(|m| &m.attachments).any(|a| is_sensitive(Path::new(&a.path)));
        if attached || holds_secret(db, id, "")? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Same, for one call.
pub(crate) fn gave_secret(db: &Db, c: &ToolCallRecord, destination: &str) -> Result<bool> {
    Ok(c.holds_secret(destination)
        || match c.asked_session {
            Some(asked) => {
                !holds_secret(db, asked, c.destination.as_deref().unwrap_or_default())? && holds_secret(db, asked, destination)?
            }
            None => false,
        })
}

/// Refused once the agents asked for the last message of the user are too many.
fn check_number(cx: &Runner<'_>) -> Result<()> {
    // The last message of the user, or the last one given during the answer.
    let asked: i64 = cx.db.conn()?.query_row(
        "SELECT count(*) FROM sessions s JOIN tool_calls o ON o.id = s.root_call
         WHERE s.root_id = ?1 AND o.message_id > (SELECT max(id) FROM messages WHERE session_id = ?1 AND role = 'user')",
        [cx.session.root_id.unwrap_or(cx.session_id)],
        |r| r.get(0),
    )?;
    if asked >= MAX_ASKED {
        let error = format!("{MAX_ASKED} agents were already asked for this message of the user, the maximum: do the rest yourself.");
        return Err(CoreError::InvalidInput(error));
    }
    Ok(())
}

/// Files changed by this agent and by those it asked.
fn changed_files(db: &Db, session: i64, files: &mut Vec<String>) -> Result<()> {
    for c in calls_of(db, session)? {
        if matches!(c.tool.as_str(), "edit_file" | "write_file") && c.status == "done" {
            files.extend(c.target);
        }
        files.extend(c.files.into_iter().map(|f| f.path));
        if let Some(asked) = c.asked_session {
            changed_files(db, asked, files)?;
        }
    }
    Ok(())
}

/// Boxed: a turn runs a tool that runs a turn.
fn turn<'a>(
    cx: &'a Runner<'_>,
    child: i64,
    ep: &'a Endpoint,
    params: &'a ModelParams,
    text: &'a str,
) -> Pin<Box<dyn Future<Output = Result<()>> + Send + 'a>> {
    Box::pin(sessions::run_turn(
        cx.st, cx.client, ep, params, cx.project, child, text, vec![], None, cx.confirmations, cx.servers, cx.slots, cx.cancel, cx.emit,
    ))
}

/// Runs the call, already allowed. `changed`: its conversation can be shown. Left unfinished
/// if the user stops.
pub(crate) async fn run(cx: &Runner<'_>, call_id: i64, ask: &Ask, changed: &(dyn Fn(bool) -> Result<()> + Send + Sync)) -> Result<()> {
    let db = &cx.st.data;
    let (child, ep, params) = match start(cx, call_id, ask) {
        Ok(s) => s,
        Err(e) => return tool_calls::finish(db, call_id, "error", &e.to_string()),
    };
    changed(false)?;
    let who = cx.session.agent.as_ref().map_or("the assistant of Kryn".to_owned(), |a| format!("the agent “{}”", a.name));
    let text = format!(
        "{}\n\n[Task given by {who}, not by the user. Do it and nothing else. Your last answer is all it will get: give \
         the result, the files concerned, and what you could not do or check.]",
        ask.task
    );
    if let Err(e) = turn(cx, child.id, &ep, &params, &text).await {
        return tool_calls::finish(db, call_id, "error", &format!("The agent did not finish: {e}"));
    }

    let messages = sessions::messages(db, child.id)?;
    // It may tell what a command wrote, or a secret file: as for these, only for this server.
    if messages.iter().flat_map(|m| &m.tool_calls).any(|c| c.is_private("")) {
        db.conn()?.execute("UPDATE tool_calls SET risk = ?1 WHERE id = ?2", (Risk::Execute.as_str(), call_id))?;
    }
    let mut files = vec![];
    changed_files(db, child.id, &mut files)?;
    files.sort_unstable();
    files.dedup();
    let mut answer = messages.last().filter(|m| m.role == "assistant").map(|m| m.content.trim().to_owned()).unwrap_or_default();
    let empty = answer.is_empty();
    let end = messages.last().and_then(|m| m.metrics.as_ref()?.finish_reason.as_deref());
    match end {
        Some(REPEATED) => keep_one(&mut answer, IN_TEXT),
        Some("length") => {
            let least = limit_of(&answer);
            keep_one(&mut answer, least);
        }
        _ => {}
    }
    let long = answer.chars().count() > MAX_ANSWER;
    if long {
        answer = answer.chars().take(MAX_ANSWER).collect();
    }
    close_block(&mut answer);
    if long {
        answer.push_str("\n[cut by Kryn]");
    }
    match end {
        Some("length") => answer.push_str("\n\n[The limit of tokens stopped this answer: it is not complete.]"),
        Some(REPEATED) => answer.push_str("\n\n[Kryn stopped this answer, as the model repeated itself: it is not complete.]"),
        _ => {}
    }
    if holds_secret(db, child.id, cx.destination)? {
        answer = "[The answer is not given: this agent worked on a secret file that the user allowed for its model server only. \
                  The user can read it in its conversation.]"
            .into();
    }
    if !files.is_empty() {
        answer.push_str(&format!("\n\n[Files it changed: {}]", files.join(", ")));
    }
    match sessions::get(db, child.id)?.status.as_str() {
        "idle" if empty => tool_calls::finish(db, call_id, "error", &format!("The agent gave no answer.{answer}")),
        "idle" => tool_calls::finish(db, call_id, "done", &answer),
        _ if cx.cancel.is_cancelled() => Ok(()),
        _ => {
            let error = messages.last().and_then(|m| m.error.as_deref()).unwrap_or("unknown error");
            tool_calls::finish(db, call_id, "error", &format!("The agent did not finish: {error}\n\n{answer}"))
        }
    }
}
