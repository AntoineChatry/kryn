//! Conversations held by Antigravity (see `antigravity`): Kryn sends the messages of the user, keeps
//! and shows what comes back, and asks the user what Antigravity asks. The tools, their rules and
//! the history given to the model are those of Antigravity.
//!
//! Only a conversation that the user created with it works with it, and only for a message they
//! wrote: Kryn never starts it by itself (tasks, duels, plans, "until it passes", other agents).

use std::collections::{BTreeSet, HashMap};

use base64::Engine;
use serde_json::Value;
use tokio::sync::mpsc;

use super::*;
use crate::antigravity::{Client, Incoming, Program, Setup, THINKING};
use crate::diff::{file_diff, FileDiff};
use crate::model_params::Reasoning;
use crate::paths::{display_rel, resolve_for_write, ProjectPath};
use crate::permissions::{effective_risk, ProjectPolicy, Target};
use crate::process::Output;
use crate::sensitive::is_sensitive;
use crate::tool_calls::Answer;

/// Before the names of its tools: some are those of Kryn.
pub(crate) const TOOL: &str = "agy:";
/// Bytes of the changes kept for one call.
const MAX_CHANGES: usize = 1024 * 1024;
/// Bytes of the arguments kept for one call.
const MAX_INPUT: usize = 64 * 1024;
/// Time left to end once the user stops.
const STOP: Duration = Duration::from_secs(5);

pub fn not_with_it() -> CoreError {
    CoreError::InvalidInput("Not with Antigravity: it only answers the messages you write, in a conversation created with it.".into())
}

/// Makes a new session a conversation of Antigravity.
pub fn hold(db: &Db, session: &Session) -> Result<Session> {
    if session.project_id.is_none() {
        return Err(CoreError::InvalidInput("Antigravity works in the folder of a project: choose one first.".into()));
    }
    if session.agent.is_some() {
        return Err(CoreError::InvalidInput("Antigravity is an agent itself: it does not take the agents of Kryn.".into()));
    }
    db.conn()?.execute("UPDATE sessions SET agy = '', mcp_tools = NULL WHERE id = ?1", [session.id])?;
    get(db, session.id)
}

/// The changes shown for one of its calls.
pub fn changes(db: &Db, call_id: i64) -> Result<Vec<Change>> {
    let args: String = db
        .conn()?
        .query_row("SELECT args FROM tool_calls WHERE id = ?1 AND substr(tool, 1, 4) = ?2", (call_id, TOOL), |r| r.get(0))
        .optional()?
        .ok_or_else(|| CoreError::NotFound("This change was not kept.".into()))?;
    let args: Value = serde_json::from_str(&args)?;
    let all = args["changes"].as_array().into_iter().flatten();
    let show = |c: &Value| {
        let mut d = file_diff(c["path"].as_str()?, c["old"].as_str(), c["new"].as_str()?);
        let blind = d.created && c["absent"] != true;
        d.created &= !blind;
        if c["part"] == true {
            // Where it is in the file is not known, nor what follows it.
            for l in &mut d.lines {
                (l.old, l.new) = (None, None);
                l.ending = if l.ending == "none" { "lf" } else { l.ending };
            }
        }
        Some(Change { diff: d, blind })
    };
    Ok(all.filter_map(show).collect())
}

/// The arguments of a call for the interface: the texts of the changes are asked apart (`changes`).
pub(crate) fn without_texts(args: &mut Value) {
    for c in args["changes"].as_array_mut().into_iter().flatten() {
        *c = json!({ "path": c["path"] });
    }
}

/// Where a file it names really is, once the links are followed. `None`: outside the project, or a
/// file of secrets. Kryn does not read it, nor keeps more of it than what the user was shown.
fn open_place(root: &Path, path: &str) -> Option<ProjectPath> {
    let p = resolve_for_write(root, path).ok()?;
    (!is_sensitive(&p.rel) && !is_sensitive(Path::new(path))).then_some(p)
}

/// What it asks to change, as it would be in the whole file: with the question, it only gives the
/// part it replaces, and nothing of a file it replaces whole. `room`: bytes that can still be kept.
fn in_file(root: &Path, change: &mut Value, room: &mut usize) {
    let place = open_place(root, change["path"].as_str().unwrap_or_default());
    let new = change["new"].as_str().unwrap_or_default().to_owned();
    let mut now = None;
    if let Some(ProjectPath { abs: file, .. }) = place {
        match std::fs::metadata(&file) {
            Ok(m) if m.is_file() && m.len() as usize * 2 + new.len() <= *room => now = std::fs::read_to_string(&file).ok(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => change["absent"] = true.into(),
            _ => {}
        }
    }
    let whole = match (change["old"].as_str(), now) {
        (None, now) => now.map(|now| (now, new)),
        (Some(old), Some(now)) if old == now => return,
        (Some(old), Some(now)) => once(&now, old).map(|at| {
            let after = [&now[..at], &new, &now[at + old.len()..]].concat();
            (now, after)
        }),
        _ => None,
    };
    if let Some((old, new)) = whole {
        *room = room.saturating_sub(old.len() + new.len());
        (change["old"], change["new"]) = (old.into(), new.into());
    } else if change["old"].is_string() {
        change["part"] = true.into();
    }
}

/// Where `part` is, if it is in one place only: elsewhere too, it is not known which one is meant.
fn once(text: &str, part: &str) -> Option<usize> {
    let at = text.find(part)?;
    let next = at + part.chars().next()?.len_utf8();
    text[next..].find(part).is_none().then_some(at)
}

/// A change that it makes, or asks to make.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    #[serde(flatten)]
    pub diff: FileDiff,
    /// The whole file is written, and what it held before is not known: it may be lost.
    pub blind: bool,
}

fn size_of(changes: &[Value]) -> usize {
    changes.iter().map(|c| c["old"].as_str().map_or(0, str::len) + c["new"].as_str().map_or(0, str::len)).sum()
}

struct Open {
    id: i64,
    text: String,
    reasoning: String,
    /// Already sent to the interface: bytes, and UTF-16 units.
    sent: (usize, usize),
    offsets: (usize, usize),
    /// It has calls: what is written next goes in another message.
    calls: bool,
    saved: Instant,
}

struct Kept {
    row: i64,
    message: i64,
    args: Value,
    /// The user is being asked: what they see does not change.
    asked: bool,
    /// They answered.
    answered: bool,
    /// How it ended, told while they were being asked.
    late: Option<Value>,
}

/// What it does for one message of the user, stored and shown as it comes.
struct Following<'a> {
    db: &'a Db,
    session: &'a Session,
    root: &'a Path,
    emit: &'a (dyn Fn(SessionEvent) + Send + Sync),
    open: Option<Open>,
    /// By its own id.
    calls: HashMap<String, Kept>,
    /// Messages to show again.
    changed: BTreeSet<i64>,
    /// When the last request was sent, and the first text came.
    asked: Instant,
    first: Option<u64>,
}

impl Following<'_> {
    fn message(&mut self) -> Result<&mut Open> {
        if self.open.is_none() {
            let id: i64 = self.db.conn()?.query_row(
                "INSERT INTO messages (session_id, role, content, status, provider_name, model)
                 VALUES (?1, 'assistant', '', 'streaming', ?2, ?3) RETURNING id",
                (self.session.id, &self.session.provider_name, &self.session.model),
                |r| r.get(0),
            )?;
            self.open = Some(Open { id, text: String::new(), reasoning: String::new(), sent: (0, 0), offsets: (0, 0), calls: false, saved: Instant::now() });
            self.show(id)?;
        }
        self.open.as_mut().ok_or_else(|| CoreError::Internal("no message open".into()))
    }

    fn write(&mut self, text: &str, reasoning: &str) -> Result<()> {
        if text.is_empty() && reasoning.is_empty() {
            return Ok(());
        }
        if self.open.as_ref().is_some_and(|o| o.calls) {
            self.end("done", None, None)?;
        }
        self.first.get_or_insert(self.asked.elapsed().as_millis() as u64);
        let o = self.message()?;
        o.text.push_str(text);
        o.reasoning.push_str(reasoning);
        Ok(())
    }

    /// Shows what came since the last time.
    fn flush(&mut self) -> Result<()> {
        if let Some(o) = &mut self.open {
            let (text, reasoning) = (&o.text[o.sent.0..], &o.reasoning[o.sent.1..]);
            if !text.is_empty() || !reasoning.is_empty() {
                (self.emit)(SessionEvent::Delta {
                    session_id: self.session.id,
                    message_id: o.id,
                    text_offset: o.offsets.0,
                    text: text.to_owned(),
                    reasoning_offset: o.offsets.1,
                    reasoning: reasoning.to_owned(),
                });
                o.offsets = (o.offsets.0 + utf16_len(text), o.offsets.1 + utf16_len(reasoning));
                o.sent = (o.text.len(), o.reasoning.len());
            }
            if o.saved.elapsed() >= PARTIAL_SAVE {
                self.save()?;
            }
        }
        while let Some(id) = self.changed.pop_first() {
            self.show(id)?;
        }
        Ok(())
    }

    fn save(&mut self) -> Result<()> {
        if let Some(o) = &mut self.open {
            o.saved = Instant::now();
            self.db.conn()?.execute(
                "UPDATE messages SET content = ?1, reasoning = NULLIF(?2, '') WHERE id = ?3",
                (&o.text, &o.reasoning, o.id),
            )?;
        }
        Ok(())
    }

    /// Whole, as stored: what was sent in pieces must be there.
    fn show(&mut self, id: i64) -> Result<()> {
        if self.open.as_ref().is_some_and(|o| o.id == id) {
            self.save()?;
            if let Some(o) = &mut self.open {
                o.sent = (o.text.len(), o.reasoning.len());
                o.offsets = (utf16_len(&o.text), utf16_len(&o.reasoning));
            }
        }
        (self.emit)(SessionEvent::Message { session_id: self.session.id, message: Box::new(message(self.db, id)?) });
        Ok(())
    }

    /// Ends the message being written, if any.
    fn end(&mut self, status: &str, error: Option<String>, metrics: Option<Metrics>) -> Result<()> {
        self.save()?;
        let Some(o) = self.open.take() else { return Ok(()) };
        self.db.conn()?.execute(
            "UPDATE messages SET status = ?1, error = ?2, metrics = ?3, finished_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ?4",
            (status, error, metrics.map(|m| serde_json::to_string(&m)).transpose()?, o.id),
        )?;
        self.changed.remove(&o.id);
        self.show(o.id)
    }

    /// Ends what it was asked, with the reason: always seen, even if nothing was written.
    fn fail(&mut self, error: &CoreError) -> Result<&'static str> {
        self.settle()?;
        self.message()?;
        self.end("error", Some(error.to_string()), None)?;
        Ok("error")
    }

    /// The calls that did not end will not: it is stopped after each answer.
    fn settle(&mut self) -> Result<()> {
        // Ended while the user was being asked, who never answered: what it did is kept.
        let late: Vec<(i64, Value)> = self.calls.values_mut().filter_map(|c| {
            let u = c.late.take()?;
            c.asked = false;
            Some((c.row, u))
        }).collect();
        for (row, u) in late {
            self.db.conn()?.execute("UPDATE tool_calls SET status = 'running' WHERE id = ?1 AND status = 'awaiting'", [row])?;
            self.call(&u, None)?;
        }
        let messages: BTreeSet<i64> = self.calls.drain().map(|(_, c)| c.message).collect();
        for id in messages {
            tool_calls::cancel_unfinished(self.db, id)?;
            self.changed.insert(id);
        }
        self.flush()
    }

    /// Its path from the folder of the project, or the full one if it is elsewhere.
    fn relative(&self, path: &str) -> String {
        // It writes `/C:/folder` too.
        let Some(address) = path.strip_prefix('/').filter(|p| p.as_bytes().get(1) == Some(&b':')) else {
            return Path::new(path).strip_prefix(self.root).map_or_else(|_| path.to_owned(), display_rel);
        };
        // Perhaps an address, with `%20` for a space: only if the file named as it is written is not there.
        let decoded = || reqwest::Url::parse(&format!("file://{}", path.replace('#', "%23").replace('?', "%3F"))).ok()?.to_file_path().ok().filter(|p| p.exists());
        let path = if !path.contains('%') || Path::new(address).exists() { None } else { decoded() }.unwrap_or_else(|| address.into());
        path.strip_prefix(self.root).map_or_else(|_| path.to_string_lossy().into_owned(), display_rel)
    }

    /// Keeps a call, or what changed in it. Returns its row. `question`: it comes with
    /// one, whose options are there.
    fn call(&mut self, u: &Value, question: Option<&Value>) -> Result<i64> {
        let id = u["toolCallId"].as_str().unwrap_or("?").to_owned();
        let name = u["name"].as_str().or(u["_meta"]["toolName"].as_str());
        // Two underscores are for the tools of the MCP servers of Kryn.
        let tool = |n: &str| format!("{TOOL}{}", n.replace("__", "_"));
        // Asked again after an answer: the answer given stays in the history, with its own row.
        let before = self.calls.get(&id).filter(|c| question.is_some() && c.answered).map(|c| (c.row, c.message, c.args.clone()));
        if let Some((row, message, _)) = &before {
            // It went on to something else: nothing more will be told about what was allowed.
            self.db.conn()?.execute(
                "UPDATE tool_calls SET status = 'done', ended_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ?1 AND status = 'running'",
                [row],
            )?;
            self.changed.insert(*message);
        }
        if before.is_some() || !self.calls.contains_key(&id) {
            let message = {
                let o = self.message()?;
                o.calls = true;
                o.id
            };
            let row: i64 = self.db.conn()?.query_row(
                "INSERT INTO tool_calls (session_id, message_id, call_id, tool, args, destination) VALUES (?1, ?2, ?3, ?4, '{}', ?5) RETURNING id",
                (self.session.id, message, &id, tool(name.or(u["kind"].as_str()).unwrap_or("tool")), crate::antigravity::ADDRESS),
                |r| r.get(0),
            )?;
            self.calls.insert(id.clone(), Kept { row, message, args: before.map_or_else(|| json!({}), |b| b.2), asked: false, answered: false, late: None });
        }
        let content = || u["content"].as_array().into_iter().flatten();
        let mut changes: Vec<Value> = content()
            .filter(|c| c["type"] == "diff")
            .map(|c| json!({ "path": self.relative(c["path"].as_str().unwrap_or("?")), "old": c["oldText"], "new": c["newText"].as_str().unwrap_or_default() }))
            .collect();
        let policy = match self.session.project_id {
            Some(p) if !changes.is_empty() => ProjectPolicy::load(self.db, p, self.root)?,
            _ => ProjectPolicy::default(),
        };
        let Some(kept) = self.calls.get_mut(&id) else { return Err(CoreError::Internal("call not kept".into())) };
        // Nothing changes in what the user is reading.
        if kept.asked {
            if matches!(u["status"].as_str(), Some("completed" | "failed")) {
                kept.late = Some(u.clone());
            }
            return Ok(kept.row);
        }
        if question.is_some() {
            if changes.is_empty() {
                // Told before the question.
                let shown = kept.args["changes"].as_array().into_iter().flatten();
                changes = shown.filter(|c| c["new"].is_string()).map(|c| json!({ "path": c["path"], "old": c["old"], "new": c["new"] })).collect();
            }
            kept.args["asked"] = true.into();
            let given: usize = changes.iter().map(|c| c["new"].as_str().map_or(0, str::len)).sum();
            let mut room = MAX_CHANGES.saturating_sub(given);
            changes.iter_mut().for_each(|c| in_file(self.root, c, &mut room));
        } else {
            let shown = kept.args["changes"].as_array().cloned().unwrap_or_default();
            // What the user was shown stays, until it says what it did.
            if !shown.is_empty() && u["status"] != "completed" {
                changes.clear();
            }
            let mut kept_ones: Vec<Value> = vec![];
            for mut c in std::mem::take(&mut changes) {
                let mut before = shown.iter().filter(|s| s["path"] == c["path"]);
                if open_place(self.root, c["path"].as_str().unwrap_or_default()).is_none() {
                    // It gives the whole file: a secret or a file from elsewhere is not copied here.
                    if kept_ones.iter().any(|k| k["path"] == c["path"]) {
                        continue;
                    }
                    let known = kept_ones.len();
                    kept_ones.extend(before.cloned());
                    if kept_ones.len() == known {
                        kept_ones.push(json!({ "path": c["path"] }));
                    }
                    continue;
                }
                if let Some(s) = before.next().filter(|_| c["old"].is_null()) {
                    (c["old"], c["absent"]) = (s["old"].clone(), s["absent"].clone());
                }
                kept_ones.push(c);
            }
            changes = kept_ones;
            // Too long to be kept: what the user was shown is better than nothing.
            if !shown.is_empty() && size_of(&changes) > MAX_CHANGES {
                changes.clear();
            }
        }
        for (own, theirs) in [("title", "title"), ("kind", "kind"), ("input", "rawInput")] {
            if !u[theirs].is_null() {
                kept.args[own] = u[theirs].clone();
            }
        }
        // The folder of the project is left out before the name of a file. Never in a command, nor
        // when it is the folder itself.
        if matches!(kept.args["kind"].as_str(), Some("edit" | "read")) && let Some(title) = kept.args["title"].as_str() {
            let folder = format!("{}/", self.root.to_string_lossy().replace('\\', "/"));
            if title.match_indices(&folder).all(|(i, _)| title[i + folder.len()..].starts_with(|c: char| c.is_alphanumeric() || "._-".contains(c))) {
                kept.args["title"] = title.replace(&format!("/{folder}"), "").replace(&folder, "").into();
            }
        }
        // A file named in the arguments, such as `.env` to be read. Before they are cut.
        let secret = kept.args["input"].as_object().into_iter().flatten().filter_map(|(_, v)| v.as_str()).any(|v| is_sensitive(Path::new(v)));
        if kept.args["input"].to_string().len() > MAX_INPUT {
            kept.args["input"] = Value::Null;
            kept.args["cut"] = true.into();
        }
        if !changes.is_empty() {
            if size_of(&changes) > MAX_CHANGES {
                kept.args["cut"] = true.into();
                kept.args["changes"] = changes.iter().map(|c| json!({ "path": c["path"] })).collect();
            } else {
                kept.args["changes"] = changes.into();
            }
        }
        // Said by it: the user is told what it may do, Kryn does not decide from it.
        let risk = match kept.args["kind"].as_str() {
            Some("read" | "search" | "think" | "fetch") => Risk::Read,
            Some("edit" | "move") => Risk::Write,
            Some("delete") => Risk::Critical,
            _ => Risk::Execute,
        };
        let special = kept.args["changes"].as_array().into_iter().flatten().filter_map(|c| c["path"].as_str()).any(|p| {
            // As it is written, and where it leads.
            let protected = |p: &Path| effective_risk(&policy, Risk::Write, Target::Path(p)) == Risk::Critical;
            open_place(self.root, p).is_none_or(|place| protected(&place.rel) || protected(Path::new(p)))
        });
        // Kept once seen: a later update may not name the files again.
        let special = special || secret || kept.args["special"] == true;
        kept.args["special"] = special.into();
        // Kryn never gives a lasting permission: there is then nothing to allow.
        kept.args["lasting"] = question.is_some_and(|q| !Client::can_allow(q)).into();
        let risk = if special { Risk::Critical } else { risk };
        let status = match u["status"].as_str() {
            Some("in_progress") => Some("running"),
            Some("completed") => Some("done"),
            Some("failed") => Some("error"),
            _ => None,
        };
        let texts: Vec<&str> = content().filter_map(|c| c["content"]["text"].as_str()).collect();
        let result = match &u["rawOutput"] {
            _ if !texts.is_empty() => Some(texts.join("\n")),
            Value::Null => None,
            Value::Object(o) if o.is_empty() => None,
            Value::String(s) => Some(s.clone()),
            other => Some(format!("{other:#}")),
        }
        .map(|r| {
            let mut o = Output::default();
            o.push(r.as_bytes());
            o.text()
        });
        // The user is being asked: that stays. Refused: too, unless it says that it did it all the same.
        self.db.conn()?.execute(
            "UPDATE tool_calls SET args = ?1, risk = ?2, tool = COALESCE(?3, tool),
                    result = CASE WHEN status = 'denied' AND ?5 IS NOT 'done' THEN result ELSE COALESCE(?4, result) END,
                    started_at = CASE WHEN ?5 IS NULL THEN started_at ELSE COALESCE(started_at, strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) END,
                    ended_at = CASE WHEN ?5 IN ('done', 'error') THEN strftime('%Y-%m-%dT%H:%M:%fZ', 'now') ELSE ended_at END,
                    status = CASE WHEN status = 'awaiting' OR (status = 'denied' AND ?5 IS NOT 'done') THEN status ELSE COALESCE(?5, status) END
             WHERE id = ?6",
            (kept.args.to_string(), risk.as_str(), name.map(tool), result, status, kept.row),
        )?;
        self.changed.insert(kept.message);
        Ok(kept.row)
    }

    fn update(&mut self, u: &Value) -> Result<()> {
        let text = u["content"]["text"].as_str().unwrap_or_default();
        match u["sessionUpdate"].as_str() {
            Some("agent_message_chunk") => self.write(text, ""),
            Some("agent_thought_chunk") => self.write("", text),
            Some("tool_call" | "tool_call_update") => self.call(u, None).map(|_| ()),
            _ => Ok(()),
        }
    }

    /// Returns how it ended, if that was told during the question.
    fn mark(&mut self, row: i64, asked: bool) -> Option<Value> {
        let c = self.calls.values_mut().find(|c| c.row == row)?;
        (c.asked, c.answered) = (asked, !asked);
        c.late.take()
    }

    fn show_call(&mut self, row: i64) -> Result<()> {
        if let Some(m) = self.calls.values().find(|c| c.row == row).map(|c| c.message) {
            self.changed.insert(m);
        }
        self.flush()?;
        // Whether the session waits for the user is read again.
        (self.emit)(SessionEvent::Status { session_id: self.session.id, status: "running".into() });
        Ok(())
    }

    /// Until the end of the answer to the request `own`. Returns the state of the session.
    #[allow(clippy::too_many_arguments)]
    async fn follow(&mut self, client: &mut Client, conversation: &str, own: u64, thinking: Reasoning, asked: &mut HashMap<i64, (Value, Value)>, confirmations: &Confirmations, cancel: &CancellationToken) -> Result<&'static str> {
        let (tell, mut told) = mpsc::unbounded_channel();
        let mut tick = tokio::time::interval(DELTA_BATCH);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut stopping = None;
        let ended = loop {
            tokio::select! {
                m = client.next() => match m {
                    Incoming::Update(u) => self.update(&u)?,
                    Incoming::Ask { id, params } if stopping.is_some() => client.refuse(&id, &params),
                    Incoming::Ask { id, params } => {
                        // Only one question at a time about a call, and none that does not say which:
                        // the answer must be about what the user sees.
                        let named = params["toolCall"]["toolCallId"].as_str();
                        if named.is_none_or(|id| self.calls.get(id).is_some_and(|c| c.asked)) {
                            client.refuse(&id, &params);
                            continue;
                        }
                        let row = self.call(&params["toolCall"], Some(&params))?;
                        self.mark(row, true);
                        self.db.conn()?.execute("UPDATE tool_calls SET status = 'awaiting' WHERE id = ?1", [row])?;
                        let answer = confirmations.ask(row)?;
                        asked.insert(row, (id, params));
                        let tell = tell.clone();
                        tokio::spawn(async move {
                            if let Ok((answer, _)) = answer.await {
                                let _ = tell.send((row, answer));
                            }
                        });
                        self.show_call(row)?;
                    }
                    Incoming::Answer { id, result } if id == own => break Some(result),
                    Incoming::Answer { .. } => {}
                    Incoming::Ended => break Some(Err(client.ended())),
                },
                Some((row, answer)) = told.recv() => if let Some((id, params)) = asked.remove(&row) {
                    let late = self.mark(row, false);
                    // Kept before it is told: the history says what the user allowed.
                    let allowed = answer != Answer::Deny && Client::can_allow(&params);
                    self.db.conn()?.execute(
                        "UPDATE tool_calls SET decision = ?1, decided_by = 'user', scope = ?2, status = ?3,
                                started_at = CASE WHEN ?1 = 'allow' THEN strftime('%Y-%m-%dT%H:%M:%fZ', 'now') END WHERE id = ?4",
                        if allowed { ("allow", Some("once"), "running", row) } else { ("deny", None, "denied", row) },
                    )?;
                    if allowed { client.allow(&id, &params) } else { client.refuse(&id, &params) }
                    if let Some(u) = late {
                        self.call(&u, None)?;
                    }
                    self.show_call(row)?;
                },
                _ = cancel.cancelled(), if stopping.is_none() => {
                    stopping = Some(tokio::time::Instant::now() + STOP);
                    client.cancel(conversation);
                    for (row, (id, _)) in asked.drain() {
                        confirmations.forget(row)?;
                        client.withdraw(&id);
                    }
                }
                _ = tokio::time::sleep_until(stopping.unwrap_or_else(tokio::time::Instant::now)), if stopping.is_some() => break None,
                _ = tick.tick() => self.flush()?,
            }
        };
        if stopping.is_some() {
            self.settle()?;
            self.end("cancelled", None, None)?;
            return Ok("cancelled");
        }
        let result = match ended {
            Some(Ok(r)) => r,
            Some(Err(e)) => return self.fail(&e),
            None => return Ok("cancelled"),
        };
        self.settle()?;
        let reason = result["stopReason"].as_str().unwrap_or("?");
        if reason != "end_turn" {
            return self.fail(&CoreError::Provider(format!("Antigravity stopped before the end: {reason}")));
        }
        // Nothing written: an empty answer, said as such.
        self.message()?;
        let usage = &result["usage"];
        self.end("done", None, Some(Metrics {
            prompt_tokens: usage["inputTokens"].as_u64(),
            completion_tokens: usage["outputTokens"].as_u64(),
            cached_tokens: usage["cachedReadTokens"].as_u64(),
            first_token_ms: self.first,
            total_ms: self.asked.elapsed().as_millis() as u64,
            finish_reason: Some(reason.to_owned()),
            params: Some(ModelParams { reasoning: client.thinks.then_some(thinking), ..ModelParams::default() }),
            ..Metrics::default()
        }))?;
        Ok("idle")
    }
}

/// What is sent: the text with that of the files attached, then the images.
fn prompt(text: &str, attachments: &[Attachment]) -> Value {
    let images = attachments.iter().filter_map(|a| {
        let data = base64::engine::general_purpose::STANDARD.encode(&a.data[..]);
        Some(json!({ "type": "image", "mimeType": a.mime.as_ref()?, "data": data }))
    });
    std::iter::once(json!({ "type": "text", "text": user_content(text, attachments) })).chain(images).collect()
}

/// `run_turn`, for a conversation of Antigravity. `other`: another agent or model was to answer.
#[allow(clippy::too_many_arguments)]
pub(super) async fn turn(
    db: &Db,
    program: Result<Program>,
    params: &ModelParams,
    session_id: i64,
    text: &str,
    attachments: Vec<Attachment>,
    other: bool,
    confirmations: &Confirmations,
    slots: &Slots,
    cancel: &CancellationToken,
    emit: &(dyn Fn(SessionEvent) + Send + Sync),
) -> Result<()> {
    check_message(text, &attachments)?;
    let session = get(db, session_id)?;
    if !session.antigravity || other {
        return Err(not_with_it());
    }
    projects::check_antigravity(db, session.project_id)?;
    let version = slots.version(session.provider_id);
    let root = place(db, &session)?.ok_or_else(no_project)?;
    start(db, &session, text, &attachments, emit)?;

    let mut f = Following { db, session: &session, root: &root, emit, open: None, calls: HashMap::new(), changed: BTreeSet::new(), asked: Instant::now(), first: None };
    let mut waited = false;
    // For the whole answer: one agent at a time.
    let slot = slots
        .acquire(session.provider_id, version, cancel, || {
            waited = true;
            emit(SessionEvent::Queued { session_id, queued: true });
        })
        .await;
    if waited {
        emit(SessionEvent::Queued { session_id, queued: false });
    }
    let status = match &slot {
        Ok(_) => talk(&mut f, program, params, prompt(text, &attachments), confirmations, cancel).await?,
        Err(Refused::Cancelled) => "cancelled",
        Err(Refused::ProviderChanged) => f.fail(&provider_changed(&session))?,
    };
    set_status(db, session_id, status)?;
    emit(SessionEvent::Status { session_id, status: status.into() });
    Ok(())
}

async fn talk(f: &mut Following<'_>, program: Result<Program>, params: &ModelParams, mut prompt: Value, confirmations: &Confirmations, cancel: &CancellationToken) -> Result<&'static str> {
    let session = f.session;
    // Again: it may have waited for its turn.
    if let Err(e) = projects::check_antigravity(f.db, session.project_id) {
        return f.fail(&e);
    }
    let thinking = params.reasoning.unwrap_or(Reasoning::Low);
    let level = serde_json::to_value(thinking)?;
    let level = level.as_str().filter(|l| THINKING.contains(l)).unwrap_or(THINKING[0]);
    let known: Option<String> = f.db.conn()?.query_row("SELECT NULLIF(agy, '') FROM sessions WHERE id = ?1", [session.id], |r| r.get(0))?;
    let setup = Setup {
        folder: f.root,
        known: known.as_deref(),
        model: &session.model,
        thinking: level,
        accept_edits: session.permission_level == PermissionLevel::Edits,
    };
    let opened = tokio::select! {
        _ = cancel.cancelled() => return Ok("cancelled"),
        r = async {
            let mut client = Client::start(&program?, setup.folder).await?;
            let id = client.open(&setup).await?;
            Ok::<_, CoreError>((client, id))
        } => r,
    };
    let (mut client, conversation) = match opened {
        Ok(o) => o,
        Err(e) => return f.fail(&e),
    };
    // Before anything is sent: a conversation must not start again from nothing without a word.
    f.db.conn()?.execute("UPDATE sessions SET agy = ?1 WHERE id = ?2", (&conversation, session.id))?;
    let status = loop {
        if let Err(e) = projects::check_antigravity(f.db, session.project_id) {
            break f.fail(&e)?;
        }
        (f.asked, f.first) = (Instant::now(), None);
        let own = client.request("session/prompt", json!({ "sessionId": conversation, "prompt": prompt }));
        // By call: its request and what it asks.
        let mut asked = HashMap::new();
        let status = f.follow(&mut client, &conversation, own, thinking, &mut asked, confirmations, cancel).await;
        for row in asked.into_keys() {
            confirmations.forget(row)?;
        }
        let status = status?;
        if status != "idle" {
            break status;
        }
        // Written by the user meanwhile.
        let more = confirmations.take_or_close(session.id)?;
        if more.is_empty() {
            break status;
        }
        let more = more.join("\n\n");
        let id = add_user_message(f.db, session.id, &more, &[])?;
        f.show(id)?;
        prompt = self::prompt(&more, &[]);
    };
    client.close().await;
    Ok(status)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;
    use crate::antigravity::{fake, ADDRESS};
    use crate::providers::ProviderInput;

    struct Env {
        st: Storage,
        project: Project,
        session: i64,
        confirmations: Confirmations,
        cancel: CancellationToken,
        _tmp: tempfile::TempDir,
    }

    fn env() -> Env {
        let tmp = tempfile::tempdir().unwrap();
        let st = Storage::open(&tmp.path().join("appdata")).unwrap();
        let dir = tmp.path().join("my proj");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), "one\n").unwrap();
        let project = projects::add(&st.data, &dir).unwrap();
        let input = ProviderInput { id: None, kind: ProviderKind::Antigravity, name: "Antigravity".into(), base_url: String::new(), enabled: true, max_parallel: None };
        let p = providers::upsert(&st.config, &input).unwrap();
        let s = create(&st.data, project.id, p.id, &p.name, "gemini-helium", None).unwrap();
        let session = hold(&st.data, &s).unwrap().id;
        Env { st, project, session, confirmations: Confirmations::default(), cancel: CancellationToken::new(), _tmp: tmp }
    }

    /// Sends a message; `on` sees the events, and may answer. Returns the messages after it.
    async fn say(e: &Env, play: &str, text: &str, params: &ModelParams, on: &(dyn Fn(&SessionEvent) + Send + Sync)) -> Vec<Message> {
        let before = messages(&e.st.data, e.session).unwrap().len();
        e.confirmations.open(e.session).unwrap();
        turn(&e.st.data, Ok(fake::program(play)), params, e.session, text, vec![], false, &e.confirmations, &Slots::default(), &e.cancel, &|ev| on(&ev))
            .await
            .unwrap();
        e.confirmations.close(e.session).unwrap();
        messages(&e.st.data, e.session).unwrap().split_off(before + 1)
    }

    fn status(e: &Env) -> String {
        get(&e.st.data, e.session).unwrap().status
    }

    /// The call that waits for the user, once shown.
    fn waiting(ev: &SessionEvent) -> Option<i64> {
        let SessionEvent::Message { message, .. } = ev else { return None };
        message.tool_calls.iter().find(|c| c.status == "awaiting").map(|c| c.id)
    }

    #[tokio::test]
    async fn the_conversation_goes_on_with_the_settings_of_the_user() {
        let e = env();
        let m = say(&e, "ok", "hello", &ModelParams::default(), &|_| ()).await;
        assert_eq!((m.len(), m[0].status.as_str()), (1, "done"));
        // The lightest thinking unless the user chose another.
        assert_eq!(m[0].content, "new default gemini-helium low 1");
        let x = m[0].metrics.as_ref().unwrap();
        assert_eq!((x.prompt_tokens, x.completion_tokens, x.cached_tokens), (Some(100), Some(7), Some(60)));
        assert_eq!(status(&e), "idle");

        set_permission_level(&e.st.data, e.session, PermissionLevel::Edits).unwrap();
        let more = ModelParams { reasoning: Some(Reasoning::High), ..Default::default() };
        let told = AtomicBool::new(false);
        let m = say(&e, "ok", "again", &more, &|_| {
            if !told.swap(true, Ordering::Relaxed) {
                e.confirmations.add(e.session, "and this").unwrap();
            }
        })
        .await;
        let shown: Vec<_> = m.iter().map(|m| m.content.as_str()).collect();
        assert_eq!(shown, ["resumed accept-edits gemini-helium high 1", "and this", "resumed accept-edits gemini-helium high 1"]);
        for level in [PermissionLevel::ReadOnly, PermissionLevel::Autonomous] {
            assert!(set_permission_level(&e.st.data, e.session, level).is_err());
        }
        assert!(restart_preview(&e.st.data, e.session, m[1].id).is_err());
    }

    #[tokio::test]
    async fn the_user_answers_what_it_asks() {
        for (answer, file, end) in [(Answer::Once, "two\n", "Done."), (Answer::Deny, "one\n", "Left as it was.")] {
            let e = env();
            let shown = std::sync::Mutex::new(String::new());
            let m = say(&e, "ok", "edit it", &ModelParams::default(), &|ev| {
                match ev {
                    SessionEvent::Delta { text, .. } => shown.lock().unwrap().push_str(text),
                    SessionEvent::Message { .. } => {}
                    _ => return,
                }
                if let Some(id) = waiting(ev) {
                    assert!(get(&e.st.data, e.session).unwrap().awaiting);
                    let diffs = changes(&e.st.data, id).unwrap();
                    assert_eq!((diffs[0].diff.path.as_str(), diffs[0].diff.added, diffs[0].diff.removed), ("a.txt", 1, 1));
                    // Only once at a time.
                    assert!(e.confirmations.answer(id, Answer::Session, None).is_err());
                    e.confirmations.answer(id, answer, None).unwrap();
                }
            })
            .await;
            assert_eq!(std::fs::read_to_string(Path::new(&e.project.path).join("a.txt")).unwrap(), file);
            assert_eq!(m.iter().map(|m| m.content.as_str()).collect::<Vec<_>>(), ["I change it.", end]);
            assert_eq!(m[0].reasoning.as_deref(), Some("hm"));
            let calls = &m[0].tool_calls;
            assert_eq!((calls[0].tool.as_str(), calls[0].status.as_str(), calls[0].result.as_deref()), ("agy:view_file", "done", Some("one")));
            let c = &calls[1];
            assert_eq!((c.tool.as_str(), c.risk.as_deref(), &c.args["changes"]), ("agy:write_file", Some("write"), &json!([{ "path": "a.txt" }])));
            let wanted = if answer == Answer::Once { ("done", Some("allow"), Some("once")) } else { ("denied", Some("deny"), None) };
            assert_eq!((c.status.as_str(), c.decision.as_deref(), c.scope.as_deref()), wanted);
            assert!(!c.undoable);
            assert_eq!(status(&e), "idle");
        }
    }

    /// As the real one does: a part of the file with the question, the whole file once done.
    #[tokio::test]
    async fn a_question_shows_the_change_in_the_whole_file() {
        let lines = |d: &FileDiff| d.lines.iter().map(|l| (l.old, l.new, l.text.clone(), l.ending)).collect::<Vec<_>>();
        let line = |old, new, text: &str| (old, new, text.to_owned(), "lf");
        let part = vec![line(Some(1), Some(1), "zero"), line(Some(2), None, "one"), line(None, Some(2), "ONE"), line(Some(3), Some(3), "two")];
        for (file, wanted) in [
            ("zero\none\ntwo\n", part),
            // Twice there: which one is not known, nor where.
            ("one\none\n", vec![line(None, None, "one"), line(None, None, "ONE")]),
        ] {
            let e = env();
            let path = Path::new(&e.project.path).join("a.txt");
            std::fs::write(&path, file).unwrap();
            let seen = std::sync::Mutex::new(vec![]);
            let m = say(&e, "ok", "in parts", &ModelParams::default(), &|ev| {
                if let Some(id) = waiting(ev) {
                    seen.lock().unwrap().push(changes(&e.st.data, id).unwrap().remove(0));
                    e.confirmations.answer(id, Answer::Once, None).unwrap();
                }
            })
            .await;
            let seen = seen.into_inner().unwrap();
            assert_eq!((seen.len(), lines(&seen[0].diff)), (3, wanted));
            // A file replaced whole is not a new one, and what goes away is shown.
            assert!(!seen[1].diff.created && !seen[1].blind && seen[1].diff.removed > 0 && seen[1].diff.added == 1);
            assert!(seen[2].diff.created);
            let calls: Vec<_> = m.iter().flat_map(|m| &m.tool_calls).collect();
            assert_eq!((calls[0].args["title"].as_str(), calls[0].result.as_deref()), (Some("File a.txt"), None));
            assert_eq!(calls[0].args["changes"], json!([{ "path": "a.txt" }]));
            let done = changes(&e.st.data, calls[0].id).unwrap();
            assert_eq!(done[0].diff.lines.iter().filter(|l| l.text == "ONE").count(), 1);
            // Still what it replaced, once done.
            assert!(changes(&e.st.data, calls[1].id).unwrap()[0].diff.removed > 0);
            // Out of the folder, however it is written.
            assert_eq!((calls[3].risk.as_deref(), calls[3].args["special"].as_bool()), (Some("critical"), Some(true)));
        }
    }

    /// Files that Kryn does not read: neither their content in the history, nor "new" said of them.
    #[tokio::test]
    async fn closed_files_are_neither_copied_nor_said_new() {
        let e = env();
        let folder = PathBuf::from(&e.project.path);
        let elsewhere = folder.parent().unwrap().join("elsewhere");
        std::fs::create_dir(&elsewhere).unwrap();
        std::fs::write(elsewhere.join("x.txt"), "HIDDEN\none\n").unwrap();
        std::fs::write(folder.join(".env"), "HIDDEN\none\n").unwrap();
        std::fs::write(folder.join("latin.txt"), b"HIDDEN \xe9\none\n").unwrap();
        assert!(std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(folder.join("link")).arg(&elsewhere).output().unwrap().status.success());
        std::fs::create_dir(folder.join(".git")).unwrap();
        assert!(std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(folder.join("inner")).arg(folder.join(".git")).output().unwrap().status.success());
        std::fs::write(folder.join("big.txt"), format!("one\n{}", "x\n".repeat(400_000))).unwrap();
        let seen = std::sync::Mutex::new(vec![]);
        let m = say(&e, "ok", "closed files", &ModelParams::default(), &|ev| {
            if let Some(id) = waiting(ev) {
                seen.lock().unwrap().push(changes(&e.st.data, id).unwrap().remove(0));
                e.confirmations.answer(id, Answer::Once, None).unwrap();
            }
        })
        .await;
        let calls: Vec<_> = m.iter().flat_map(|m| &m.tool_calls).collect();
        let kept = |id: i64| -> String { e.st.data.conn().unwrap().query_row("SELECT args FROM tool_calls WHERE id = ?1", [id], |r| r.get(0)).unwrap() };
        let mut asked = 0;
        for c in &calls {
            let path = c.args["changes"][0]["path"].as_str().unwrap();
            let args = kept(c.id);
            assert!(!args.contains("HIDDEN"), "{path}: {args}");
            assert_eq!(c.risk.as_deref(), Some(if matches!(path, "latin.txt" | "big.txt") { "write" } else { "critical" }), "{path}");
            if c.decision.is_some() {
                let s = &seen.lock().unwrap()[asked];
                asked += 1;
                assert_eq!((s.diff.created, s.diff.path.as_str()), (false, path));
                // Either the part it replaces, or a warning.
                assert_eq!(s.blind, s.diff.removed == 0, "{path}");
                // What was allowed is still there.
                assert_eq!(changes(&e.st.data, c.id).unwrap()[0].diff.added, s.diff.added, "{path}");
            }
        }
        assert_eq!((asked, calls.len()), (10, 12));
    }

    #[test]
    fn one_place_only() {
        assert_eq!((once("a b", "b"), once("abab", "ab"), once("}\n}\n}", "}\n}"), once("éa", "é"), once("a", "")), (Some(2), None, None, Some(0), None));
    }

    /// An answer only counts for what was shown.
    #[tokio::test]
    async fn one_question_at_a_time_about_a_call() {
        let e = env();
        let shown = std::sync::Mutex::new(vec![]);
        let m = say(&e, "ok", "twice", &ModelParams::default(), &|ev| {
            let Some(id) = waiting(ev) else { return };
            let mut shown = shown.lock().unwrap();
            if shown.iter().any(|(row, _)| *row == id) {
                return;
            }
            // Time for the second question to come.
            std::thread::sleep(Duration::from_millis(200));
            let new = changes(&e.st.data, id).unwrap();
            shown.push((id, format!("{:?}", new[0].diff.lines)));
            e.confirmations.answer(id, if shown.len() == 1 { Answer::Once } else { Answer::Deny }, None).unwrap();
        })
        .await;
        let shown = shown.into_inner().unwrap();
        assert_eq!(shown.len(), 2);
        assert!(shown[0].1.contains("first") && shown[1].1.contains("third"), "{shown:?}");
        assert_eq!(m.last().unwrap().content.trim().split(' ').collect::<BTreeSet<_>>(), BTreeSet::from(["901=yes", "902=no", "903=no"]));
        // The first answer stays, and what was done in spite of the second one is seen.
        let calls: Vec<_> = m.iter().flat_map(|m| &m.tool_calls).collect();
        assert_eq!((calls[0].decision.as_deref(), calls[0].status.as_str()), (Some("allow"), "done"));
        assert_eq!((calls[1].decision.as_deref(), calls[1].status.as_str(), calls[1].result.as_deref()), (Some("deny"), "done", Some("done anyway")));
    }

    #[tokio::test]
    async fn no_lasting_permission() {
        let e = env();
        let m = say(&e, "ok", "lasting", &ModelParams::default(), &|ev| {
            if let Some(id) = waiting(ev) {
                e.confirmations.answer(id, Answer::Once, None).unwrap();
            }
        })
        .await;
        let c = &m[0].tool_calls[0];
        assert_eq!((c.status.as_str(), c.risk.as_deref(), &c.args["lasting"]), ("denied", Some("critical"), &json!(true)));
        assert_eq!(m.last().unwrap().content, "no");
        // A model without levels of thinking is used as it is.
        let e = env();
        let m = say(&e, "plain", "x", &ModelParams::default(), &|_| ()).await;
        assert_eq!((m[0].status.as_str(), m[0].metrics.as_ref().unwrap().params.as_ref().unwrap().reasoning), ("done", None));
        // What it did without waiting for the answer is seen.
        let e = env();
        let m = say(&e, "ok", "early", &ModelParams::default(), &|ev| {
            if let Some(id) = waiting(ev) {
                std::thread::sleep(Duration::from_millis(200));
                e.confirmations.answer(id, Answer::Deny, None).unwrap();
            }
        })
        .await;
        let c = &m[0].tool_calls[0];
        assert_eq!((c.status.as_str(), c.decision.as_deref(), c.result.as_deref()), ("done", Some("deny"), Some("already")));
        // Also when it ends its turn, so that nobody can answer any more.
        let e = env();
        let m = say(&e, "ok", "early, alone", &ModelParams::default(), &|_| ()).await;
        let c = &m[0].tool_calls[0];
        assert_eq!((c.status.as_str(), c.decision.as_deref(), c.result.as_deref()), ("done", None, Some("already")));
        assert_eq!(e.confirmations.answer(c.id, Answer::Once, None).unwrap_err().code(), "not_found");
    }

    #[tokio::test]
    async fn the_user_stops_it() {
        for text in ["wait", "wait, it asks"] {
            let e = env();
            let asks = text.contains("asks");
            let m = say(&e, "ok", text, &ModelParams::default(), &|ev| {
                let started = matches!(ev, SessionEvent::Delta { .. });
                if if asks { waiting(ev).is_some() } else { started } {
                    e.cancel.cancel();
                }
            })
            .await;
            assert_eq!((m[0].content.as_str(), m[0].status.as_str(), status(&e).as_str()), ("started", "cancelled", "cancelled"));
            if asks {
                let c = &m[0].tool_calls[0];
                assert_eq!((c.status.as_str(), c.risk.as_deref()), ("cancelled", Some("execute")));
                assert_eq!(e.confirmations.answer(c.id, Answer::Once, None).unwrap_err().code(), "not_found");
            }
        }
    }

    #[tokio::test]
    async fn a_failure_is_told() {
        for (play, text, error) in [
            ("signed-out", "x", "not signed in"),
            ("old", "x", "1.5.30"),
            ("ok", "crash", "out of luck"),
            ("ok", "full", "answered with an error: no"),
        ] {
            let e = env();
            let m = say(&e, play, text, &ModelParams::default(), &|_| ()).await;
            assert!(m[0].error.as_deref().unwrap().contains(error), "{:?}", m[0].error);
            assert_eq!((m[0].status.as_str(), status(&e).as_str()), ("error", "error"));
        }
        // Not a new conversation without a word.
        let e = env();
        say(&e, "ok", "x", &ModelParams::default(), &|_| ()).await;
        let m = say(&e, "lost", "y", &ModelParams::default(), &|_| ()).await;
        assert!(m[0].error.as_deref().unwrap().contains("start a new one"));
    }

    /// The project is locked while a message waits for its turn, then while another is answered.
    #[tokio::test]
    async fn a_local_project_sends_it_nothing_more() {
        let e = env();
        let lock = |on| _ = projects::set_local_only(&e.st.data, e.project.id, on).unwrap();
        let told = AtomicBool::new(false);
        let m = say(&e, "ok", "x", &ModelParams::default(), &|ev| {
            // Its answer has begun.
            if matches!(ev, SessionEvent::Delta { .. }) && !told.swap(true, Ordering::Relaxed) {
                e.confirmations.add(e.session, "and this").unwrap();
                lock(true);
            }
        })
        .await;
        let refused = |m: &Message| m.status == "error" && m.error.as_deref().is_some_and(|e| e.contains("only uses local models"));
        assert_eq!(m.iter().map(|m| (m.role.as_str(), m.status.as_str())).collect::<Vec<_>>(), [("assistant", "done"), ("user", "done"), ("assistant", "error")]);
        assert!(refused(&m[2]) && m[2].content.is_empty(), "{m:?}");

        lock(false);
        let slots = Slots::default();
        let provider = get(&e.st.data, e.session).unwrap().provider_id;
        slots.set_limit(provider, 1);
        let taken = slots.acquire(provider, slots.version(provider), &e.cancel, || ()).await.ok().unwrap();
        let taken = std::sync::Mutex::new(Some(taken));
        e.confirmations.open(e.session).unwrap();
        let on = |ev| {
            if matches!(ev, SessionEvent::Queued { queued: true, .. }) {
                lock(true);
                taken.lock().unwrap().take();
            }
        };
        turn(&e.st.data, Ok(fake::program("ok")), &ModelParams::default(), e.session, "y", vec![], false, &e.confirmations, &slots, &e.cancel, &on).await.unwrap();
        assert!(taken.lock().unwrap().is_none() && refused(messages(&e.st.data, e.session).unwrap().last().unwrap()));
        // Nothing is kept of a message sent once it is locked.
        let before = messages(&e.st.data, e.session).unwrap().len();
        let r = turn(&e.st.data, Ok(fake::program("ok")), &ModelParams::default(), e.session, "z", vec![], false, &e.confirmations, &slots, &e.cancel, &|_| ()).await;
        assert!(r.is_err() && messages(&e.st.data, e.session).unwrap().len() == before);
    }

    /// Whatever starts it: tasks, duels and plans make their sessions without `hold`.
    #[tokio::test]
    async fn never_by_itself() {
        let e = env();
        let ep = Endpoint { kind: ProviderKind::Antigravity, base_url: ADDRESS.into(), api_key: None };
        let run = async |ep: &Endpoint, session: i64, by: Option<&Answerer>| {
            run_turn(&e.st, &llm::http_client(), ep, &ModelParams::default(), &e.project, session, "x", vec![], by, &e.confirmations, &Servers::default(), &Slots::default(), &e.cancel, &|_| ())
                .await
                .unwrap_err()
                .to_string()
        };
        let refusal = not_with_it().to_string();
        let other = create(&e.st.data, e.project.id, 1, "Antigravity", "gemini-helium", None).unwrap().id;
        assert_eq!(run(&ep, other, None).await, refusal);
        let relay = with_model(None, 1, "Antigravity".into(), "gemini-helium".into());
        assert_eq!(run(&ep, e.session, Some(&relay)).await, refusal);
        // Its conversation is not sent elsewhere either.
        let ollama = Endpoint { kind: ProviderKind::Ollama, base_url: "http://127.0.0.1:9".into(), api_key: None };
        assert_eq!(run(&ollama, e.session, None).await, refusal);
        let req = ChatRequest { model: "gemini-helium".into(), messages: vec![], params: ModelParams::default(), tools: vec![] };
        assert_eq!(chat_stream(&llm::http_client(), &ep, &req, &e.cancel, &mut |_| ()).await.unwrap_err().to_string(), refusal);
        assert!(messages(&e.st.data, e.session).unwrap().is_empty() && messages(&e.st.data, other).unwrap().is_empty());

        // Nor a loop, whether it would hold it or take it over.
        let texts = serde_json::from_value(json!({ "message": "", "exitCode": "", "timedOut": "", "takeOver": "", "page": "", "pageStart": "", "pageStep": "", "pageEnd": "", "pageShown": "", "whys": {} }));
        let texts: crate::loops::Texts = texts.unwrap();
        let chosen = crate::loops::Chosen { command: true, page_tests: vec![] };
        let started = crate::loops::start(&e.st, e.session, 1, &chosen, vec![], texts);
        assert_eq!(started.unwrap_err().to_string(), refusal);

        let alone = create(&e.st.data, None, 1, "Antigravity", "gemini-helium", None).unwrap();
        assert_eq!(hold(&e.st.data, &alone).unwrap_err().code(), "invalid_input");
    }
}
