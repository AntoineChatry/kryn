//! Minimal versioned migration runner based on `PRAGMA user_version`.
//!
//! Migration `i` (0-based in the slice) brings the schema to version `i + 1`.
//! Each migration runs in its own transaction together with the version bump,
//! so a failing migration leaves the database at the previous version.
//! Migrations are append-only: never edit one that has shipped.

use rusqlite::Connection;

use crate::error::{CoreError, Result};

pub fn user_version(conn: &Connection) -> Result<u32> {
    Ok(conn.pragma_query_value(None, "user_version", |r| r.get(0))?)
}

/// Applies pending migrations. Returns the final schema version.
pub fn migrate(conn: &mut Connection, db: &'static str, migrations: &[&str]) -> Result<u32> {
    let supported = migrations.len() as u32;
    let current = user_version(conn)?;
    if current > supported {
        return Err(CoreError::SchemaTooNew { db, found: current, supported });
    }
    for (idx, sql) in migrations.iter().enumerate().skip(current as usize) {
        let version = idx as u32 + 1;
        let apply = |conn: &mut Connection| -> rusqlite::Result<()> {
            let tx = conn.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", version)?;
            tx.commit()
        };
        apply(conn).map_err(|source| CoreError::Migration { db, version, source })?;
    }
    Ok(supported)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tables(conn: &Connection) -> Vec<String> {
        let mut st = conn
            .prepare("SELECT name FROM sqlite_master WHERE type='table' ORDER BY name")
            .unwrap();
        st.query_map([], |r| r.get(0)).unwrap().map(|r| r.unwrap()).collect()
    }

    const M1: &str = "CREATE TABLE a (id INTEGER PRIMARY KEY);";
    const M2: &str = "CREATE TABLE b (id INTEGER PRIMARY KEY);";

    #[test]
    fn applies_all_migrations_on_fresh_db() {
        let mut c = Connection::open_in_memory().unwrap();
        assert_eq!(migrate(&mut c, "t", &[M1, M2]).unwrap(), 2);
        assert_eq!(user_version(&c).unwrap(), 2);
        assert_eq!(tables(&c), ["a", "b"]);
    }

    #[test]
    fn is_idempotent_and_incremental() {
        let mut c = Connection::open_in_memory().unwrap();
        migrate(&mut c, "t", &[M1]).unwrap();
        // Re-running with the same list does nothing (would fail on CREATE otherwise).
        migrate(&mut c, "t", &[M1]).unwrap();
        // A new release appends M2: only M2 runs.
        migrate(&mut c, "t", &[M1, M2]).unwrap();
        assert_eq!(user_version(&c).unwrap(), 2);
        assert_eq!(tables(&c), ["a", "b"]);
    }

    #[test]
    fn failing_migration_is_rolled_back() {
        let mut c = Connection::open_in_memory().unwrap();
        // Second statement is invalid: the first one must not persist.
        let bad = "CREATE TABLE b (id INTEGER); THIS IS NOT SQL;";
        let err = migrate(&mut c, "t", &[M1, bad]).unwrap_err();
        assert!(matches!(err, CoreError::Migration { version: 2, .. }), "{err:?}");
        assert_eq!(user_version(&c).unwrap(), 1);
        assert_eq!(tables(&c), ["a"]);
    }

    #[test]
    fn refuses_database_from_newer_version() {
        let mut c = Connection::open_in_memory().unwrap();
        migrate(&mut c, "t", &[M1, M2]).unwrap();
        let err = migrate(&mut c, "t", &[M1]).unwrap_err();
        assert!(
            matches!(err, CoreError::SchemaTooNew { found: 2, supported: 1, .. }),
            "{err:?}"
        );
    }
}
