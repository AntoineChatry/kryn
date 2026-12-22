//! What the models and their tools did (step 4.5): use of each model, and the log.
//! Read from the sessions (side questions included, in the use only) and the journal of `data.db`: nothing is stored twice, and what a
//! deleted session did is no longer counted.

use rusqlite::{params, Row};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::Result;
use crate::storage::Db;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelUse {
    /// Its name when it answered.
    pub provider: String,
    pub model: String,
    /// Answers asked, whatever their end. One message of the user may need several.
    pub requests: i64,
    pub errors: i64,
    /// Figures of the server; `None` if it gave none.
    pub input: Option<i64>,
    pub cached: Option<i64>,
    pub output: Option<i64>,
    /// Requests left out of these sums although they did not fail.
    pub uncounted: i64,
    pub tokens_per_second: Option<f64>,
    pub tool_calls: i64,
    pub last: String,
}

/// Most recently used first. `hours`: only the last ones.
pub fn usage(db: &Db, hours: Option<u32>) -> Result<Vec<ModelUse>> {
    let conn = db.conn()?;
    // A long answer weighs more in the throughput than a short one.
    let mut st = conn.prepare(
        "WITH answers AS (
             SELECT id, provider_name, model, status, created_at,
                    metrics ->> 'promptTokens' AS input, metrics ->> 'cachedTokens' AS cached,
                    metrics ->> 'completionTokens' AS output, metrics ->> 'tokensPerSecond' AS speed
             FROM (SELECT id, provider_name, model, status, created_at, metrics FROM messages
                   WHERE role = 'assistant' AND status <> 'streaming'
                   UNION ALL
                   SELECT NULL, provider_name, model, status, created_at, metrics FROM side_answers)
             WHERE ?1 IS NULL OR created_at >= strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-' || ?1 || ' hours')
         )
         SELECT COALESCE(provider_name, ''), COALESCE(model, ''), count(*), sum(status = 'error'),
                sum(input), sum(cached), sum(output),
                sum(status <> 'error' AND (input IS NULL OR output IS NULL)),
                sum(output) FILTER (WHERE speed > 0) / sum(output / speed) FILTER (WHERE speed > 0),
                sum((SELECT count(*) FROM tool_calls t WHERE t.message_id = answers.id)),
                max(created_at)
         FROM answers GROUP BY 1, 2 ORDER BY 11 DESC",
    )?;
    let rows = st.query_map([hours], |r| {
        Ok(ModelUse {
            provider: r.get(0)?,
            model: r.get(1)?,
            requests: r.get(2)?,
            errors: r.get(3)?,
            input: r.get(4)?,
            cached: r.get(5)?,
            output: r.get(6)?,
            uncounted: r.get(7)?,
            tokens_per_second: r.get(8)?,
            tool_calls: r.get(9)?,
            last: r.get(10)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Source {
    Answer,
    Event,
    Tool,
}

impl Source {
    fn as_str(self) -> &'static str {
        match self {
            Source::Answer => "answer",
            Source::Event => "event",
            Source::Tool => "tool",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    #[serde(flatten)]
    pub at: Position,
    /// An answer, a call or a command that failed or was cut by a stop of Kryn, a server in error.
    pub problem: bool,
    /// Model, tool, or kind of event.
    pub name: String,
    pub provider: Option<String>,
    pub session: Option<SessionRef>,
    pub status: Option<String>,
    /// Beginning of the error.
    pub error: Option<String>,
    /// File or command of a call.
    pub target: Option<String>,
    pub duration_ms: Option<i64>,
    pub input: Option<i64>,
    pub output: Option<i64>,
    /// Of an event.
    pub payload: Option<Value>,
}

/// Where an entry is in the log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Position {
    pub ts: String,
    pub source: Source,
    pub id: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionRef {
    pub id: i64,
    pub project_id: Option<i64>,
    pub title: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Filter {
    pub source: Option<Source>,
    pub problems: bool,
    /// The entries older than this one.
    pub before: Option<Position>,
}

/// Characters of an error shown in the log; the session has all of it.
const ERROR_CHARS: u32 = 500;

/// Most recent first. What is under way is not there yet.
pub fn log(db: &Db, filter: &Filter, limit: u32) -> Result<Vec<Entry>> {
    let conn = db.conn()?;
    let mut st = conn.prepare(
        "WITH entries (source, ts, id, session_id, name, provider, status, error, target, duration, input, output, payload, problem) AS (
             SELECT 'answer', COALESCE(finished_at, created_at), id, session_id, COALESCE(model, ''), provider_name, status,
                    substr(error, 1, ?1), NULL, metrics ->> 'totalMs', metrics ->> 'promptTokens', metrics ->> 'completionTokens',
                    NULL, status IN ('error', 'interrupted')
             FROM messages WHERE role = 'assistant' AND status <> 'streaming'
             UNION ALL
             SELECT 'tool', COALESCE(t.ended_at, m.finished_at, m.created_at), t.id, t.session_id, t.tool, NULL, t.status,
                    -- Of a command that failed: its exit code, not what it wrote.
                    CASE WHEN t.status = 'error' THEN substr(t.result, 1, ?1)
                         WHEN t.failed THEN substr(t.result, 1, instr(t.result || char(10), char(10)) - 1) END, t.target,
                    -- The end of an interrupted call is the next start of Kryn.
                    CASE WHEN t.status <> 'interrupted'
                         THEN CAST(round((julianday(t.ended_at) - julianday(t.started_at)) * 86400000) AS INTEGER) END, NULL, NULL,
                    NULL, t.status IN ('error', 'interrupted') OR t.failed
             FROM (SELECT *, tool = 'run_command' AND status = 'done'
                             AND result GLOB 'Exit code: *' AND result NOT GLOB 'Exit code: 0 *' AS failed
                   FROM tool_calls) t JOIN messages m ON m.id = t.message_id
             WHERE t.status NOT IN ('pending', 'awaiting', 'running')
             UNION ALL
             SELECT 'event', ts, id, NULL, kind, NULL, NULL, NULL, NULL, NULL, NULL, NULL, payload, kind = 'mcp.failed'
             FROM events
         )
         SELECT e.source, e.ts, e.id, COALESCE(s.root_id, e.session_id), s.project_id, s.title, e.name, e.provider, e.status, e.error,
                e.target, e.duration, e.input, e.output, e.payload, e.problem
         FROM entries e LEFT JOIN sessions s ON s.id = e.session_id
         WHERE (?2 IS NULL OR e.source = ?2) AND (NOT ?3 OR e.problem)
           AND (?4 IS NULL OR (e.ts, e.source, e.id) < (?4, ?5, ?6))
         ORDER BY e.ts DESC, e.source DESC, e.id DESC LIMIT ?7",
    )?;
    let before = filter.before.as_ref();
    let rows = st.query_map(
        params![
            ERROR_CHARS,
            filter.source.map(Source::as_str),
            filter.problems,
            before.map(|b| &b.ts),
            before.map(|b| b.source.as_str()),
            before.map(|b| b.id),
            limit
        ],
        entry,
    )?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn entry(r: &Row) -> rusqlite::Result<Entry> {
    let source = match r.get_ref(0)?.as_str()? {
        "answer" => Source::Answer,
        "tool" => Source::Tool,
        _ => Source::Event,
    };
    let session = match r.get(3)? {
        Some(id) => Some(SessionRef { id, project_id: r.get(4)?, title: r.get(5)? }),
        None => None,
    };
    Ok(Entry {
        at: Position { ts: r.get(1)?, source, id: r.get(2)? },
        session,
        name: r.get(6)?,
        provider: r.get(7)?,
        status: r.get(8)?,
        error: r.get(9)?,
        target: r.get(10)?,
        duration_ms: r.get(11)?,
        input: r.get(12)?,
        output: r.get(13)?,
        payload: r.get::<_, Option<String>>(14)?.and_then(|p| serde_json::from_str(&p).ok()),
        problem: r.get(15)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Storage;

    fn env() -> (tempfile::TempDir, Storage) {
        let dir = tempfile::tempdir().unwrap();
        let st = Storage::open(dir.path()).unwrap();
        st.data
            .conn()
            .unwrap()
            .execute_batch(
                r#"INSERT INTO projects (id, name, path) VALUES (1, 'P', 'C:\p');
                INSERT INTO sessions (id, project_id, title, provider_id, provider_name, model) VALUES (1, 1, 'S', 1, 'O', 'a');
                INSERT INTO messages (id, session_id, role, content, status, error, provider_name, model, metrics, created_at, finished_at) VALUES
                 (1, 1, 'user', 'x', 'done', NULL, NULL, NULL, NULL, '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z'),
                 (2, 1, 'assistant', 'x', 'done', NULL, 'O', 'a', '{"promptTokens":100,"completionTokens":300,"tokensPerSecond":30.0,"totalMs":12000}', '2026-01-01T00:00:01.000Z', '2026-01-01T00:00:13.000Z'),
                 (3, 1, 'assistant', 'x', 'done', NULL, 'O', 'a', '{"promptTokens":50,"cachedTokens":40,"completionTokens":100,"tokensPerSecond":10.0,"totalMs":9000}', '2026-01-01T00:00:14.000Z', '2026-01-01T00:00:23.000Z'),
                 (4, 1, 'assistant', '', 'error', 'No answer', 'O', 'a', NULL, '2026-01-01T00:00:30.000Z', '2026-01-01T00:00:31.000Z'),
                 (5, 1, 'assistant', 'x', 'cancelled', NULL, 'O', 'a', '{"totalMs":5}', '2026-01-01T00:00:32.000Z', '2026-01-01T00:00:33.000Z'),
                 (6, 1, 'assistant', 'x', 'done', NULL, 'L', 'b', '{"totalMs":5}', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
                 (7, 1, 'assistant', 'x', 'streaming', NULL, 'L', 'b', NULL, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), NULL);
                INSERT INTO tool_calls (id, session_id, message_id, call_id, tool, args, status, result, target, started_at, ended_at) VALUES
                 (1, 1, 2, 'c1', 'read_file', '{}', 'done', 'content', 'a.rs', '2026-01-01T00:00:13.000Z', '2026-01-01T00:00:13.250Z'),
                 (2, 1, 2, 'c2', 'read_file', '{}', 'error', 'Not found', 'b.rs', '2026-01-01T00:00:13.250Z', '2026-01-01T00:00:13.250Z'),
                 (3, 1, 7, 'c3', 'read_file', '{}', 'awaiting', NULL, 'c.rs', NULL, NULL);
                INSERT INTO events (id, ts, kind, payload) VALUES
                 (1, '2026-01-01T00:00:13.250Z', 'project.opened', '{"name":"P"}'),
                 (2, '2026-01-01T00:00:40.000Z', 'mcp.failed', '{"name":"M"}');"#,
            )
            .unwrap();
        (dir, st)
    }

    #[test]
    fn use_of_each_model() {
        let (_dir, st) = env();
        let all = usage(&st.data, None).unwrap();
        assert_eq!(all.iter().map(|m| m.model.as_str()).collect::<Vec<_>>(), ["b", "a"]);
        let a = &all[1];
        assert_eq!((a.requests, a.errors, a.tool_calls, a.uncounted), (4, 1, 2, 1));
        assert_eq!((a.input, a.cached, a.output), (Some(150), Some(40), Some(400)));
        // 300 tokens in 10 s, then 100 in 10 s.
        assert_eq!(a.tokens_per_second, Some(20.0));
        // No figure given: not zero.
        let b = &all[0];
        assert_eq!((b.requests, b.input, b.output, b.tokens_per_second, b.uncounted), (1, None, None, None, 1));

        let today = usage(&st.data, Some(24)).unwrap();
        assert_eq!(today, all[..1]);

        // Side questions count with the answers.
        st.data
            .conn()
            .unwrap()
            .execute_batch(
                r#"INSERT INTO side_answers (session_id, provider_name, model, status, metrics, created_at) VALUES
                 (1, 'O', 'a', 'done', '{"promptTokens":10,"cachedTokens":5,"completionTokens":100,"tokensPerSecond":10.0,"totalMs":1}', '2026-01-02T00:00:00.000Z'),
                 (1, 'O', 'a', 'error', NULL, '2026-01-02T00:00:01.000Z');"#,
            )
            .unwrap();
        let a = &usage(&st.data, None).unwrap()[1];
        assert_eq!((a.requests, a.errors, a.tool_calls, a.uncounted), (6, 2, 2, 1));
        assert_eq!((a.input, a.cached, a.output), (Some(160), Some(45), Some(500)));
        assert_eq!(usage(&st.data, Some(24)).unwrap(), today);
    }

    #[test]
    fn log_by_pages_without_a_gap() {
        let (_dir, st) = env();
        let key = |e: &Entry| (e.at.source, e.at.id);
        let all = log(&st.data, &Filter::default(), 100).unwrap();
        use Source::{Answer, Event, Tool};
        // Same instant for the last three.
        assert_eq!(
            all.iter().map(key).collect::<Vec<_>>(),
            [(Answer, 6), (Event, 2), (Answer, 5), (Answer, 4), (Answer, 3), (Tool, 2), (Tool, 1), (Event, 1), (Answer, 2)]
        );
        let mut paged = vec![];
        loop {
            let before = paged.last().map(|e: &Entry| e.at.clone());
            let page = log(&st.data, &Filter { before, ..Default::default() }, 2).unwrap();
            if page.is_empty() {
                break;
            }
            paged.extend(page);
        }
        assert_eq!(paged, all);

        let call = &all[5];
        assert_eq!((call.name.as_str(), call.target.as_deref(), call.error.as_deref()), ("read_file", Some("b.rs"), Some("Not found")));
        assert_eq!(call.session.as_ref().unwrap().title, "S");
        // What a tool answered is not an error.
        assert_eq!((all[6].error.as_deref(), all[6].duration_ms), (None, Some(250)));
        assert_eq!((all[8].input, all[8].output, all[8].duration_ms), (Some(100), Some(300), Some(12000)));
        assert_eq!(all[7].payload.as_ref().unwrap()["name"], "P");
    }

    #[test]
    fn failed_and_interrupted_commands() {
        let (_dir, st) = env();
        st.data
            .conn()
            .unwrap()
            .execute_batch(
                "INSERT INTO tool_calls (id, session_id, message_id, call_id, tool, args, status, result, started_at, ended_at) VALUES
                 (10, 1, 2, 'a', 'run_command', '{}', 'done', 'Exit code: 0 (1 s)' || char(10) || 'ok', '2026-02-01T00:00:00.000Z', '2026-02-01T00:00:01.000Z'),
                 (11, 1, 2, 'b', 'run_command', '{}', 'done', 'Exit code: 101 (2 s)' || char(10) || 'output', '2026-02-01T00:00:02.000Z', '2026-02-01T00:00:04.000Z'),
                 (12, 1, 2, 'c', 'run_command', '{}', 'interrupted', NULL, '2026-02-01T00:00:05.000Z', '2026-02-02T00:00:00.000Z');",
            )
            .unwrap();
        let found = log(&st.data, &Filter { source: Some(Source::Tool), ..Default::default() }, 3).unwrap();
        let seen: Vec<_> = found.iter().map(|e| (e.at.id, e.problem, e.error.as_deref(), e.duration_ms)).collect();
        assert_eq!(seen, [(12, true, None, None), (11, true, Some("Exit code: 101 (2 s)"), Some(2000)), (10, false, None, Some(1000))]);
    }

    #[test]
    fn log_filters() {
        let (_dir, st) = env();
        let find = |source, problems| {
            let f = Filter { source, problems, before: None };
            log(&st.data, &f, 100).unwrap().iter().map(|e| (e.at.source, e.at.id)).collect::<Vec<_>>()
        };
        assert_eq!(find(Some(Source::Tool), false), [(Source::Tool, 2), (Source::Tool, 1)]);
        assert_eq!(find(None, true), [(Source::Event, 2), (Source::Answer, 4), (Source::Tool, 2)]);
        assert_eq!(find(Some(Source::Answer), true), [(Source::Answer, 4)]);
    }
}
