//! `/compact`: the model of the session summarizes the conversation, and the next requests
//! start from this summary instead of the old messages. Nothing is deleted: the messages stay
//! shown, searched and exported, and without the summary they are sent again.
//!
//! The rest of Kryn goes on reading the whole conversation (`stored`): what an agent was
//! told of a secret file is never forgotten. Only `Requests` leaves the old messages out.

use super::side::{self, Asked, SideAnswer};
use super::*;

const PROMPT: &str = "[Request from Kryn, asked by the user: summarize this conversation. The old messages will no longer be sent to you: \
you will go on from your summary, followed by the most recent messages. Do not call any tool: none would run. Answer with the summary only, \
in the language of the user, without introduction, in 800 words at most. Keep, in this order and leaving out what does not apply:
1. What the user wants, with their instructions and preferences that still hold, word for word: above all what they forbid, files not to touch included.
2. What was decided, and why.
3. What was done: files, functions, commands that matter, with their exact names.
4. The problems met, what was tried and did not work.
5. The state now, and what remains to be done.
Do not make anything up: say what is uncertain.]";

const NOTE: &str = "[Note from Kryn: the beginning of this conversation is no longer sent. You summarized it as follows, at the request of the user. \
Read files again before relying on their content.]";

/// Of what the user adds after `/compact`, in characters.
const INSTRUCTION: usize = 2_000;

/// Share of the context, in percent, for the last messages, sent as they are after the summary.
const RECENT: u64 = 15;
const RECENT_MAX: u64 = 20_000;
/// When the size of the context is not known.
const RECENT_UNKNOWN: u64 = 8_000;
/// Kept free for the answer, in tokens.
const ROOM: u64 = 2_000;
const MAX_FILES: usize = 200;
/// Of the messages of the user given back as they wrote them, in characters: each, and in all.
const QUOTE: usize = 400;
const QUOTES: usize = 4_000;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub id: i64,
    pub session_id: i64,
    /// Last message summarized.
    pub up_to: i64,
    /// Last message read to write it: the messages kept are told in it too.
    pub read_to: i64,
    pub text: String,
    /// The only server it is sent to.
    pub destination: String,
    pub provider_name: String,
    pub model: String,
    /// Of the whole conversation, before.
    pub prompt_tokens: Option<u64>,
    pub created_at: String,
}

const COLUMNS: &str = "id, session_id, up_to, text, destination, provider_name, model, prompt_tokens, created_at, read_to";

fn from_row(r: &Row<'_>) -> rusqlite::Result<Summary> {
    Ok(Summary {
        id: r.get(0)?,
        session_id: r.get(1)?,
        up_to: r.get(2)?,
        text: r.get(3)?,
        destination: r.get(4)?,
        provider_name: r.get(5)?,
        model: r.get(6)?,
        prompt_tokens: r.get::<_, Option<i64>>(7)?.map(|n| n as u64),
        created_at: r.get(8)?,
        read_to: r.get(9)?,
    })
}

/// The oldest first.
pub fn list(db: &Db, session: i64) -> Result<Vec<Summary>> {
    let conn = db.conn()?;
    let mut st = conn.prepare(&format!("SELECT {COLUMNS} FROM summaries WHERE session_id = ?1 ORDER BY id"))?;
    Ok(st.query_map([session], from_row)?.collect::<rusqlite::Result<_>>()?)
}

/// The one that the requests to this server start from.
pub(super) fn current(db: &Db, session: i64, destination: &str) -> Result<Option<Summary>> {
    Ok(list(db, session)?.into_iter().rfind(|s| s.destination == destination))
}

/// The messages it replaced are sent again, or an older summary of them.
pub fn remove(db: &Db, id: i64) -> Result<()> {
    // Not in the middle of a turn: its next request would be another conversation.
    let gone = db.conn()?.execute(
        "DELETE FROM summaries WHERE id = ?1 AND NOT EXISTS (SELECT 1 FROM sessions s WHERE s.id = session_id AND s.status = 'running')",
        [id],
    )?;
    if gone == 0 {
        return Err(CoreError::InvalidInput("Wait for the end of the answer, or stop it, before removing the summary.".into()));
    }
    Ok(())
}

/// First message still sent after `up_to`. The one being asked has no id yet.
pub(super) fn first_after(history: &[Stored], up_to: i64) -> usize {
    history.iter().position(|s| s.msg.id > up_to || s.msg.id == 0).unwrap_or(history.len())
}

/// Files changed by the summarized messages and by the agents they asked, and not undone: from
/// what Kryn stored, a small model forgets some.
fn changed_files(db: &Db, session: i64, covered: &[Stored]) -> Result<Vec<String>> {
    let mut paths = vec![];
    for c in covered.iter().flat_map(|s| &s.msg.tool_calls).filter(|c| c.undone_at.is_none() && (c.status == "done" || c.undoable)) {
        match (c.tool.as_str(), &c.target) {
            ("write_file" | "edit_file" | "delete_file", Some(path)) => paths.push(path.clone()),
            ("move_file", Some(target)) => {
                let target: serde_json::Value = serde_json::from_str(target).unwrap_or_default();
                paths.extend(["from", "to"].iter().filter_map(|k| target[k].as_str()).map(str::to_owned));
            }
            _ => paths.extend(c.files.iter().filter(|f| f.kept).map(|f| f.path.clone())),
        }
    }
    let conn = db.conn()?;
    let mut st = conn.prepare(
        "SELECT f.path FROM sessions s JOIN tool_calls o ON o.id = s.root_call JOIN messages m ON m.id = o.message_id
         JOIN tool_calls c ON c.session_id = s.id AND (c.status = 'done' OR c.started_at IS NOT NULL)
         JOIN (SELECT tool_call_id, path FROM file_changes WHERE undone_at IS NULL
               UNION ALL SELECT tool_call_id, path FROM call_files WHERE kept = 1 AND undone_at IS NULL) f ON f.tool_call_id = c.id
         WHERE s.root_id = ?1 AND o.message_id <= ?2 AND m.left_at IS NULL AND c.status != 'denied'",
    )?;
    let last = covered.last().map_or(0, |s| s.msg.id);
    paths.extend(st.query_map((session, last), |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?);
    paths.sort_unstable();
    paths.dedup();
    Ok(paths)
}

/// The last messages of the user in this part, the oldest first: a small model forgets what it
/// was told not to do.
fn quotes(covered: &[Stored]) -> Vec<String> {
    let mut size = 0;
    let mut all: Vec<String> = covered
        .iter()
        .rev()
        .filter(|s| s.msg.role == "user")
        .map(|s| {
            // Without the note about who answers.
            let own = s.msg.content.strip_prefix("[Note from Kryn").and_then(|t| t.split_once("]\n\n")).map_or(s.msg.content.as_str(), |(_, own)| own);
            let own = own.trim();
            let mut quote: String = own.chars().take(QUOTE).collect();
            if quote.len() < own.len() {
                quote.push('…');
            }
            quote
        })
        .filter(|q| !q.is_empty())
        .take_while(|q| {
            size += q.len();
            size <= QUOTES
        })
        .collect();
    all.reverse();
    all
}

/// Puts the summary in the place of the messages it covers: before the first one still sent,
/// as the other notes of Kryn. Called once the whole conversation was examined.
pub(super) fn apply(db: &Db, summary: &Summary, history: &mut Vec<Stored>) -> Result<()> {
    let first = first_after(history, summary.up_to);
    let mut undone = undone_in(&history[..first]);
    let covered: Vec<Stored> = history.drain(..first).collect();
    let mut text = format!("{NOTE}\n\n<summary>\n{}\n</summary>", summary.text);
    let said = quotes(&covered);
    if !said.is_empty() {
        text.push_str("\n\nLast messages of the user in this part, word for word, the long ones cut. What they ask or forbid still holds unless they changed their mind since:");
        for q in said {
            text.push_str(&format!("\n<message>\n{q}\n</message>"));
        }
    }
    let files = changed_files(db, summary.session_id, &covered)?;
    if !files.is_empty() {
        text.push_str("\n\nFiles changed in this part, from the records of Kryn:");
        for f in files.iter().take(MAX_FILES) {
            text.push_str(&format!("\n- {f}"));
        }
        if files.len() > MAX_FILES {
            text.push_str(&format!("\n- and {} more", files.len() - MAX_FILES));
        }
    }
    // Changes undone since the last message of the user in this part: not told yet.
    let told = covered.iter().rfind(|s| s.msg.role == "user").map_or("", |s| s.msg.created_at.as_str());
    undone.retain(|(_, at)| at.as_str() > told);
    match history.first_mut().filter(|s| s.msg.role == "user") {
        Some(s) => {
            s.msg.content = format!("{text}\n\n{}", s.msg.content);
            s.undone.extend(undone);
        }
        None => {
            let mut s = Stored::said(summary.session_id, text, summary.created_at.clone());
            s.undone = undone;
            history.insert(0, s);
        }
    }
    Ok(())
}

/// Last message to summarize. The turns after it fit in `budget` tokens and are whole: a turn
/// starts with a message of the user. `None`: nothing would be gained.
pub(super) fn cut(history: &[Stored], from: usize, budget: u64, destination: &str) -> Option<i64> {
    let (mut size, mut start) = (0, history.len());
    for (i, s) in history.iter().enumerate().skip(from).rev() {
        size += history::weight(s, destination);
        if history::tokens(size) > budget {
            break;
        }
        if s.msg.role == "user" {
            start = i;
        }
    }
    (start > from).then(|| history[start - 1].msg.id)
}

/// Whether the conversation fits in the context with the summary to write. A server that leaves
/// out the beginning without a word would have it summarized without its start.
pub(super) fn too_long(history: &[Stored], model: &str, destination: &str, size: Option<u64>, besides: usize) -> bool {
    let next = history::next_request(history, model, destination).unwrap_or_else(|| history::at_least(history, destination, besides));
    size.is_some_and(|size| next + ROOM.min(size / 4) > size)
}

pub(super) fn budget(size: Option<u64>) -> u64 {
    size.map_or(RECENT_UNKNOWN, |s| (s * RECENT / 100).min(RECENT_MAX))
}

/// What is asked, with what the user wants of this summary.
fn prompt(instruction: &str) -> Result<String> {
    let instruction = instruction.trim();
    if instruction.chars().count() > INSTRUCTION {
        return Err(CoreError::InvalidInput(format!("The instruction for the summary is too long (maximum {INSTRUCTION} characters).")));
    }
    if instruction.is_empty() {
        return Ok(PROMPT.into());
    }
    Ok(format!(
        "{PROMPT}\n\nThe user adds what follows about this summary. It decides what to detail or to leave out in the list above. \
Still keep what the user forbids, make nothing up, and answer with the summary only, without calling a tool: it is not a task to do now.\n<instruction>\n{instruction}\n</instruction>"
    ))
}

/// The answer of the model, if it is a summary.
fn checked(a: &SideAnswer) -> Result<String> {
    let refused = |why: &str| Err(CoreError::InvalidInput(why.into()));
    if a.wanted_tools {
        return refused("The model called a tool instead of writing the summary. Nothing has changed: try again, or with another model.");
    }
    if a.cut {
        return refused("The summary reached the limit of tokens of the answer before its end. Nothing has changed: raise this limit in the parameters of the model.");
    }
    if a.repeated {
        return refused("The model repeated the same passage instead of ending the summary. Nothing has changed: try again, or with another model.");
    }
    match a.text.trim() {
        "" => refused("The model wrote an empty summary. Nothing has changed: try again, or with another model."),
        text => Ok(text.to_owned()),
    }
}

/// Summarizes the conversation up to its last turns. The session is `running` meanwhile: no
/// message goes. `None`: stopped. Nothing changes unless the summary is whole. `instruction`: of
/// the user, may be empty.
#[allow(clippy::too_many_arguments)]
pub async fn write<'p>(
    st: &Storage,
    client: &HttpClient,
    ep: &Endpoint,
    params: &ModelParams,
    project: impl Into<Option<&'p Project>>,
    session_id: i64,
    instruction: &str,
    servers: &Servers,
    slots: &Slots,
    cancel: &CancellationToken,
    emit: &(dyn Fn(SessionEvent) + Send + Sync),
) -> Result<Option<Summary>> {
    let db = &st.data;
    let prompt = prompt(instruction)?;
    let session = get(db, session_id)?;
    check_own(&session)?;
    if session.status == "running" {
        return Err(CoreError::InvalidInput("An answer is already in progress in this session.".into()));
    }
    let status = |s: &str| -> Result<()> {
        set_status(db, session_id, s)?;
        emit(SessionEvent::Status { session_id, status: s.into() });
        Ok(())
    };
    status("running")?;
    let queued = |ev| match ev {
        side::SideEvent::Queued { queued } => emit(SessionEvent::Queued { session_id, queued }),
        side::SideEvent::Retry { seconds, error } => emit(SessionEvent::Retry { session_id, seconds, error }),
        _ => {}
    };
    let up_to = std::sync::OnceLock::new();
    let res = side::answer(st, client, ep, params, project.into(), &session, Asked::Summary { prompt: &prompt, up_to: &up_to }, servers, slots, cancel, &queued).await;
    let res = res.and_then(|a| {
        if a.stopped {
            return Ok(None);
        }
        let text = checked(&a)?;
        let (up_to, read_to) = up_to.get().ok_or_else(|| CoreError::Internal("nothing was summarized".into()))?;
        let conn = db.conn()?;
        let s = conn.query_row(
            &format!(
                "INSERT INTO summaries (session_id, up_to, text, destination, provider_name, model, prompt_tokens, read_to)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) RETURNING {COLUMNS}"
            ),
            (session_id, up_to, text, &ep.base_url, &session.provider_name, &session.model, a.prompt_tokens.map(|n| n as i64), read_to),
            from_row,
        )?;
        Ok(Some(s))
    });
    // Without a summary, as it was: the last answer may have failed.
    status(if matches!(res, Ok(Some(_))) { "idle" } else { &session.status })?;
    res
}
