//! Tool calls of a session: storage, decision and execution (docs/DESIGN.md §4.7).
//!
//! Every state is stored before it is shown, so the history says what really happened
//! even after a crash.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use rusqlite::{Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use crate::caution;
use crate::delegation::{self, Ask, Helper, ASK_AGENT};
use crate::diff::{file_diff, FileDiff};
use crate::error::{CoreError, Result};
use crate::folders;
use crate::llm::chat::{Image, ToolCall};
use crate::llm::{Endpoint, HttpClient};
use crate::mcp;
use crate::mcp::client::{Call, Offered, Servers};
use crate::model_params::ModelParams;
use crate::paths::{display_rel, Reach};
use crate::permissions::{allow_command, decide, effective_risk, Decision, PermissionLevel, ProjectPolicy, Risk, Target};
use crate::plans::{self, PROPOSE_PLAN};
use crate::project_file;
use crate::projects::Project;
use crate::review::{self, Review, Verdict};
use crate::sessions::{self, agy, message, Message, Session, SessionEvent};
use crate::sensitive::{is_env_file, is_sensitive};
use crate::skills::{Chosen, Use, USE_SKILL};
use crate::slots::Slots;
use crate::storage::{Db, Storage};
use crate::tools;
use crate::tools::outside;
use crate::tools::{ReadPage, SearchWeb, READ_WEB_PAGE, SEARCH_WEB};
use crate::web_preview::{Act, Look, WEB_PREVIEW, WEB_PREVIEW_ACT};

/// The user's answer to a call that needs a confirmation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Answer {
    Once,
    /// This tool on this target with this server, until the end of the session.
    Session,
    /// Same, and this command without asking at the Autonomous level, in every session of
    /// the project.
    Project,
    /// This call, with the values hidden (environment files).
    Masked,
    Deny,
}

/// Characters of the reason given with a refusal.
const MAX_NOTE: usize = 500;

struct Pending {
    sender: oneshot::Sender<(Answer, Option<String>)>,
    maskable: bool,
    /// Only reading and ordinary commands can be allowed for the whole session.
    rememberable: bool,
    /// Ordinary commands of an Autonomous session.
    for_project: bool,
    /// Change of a secret file, or file to delete: only kept here.
    diff: Option<FileDiff>,
}

/// What the user tells the turns under way: answers to the calls waiting for them, by id,
/// and messages written meanwhile, by session. They only live in memory: after a restart
/// the call is `interrupted`, and nothing can be answered.
#[derive(Default)]
pub struct Confirmations {
    pending: Mutex<HashMap<i64, Pending>>,
    /// Sessions in a turn, with the messages that wait for the end of the current step.
    waiting: Mutex<HashMap<i64, Vec<String>>>,
}

impl Confirmations {
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, HashMap<i64, Pending>>> {
        self.pending.lock().map_err(|_| CoreError::Internal("confirmations lock poisoned".into()))
    }

    /// `note`: why the user refuses, for the model.
    pub fn answer(&self, call_id: i64, answer: Answer, note: Option<String>) -> Result<()> {
        let note = note.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty());
        if note.as_ref().is_some_and(|n| n.chars().count() > MAX_NOTE) {
            return Err(CoreError::InvalidInput(format!("Reason too long (maximum {MAX_NOTE} characters).")));
        }
        let mut pending = self.lock()?;
        let gone = || CoreError::NotFound("This request no longer waits for an answer.".into());
        let p = pending.get(&call_id).ok_or_else(gone)?;
        let possible = match answer {
            Answer::Masked => p.maskable,
            Answer::Session => p.rememberable,
            Answer::Project => p.for_project,
            Answer::Once | Answer::Deny => true,
        };
        if !possible {
            return Err(CoreError::InvalidInput("This choice is not possible for this action.".into()));
        }
        let p = pending.remove(&call_id).ok_or_else(gone)?;
        p.sender.send((answer, note)).map_err(|_| gone())
    }

    fn waiting(&self) -> Result<std::sync::MutexGuard<'_, HashMap<i64, Vec<String>>>> {
        self.waiting.lock().map_err(|_| CoreError::Internal("waiting messages lock poisoned".into()))
    }

    /// A turn of this session starts: messages can be added to it.
    pub(crate) fn open(&self, session_id: i64) -> Result<()> {
        self.waiting()?.insert(session_id, vec![]);
        Ok(())
    }

    /// A message written while the session works, given to the model after the current
    /// step. False if no turn takes it any more: it is to be sent as a new message.
    pub fn add(&self, session_id: i64, text: &str) -> Result<bool> {
        if text.trim().is_empty() {
            return Err(CoreError::InvalidInput("Empty message.".into()));
        }
        Ok(self.waiting()?.get_mut(&session_id).map(|w| w.push(text.to_owned())).is_some())
    }

    /// The messages waiting, which the turn takes.
    pub(crate) fn take(&self, session_id: i64) -> Result<Vec<String>> {
        Ok(self.waiting()?.get_mut(&session_id).map(std::mem::take).unwrap_or_default())
    }

    /// The turn would end: it goes on with the messages waiting, if any; otherwise it takes
    /// no more, in the same step, so that none is lost between the two.
    pub(crate) fn take_or_close(&self, session_id: i64) -> Result<Vec<String>> {
        let mut waiting = self.waiting()?;
        let texts = waiting.get_mut(&session_id).map(std::mem::take).unwrap_or_default();
        if texts.is_empty() {
            waiting.remove(&session_id);
        }
        Ok(texts)
    }

    /// The turn ended: the messages it did not take, to give back to the user.
    pub(crate) fn close(&self, session_id: i64) -> Result<Vec<String>> {
        Ok(self.waiting()?.remove(&session_id).unwrap_or_default())
    }

    /// Asks about a call of Antigravity: once, or not.
    pub(crate) fn ask(&self, call_id: i64) -> Result<oneshot::Receiver<(Answer, Option<String>)>> {
        let (sender, receiver) = oneshot::channel();
        self.lock()?.insert(call_id, Pending { sender, maskable: false, rememberable: false, for_project: false, diff: None });
        Ok(receiver)
    }

    /// Nobody waits for the answer any more.
    pub(crate) fn forget(&self, call_id: i64) -> Result<()> {
        self.lock()?.remove(&call_id);
        Ok(())
    }

    fn diff(&self, call_id: i64) -> Result<Option<FileDiff>> {
        Ok(self.lock()?.get(&call_id).and_then(|p| p.diff.clone()))
    }
}

/// The change proposed by a call.
pub fn diff(db: &Db, confirmations: &Confirmations, call_id: i64) -> Result<FileDiff> {
    if let Some(d) = confirmations.diff(call_id)? {
        return Ok(d);
    }
    let deleted = db.conn()?.query_row(
        "SELECT f.path, f.before_content FROM call_files f JOIN tool_calls c ON c.id = f.tool_call_id
         WHERE c.id = ?1 AND c.tool = 'delete_file'",
        [call_id],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?)),
    ).optional()?;
    if let Some((path, content)) = deleted {
        return Ok(tools::relocate::deletion_diff(&path, &content));
    }
    let (path, before, after) = kept_change(db, call_id)?;
    Ok(file_diff(&path, before.as_deref(), &after))
}

/// Path, text before and text after a change.
fn kept_change(db: &Db, call_id: i64) -> Result<(String, Option<String>, String)> {
    db.conn()?
        .query_row("SELECT path, before_text, after_text FROM file_changes WHERE tool_call_id = ?1", [call_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()?
        .ok_or_else(|| CoreError::NotFound("This change was not kept.".into()))
}

/// Undoes an accepted change, if the file is still as the change left it. The model is told
/// at the next message (`sessions::build_context`). Returns the message of the call.
///
/// `removed`: folder that receives the files created during a call to an MCP server.
pub fn undo(db: &Db, call_id: i64, removed: &Path) -> Result<Message> {
    let (call, project, session, copy, running, later) = {
        let conn = db.conn()?;
        let call = conn
            .query_row(&format!("SELECT {COLUMNS} FROM tool_calls WHERE id = ?1"), [call_id], from_row)
            .optional()?
            .filter(|c| c.undoable)
            .ok_or_else(|| CoreError::NotFound("This change cannot be undone.".into()))?;
        let (project, session, copy): (i64, i64, bool) = conn.query_row(
            "SELECT s.project_id, COALESCE(s.root_id, s.id),
                    COALESCE(s.worktree, (SELECT p.worktree FROM sessions p WHERE p.id = s.root_id)) IS NOT NULL
             FROM tool_calls c JOIN sessions s ON s.id = c.session_id WHERE c.id = ?1",
            [call_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        // The sessions that work in the same folder: this one with the agents it asked, or those
        // without a copy.
        let same_folder = "s.project_id = ?1 AND CASE WHEN ?2 THEN COALESCE(s.root_id, s.id) = ?3
            ELSE COALESCE(s.worktree, (SELECT p.worktree FROM sessions p WHERE p.id = s.root_id)) IS NULL END";
        let running: bool = conn.query_row(
            &format!("SELECT EXISTS (SELECT 1 FROM sessions s WHERE {same_folder} AND s.status = 'running')"),
            (project, copy, session),
            |r| r.get(0),
        )?;
        // A whole path is outside the project: any session may have changed it.
        // The content is not enough to know: a later change may have given back the same one.
        let later: Option<String> = conn.query_row(
            &format!(
                "WITH f AS (
                   SELECT f.tool_call_id AS id, f.path FROM file_changes f JOIN tool_calls c ON c.id = f.tool_call_id
                   WHERE f.undone_at IS NULL
                     AND (c.status = 'done' OR (c.status = 'interrupted' AND c.started_at IS NOT NULL))
                   UNION ALL
                   SELECT tool_call_id, path FROM call_files WHERE kept = 1 AND undone_at IS NULL)
                 SELECT f.path FROM f JOIN tool_calls c ON c.id = f.id JOIN sessions s ON s.id = c.session_id
                 WHERE (({same_folder}) OR f.path GLOB '?:*' OR f.path GLOB '\\\\*') AND c.id > ?4
                   AND EXISTS (SELECT 1 FROM f AS own WHERE own.id = ?4 AND own.path = f.path COLLATE NOCASE)
                 LIMIT 1"
            ),
            (project, copy, session, call_id),
            |r| r.get(0),
        ).optional()?;
        (call, project, session, copy, running, later)
    };
    // A model would go on with a file that is no longer what it was told.
    if running {
        return Err(CoreError::InvalidInput(
            "An answer is in progress in this project: wait for its end, or stop it, before undoing a change.".into(),
        ));
    }
    let reach = folders::reach(db, project, &crate::sessions::folder(db, project, copy.then_some(session))?)?;
    if let Some(path) = later {
        return Err(changed_since(&path));
    }
    if !call.files.is_empty() {
        // The content of a file that was moved goes back to its first place.
        let removed = call.is_external().then(|| removed.join(call_id.to_string()));
        undo_files(db, call_id, &reach, removed.as_deref())?;
        return message(db, call.message_id);
    }
    let (path, before, after) = kept_change(db, call_id)?;
    if !tools::write::undo(&reach, &path, before.as_deref().map(str::as_bytes), Some(after.as_bytes()))? {
        return Err(changed_since(&path));
    }
    db.conn()?.execute(&format!("UPDATE file_changes SET undone_at = {NOW} WHERE tool_call_id = ?1"), [call_id])?;
    message(db, call.message_id)
}

/// The calls whose changes can be undone, from this message of the session on, the last one
/// first. Those of the agents it asked count too.
pub(crate) fn undoable_since(db: &Db, session_id: i64, message_id: i64) -> Result<Vec<ToolCallRecord>> {
    let conn = db.conn()?;
    let mut st = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM tool_calls WHERE EXISTS (
           SELECT 1 FROM tool_calls o JOIN messages m ON m.id = o.message_id
           WHERE o.id IN (tool_calls.id, (SELECT s.root_call FROM sessions s WHERE s.id = tool_calls.session_id))
             AND o.session_id = ?1 AND o.message_id >= ?2 AND m.left_at IS NULL)
         ORDER BY id DESC"
    ))?;
    let calls = st.query_map([session_id, message_id], from_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(calls.into_iter().filter(|c| c.undoable).collect())
}

/// Undoes them all, the last one first. Stops at the first one that cannot be.
pub(crate) fn undo_since(db: &Db, session_id: i64, message_id: i64, removed: &Path) -> Result<()> {
    let calls = undoable_since(db, session_id, message_id)?;
    let total = calls.len();
    for (done, c) in calls.into_iter().enumerate() {
        if let Err(e) = undo(db, c.id, removed) {
            // Its own message says that nothing was undone.
            if done == 0 {
                return Err(e);
            }
            let name = c.target.unwrap_or(c.tool);
            return Err(CoreError::InvalidInput(format!(
                "The change of “{name}” could not be undone. The conversation stays as it is. Changes undone: {done} of {total}."
            )));
        }
    }
    Ok(())
}

type StoredFile = (String, Option<Vec<u8>>, Option<Vec<u8>>);

fn changed_since(path: &str) -> CoreError {
    CoreError::InvalidInput(format!(
        "“{path}” has changed since: nothing was undone. Undo the later changes of this file first, or use Git or an editor."
    ))
}

/// All the files that a call changed, or none. Those it created go to `removed`, if given: they
/// may have been moved from a place that Kryn does not see.
fn undo_files(db: &Db, call_id: i64, reach: &Reach, removed: Option<&Path>) -> Result<()> {
    let files: Vec<StoredFile> = db
        .conn()?
        .prepare("SELECT path, before_content, after_content FROM call_files WHERE tool_call_id = ?1 AND kept = 1 ORDER BY kind = 'created'")?
        .query_map([call_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (path, before, after) in &files {
        if !tools::write::can_undo(reach, path, before.as_deref(), after.as_deref())? {
            return Err(changed_since(path));
        }
    }
    for (path, before, after) in &files {
        if let (None, Some(content), Some(removed)) = (before, after, removed) {
            let aside = removed.join(path);
            std::fs::create_dir_all(aside.parent().unwrap_or(removed))?;
            std::fs::write(aside, content)?;
        }
        // A failure leaves the rest to do: the same request goes on from there.
        if !tools::write::undo(reach, path, before.as_deref(), after.as_deref())? {
            return Err(changed_since(path));
        }
    }
    db.conn()?.execute(&format!("UPDATE call_files SET undone_at = {NOW} WHERE tool_call_id = ?1 AND kept = 1"), [call_id])?;
    Ok(())
}

/// A file of the project that changed during a call to an MCP server, or that Kryn moved or
/// deleted.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CallFile {
    pub path: String,
    pub kind: outside::Kind,
    /// It can be put back.
    #[serde(deserialize_with = "flag")]
    pub kept: bool,
}

/// SQLite has no booleans in JSON made from a column.
fn flag<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<bool, D::Error> {
    Ok(u8::deserialize(d)? != 0)
}

/// What a call needs to run, shared by the calls of a turn.
pub(crate) struct Runner<'a> {
    pub db: &'a Db,
    pub session_id: i64,
    /// Address of the server the results are sent to.
    pub destination: &'a str,
    /// `None` without a project, as `project`.
    pub root: Option<&'a Path>,
    pub servers: &'a Servers,
    /// Tools of the MCP servers given to the model.
    pub external: &'a [Offered],
    /// Files of the folder after the last call of an MCP server: the next copy starts from it.
    pub files: &'a Mutex<Option<Arc<outside::Copy>>>,
    /// Plan this session proposes the tasks of.
    pub plan: Option<i64>,
    pub confirmations: &'a Confirmations,
    pub cancel: &'a CancellationToken,
    /// Output so far of the command of a call.
    pub output: &'a (dyn Fn(i64, String) + Send + Sync),
    /// The agents it can ask, and what their turns need.
    pub team: &'a [Helper],
    pub st: &'a Storage,
    pub client: &'a HttpClient,
    pub ep: &'a Endpoint,
    pub params: &'a ModelParams,
    pub project: Option<&'a Project>,
    pub session: &'a Session,
    pub slots: &'a Slots,
    /// Of the provider, when the turn started (see `Slots::version`).
    pub provider_version: u64,
    pub emit: &'a (dyn Fn(SessionEvent) + Send + Sync),
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallRecord {
    pub id: i64,
    pub message_id: i64,
    pub call_id: String,
    pub tool: String,
    pub args: Value,
    /// Same, as text, while the user is asked about a call to an MCP server: the numbers of
    /// the interface are less precise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub args_text: Option<String>,
    /// read | write | execute | critical; `None` if the call was invalid.
    pub risk: Option<String>,
    /// allow | deny; `None` if the call was invalid or never examined.
    pub decision: Option<String>,
    /// pending | awaiting | running | done | error | denied | cancelled | interrupted
    pub status: String,
    pub result: Option<String>,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
    /// Path relative to the project, or JSON (see `Action::description`).
    pub target: Option<String>,
    /// Why the user was asked.
    pub reason: Option<String>,
    /// What the user allowed: once | session | masked.
    pub scope: Option<String>,
    /// Whether the values can be hidden.
    pub maskable: bool,
    /// Server the user was asked about.
    pub destination: Option<String>,
    /// Whether this change was written, or may have been, and its versions are kept.
    pub undoable: bool,
    /// When the user undid this change.
    pub undone_at: Option<String>,
    /// Files of the project that changed during a call to an MCP server, by it or not.
    pub files: Vec<CallFile>,
    /// `false`: the files could not be followed (too many, or an error), what changed is not
    /// known.
    pub copied: Option<bool>,
    /// Since when the result is no longer sent to the model, to make room (see `history`).
    pub removed_at: Option<String>,
    /// Images given by an MCP server, the web preview or `read_file` with the result (marked in it as `[image n: …]`).
    pub images: usize,
    /// Conversation of the agent asked by this call.
    pub asked_session: Option<i64>,
    /// The model that let this command run without asking, at the Auto level.
    pub review: Option<Review>,
    /// Their bytes, loaded only for the model (`sessions::put_call_images`).
    #[serde(skip)]
    pub image_data: Vec<Image>,
    /// Not sent: more recent images given by tools are (`sessions::MAX_TOOL_IMAGES`).
    #[serde(skip)]
    pub images_left_out: bool,
}

const COLUMNS: &str = "id, message_id, call_id, tool, args, risk, decision, status, result, started_at, ended_at, target, reason, scope, destination,
    (SELECT undone_at IS NULL FROM file_changes WHERE tool_call_id = tool_calls.id),
    COALESCE((SELECT undone_at FROM file_changes WHERE tool_call_id = tool_calls.id),
             (SELECT max(undone_at) FROM call_files WHERE tool_call_id = tool_calls.id)),
    (SELECT json_group_array(json_object('path', path, 'kind', kind, 'kept', kept)) FROM call_files WHERE tool_call_id = tool_calls.id),
    copied, removed_at, (SELECT count(*) FROM call_images WHERE tool_call_id = tool_calls.id),
    (SELECT s.id FROM sessions s WHERE s.parent_call = tool_calls.id), review";
const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%fZ', 'now')";

fn from_row(r: &Row<'_>) -> rusqlite::Result<ToolCallRecord> {
    let tool: String = r.get(3)?;
    let target: Option<String> = r.get(11)?;
    let (status, started_at): (String, Option<String>) = (r.get(7)?, r.get(9)?);
    let mut args: Value = crate::sessions::json_col(4, &r.get::<_, String>(4)?)?;
    if tool.starts_with(agy::TOOL) {
        agy::without_texts(&mut args);
    }
    let written = status == "done" || (status == "interrupted" && started_at.is_some());
    let undone_at: Option<String> = r.get(16)?;
    let files: Vec<CallFile> = crate::sessions::json_col(17, &r.get::<_, String>(17)?)?;
    Ok(ToolCallRecord {
        undoable: (written && r.get::<_, Option<bool>>(15)? == Some(true))
            || (undone_at.is_none() && files.iter().any(|f| f.kept)),
        undone_at,
        files,
        copied: r.get(18)?,
        removed_at: r.get(19)?,
        images: r.get::<_, i64>(20)? as usize,
        asked_session: r.get(21)?,
        review: r.get::<_, Option<String>>(22)?.map(|t| crate::sessions::json_col(22, &t)).transpose()?,
        image_data: vec![],
        images_left_out: false,
        id: r.get(0)?,
        message_id: r.get(1)?,
        call_id: r.get(2)?,
        maskable: tool == "read_file" && target.as_deref().is_some_and(|t| is_env_file(Path::new(t))),
        args_text: (status == "awaiting" && mcp::is_external(&tool)).then(|| format!("{args:#}")),
        tool,
        target,
        reason: r.get(12)?,
        scope: r.get(13)?,
        destination: r.get(14)?,
        args,
        risk: r.get(5)?,
        decision: r.get(6)?,
        status,
        result: r.get(8)?,
        started_at,
        ended_at: r.get(10)?,
    })
}

impl ToolCallRecord {
    fn is_command(&self) -> bool {
        self.tool == "run_command"
    }

    fn is_ask(&self) -> bool {
        self.tool == ASK_AGENT.name
    }

    fn is_external(&self) -> bool {
        mcp::is_external(&self.tool)
    }

    fn is_page(&self) -> bool {
        self.tool == WEB_PREVIEW.name
    }

    fn is_page_act(&self) -> bool {
        self.tool == WEB_PREVIEW_ACT.name
    }

    /// Whether the call may hold the content of a secret file, for a server that is not the
    /// one it was written on. A command may have printed anything, an MCP server given anything. A call that failed early has
    /// no target: it is not trusted, since its path may be anything (other argument name, unknown tool…).
    fn is_withheld(&self, destination: &str) -> bool {
        // That of a call to another agent is known once it has ended.
        let reads = if self.is_ask() { self.risk.as_deref() == Some("read") } else { tools::spec(&self.tool).is_some_and(|s| s.risk == Risk::Read) };
        let ordinary = match self.tool.as_str() {
            "run_command" => false,
            _ if self.is_external() || self.is_ask() || self.is_page_act() => false,
            // A commit only holds a message and names, unless a hook refused it: its output.
            "git_commit" => self.status != "error",
            // A secret file is refused: its paths are ordinary.
            "move_file" => self.target.is_some(),
            _ => self.target.as_deref().is_some_and(|t| !is_sensitive(Path::new(t))),
        };
        self.destination.as_deref() != Some(destination) && !reads && !ordinary
    }

    /// The user agreed to send the content of this file to the server of then.
    fn is_agreed_content(&self) -> bool {
        // A page of the web is the same for everyone: the agreement is about its address, or the search.
        !self.is_ask() && ![READ_WEB_PAGE.name, SEARCH_WEB.name].contains(&self.tool.as_str()) && self.risk.as_deref() == Some("read") && matches!(self.scope.as_deref(), Some("once" | "session"))
    }

    /// Whether an answer written after this call may repeat what another server must not get.
    pub(crate) fn is_private(&self, destination: &str) -> bool {
        self.is_withheld(destination) || (self.is_agreed_content() && self.destination.as_deref() != Some(destination))
    }

    /// Same, for the content of a secret file, read or changed, and not for what a command or
    /// another server gave.
    pub(crate) fn holds_secret(&self, destination: &str) -> bool {
        let file = !self.is_command() && !self.is_external() && !self.is_ask() && !self.is_page() && !self.is_page_act() && self.tool != "git_commit";
        file && self.started_at.is_some() && self.target.is_some() && self.is_private(destination)
    }

    /// The content it gave to a file, as this server gets it: it can be read again on the disk, unless
    /// the user undid it.
    fn written(&self, destination: &str) -> Option<&str> {
        let wrote = self.tool == "write_file" && self.status == "done" && self.undone_at.is_none() && !self.is_withheld(destination);
        self.args["content"].as_str().filter(|_| wrote)
    }

    /// What its removal takes out of the request, in characters, without its images.
    pub(crate) fn removable_len(&self, destination: &str) -> usize {
        self.written(destination).map_or_else(|| self.full_result(destination).len(), str::len)
    }

    /// The content removed is missing, not replaced by a note: a model that did the same in a new call
    /// would be refused, instead of writing the note in a file.
    pub(crate) fn args_for_model(&self, destination: &str) -> Value {
        if self.removed_at.is_some() && self.written(destination).is_some() {
            return serde_json::json!({ "path": self.args["path"] });
        }
        match (self.is_withheld(destination), &self.target) {
            (false, _) => self.args.clone(),
            (true, Some(path)) if !self.is_command() && !self.is_external() && !self.is_ask() && !self.is_page_act() && self.tool != "git_commit" => serde_json::json!({ "path": path }),
            (true, _) => serde_json::json!({}),
        }
    }

    /// The call, to rebuild the conversation.
    pub(crate) fn request(&self, destination: &str) -> ToolCall {
        ToolCall {
            id: Some(self.call_id.clone()),
            name: self.tool.clone(),
            arguments: self.args_for_model(destination),
        }
    }

    /// Stopped after a change had started, by a crash or a storage error.
    fn may_have_written(&self) -> bool {
        self.status == "interrupted"
            && self.started_at.is_some()
            && matches!(self.risk.as_deref(), Some("write" | "critical"))
    }

    /// A command, an action in the web preview, or a call to an MCP server or another agent, that did something and did not end by itself.
    fn command_stopped(&self) -> bool {
        (self.is_command() || self.is_external() || self.is_ask() || self.is_page_act()) && self.started_at.is_some() && matches!(self.status.as_str(), "cancelled" | "interrupted")
    }

    /// What the model is told. Every call gets a result, or servers refuse the history.
    ///
    /// The content of a secret file is only sent to the server the user agreed to, even
    /// later when the session has moved to another one.
    ///
    /// Once removed, a note takes the place of what this server would have got.
    /// Whether its images go with its result: it is given as it is.
    pub(crate) fn images_for_model(&self, destination: &str) -> bool {
        self.images > 0
            && self.status == "done"
            && self.removed_at.is_none()
            && self.result.as_deref().is_some_and(|r| self.full_result(destination) == r)
    }

    pub(crate) fn result_for_model(&self, destination: &str) -> String {
        let full = self.full_result(destination);
        if let Some(text) = self.written(destination).filter(|_| self.removed_at.is_some()) {
            return format!(
                "{full}\n[The content of this call was removed by Kryn to make room: {} characters. If you still need it, read the file, and always before you change it.]",
                text.chars().count()
            );
        }
        // Of a file written, the result is never what was removed.
        if self.removed_at.is_none() || self.status != "done" || self.tool == "write_file" || self.result.as_ref() != Some(&full) {
            return full;
        }
        let advice = match self.tool.as_str() {
            "read_file" => "read it again, only the part you need, and always before you change the file",
            "use_skill" => "load it again before you go on with the work it is about",
            _ if self.risk.as_deref() == Some("read") => "call the tool again",
            _ => "say so; do not run this again only to see it, it may have effects",
        };
        // Whether it worked is worth its few characters.
        let outcome = full.lines().next().filter(|_| self.is_command()).map(|l| format!(" {l}.")).unwrap_or_default();
        format!("[Result removed by Kryn to make room: {} characters.{outcome} If you still need it, {advice}.]", full.chars().count())
    }

    /// The result, if it had not been removed.
    pub(crate) fn full_result(&self, destination: &str) -> String {
        let r = self.result.as_deref().unwrap_or_default();
        if self.is_agreed_content() && self.status == "done" && self.destination.as_deref() != Some(destination) {
            return if self.is_page() {
                "Not available: the user allowed this page for another model server only.".into()
            } else {
                "Not available: the user allowed this file for another model server only.".into()
            };
        }
        if self.is_command() && self.is_withheld(destination) && self.started_at.is_some() && self.status != "denied" {
            return "Not available: this command was run with another model server.".into();
        }
        if self.is_external() && self.is_withheld(destination) && self.started_at.is_some() && self.status != "denied" {
            return "Not available: this tool was called with another model server.".into();
        }
        if self.is_ask() && self.is_withheld(destination) && self.started_at.is_some() && self.status != "denied" {
            return "Not available: this agent was asked with another model server.".into();
        }
        if self.is_page_act() && self.is_withheld(destination) && self.started_at.is_some() && self.status != "denied" {
            return "Not available: this page was used with another model server.".into();
        }
        match self.status.as_str() {
            "done" => r.to_owned(),
            "error" if self.is_withheld(destination) => "Error: the call failed.".into(),
            "error" => format!("Error: {r}"),
            "denied" => format!("Denied, the tool was not executed: {r}"),
            // Only for a question asked beside the session (`sessions::side`).
            "pending" | "awaiting" | "running" => "In progress: not finished yet.".into(),
            _ if self.command_stopped() && self.is_external() => {
                format!("The call was stopped before its end, it may have had effects. {r}")
            }
            _ if self.command_stopped() && self.is_ask() => "The agent was stopped before its end, it may have changed files.".into(),
            _ if self.command_stopped() && self.is_page_act() => "Stopped: the action may have been done in the page or not, look at it again.".into(),
            _ if self.command_stopped() => format!("The command was stopped before its end, it may have had effects. {r}"),
            _ if self.tool == "git_commit" && self.may_have_written() => {
                "Interrupted: the commit may have been made or not, check with git_diff.".into()
            }
            _ if self.may_have_written() => {
                "Interrupted: the file may have been changed or not, read it again.".into()
            }
            _ => "Not completed: the session was stopped.".into(),
        }
    }
}

pub(crate) fn of_session(conn: &Connection, session_id: i64) -> Result<HashMap<i64, Vec<ToolCallRecord>>> {
    let mut st = conn.prepare(&format!("SELECT {COLUMNS} FROM tool_calls WHERE session_id = ?1 ORDER BY id"))?;
    let mut out: HashMap<i64, Vec<ToolCallRecord>> = HashMap::new();
    for c in st.query_map([session_id], from_row)? {
        let c = c?;
        out.entry(c.message_id).or_default().push(c);
    }
    Ok(out)
}

pub(crate) fn of_message(conn: &Connection, message_id: i64) -> Result<Vec<ToolCallRecord>> {
    let mut st = conn.prepare(&format!("SELECT {COLUMNS} FROM tool_calls WHERE message_id = ?1 ORDER BY id"))?;
    let rows = st.query_map([message_id], from_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn insert(conn: &Connection, session_id: i64, message_id: i64, calls: &[ToolCall]) -> Result<()> {
    for (i, c) in calls.iter().enumerate() {
        conn.execute(
            "INSERT INTO tool_calls (session_id, message_id, call_id, tool, args) VALUES (?1, ?2, ?3, ?4, ?5)",
            (
                session_id,
                message_id,
                c.id.clone().unwrap_or_else(|| format!("call_{message_id}_{i}")),
                &c.name,
                c.arguments.to_string(),
            ),
        )?;
    }
    Ok(())
}

/// Calls of a message that have not ended are marked cancelled.
pub(crate) fn cancel_unfinished(db: &Db, message_id: i64) -> Result<()> {
    db.conn()?.execute(
        &format!(
            "UPDATE tool_calls SET status = 'cancelled', ended_at = {NOW}
             WHERE message_id = ?1 AND status IN ('pending', 'awaiting', 'running')"
        ),
        [message_id],
    )?;
    Ok(())
}

/// Startup recovery, see `sessions::recover_interrupted`.
pub(crate) fn recover_interrupted(conn: &Connection) -> Result<()> {
    conn.execute(
        &format!(
            "UPDATE tool_calls SET status = 'interrupted', ended_at = {NOW}
             WHERE status IN ('pending', 'awaiting', 'running')"
        ),
        [],
    )?;
    Ok(())
}

/// The session stopped on an error: its unfinished calls will not end.
pub(crate) fn interrupt_session(conn: &Connection, session_id: i64) -> Result<()> {
    conn.execute(
        &format!(
            "UPDATE tool_calls SET status = 'interrupted', ended_at = {NOW}
             WHERE session_id = ?1 AND status IN ('pending', 'awaiting', 'running')"
        ),
        [session_id],
    )?;
    Ok(())
}

/// Done, with the images given by an MCP server, the web preview or `read_file`.
fn finish_with_images(db: &Db, id: i64, result: &str, images: &[Image]) -> Result<()> {
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    tx.execute(&format!("UPDATE tool_calls SET status = 'done', result = ?1, ended_at = {NOW} WHERE id = ?2"), (result, id))?;
    for (n, i) in images.iter().enumerate() {
        tx.execute(
            "INSERT INTO call_images (tool_call_id, position, mime, data) VALUES (?1, ?2, ?3, ?4)",
            (id, n as i64, &i.mime, &i.data[..]),
        )?;
    }
    tx.commit()?;
    Ok(())
}

pub(crate) fn finish(db: &Db, id: i64, status: &str, result: &str) -> Result<()> {
    db.conn()?.execute(
        &format!("UPDATE tool_calls SET status = ?1, result = ?2, ended_at = {NOW} WHERE id = ?3"),
        (status, result, id),
    )?;
    Ok(())
}

/// Whether the user allowed this tool on this target, with this server, for the rest of
/// the session. For a page or a search of the web, or an action in the web preview, `target` is its site.
fn allowed_for_session(conn: &Connection, cx: &Runner<'_>, tool: &str, target: &str) -> Result<bool> {
    Ok(conn.query_row(
        // In this conversation, or in those of the agents of the same session. `o`: the call of the session that led to it.
        "SELECT EXISTS (SELECT 1 FROM tool_calls t JOIN sessions s ON s.id = t.session_id LEFT JOIN tool_calls o ON o.id = s.root_call
                        WHERE COALESCE(s.root_id, s.id) = (SELECT COALESCE(root_id, id) FROM sessions WHERE id = ?1)
                        AND t.tool = ?2 AND CASE WHEN t.tool IN ('read_web_page', 'search_web', 'web_preview_act') THEN t.target ->> 'site' ELSE t.target END = ?3 AND t.destination = ?4
                        AND t.decision = 'allow' AND t.decided_by = 'user' AND t.scope = 'session'
                        AND NOT EXISTS (SELECT 1 FROM messages m WHERE m.id IN (t.message_id, o.message_id) AND m.left_at IS NOT NULL))",
        (cx.session_id, tool, target, cx.destination),
        |r| r.get(0),
    )?)
}

/// What the question about a command must say: its files are not as they were when it was last
/// allowed for the session or run, or the agents wrote risky code since without showing it.
/// `known`: it was allowed with these files as they are, and is not asked if this gives nothing.
fn warning(db: &Db, cx: &Runner<'_>, command: &tools::RunCommand, known: bool) -> Result<Option<String>> {
    let conn = db.conn()?;
    let last: Option<(String, Option<String>)> = conn
        .query_row(
            // `CASE`: the target of another tool is not JSON.
            "SELECT t.started_at, t.target ->> '$.files' FROM tool_calls t JOIN sessions s ON s.id = t.session_id LEFT JOIN tool_calls o ON o.id = s.root_call
             WHERE COALESCE(s.root_id, s.id) = (SELECT COALESCE(root_id, id) FROM sessions WHERE id = ?1)
             AND CASE WHEN t.tool = 'run_command' THEN json_remove(t.target, '$.files') = json_remove(?2, '$.files') END
             AND t.destination = ?3 AND t.decision = 'allow' AND t.decided_by = 'user' AND t.scope = 'session' AND t.started_at IS NOT NULL
             AND NOT EXISTS (SELECT 1 FROM messages m WHERE m.id IN (t.message_id, o.message_id) AND m.left_at IS NOT NULL)
             ORDER BY t.started_at DESC, t.id DESC LIMIT 1",
            (cx.session_id, command.target(), cx.destination),
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let (since, files) = last.unwrap_or_default();
    // `None`: never allowed, or before Kryn kept them.
    if let Some(files) = files.filter(|_| !known)
        && let Some(why) = caution::changed(&serde_json::from_str(&files)?, command.files())
    {
        return Ok(Some(why));
    }
    unseen_risks(&conn, cx, &since)
}

/// Risky code that the agents wrote after this time without showing it.
fn unseen_risks(conn: &Connection, cx: &Runner<'_>, since: &str) -> Result<Option<String>> {
    // Those the user accepted one by one were shown. By time: the calls of another agent are
    // numbered after those that follow it.
    let mut st = conn.prepare(
        "SELECT f.path, f.before_text, f.after_text FROM file_changes f JOIN tool_calls t ON t.id = f.tool_call_id JOIN sessions s ON s.id = t.session_id
         WHERE t.ended_at > ?2 AND COALESCE(s.root_id, s.id) = (SELECT COALESCE(root_id, id) FROM sessions WHERE id = ?1)
         AND t.decided_by = 'policy' AND t.status = 'done' AND f.undone_at IS NULL ORDER BY t.ended_at, t.id",
    )?;
    let text = |r: &Row<'_>, i: usize| r.get::<_, Option<String>>(i).map(Option::unwrap_or_default);
    let written = st.query_map((cx.session_id, since), |r| Ok((r.get(0)?, text(r, 1)?, text(r, 2)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(caution::new_risks(written))
}

/// When the user last accepted a command although it was said that the agents had written risky
/// code: at the Auto level, that code is not a question for each new command.
fn told_risks(conn: &Connection, cx: &Runner<'_>) -> Result<String> {
    Ok(conn.query_row(
        "SELECT COALESCE(max(t.started_at), '') FROM tool_calls t JOIN sessions s ON s.id = t.session_id LEFT JOIN tool_calls o ON o.id = s.root_call
         WHERE COALESCE(s.root_id, s.id) = (SELECT COALESCE(root_id, id) FROM sessions WHERE id = ?1)
         AND t.tool = 'run_command' AND t.destination = ?2 AND t.decision = 'allow' AND t.decided_by = 'user' AND t.reason LIKE 'The agent wrote code that may%'
         AND NOT EXISTS (SELECT 1 FROM messages m WHERE m.id IN (t.message_id, o.message_id) AND m.left_at IS NOT NULL)",
        (cx.session_id, cx.destination),
        |r| r.get(0),
    )?)
}

/// Validates, decides and runs one pending call. Only storage failures are returned as
/// `Err`: the rest is the outcome of the call. `changed` is called when the call waits
/// for the user or starts, with whether the session started or stopped waiting; the
/// caller shows the final state. If the turn is cancelled, the call is left unfinished.
pub(crate) async fn run(
    cx: &Runner<'_>,
    call: &ToolCallRecord,
    changed: &(dyn Fn(bool) -> Result<()> + Send + Sync),
) -> Result<()> {
    let db = cx.db;
    // Read for each call: the user may have just allowed a command, or the changes of files.
    let place = cx.project.zip(cx.root);
    let policy = place.map(|(p, root)| ProjectPolicy::load(db, p.id, root)).transpose()?.unwrap_or_default();
    // The agent that the user chose for this message may only read: its level does not change.
    let level = match cx.session.permission_level {
        PermissionLevel::ReadOnly => PermissionLevel::ReadOnly,
        _ => sessions::get(db, cx.session_id)?.permission_level,
    };
    db.conn()?.execute("UPDATE tool_calls SET destination = ?1 WHERE id = ?2", (cx.destination, call.id))?;
    if let Some(plan) = cx.plan.filter(|_| call.tool == PROPOSE_PLAN.name) {
        // Nothing to decide: the user answers about the plan itself.
        db.conn()?.execute(
            &format!(
                "UPDATE tool_calls SET risk = ?1, decision = 'allow', decided_by = 'policy', started_at = {NOW} WHERE id = ?2"
            ),
            (PROPOSE_PLAN.risk.as_str(), call.id),
        )?;
        return match plans::propose(db, plan, &call.args) {
            Ok(text) => finish(db, call.id, "done", &text),
            Err(e) => finish(db, call.id, "error", &e.to_string()),
        };
    }
    // Before looking at the files: the answer must not depend on their content.
    let refusal = |spec: &tools::ToolSpec| {
        if !cx.session.has_tool(spec.name) {
            return Some(format!("The agent of this session does not have the tool {}.", spec.name));
        }
        // It was not given to the model, which may call it all the same.
        if place.is_none() && tools::needs_project(spec.name) {
            return Some(format!("This conversation has no project: there is no folder for {}.", spec.name));
        }
        match decide(level, &policy, spec.risk, Target::Other) {
            Decision::Deny { reason } if spec.risk != Risk::Read => Some(reason),
            _ => None,
        }
    };
    if let Some(spec) = tools::spec(&call.tool)
        && let Some(reason) = refusal(spec)
    {
        db.conn()?.execute(
            "UPDATE tool_calls SET risk = ?1, decision = 'deny', decided_by = 'policy' WHERE id = ?2",
            (spec.risk.as_str(), call.id),
        )?;
        return finish(db, call.id, "denied", &reason);
    }
    let external = cx.external.iter().find(|o| o.tool.name == call.tool);
    let prepared = if let Some(o) = external {
        Call::prepare(cx.servers, o, &call.args)
            .map(|c| (tools::Prepared { risk: Risk::Execute, action: tools::Action::External(c) }, None))
    } else if call.tool == ASK_AGENT.name {
        Ask::prepare(cx, &call.args).map(|a| (tools::Prepared { risk: Risk::Read, action: tools::Action::Agent(a) }, None))
    } else if let Some((project, root)) = place.filter(|_| call.tool == WEB_PREVIEW.name) {
        let copy = root != Path::new(&project.path);
        let (page, project, args) = (cx.servers.page(), project.id, call.args.clone());
        // Each element takes room: only for the agent that can use them.
        let acts = level != PermissionLevel::ReadOnly && cx.session.has_tool(WEB_PREVIEW_ACT.name);
        tokio::select! {
            _ = cx.cancel.cancelled() => return Ok(()),
            r = blocking(move || Look::prepare(page, project, copy, acts, &args)) => r,
        }
        .map(|p| (tools::Prepared { risk: Risk::Read, action: tools::Action::Page(p) }, None))
    } else if let Some((project, root)) = place.filter(|_| call.tool == WEB_PREVIEW_ACT.name) {
        let copy = root != Path::new(&project.path);
        let (page, project, args, root) = (cx.servers.page(), project.id, call.args.clone(), PathBuf::from(root));
        tokio::select! {
            _ = cx.cancel.cancelled() => return Ok(()),
            r = blocking(move || Act::prepare(page, project, &root, copy, &args)) => r,
        }
        .map(|a| (tools::Prepared { risk: Risk::Execute, action: tools::Action::PageAct(Box::new(a)) }, None))
    } else if call.tool == READ_WEB_PAGE.name {
        ReadPage::prepare(&call.args).map(|p| (tools::Prepared { risk: Risk::Read, action: tools::Action::Web(p) }, None))
    } else if call.tool == SEARCH_WEB.name {
        SearchWeb::prepare(&call.args).map(|s| (tools::Prepared { risk: Risk::Read, action: tools::Action::Search(s) }, None))
    } else if call.tool == USE_SKILL.name {
        let (chosen, args) = (Chosen::read(cx.st, cx.project.map(|p| p.id))?, call.args.clone());
        tokio::select! {
            _ = cx.cancel.cancelled() => return Ok(()),
            r = blocking(move || Use::prepare(&chosen, &args)) => r,
        }
        .map(|u| (tools::Prepared { risk: Risk::Read, action: tools::Action::Skill(u) }, None))
    } else if let Some((project, root)) = place {
        let (name, args, reach) = (call.tool.clone(), call.args.clone(), folders::reach(db, project.id, root)?);
        // Read at each command: the user may have just approved the file.
        let env = if name == "run_command" {
            match project_file::applied(db, project.id) {
                Ok(env) => env,
                Err(e) => return finish(db, call.id, "error", &e.to_string()),
            }
        } else {
            Default::default()
        };
        tokio::select! {
            _ = cx.cancel.cancelled() => return Ok(()),
            r = blocking(move || {
                let p = tools::prepare(&name, &args, reach, &env)?;
                let secret = matches!(p.action.target(), Target::Secret(_));
                let diff = p.action.change().filter(|_| secret).map(|c| c.diff());
                let diff = diff.or_else(|| p.action.relocation().and_then(|r| r.diff()));
                Ok((p, diff))
            }) => r,
        }
    } else {
        // Those that exist were refused above.
        Err(CoreError::InvalidInput(format!("Unknown tool “{}”.", call.tool)))
    };
    let (prepared, shown_diff) = match prepared {
        Ok(p) => p,
        Err(e) => return finish(db, call.id, "error", &e.to_string()),
    };

    let action = prepared.action;
    let target = action.target();
    // The user put this very command in the list of the project: nothing more to say about it.
    let listed = level == PermissionLevel::Autonomous && matches!(target, Target::Command(argv) if policy.allowed_commands.iter().any(|c| c == argv))
        && action.command().is_some_and(|c| c.caution() != Some(caution::BATCH));
    let asked_risk = if listed { Risk::Execute } else { prepared.risk };
    let risk = effective_risk(&policy, asked_risk, target);
    let target_name = match target {
        Target::Path(p) | Target::Secret(p) => Some(display_rel(p)),
        _ => action.description(),
    };
    let mut decision = decide(level, &policy, asked_risk, target);
    if let (Decision::Ask { reason }, Some(why)) = (&mut decision, action.command().and_then(|c| c.caution())) {
        *reason = why.to_owned();
    }
    // What the user allowed for the session did not include it.
    let repeats = match &action {
        tools::Action::Agent(ask) if ask.elsewhere() => ask.may_repeat(cx)?,
        tools::Action::PageAct(a) if a.gives_file() => true,
        tools::Action::PageAct(a) if !a.types() => false,
        tools::Action::Web(_) | tools::Action::Search(_) | tools::Action::PageAct(_) => delegation::knows_secret(db, cx.session_id)?,
        _ => false,
    };
    if repeats {
        decision = match &action {
            tools::Action::Web(_) => Decision::Ask {
                reason: "This conversation holds a secret file, which the address may repeat. Kryn asks each time.".into(),
            },
            tools::Action::PageAct(a) if a.gives_file() => Decision::Ask {
                reason: "The page gets the content of this file. Kryn asks each time.".into(),
            },
            tools::Action::PageAct(_) => Decision::Ask {
                reason: "This conversation holds a secret file, which the text may repeat. Kryn asks each time.".into(),
            },
            tools::Action::Search(_) => Decision::Ask {
                reason: "This conversation holds a secret file, which the search may repeat. Kryn asks each time.".into(),
            },
            _ => Decision::Ask {
                reason: "The task may repeat the output of a command or a secret file, which the server of this agent did not get. Kryn asks each time.".into(),
            },
        };
    }
    db.conn()?.execute(
        "UPDATE tool_calls SET risk = ?1, target = ?2 WHERE id = ?3",
        (risk.as_str(), &target_name, call.id),
    )?;
    if let Some(c) = action.change().filter(|_| shown_diff.is_none()) {
        db.conn()?.execute(
            "INSERT INTO file_changes (tool_call_id, path, before_text, after_text) VALUES (?1, ?2, ?3, ?4)",
            (call.id, &target_name, &c.before, &c.after),
        )?;
    }

    // (decided by, answer, reason of a refusal)
    let (by, answer, refusal) = match decision {
        Decision::Allow => ("policy", None, None),
        Decision::Deny { reason } => ("policy", Some(Answer::Deny), Some(reason)),
        Decision::Ask { reason } => {
            let rememberable = matches!(risk, Risk::Read | Risk::Execute) && target_name.is_some() && !repeats;
            let known = match &target_name {
                Some(t) if rememberable => allowed_for_session(&*db.conn()?, cx, &call.tool, &action.site().unwrap_or_else(|| t.clone()))?,
                _ => false,
            };
            let ordinary = action.command().filter(|_| rememberable);
            let auto = ordinary.filter(|_| level == PermissionLevel::Auto && !known);
            let warned = match ordinary {
                // One whose script has changed is reviewed as a new one.
                Some(_) if auto.is_some() => {
                    let conn = db.conn()?;
                    let since = told_risks(&conn, cx)?;
                    unseen_risks(&conn, cx, &since)?
                }
                Some(c) => warning(db, cx, c, known)?,
                None => None,
            };
            let verdict = match auto.filter(|_| warned.is_none()) {
                Some(c) => Some(review::judge(cx, c).await?),
                None => None,
            };
            let (reviewed, doubt) = match verdict {
                // The user may have changed the level meanwhile.
                Some(Verdict::Allow(r)) => ((sessions::get(db, cx.session_id)?.permission_level == PermissionLevel::Auto).then_some(r), None),
                Some(Verdict::Ask(why)) => (None, Some(why)),
                Some(Verdict::Stopped) => return Ok(()),
                None => (None, None),
            };
            let (answer, note) = if let Some(r) = &reviewed {
                db.conn()?.execute("UPDATE tool_calls SET review = ?1 WHERE id = ?2", (serde_json::to_string(r)?, call.id))?;
                (Answer::Once, None)
            } else if known && warned.is_none() {
                (Answer::Session, None)
            } else {
                let reason = warned.or(doubt).unwrap_or(reason);
                db.conn()?.execute(
                    "UPDATE tool_calls SET status = 'awaiting', reason = ?1 WHERE id = ?2",
                    (&reason, call.id),
                )?;
                let (sender, receiver) = oneshot::channel();
                let pending = Pending {
                    sender,
                    maskable: action.maskable(),
                    rememberable,
                    for_project: level == PermissionLevel::Autonomous && rememberable && action.command().is_some_and(|c| c.at_root()),
                    diff: shown_diff,
                };
                cx.confirmations.lock()?.insert(call.id, pending);
                changed(true)?;
                let answer = tokio::select! {
                    _ = cx.cancel.cancelled() => None,
                    a = receiver => a.ok(),
                };
                let Some(answer) = answer else {
                    cx.confirmations.lock()?.remove(&call.id);
                    return Ok(());
                };
                answer
            };
            let refusal = (answer == Answer::Deny).then(|| match note {
                Some(n) => format!("Refused by the user. Reason: {n}"),
                None => "Refused by the user.".to_owned(),
            });
            if reviewed.is_some() { ("policy", None, None) } else { ("user", Some(answer), refusal) }
        }
    };

    if cx.cancel.is_cancelled() {
        return Ok(());
    }
    if answer == Some(Answer::Project)
        && let Some((project, c)) = cx.project.zip(action.command())
    {
        allow_command(db, project.id, &c.argv)?;
    }
    let scope = match answer {
        Some(Answer::Once) => Some("once"),
        Some(Answer::Session | Answer::Project) => Some("session"),
        Some(Answer::Masked) => Some("masked"),
        Some(Answer::Deny) | None => None,
    };
    db.conn()?.execute(
        &format!(
            "UPDATE tool_calls SET decision = ?1, decided_by = ?2, scope = ?3, status = ?4, started_at = {NOW}
             WHERE id = ?5"
        ),
        (
            if refusal.is_none() { "allow" } else { "deny" },
            by,
            scope,
            if refusal.is_none() { "running" } else { "denied" },
            call.id,
        ),
    )?;
    if let Some(reason) = refusal {
        finish(db, call.id, "denied", &reason)?;
        return changed(by == "user");
    }
    changed(by == "user")?;
    if let tools::Action::Agent(ask) = &action {
        return delegation::run(cx, call.id, ask, changed).await;
    }

    let masked = answer == Some(Answer::Masked);
    let stop = cx.cancel.clone();
    let command = action.command().is_some() || external.is_some();
    // Not abandoned when the user stops: the history must say whether the file changed, and
    // what a command did.
    let must_end = action.must_end();
    let watched = cx.root.filter(|_| external.is_some_and(Offered::acts_here));
    let before = match watched {
        Some(root) => copy_files(cx, root).await?,
        None => None,
    };
    if watched.is_some() && cx.cancel.is_cancelled() {
        // Nothing was run.
        db.conn()?.execute("UPDATE tool_calls SET started_at = NULL WHERE id = ?1", [call.id])?;
        return Ok(());
    }
    if watched.is_some() {
        db.conn()?.execute("UPDATE tool_calls SET copied = ?1 WHERE id = ?2", (before.is_some(), call.id))?;
    }
    let relocated = action.relocation().map(|r| r.files());
    if let Some(files) = &relocated {
        // Before, and on the disk for good: neither a crash nor a power cut may lose the content.
        db.synced(|conn| keep_files(conn, call.id, files))?;
    }
    let (live, mut output) = mpsc::unbounded_channel();
    let execution = blocking(move || match &action {
        // With the images it may give. Its values cannot be hidden.
        tools::Action::External(_) | tools::Action::Page(_) if masked => Err(CoreError::Internal("this action cannot hide values".into())),
        tools::Action::External(c) => c.execute(&stop).map(|r| (r.text, r.images)),
        tools::Action::Page(p) => p.execute(),
        // Never an image when the values must be hidden, whatever its first bytes.
        tools::Action::ReadFile(r) if !masked => match r.image()? {
            Some((text, image)) => Ok((text, vec![image])),
            None => r.execute(masked, &stop).map(|text| (text, vec![])),
        },
        a => a.execute(masked, &stop, &|text| {
            let _ = live.send(text);
        })
        .map(|text| (text, vec![])),
    });
    tokio::pin!(execution);
    let outcome = loop {
        tokio::select! {
            r = &mut execution => break r,
            Some(text) = output.recv() => (cx.output)(call.id, text),
            _ = cx.cancel.cancelled(), if !must_end => return Ok(()),
        }
    };
    if relocated.is_some() && outcome.is_err() {
        // Nothing was done: there is nothing to put back.
        db.conn()?.execute("DELETE FROM call_files WHERE tool_call_id = ?1", [call.id])?;
    }
    match outcome {
        Ok((text, images)) => finish_with_images(db, call.id, &text, &images),
        Err(e) if command && cx.cancel.is_cancelled() => finish(db, call.id, "cancelled", &e.to_string()),
        Err(e) => finish(db, call.id, "error", &e.to_string()),
    }?;
    // Also after a failure: the server may have done a part of the work. Once the result is
    // safe: it must not be lost with the files.
    if let Some((root, before)) = watched.zip(before)
        && follow_files(cx, root, call.id, before).await.is_err()
    {
        db.conn()?.execute("UPDATE tool_calls SET copied = 0 WHERE id = ?1", [call.id])?;
    }
    Ok(())
}

/// Keeps what changed since `before`.
async fn follow_files(cx: &Runner<'_>, root: &Path, call_id: i64, before: Arc<outside::Copy>) -> Result<()> {
    let folder = root.to_owned();
    let (after, files) = blocking(move || {
        let after = outside::copy_after(&folder, &before).map(|after| outside::share(&folder, after));
        let files = after.as_ref().map(|after| outside::changes(&folder, &before, after));
        Ok((after, files))
    })
    .await?;
    *cx.files.lock().unwrap_or_else(|e| e.into_inner()) = after;
    let files = files.ok_or_else(|| CoreError::Internal("too many files".into()))?;
    keep_files(&mut *cx.db.conn()?, call_id, &files)
}

/// Before a call. `None`: too many files, or the user stopped.
async fn copy_files(cx: &Runner<'_>, root: &Path) -> Result<Option<Arc<outside::Copy>>> {
    let last = || cx.files.lock().unwrap_or_else(|e| e.into_inner());
    let (root, previous, stop) = (root.to_owned(), last().clone().or_else(|| outside::last(root)), cx.cancel.clone());
    let copy = blocking(move || Ok(outside::copy(&root, previous.as_deref(), &stop).map(|copy| outside::share(&root, copy)))).await?;
    last().clone_from(&copy);
    Ok(copy)
}

fn keep_files(conn: &mut Connection, call_id: i64, files: &[outside::Changed]) -> Result<()> {
    let tx = conn.transaction()?;
    for f in files {
        let kind = match f.kind {
            outside::Kind::Created => "created",
            outside::Kind::Changed => "changed",
            outside::Kind::Deleted => "deleted",
        };
        tx.execute(
            "INSERT INTO call_files (tool_call_id, path, kind, kept, before_content, after_content) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            (call_id, &f.path, kind, f.kept, f.before.as_deref(), f.after.as_deref()),
        )?;
    }
    tx.commit()?;
    Ok(())
}

pub(crate) async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f)
        .await
        .unwrap_or_else(|e| Err(CoreError::Internal(format!("tool task failed: {e}"))))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A hook may print anything, as a command.
    #[test]
    fn the_message_of_a_hook_stays_with_its_server() {
        let call = |status: &str, result: &str| ToolCallRecord {
            args_text: None,
            files: vec![],
            copied: None,
            removed_at: None,
            images: 0,
            asked_session: None,
            review: None,
            image_data: vec![],
            images_left_out: false,
            id: 1,
            message_id: 1,
            call_id: "c".into(),
            tool: "git_commit".into(),
            args: serde_json::json!({ "message": "m", "paths": ["a"] }),
            risk: Some("critical".into()),
            decision: Some("allow".into()),
            status: status.into(),
            result: Some(result.into()),
            started_at: Some("x".into()),
            ended_at: None,
            target: Some("{}".into()),
            reason: None,
            scope: Some("once".into()),
            maskable: false,
            destination: Some("http://a".into()),
            undoable: false,
            undone_at: None,
        };
        let refused = call("error", "Git answered: KEY=secret");
        assert!(refused.result_for_model("http://a").contains("secret"));
        assert_eq!(refused.result_for_model("http://b"), "Error: the call failed.");
        assert_eq!(refused.args_for_model("http://b"), serde_json::json!({}));
        let done = call("done", "Commit abc made.");
        assert_eq!(done.result_for_model("http://b"), "Commit abc made.");
        assert_eq!(done.args_for_model("http://b"), done.args);
    }
}
