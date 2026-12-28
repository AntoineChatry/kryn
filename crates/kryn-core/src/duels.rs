//! Duels: one request given to several models, each in its own session and its own copy of the
//! project, all from the same commit. The command chosen by the user then runs in each copy, and
//! the user keeps one of the results.
//!
//! As in `plans`, nothing here asks a model or runs the command: the caller does, and says when
//! the answer of a session ends.

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use crate::checks::{self, Check, CheckRun};
use crate::error::{CoreError, Result};
use crate::git::merge::session_brought;
use crate::git::read::Repo;
use crate::permissions::PermissionLevel;
use crate::plans::{self, Launch};
use crate::sessions::side::SideUse;
use crate::sessions::{self, json_col, Session};
use crate::storage::{Db, Storage};
use crate::{agents, llm, projects, providers, schedules};

pub const MIN_CONTESTANTS: usize = 2;
pub const MAX_CONTESTANTS: usize = 4;
const MAX_TITLE: usize = 120;
const MAX_TEXT: usize = 20_000;
const GO_ON: &str = "Go on where you stopped, and finish the request.";

const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%fZ', 'now')";
/// Milliseconds since its last message was sent.
const WORKED: &str = "worked_ms + COALESCE(CAST(ROUND((julianday('now') - julianday(started_at)) * 86400000) AS INTEGER), 0)";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Duel {
    pub id: i64,
    pub project_id: i64,
    pub title: String,
    pub request: String,
    pub autonomous: bool,
    pub check: Option<Check>,
    pub winner: Option<u32>,
    pub created_at: String,
    pub contestants: Vec<Contestant>,
    #[serde(skip)]
    start: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Contestant {
    pub number: u32,
    /// `None`: the general assistant.
    pub agent_id: Option<i64>,
    pub agent_name: Option<String>,
    pub provider_id: i64,
    pub provider_name: String,
    pub model: String,
    /// waiting | running | checking | done | error | cancelled | interrupted
    pub status: String,
    pub error: Option<String>,
    /// `None`: not started, or deleted.
    pub session_id: Option<i64>,
    /// While it answers.
    pub started_at: Option<String>,
    /// What it worked before, the waits for the user and for its turn included.
    pub worked_ms: i64,
    pub check: Option<CheckRun>,
    /// Why the command could not run.
    pub check_error: Option<String>,
    /// The answers of its session and of the agents it asked.
    pub uses: Vec<SideUse>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DuelInput {
    pub project_id: i64,
    pub request: String,
    pub autonomous: bool,
    pub check: Option<Check>,
    pub contestants: Vec<ContestantInput>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContestantInput {
    pub agent_id: Option<i64>,
    pub provider_id: i64,
    pub model: String,
}

fn bad(message: impl Into<String>) -> CoreError {
    CoreError::InvalidInput(message.into())
}

fn changed_state() -> CoreError {
    bad("This contestant is no longer in the same state: look at the duel again.")
}

fn duel_from_row(r: &Row<'_>) -> rusqlite::Result<Duel> {
    Ok(Duel {
        id: r.get(0)?,
        project_id: r.get(1)?,
        title: r.get(2)?,
        request: r.get(3)?,
        autonomous: r.get(4)?,
        check: r.get::<_, Option<String>>(5)?.map(|s| json_col(5, &s)).transpose()?,
        winner: r.get(6)?,
        created_at: r.get(7)?,
        start: r.get(8)?,
        contestants: vec![],
    })
}

const DUEL_COLUMNS: &str = "id, project_id, title, request, autonomous, check_command, winner, created_at, start_commit";

/// `uses` is left empty.
fn load(conn: &Connection, id: i64) -> Result<Duel> {
    let mut duel = conn
        .query_row(&format!("SELECT {DUEL_COLUMNS} FROM duels WHERE id = ?1"), [id], duel_from_row)
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("Duel {id} not found.")))?;
    let mut st = conn.prepare_cached(
        "SELECT number, agent_id, agent_name, provider_id, provider_name, model, status,
                COALESCE(error, CASE WHEN status = 'error' THEN
                  (SELECT m.error FROM messages m WHERE m.session_id = contestants.session_id AND m.role = 'assistant' ORDER BY m.id DESC LIMIT 1) END),
                session_id, started_at, worked_ms, check_run, check_error
         FROM contestants WHERE duel_id = ?1 ORDER BY number",
    )?;
    let rows = st.query_map([id], |r| {
        Ok(Contestant {
            number: r.get(0)?,
            agent_id: r.get(1)?,
            agent_name: r.get(2)?,
            provider_id: r.get(3)?,
            provider_name: r.get(4)?,
            model: r.get(5)?,
            status: r.get(6)?,
            error: r.get(7)?,
            session_id: r.get(8)?,
            started_at: r.get(9)?,
            worked_ms: r.get(10)?,
            check: r.get::<_, Option<String>>(11)?.map(|s| json_col(11, &s)).transpose()?,
            check_error: r.get(12)?,
            uses: vec![],
        })
    })?;
    duel.contestants = rows.collect::<rusqlite::Result<_>>()?;
    Ok(duel)
}

pub fn get(db: &Db, id: i64) -> Result<Duel> {
    let mut duel = load(&*db.conn()?, id)?;
    for c in &mut duel.contestants {
        if let Some(session) = c.session_id {
            c.uses = schedules::uses(db, session)?;
        }
    }
    Ok(duel)
}

/// Duels of a project, the last one first.
pub fn list(db: &Db, project: i64) -> Result<Vec<Duel>> {
    let ids: Vec<i64> = {
        let conn = db.conn()?;
        let mut st = conn.prepare("SELECT id FROM duels WHERE project_id = ?1 ORDER BY id DESC")?;
        let rows = st.query_map([project], |r| r.get(0))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    ids.into_iter().map(|id| get(db, id)).collect()
}

/// Stores a duel whose contestants all wait: see `start_next`.
pub fn create(st: &Storage, input: &DuelInput) -> Result<Duel> {
    let request = input.request.trim();
    if request.is_empty() {
        return Err(bad("Write what the models have to do."));
    }
    if request.chars().count() > MAX_TEXT {
        return Err(bad(format!("This text is too long (maximum {MAX_TEXT} characters).")));
    }
    if !(MIN_CONTESTANTS..=MAX_CONTESTANTS).contains(&input.contestants.len()) {
        return Err(bad(format!("A duel has {MIN_CONTESTANTS} to {MAX_CONTESTANTS} contestants.")));
    }
    let check = input.check.as_ref().map(|c| Check { command: c.command.trim().to_owned(), ..c.clone() });
    if let Some(c) = &check {
        checks::validate(c)?;
    }
    let project = projects::get(&st.data, input.project_id)?;
    let start = Repo::open(Path::new(&project.path))?
        .resolve("HEAD^{commit}")?
        .ok_or_else(|| bad("This repository has no commit yet: make one first, the copies of the duel start from it."))?;
    // What would stop a contestant is told now, before any of them starts.
    let mut chosen = vec![];
    for c in &input.contestants {
        if c.model.trim().is_empty() {
            return Err(bad("Choose a model."));
        }
        let provider = providers::get(&st.config, c.provider_id)?;
        providers::check_enabled(&provider)?;
        providers::check_alone(&provider)?;
        projects::check_provider(&st.data, project.id, &provider)?;
        let agent = c.agent_id.map(|id| agents::get(&st.config, id)).transpose()?;
        chosen.push((c, provider.name, agent.map(|a| a.spec.name)));
    }
    let title = plans::short(request.lines().next().unwrap_or_default(), MAX_TITLE);
    let id = {
        let mut conn = st.data.conn()?;
        let tx = conn.transaction()?;
        let id: i64 = tx.query_row(
            "INSERT INTO duels (project_id, title, request, start_commit, autonomous, check_command) VALUES (?1, ?2, ?3, ?4, ?5, ?6) RETURNING id",
            (project.id, &title, request, &start, input.autonomous, check.as_ref().map(serde_json::to_string).transpose()?),
            |r| r.get(0),
        )?;
        for (number, (c, provider, agent)) in (1i64..).zip(&chosen) {
            tx.execute(
                "INSERT INTO contestants (duel_id, number, agent_id, agent_name, provider_id, provider_name, model) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                (id, number, c.agent_id, agent, c.provider_id, provider, &c.model),
            )?;
        }
        tx.commit()?;
        id
    };
    get(&st.data, id)
}

/// A server of this computer or of the local network: its models share one GPU.
fn is_local(st: &Storage, c: &Contestant) -> bool {
    providers::get(&st.config, c.provider_id).is_ok_and(|p| llm::is_local(&p.base_url))
}

/// A contestant that could start.
#[derive(Debug)]
pub struct Started {
    /// `None`: it could not, its error says why.
    pub launch: Option<Launch>,
    /// Number of this start: it may be stopped, then started again before its preparation ends.
    pub run: i64,
}

/// Prepares the first contestant that can start, `None` if there is none. To call until then:
/// at the creation and each time one ends. Local models take turns, their check included, so
/// that none slows down another; the others start at once.
pub fn start_next(st: &Storage, id: i64) -> Result<Option<Started>> {
    let duel = load(&*st.data.conn()?, id)?;
    let local_at_work = duel.contestants.iter().any(|c| matches!(c.status.as_str(), "running" | "checking") && is_local(st, c));
    let next = duel.contestants.iter().find(|c| c.status == "waiting" && !(local_at_work && is_local(st, c)));
    let Some(next) = next else { return Ok(None) };
    let run = st.data.conn()?.query_row(
        "UPDATE contestants SET status = 'running', started_at = NULL, check_number = check_number + 1
         WHERE duel_id = ?1 AND number = ?2 AND status = 'waiting' RETURNING check_number",
        (id, next.number),
        |r| r.get(0),
    );
    // Otherwise stopped meanwhile.
    let Some(run) = run.optional()? else { return Ok(None) };
    let launch = match prepare(st, &duel, next) {
        Ok(l) => Some(l),
        Err(e) => {
            st.data.conn()?.execute(
                "UPDATE contestants SET status = 'error', error = ?1 WHERE duel_id = ?2 AND number = ?3 AND status = 'running'",
                (e.to_string(), id, next.number),
            )?;
            None
        }
    };
    Ok(Some(Started { launch, run }))
}

/// Session, copy of the project and message of a contestant.
fn prepare(st: &Storage, duel: &Duel, c: &Contestant) -> Result<Launch> {
    let db = &st.data;
    let project = projects::get(db, duel.project_id)?;
    if let Some(session_id) = c.session_id {
        let asked: bool =
            db.conn()?.query_row("SELECT EXISTS (SELECT 1 FROM messages WHERE session_id = ?1 AND role = 'user' AND content = ?2 AND left_at IS NULL)", (session_id, &duel.request), |r| r.get(0))?;
        // Its request may never have been sent: its copy was not ready.
        return Ok(if asked {
            Launch { session_id, text: GO_ON.into(), setup: None }
        } else {
            Launch { session_id, text: duel.request.clone(), setup: project.setup_command }
        });
    }
    let provider = providers::get(&st.config, c.provider_id)?;
    let agent = c.agent_id.map(|id| agents::get(&st.config, id)).transpose()?;
    let assistant = agents::assistant_tools(&st.config)?;
    let session = sessions::create(db, project.id, provider.id, &provider.name, &c.model, agent.as_ref())?;
    let session = sessions::give_assistant_tools(db, session, &assistant)?;
    let session = sessions::give_copy(db, &session, Some(&duel.start))?;
    let writes = agent.is_none_or(|a| plans::changes_files(&a.spec.tools));
    if let Err(e) = enter(db, duel, c, &session, writes) {
        let _ = sessions::delete(db, session.id, true);
        return Err(e);
    }
    Ok(Launch { session_id: session.id, text: duel.request.clone(), setup: project.setup_command })
}

fn enter(db: &Db, duel: &Duel, c: &Contestant, session: &Session, writes: bool) -> Result<()> {
    if duel.autonomous && writes && matches!(session.permission_level, PermissionLevel::Confirm | PermissionLevel::Edits) {
        sessions::set_permission_level(db, session.id, PermissionLevel::Autonomous)?;
    }
    sessions::rename(db, session.id, &format!("{}. {}", c.number, duel.title))?;
    let n = db.conn()?.execute(
        "UPDATE contestants SET session_id = ?1 WHERE duel_id = ?2 AND number = ?3",
        (session.id, duel.id, c.number),
    )?;
    // The duel was stopped and deleted meanwhile.
    if n == 0 { Err(changed_state()) } else { Ok(()) }
}

/// Its message is still to be sent, by this start. To ask once its preparation can be stopped,
/// before it runs.
pub fn preparing(db: &Db, session: i64, run: i64) -> Result<bool> {
    let sql = "SELECT EXISTS (SELECT 1 FROM contestants WHERE session_id = ?1 AND status = 'running' AND started_at IS NULL AND check_number = ?2)";
    Ok(db.conn()?.query_row(sql, [session, run], |r| r.get(0))?)
}

/// Its message may be sent: it was not stopped while its copy was prepared. Its time starts.
pub fn sending(db: &Db, session: i64, run: i64) -> Result<bool> {
    let n = db.conn()?.execute(
        &format!("UPDATE contestants SET started_at = {NOW} WHERE session_id = ?1 AND status = 'running' AND started_at IS NULL AND check_number = ?2"),
        [session, run],
    )?;
    Ok(n > 0)
}

/// This start failed: nothing changes if it was stopped, even if another one followed.
pub fn start_failed(db: &Db, session: i64, run: i64, error: &str) -> Result<()> {
    db.conn()?.execute(
        &format!("UPDATE contestants SET status = 'error', error = ?1, worked_ms = {WORKED}, started_at = NULL WHERE session_id = ?2 AND status = 'running' AND check_number = ?3"),
        (error, session, run),
    )?;
    Ok(())
}

#[derive(Debug)]
pub struct Ended {
    pub duel: i64,
    /// The command has to run in its copy: number of this run.
    pub to_check: Option<i64>,
}

/// The answer of a session ended, or could not start (`failed`). `None`: it is in no duel. Only
/// a running contestant changes, once it has its request: what the user asks it before or later
/// does not count.
pub fn session_ended(db: &Db, session: i64, failed: Option<&str>) -> Result<Option<Ended>> {
    let conn = db.conn()?;
    let found: Option<(i64, bool, bool, i64)> = conn
        .query_row(
            "SELECT d.id, d.check_command IS NOT NULL, c.status = 'running' AND c.started_at IS NOT NULL, c.check_number + 1 FROM contestants c JOIN duels d ON d.id = c.duel_id WHERE c.session_id = ?1",
            [session],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let Some((duel, has_check, running, number)) = found else { return Ok(None) };
    if !running {
        return Ok(Some(Ended { duel, to_check: None }));
    }
    let (status, error) = plans::outcome(&conn, session, failed)?;
    let uses = serde_json::to_string(&schedules::uses_in(&conn, session)?)?;
    let to_check = (status == "done" && has_check).then_some(number);
    conn.execute(
        &format!("UPDATE contestants SET status = ?1, error = ?2, worked_ms = {WORKED}, started_at = NULL,
             before_check = ?1, check_number = COALESCE(?4, check_number), uses = ?5 WHERE session_id = ?3"),
        (status, error, session, to_check, uses),
    )?;
    if to_check.is_some() {
        conn.execute("UPDATE contestants SET status = 'checking' WHERE session_id = ?1", [session])?;
    }
    Ok(Some(Ended { duel, to_check }))
}

/// The command to run in the copy of this session, unless the user stopped this run meanwhile.
pub fn check_of(db: &Db, session: i64, number: i64) -> Result<Option<Check>> {
    let raw: Option<String> = db
        .conn()?
        .query_row(
            "SELECT d.check_command FROM contestants c JOIN duels d ON d.id = c.duel_id
             WHERE c.session_id = ?1 AND c.status = 'checking' AND c.check_number = ?2 AND d.check_command IS NOT NULL",
            [session, number],
            |r| r.get(0),
        )
        .optional()?;
    Ok(raw.map(|s| serde_json::from_str(&s)).transpose()?)
}

/// The command ended, or could not run. Its result does not count if the user stopped this run.
pub fn checked(db: &Db, session: i64, number: i64, run: &std::result::Result<CheckRun, String>) -> Result<()> {
    let (run, error) = match run {
        Ok(r) => (Some(serde_json::to_string(r)?), None),
        Err(e) => (None, Some(e)),
    };
    db.conn()?.execute(
        "UPDATE contestants SET status = before_check, check_run = ?1, check_error = ?2 WHERE session_id = ?3 AND status = 'checking' AND check_number = ?4",
        (run, error, session, number),
    )?;
    Ok(())
}

/// The contestant of this number and whether its session answers now.
fn contestant(db: &Db, id: i64, number: u32) -> Result<(Contestant, bool)> {
    let duel = load(&*db.conn()?, id)?;
    let c = duel.contestants.into_iter().find(|c| c.number == number).ok_or_else(changed_state)?;
    let busy = c.session_id.map(|s| sessions::get(db, s)).transpose()?.is_some_and(|s| s.status == "running");
    Ok((c, busy))
}

/// The command has to run again, after the user went on with this contestant for instance: its
/// status stays what it was. Returns its session and the number of the run.
pub fn check_again(db: &Db, id: i64, number: u32) -> Result<(i64, i64)> {
    let (c, busy) = contestant(db, id, number)?;
    let session = c.session_id.ok_or_else(changed_state)?;
    if busy {
        return Err(bad("An answer is already in progress in this session."));
    }
    let run = db.conn()?.query_row(
        "UPDATE contestants SET before_check = status, status = 'checking', check_number = check_number + 1, check_run = NULL, check_error = NULL
         WHERE duel_id = ?1 AND number = ?2 AND status IN ('done', 'error', 'cancelled', 'interrupted')
           AND (SELECT check_command FROM duels WHERE id = ?1) IS NOT NULL
         RETURNING check_number",
        (id, number),
        |r| r.get(0),
    );
    Ok((session, run.optional()?.ok_or_else(changed_state)?))
}

/// A contestant that ended without being done waits for its turn again: it goes on in its
/// session, or gets its request there if it never reached it. The caller holds the lock under
/// which contestants start. Returns its session, where a stopped preparation may still be ending.
pub fn retry(db: &Db, id: i64, number: u32) -> Result<Option<i64>> {
    let (c, busy) = contestant(db, id, number)?;
    if !matches!(c.status.as_str(), "error" | "cancelled" | "interrupted") {
        return Err(changed_state());
    }
    if busy {
        return Err(bad("An answer is already in progress in this session."));
    }
    db.conn()?.execute(
        "UPDATE contestants SET status = 'waiting', error = NULL, check_run = NULL, check_error = NULL, started_at = NULL WHERE duel_id = ?1 AND number = ?2",
        (id, number),
    )?;
    Ok(c.session_id)
}

/// No other contestant starts, nor those whose request is not sent yet, and those whose command
/// runs go without its result.
/// Returns the sessions to stop.
pub fn stop(db: &Db, id: i64) -> Result<Vec<i64>> {
    let conn = db.conn()?;
    let sessions = {
        let mut st = conn.prepare("SELECT session_id FROM contestants WHERE duel_id = ?1 AND status IN ('running', 'checking') AND session_id IS NOT NULL")?;
        let rows = st.query_map([id], |r| r.get(0))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    conn.execute(
        "UPDATE contestants SET status = CASE status WHEN 'checking' THEN before_check ELSE 'cancelled' END
         WHERE duel_id = ?1 AND (status IN ('waiting', 'checking') OR (status = 'running' AND started_at IS NULL))",
        [id],
    )?;
    Ok(sessions)
}

/// The duel this session belongs to.
pub fn of_session(db: &Db, session: i64) -> Result<Option<i64>> {
    Ok(db.conn()?.query_row("SELECT duel_id FROM contestants WHERE session_id = ?1", [session], |r| r.get(0)).optional()?)
}

/// The work of this session was brought into the project: if it is a contestant, the user kept
/// it. Returns its duel if this changes it.
pub fn merged(db: &Db, session: i64) -> Result<Option<i64>> {
    keep(db, session, true)
}

/// `replace`: even if another one was kept before.
fn keep(db: &Db, session: i64, replace: bool) -> Result<Option<i64>> {
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    let kept: Option<(i64, u32)> = tx
        .query_row(
            "SELECT c.duel_id, c.number FROM contestants c JOIN duels d ON d.id = c.duel_id WHERE c.session_id = ?1 AND d.winner IS NOT c.number AND (?2 OR d.winner IS NULL)",
            (session, replace),
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((id, number)) = kept else { return Ok(None) };
    tx.execute("UPDATE duels SET winner = ?2 WHERE id = ?1", (id, number))?;
    // Compared as they are now: those that did not go to the end were not judged.
    tx.execute("DELETE FROM duel_results WHERE duel_id = ?1", [id])?;
    tx.execute(
        "INSERT INTO duel_results (duel_id, number, project_id, provider_id, provider_name, model, kept, passed, worked_ms, uses)
         SELECT d.id, c.number, d.project_id, c.provider_id, c.provider_name, c.model, c.number = ?2,
                CASE WHEN c.check_run ->> 'ending' <> 'stopped' THEN c.check_run ->> 'passed' END, c.worked_ms, c.uses
         FROM contestants c JOIN duels d ON d.id = c.duel_id
         WHERE d.id = ?1 AND (c.number = ?2 OR c.status = 'done' OR (c.status = 'checking' AND c.before_check = 'done'))",
        (id, number),
    )?;
    tx.commit()?;
    Ok(Some(id))
}

/// Looks for a contestant whose commits the user merged without Kryn, if none is kept yet. Says
/// nothing if there are several. Returns whether one was found.
pub fn find_merged(db: &Db, id: i64) -> Result<bool> {
    let duel = load(&*db.conn()?, id)?;
    let project = projects::get(db, duel.project_id)?;
    if duel.winner.is_some() {
        return Ok(false);
    }
    let repo = Repo::open(Path::new(&project.path))?;
    // On no branch, the user may only be looking at a contestant. And if nothing was committed
    // since, there is no need to read every copy.
    if repo.branch()?.is_none() || repo.resolve("HEAD^{commit}")?.is_none_or(|head| head == duel.start) {
        return Ok(false);
    }
    let mut found = vec![];
    for c in duel.contestants.iter().filter(|c| !matches!(c.status.as_str(), "waiting" | "running" | "checking")) {
        let Some(session) = c.session_id else { continue };
        // A copy that is gone, or that Git cannot read, tells nothing.
        if sessions::get(db, session)?.status != "running" && session_brought(db, project.id, session).unwrap_or(false) {
            found.push(session);
        }
    }
    let [session] = found[..] else { return Ok(false) };
    Ok(keep(db, session, false)?.is_some())
}

/// A contestant of a duel where one was kept, as it was then.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DuelResult {
    pub duel_id: i64,
    pub provider_id: i64,
    pub provider_name: String,
    pub model: String,
    pub kept: bool,
    /// `None`: no check, or it did not go to its end.
    pub passed: Option<bool>,
    pub worked_ms: i64,
    /// What its answer to the request used. `None`: unknown.
    pub uses: Option<Vec<SideUse>>,
}

/// Of a project, the last duel first, those deleted since included.
pub fn results(db: &Db, project: i64) -> Result<Vec<DuelResult>> {
    let conn = db.conn()?;
    let mut st = conn.prepare(
        "SELECT duel_id, provider_id, provider_name, model, kept, passed, worked_ms, uses FROM duel_results WHERE project_id = ?1 ORDER BY duel_id DESC, number",
    )?;
    let rows = st.query_map([project], |r| {
        Ok(DuelResult {
            duel_id: r.get(0)?,
            provider_id: r.get(1)?,
            provider_name: r.get(2)?,
            model: r.get(3)?,
            kept: r.get(4)?,
            passed: r.get(5)?,
            worked_ms: r.get(6)?,
            uses: r.get::<_, Option<String>>(7)?.map(|s| json_col(7, &s)).transpose()?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The sessions stay, with their copies, and its result too unless `forget`.
pub fn delete(db: &Db, id: i64, forget: bool) -> Result<()> {
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    let n = tx.execute(
        "DELETE FROM duels WHERE id = ?1 AND NOT EXISTS
         (SELECT 1 FROM contestants WHERE duel_id = ?1 AND status IN ('waiting', 'running', 'checking'))",
        [id],
    )?;
    if n == 0 {
        return Err(bad("Stop this duel first."));
    }
    if forget {
        tx.execute("DELETE FROM duel_results WHERE duel_id = ?1", [id])?;
    }
    Ok(tx.commit()?)
}

/// After a restart nothing goes on by itself. To call after `sessions::recover_interrupted`.
pub fn recover_interrupted(db: &Db) -> Result<()> {
    db.conn()?.execute(
        "UPDATE contestants SET status = CASE status WHEN 'checking' THEN before_check ELSE 'interrupted' END, started_at = NULL WHERE status IN ('waiting', 'running', 'checking')",
        [],
    )?;
    Ok(())
}

#[cfg(all(test, windows))]
mod tests;
