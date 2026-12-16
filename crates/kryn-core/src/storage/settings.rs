//! Global key/value settings stored as JSON in `config.db`.

use std::collections::BTreeMap;

use rusqlite::OptionalExtension;
use serde_json::Value;

use super::Db;
use crate::error::Result;

pub fn get(db: &Db, key: &str) -> Result<Option<Value>> {
    let conn = db.conn()?;
    let raw: Option<String> = conn
        .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0))
        .optional()?;
    Ok(raw.map(|s| serde_json::from_str(&s)).transpose()?)
}

pub fn set(db: &Db, key: &str, value: &Value) -> Result<()> {
    let conn = db.conn()?;
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value,
           updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')",
        (key, serde_json::to_string(value)?),
    )?;
    Ok(())
}

pub fn delete(db: &Db, key: &str) -> Result<bool> {
    let conn = db.conn()?;
    Ok(conn.execute("DELETE FROM settings WHERE key = ?1", [key])? > 0)
}

/// All settings whose key starts with `prefix` (exact, case-sensitive prefix match).
pub fn list_prefix(db: &Db, prefix: &str) -> Result<BTreeMap<String, Value>> {
    let conn = db.conn()?;
    let mut st = conn.prepare(
        "SELECT key, value FROM settings WHERE substr(key, 1, length(?1)) = ?1 ORDER BY key",
    )?;
    let rows = st.query_map([prefix], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    let mut out = BTreeMap::new();
    for row in rows {
        let (k, v) = row?;
        out.insert(k, serde_json::from_str(&v)?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Storage;
    use serde_json::json;

    #[test]
    fn roundtrip_overwrite_and_delete() {
        let dir = tempfile::tempdir().unwrap();
        let st = Storage::open(dir.path()).unwrap();
        let db = &st.config;

        assert_eq!(get(db, "layout").unwrap(), None);

        let v1 = json!({ "sidebar": 240, "right": { "open": true, "size": 30.5 } });
        set(db, "layout", &v1).unwrap();
        assert_eq!(get(db, "layout").unwrap(), Some(v1));

        set(db, "layout", &json!("compact")).unwrap();
        assert_eq!(get(db, "layout").unwrap(), Some(json!("compact")));

        assert!(delete(db, "layout").unwrap());
        assert!(!delete(db, "layout").unwrap());
        assert_eq!(get(db, "layout").unwrap(), None);
    }

    #[test]
    fn list_prefix_is_exact_and_ignores_like_wildcards() {
        let dir = tempfile::tempdir().unwrap();
        let st = Storage::open(dir.path()).unwrap();
        let db = &st.config;
        set(db, "ui.density", &json!("compact")).unwrap();
        set(db, "ui.layout.main", &json!({ "sidebar": 20 })).unwrap();
        set(db, "uiX", &json!(1)).unwrap(); // must not match "ui."
        set(db, "other", &json!(2)).unwrap();

        let ui = list_prefix(db, "ui.").unwrap();
        assert_eq!(ui.keys().collect::<Vec<_>>(), ["ui.density", "ui.layout.main"]);
        assert_eq!(ui["ui.density"], json!("compact"));

        // '%' and '_' are literal here (no LIKE semantics).
        assert!(list_prefix(db, "u%").unwrap().is_empty());
        assert_eq!(list_prefix(db, "").unwrap().len(), 4);
    }

    #[test]
    fn db_rejects_invalid_json_written_directly() {
        let dir = tempfile::tempdir().unwrap();
        let st = Storage::open(dir.path()).unwrap();
        let conn = st.config.conn().unwrap();
        let r = conn.execute("INSERT INTO settings (key, value) VALUES ('x', '{oops')", []);
        assert!(r.is_err(), "CHECK(json_valid) must reject malformed JSON");
    }
}
