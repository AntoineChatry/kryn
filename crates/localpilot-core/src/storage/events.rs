//! Activity journal in `data.db` (Dashboard "Recent activity", Logs).
//! Payloads must never contain secrets (docs/DESIGN.md §4.7).

use serde::Serialize;
use serde_json::Value;

use super::Db;
use crate::error::Result;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EventRecord {
    pub id: i64,
    pub ts: String,
    pub session_id: Option<String>,
    pub kind: String,
    pub payload: Value,
}

pub fn append(db: &Db, session_id: Option<&str>, kind: &str, payload: &Value) -> Result<i64> {
    let conn = db.conn()?;
    conn.execute(
        "INSERT INTO events (session_id, kind, payload) VALUES (?1, ?2, ?3)",
        (session_id, kind, serde_json::to_string(payload)?),
    )?;
    Ok(conn.last_insert_rowid())
}

/// Most recent events first.
pub fn recent(db: &Db, limit: u32) -> Result<Vec<EventRecord>> {
    let conn = db.conn()?;
    let mut st = conn.prepare(
        "SELECT id, ts, session_id, kind, payload FROM events ORDER BY id DESC LIMIT ?1",
    )?;
    let rows = st.query_map([limit], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get::<_, String>(4)?))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, ts, session_id, kind, payload) = row?;
        out.push(EventRecord { id, ts, session_id, kind, payload: serde_json::from_str(&payload)? });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Storage;
    use serde_json::json;

    #[test]
    fn append_and_list_most_recent_first() {
        let dir = tempfile::tempdir().unwrap();
        let st = Storage::open(dir.path()).unwrap();
        let db = &st.data;

        let a = append(db, None, "app.started", &json!({})).unwrap();
        let b = append(db, Some("s1"), "session.created", &json!({ "title": "t" })).unwrap();
        assert!(b > a);

        let ev = recent(db, 10).unwrap();
        assert_eq!(ev.len(), 2);
        assert_eq!(ev[0].kind, "session.created");
        assert_eq!(ev[0].session_id.as_deref(), Some("s1"));
        assert_eq!(ev[0].payload, json!({ "title": "t" }));
        assert!(ev[0].ts.ends_with('Z'), "UTC ISO timestamp: {}", ev[0].ts);
        assert_eq!(ev[1].kind, "app.started");

        assert_eq!(recent(db, 1).unwrap().len(), 1);
    }
}
