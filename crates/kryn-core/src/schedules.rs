//! Scheduled tasks: a message sent to an agent at a chosen time, in a new session each time.
//!
//! Kryn has to be open. A time that passed while it was closed, or the computer asleep, is
//! `missed`: the user launches it or leaves it, it never starts late by itself.

use rusqlite::{Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};
use crate::sessions::side::SideUse;
use crate::sessions::{self, Metrics, Session};
use crate::storage::Db;

const MAX_NAME: usize = 80;
const MAX_PROMPT: usize = 20_000;
/// Later than this, it is missed.
const LATE_SECONDS: i64 = 600;
const SHOWN_RUNS: i64 = 5;

/// The next time after now of a row of `schedules`, UTC; NULL if there is none. Computed from
/// the local date each time: the clocks may change in between.
const NEXT: &str = "CASE WHEN days = 0 THEN
    CASE WHEN julianday(on_date || ' ' || at_time, 'utc') > julianday('now')
         THEN strftime('%Y-%m-%dT%H:%M:%SZ', on_date || ' ' || at_time, 'utc') END
  ELSE (WITH RECURSIVE n(i) AS (SELECT 0 UNION ALL SELECT i + 1 FROM n WHERE i < 8)
        SELECT strftime('%Y-%m-%dT%H:%M:%SZ', d || ' ' || at_time, 'utc') AS t
        FROM (SELECT date('now', 'localtime', '+' || i || ' days') AS d FROM n)
        WHERE (days >> CAST(strftime('%w', d) AS INTEGER)) & 1 AND t > strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
        ORDER BY t LIMIT 1) END";

const COLUMNS: &str = "id, project_id, name, prompt, agent_id, provider_id, model, days, at_time, on_date, paused, next_at, missed_at, last_error";

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleInput {
    pub id: Option<i64>,
    pub project_id: i64,
    pub name: String,
    pub prompt: String,
    pub agent_id: Option<i64>,
    pub provider_id: i64,
    pub model: String,
    /// Bit 0 Sunday … bit 6 Saturday; 0: once, on `date`.
    pub days: u8,
    /// Local, `HH:MM`.
    pub time: String,
    /// Local, `YYYY-MM-DD`.
    pub date: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Schedule {
    pub id: i64,
    pub project_id: i64,
    pub name: String,
    pub prompt: String,
    pub agent_id: Option<i64>,
    pub provider_id: i64,
    pub model: String,
    pub days: u8,
    pub time: String,
    pub date: Option<String>,
    pub paused: bool,
    pub next_at: Option<String>,
    pub missed_at: Option<String>,
    pub last_error: Option<String>,
    /// The last ones first.
    pub runs: Vec<Run>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Run {
    pub session: Session,
    /// What its answers used, those of the agents it asked too.
    pub uses: Vec<SideUse>,
}

/// What the time that came asks for.
#[derive(Debug, Clone, PartialEq)]
pub struct Due {
    pub id: i64,
    pub name: String,
    /// Too late: to propose, not to launch.
    pub missed: bool,
}

fn from_row(r: &Row<'_>) -> rusqlite::Result<Schedule> {
    Ok(Schedule {
        id: r.get(0)?,
        project_id: r.get(1)?,
        name: r.get(2)?,
        prompt: r.get(3)?,
        agent_id: r.get(4)?,
        provider_id: r.get(5)?,
        model: r.get(6)?,
        days: r.get(7)?,
        time: r.get(8)?,
        date: r.get(9)?,
        paused: r.get(10)?,
        next_at: r.get(11)?,
        missed_at: r.get(12)?,
        last_error: r.get(13)?,
        runs: vec![],
    })
}

fn bad(text: &str) -> CoreError {
    CoreError::InvalidInput(text.into())
}

fn not_found(id: i64) -> CoreError {
    CoreError::NotFound(format!("Scheduled task {id} not found."))
}

/// Without its runs.
pub fn get(db: &Db, id: i64) -> Result<Schedule> {
    db.conn()?
        .query_row(&format!("SELECT {COLUMNS} FROM schedules WHERE id = ?1"), [id], from_row)
        .optional()?
        .ok_or_else(|| not_found(id))
}

/// Of every project: missed first, then by next time.
pub fn list(db: &Db) -> Result<Vec<Schedule>> {
    let mut all = {
        let conn = db.conn()?;
        let mut st = conn.prepare(&format!("SELECT {COLUMNS} FROM schedules ORDER BY missed_at IS NULL, paused, next_at IS NULL, next_at, id"))?;
        let rows = st.query_map([], from_row)?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    for s in &mut all {
        for session in sessions::of_schedule(db, s.id, SHOWN_RUNS)? {
            let uses = uses(db, session.id)?;
            s.runs.push(Run { session, uses });
        }
    }
    Ok(all)
}

/// The answers of a session and of the agents it asked.
pub(crate) fn uses(db: &Db, session: i64) -> Result<Vec<SideUse>> {
    uses_in(&*db.conn()?, session)
}

pub(crate) fn uses_in(conn: &Connection, session: i64) -> Result<Vec<SideUse>> {
    let mut st = conn.prepare_cached(
        "SELECT COALESCE(m.provider_name, ''), COALESCE(m.model, ''), m.metrics FROM messages m JOIN sessions s ON s.id = m.session_id
         WHERE (s.id = ?1 OR s.root_id = ?1) AND m.metrics IS NOT NULL",
    )?;
    let rows = st.query_map([session], |r| {
        let metrics: String = r.get(2)?;
        Ok(SideUse { kind: "answer".into(), provider_name: r.get(0)?, model: r.get(1)?, metrics: serde_json::from_str::<Metrics>(&metrics).ok() })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Creates it, or changes that of `input.id`, which then waits for its next time.
pub fn save(db: &Db, input: &ScheduleInput) -> Result<Schedule> {
    let (name, prompt) = (input.name.trim(), input.prompt.trim());
    if name.is_empty() {
        return Err(bad("The name is empty."));
    }
    if name.chars().count() > MAX_NAME {
        return Err(CoreError::InvalidInput(format!("Name too long (maximum {MAX_NAME} characters).")));
    }
    if prompt.is_empty() {
        return Err(bad("The message is empty."));
    }
    if prompt.chars().count() > MAX_PROMPT {
        return Err(CoreError::InvalidInput(format!("Message too long (maximum {MAX_PROMPT} characters).")));
    }
    if input.model.trim().is_empty() {
        return Err(bad("Choose a model."));
    }
    let date = if input.days == 0 { input.date.as_deref() } else { None };
    let mut conn = db.conn()?;
    let valid: bool = conn.query_row(
        "SELECT ?1 <= 127 AND COALESCE(strftime('%H:%M', ?2) = ?2, 0) AND (?1 > 0 OR COALESCE(date(?3) = ?3, 0))",
        (input.days, &input.time, date),
        |r| r.get(0),
    )?;
    if !valid {
        return Err(bad("Choose a day and a time."));
    }
    let tx = conn.transaction()?;
    let values = (input.project_id, name, prompt, input.agent_id, input.provider_id, &input.model, input.days, &input.time, date, input.id);
    let id: Option<i64> = tx
        .query_row(
            if input.id.is_some() {
                "UPDATE schedules SET project_id = ?1, name = ?2, prompt = ?3, agent_id = ?4, provider_id = ?5, model = ?6, days = ?7,
                        at_time = ?8, on_date = ?9, paused = 0, missed_at = NULL, last_error = NULL WHERE id = ?10 RETURNING id"
            } else {
                "INSERT INTO schedules (project_id, name, prompt, agent_id, provider_id, model, days, at_time, on_date)
                 SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9 WHERE ?10 IS NULL RETURNING id"
            },
            values,
            |r| r.get(0),
        )
        .optional()?;
    let id = id.ok_or_else(|| not_found(input.id.unwrap_or_default()))?;
    plan_next(&tx, id)?;
    tx.commit()?;
    drop(conn);
    get(db, id)
}

fn plan_next(conn: &rusqlite::Connection, id: i64) -> Result<()> {
    let next: Option<String> =
        conn.query_row(&format!("UPDATE schedules SET next_at = {NEXT} WHERE id = ?1 RETURNING next_at"), [id], |r| r.get(0))?;
    next.map(|_| ()).ok_or_else(|| bad("Choose a time to come."))
}

/// Resumed, it waits for its next time: what passed meanwhile is not missed.
pub fn set_paused(db: &Db, id: i64, paused: bool) -> Result<()> {
    get(db, id)?;
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    tx.execute("UPDATE schedules SET paused = ?1, next_at = NULL WHERE id = ?2", (paused, id))?;
    if !paused {
        plan_next(&tx, id)?;
    }
    tx.commit()?;
    Ok(())
}

/// Its sessions stay.
pub fn delete(db: &Db, id: i64) -> Result<()> {
    db.conn()?.execute("DELETE FROM schedules WHERE id = ?1", [id])?;
    Ok(())
}

/// The missed one is left.
pub fn dismiss(db: &Db, id: i64) -> Result<()> {
    db.conn()?.execute("UPDATE schedules SET missed_at = NULL WHERE id = ?1", [id])?;
    Ok(())
}

pub fn set_error(db: &Db, id: i64, error: &str) -> Result<()> {
    db.conn()?.execute("UPDATE schedules SET last_error = ?1 WHERE id = ?2", (error, id))?;
    Ok(())
}

/// Those whose time has come, each given once: the next time is stored first, so a launch that
/// fails, or a crash, does not start it again and again.
pub fn take_due(db: &Db) -> Result<Vec<Due>> {
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    let due = {
        let mut st = tx.prepare_cached(
            "SELECT id, name, next_at, (julianday('now') - julianday(next_at)) * 86400 > ?1 FROM schedules
             WHERE paused = 0 AND next_at <= strftime('%Y-%m-%dT%H:%M:%SZ', 'now') ORDER BY next_at, id",
        )?;
        let rows = st.query_map([LATE_SECONDS], |r| Ok((Due { id: r.get(0)?, name: r.get(1)?, missed: r.get(3)? }, r.get::<_, String>(2)?)))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    let mut out = vec![];
    for (d, at) in due {
        tx.execute(
            &format!("UPDATE schedules SET next_at = {NEXT}, missed_at = CASE WHEN ?1 THEN next_at ELSE missed_at END WHERE id = ?2 AND next_at = ?3"),
            (d.missed, d.id, at),
        )?;
        out.push(d);
    }
    tx.commit()?;
    Ok(out)
}

/// Refused while the session of an earlier time works, or waits for the user: they would pile up.
pub fn check_free(db: &Db, id: i64) -> Result<()> {
    let busy: bool =
        db.conn()?.query_row("SELECT EXISTS (SELECT 1 FROM sessions WHERE schedule_id = ?1 AND status = 'running')", [id], |r| r.get(0))?;
    if busy { Err(bad("Not started: the previous run is not finished.")) } else { Ok(()) }
}

/// `session` is one of its runs, under its name.
pub fn attach(db: &Db, schedule: &Schedule, session: i64) -> Result<()> {
    db.conn()?.execute("UPDATE sessions SET schedule_id = ?1, title = ?2 WHERE id = ?3", (schedule.id, &schedule.name, session))?;
    Ok(())
}

/// The message has left.
pub fn started(db: &Db, id: i64) -> Result<()> {
    db.conn()?.execute("UPDATE schedules SET missed_at = NULL, last_error = NULL WHERE id = ?1", [id])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Storage;

    fn storage() -> (tempfile::TempDir, Storage) {
        let tmp = tempfile::tempdir().unwrap();
        let st = Storage::open(tmp.path()).unwrap();
        st.data.conn().unwrap().execute_batch("INSERT INTO projects (id, name, path) VALUES (1, 'One', 'C:/1')").unwrap();
        (tmp, st)
    }

    fn sql(db: &Db, q: &str) -> String {
        db.conn().unwrap().query_row(q, [], |r| r.get::<_, String>(0)).unwrap()
    }

    fn input(days: u8, time: &str, date: Option<&str>) -> ScheduleInput {
        ScheduleInput {
            id: None,
            project_id: 1,
            name: " Review ".into(),
            prompt: "Read the commits".into(),
            agent_id: None,
            provider_id: 1,
            model: "m".into(),
            days,
            time: time.into(),
            date: date.map(Into::into),
        }
    }

    fn late(db: &Db, id: i64, by: &str) {
        db.conn().unwrap().execute("UPDATE schedules SET next_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now', ?1) WHERE id = ?2", (by, id)).unwrap();
    }

    #[test]
    fn next_time_in_local_time() {
        let (_tmp, st) = storage();
        let db = &st.data;
        for shift in ["-2 minutes", "+2 minutes"] {
            // Every day: today if it is still to come, otherwise tomorrow.
            let time = sql(db, &format!("SELECT strftime('%H:%M', 'now', 'localtime', '{shift}')"));
            let s = save(db, &input(127, &time, Some("ignored"))).unwrap();
            let next = s.next_at.unwrap();
            assert_eq!(sql(db, &format!("SELECT strftime('%H:%M', '{next}', 'localtime')")), time);
            let hours: f64 = sql(db, &format!("SELECT CAST((julianday('{next}') - julianday('now')) * 24 AS TEXT)")).parse().unwrap();
            assert!(hours > 0.0 && hours < 25.1, "{hours}");
            assert_eq!((s.name.as_str(), s.date), ("Review", None));
        }
        // One day of the week.
        for w in 0..7u8 {
            let next = save(db, &input(1 << w, "12:00", None)).unwrap().next_at.unwrap();
            assert_eq!(sql(db, &format!("SELECT strftime('%w %H:%M', '{next}', 'localtime')")), format!("{w} 12:00"));
            assert!(sql(db, &format!("SELECT CAST(julianday('{next}') - julianday('now') < 7.1 AS TEXT)")) == "1");
        }
        let once = save(db, &input(0, "02:00", Some("2099-07-01"))).unwrap().next_at.unwrap();
        assert_eq!(sql(db, &format!("SELECT strftime('%Y-%m-%d %H:%M', '{once}', 'localtime')")), "2099-07-01 02:00");
    }

    #[test]
    fn refuses_what_has_no_sense() {
        let (_tmp, st) = storage();
        let db = &st.data;
        for (days, time, date) in [(0, "02:00", None), (0, "02:00", Some("2020-01-01")), (0, "02:00", Some("2099-02-31")), (1, "25:00", None), (1, "9:00", None), (128, "09:00", None), (1, "now", None)] {
            assert!(save(db, &input(days, time, date)).is_err(), "{days} {time} {date:?}");
        }
        assert!(save(db, &ScheduleInput { prompt: " ".into(), ..input(1, "09:00", None) }).is_err());
        assert!(save(db, &ScheduleInput { id: Some(99), ..input(1, "09:00", None) }).is_err());
        assert!(list(db).unwrap().is_empty());
    }

    #[test]
    fn each_time_is_given_once_and_a_late_one_is_missed() {
        let (_tmp, st) = storage();
        let db = &st.data;
        let daily = save(db, &input(127, "12:00", None)).unwrap().id;
        let once = save(db, &input(0, "02:00", Some("2099-07-01"))).unwrap().id;
        assert!(take_due(db).unwrap().is_empty());
        late(db, daily, "-20 seconds");
        assert_eq!(take_due(db).unwrap(), [Due { id: daily, name: "Review".into(), missed: false }]);
        assert!(take_due(db).unwrap().is_empty());
        let s = get(db, daily).unwrap();
        assert!(s.next_at.is_some() && s.missed_at.is_none());

        db.conn().unwrap().execute("UPDATE schedules SET on_date = '2020-01-01' WHERE id = ?1", [once]).unwrap();
        late(db, once, "-1 day");
        assert!(take_due(db).unwrap()[0].missed);
        let s = get(db, once).unwrap();
        assert!(s.next_at.is_none() && s.missed_at.is_some());
        assert_eq!(list(db).unwrap()[0].id, once);
        // Its only time has passed: nothing to resume.
        assert!(set_paused(db, once, false).is_err());
        dismiss(db, once).unwrap();
        assert!(get(db, once).unwrap().missed_at.is_none());

        // What passes during a pause is not missed.
        set_paused(db, daily, true).unwrap();
        assert!(get(db, daily).unwrap().next_at.is_none() && take_due(db).unwrap().is_empty());
        set_paused(db, daily, false).unwrap();
        assert!(get(db, daily).unwrap().next_at.is_some());
    }

    #[test]
    fn runs_with_what_they_used() {
        let (_tmp, st) = storage();
        let db = &st.data;
        let s = save(db, &input(127, "12:00", None)).unwrap();
        set_error(db, s.id, "x").unwrap();
        let run = sessions::create(db, 1, 1, "P", "m", None).unwrap();
        attach(db, &s, run.id).unwrap();
        started(db, s.id).unwrap();
        db.conn()
            .unwrap()
            .execute_batch(&format!(
                "INSERT INTO messages (session_id, role, content, status) VALUES ({0}, 'user', 'q', 'done');
                 INSERT INTO messages (session_id, role, content, status, provider_name, model, metrics) VALUES ({0}, 'assistant', 'a', 'done', 'P', 'm', '{{\"promptTokens\":10}}');
                 UPDATE sessions SET status = 'running' WHERE id = {0};",
                run.id
            ))
            .unwrap();
        let shown = &list(db).unwrap()[0];
        assert_eq!((shown.runs.len(), shown.runs[0].session.title.as_str(), shown.runs[0].uses.len()), (1, "Review", 1));
        assert!(shown.last_error.is_none());
        assert!(check_free(db, s.id).is_err());
        db.conn().unwrap().execute("UPDATE sessions SET status = 'idle'", []).unwrap();
        check_free(db, s.id).unwrap();
        // The session stays without its task.
        delete(db, s.id).unwrap();
        assert!(sessions::get(db, run.id).is_ok() && list(db).unwrap().is_empty());
    }
}
