//! Persistence: two separate SQLite files (docs/DESIGN.md D3).
//!
//! - `config.db`: global configuration (settings, providers, agents…)
//! - `data.db`: user data (projects, sessions, messages, events…)
//!
//! There are no foreign keys across the two files. Deleting `data.db` wipes user data
//! while keeping the configuration.
//!
//! Concurrency: one connection per file behind a `Mutex`. Operations are short; callers
//! in async contexts must run them on a blocking thread (`spawn_blocking`).

pub mod events;
pub mod migrate;
pub mod settings;

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use rusqlite::Connection;

use crate::error::{CoreError, Result};

pub const CONFIG_MIGRATIONS: &[&str] = &[
    include_str!("../../migrations/config/0001_init.sql"),
    include_str!("../../migrations/config/0002_providers.sql"),
    include_str!("../../migrations/config/0003_model_params.sql"),
    include_str!("../../migrations/config/0004_agents.sql"),
    include_str!("../../migrations/config/0005_max_parallel.sql"),
    include_str!("../../migrations/config/0006_mcp_servers.sql"),
    include_str!("../../migrations/config/0007_remote_mcp.sql"),
    include_str!("../../migrations/config/0008_routing.sql"),
    include_str!("../../migrations/config/0009_provider_kinds.sql"),
    include_str!("../../migrations/config/0010_agent_look.sql"),
    include_str!("../../migrations/config/0011_antigravity.sql"),
    include_str!("../../migrations/config/0012_chatgpt.sql"),
    include_str!("../../migrations/config/0013_agent_tools.sql"),
];
pub const DATA_MIGRATIONS: &[&str] = &[
    include_str!("../../migrations/data/0001_init.sql"),
    include_str!("../../migrations/data/0002_projects.sql"),
    include_str!("../../migrations/data/0003_sessions.sql"),
    include_str!("../../migrations/data/0004_tool_calls.sql"),
    include_str!("../../migrations/data/0005_tool_confirmations.sql"),
    include_str!("../../migrations/data/0006_tool_destination.sql"),
    include_str!("../../migrations/data/0007_file_changes.sql"),
    include_str!("../../migrations/data/0008_reasoning_details.sql"),
    include_str!("../../migrations/data/0009_default_title.sql"),
    include_str!("../../migrations/data/0010_undo.sql"),
    include_str!("../../migrations/data/0011_session_agent.sql"),
    include_str!("../../migrations/data/0012_worktrees.sql"),
    include_str!("../../migrations/data/0013_plans.sql"),
    include_str!("../../migrations/data/0014_call_files.sql"),
    include_str!("../../migrations/data/0015_removed_results.sql"),
    include_str!("../../migrations/data/0016_project_check.sql"),
    include_str!("../../migrations/data/0017_assistant_tools.sql"),
    include_str!("../../migrations/data/0018_left_messages.sql"),
    include_str!("../../migrations/data/0019_message_images.sql"),
    include_str!("../../migrations/data/0020_call_images.sql"),
    include_str!("../../migrations/data/0021_project_file.sql"),
    include_str!("../../migrations/data/0022_asked_agents.sql"),
    include_str!("../../migrations/data/0023_nested_agents.sql"),
    include_str!("../../migrations/data/0024_answering_agent.sql"),
    include_str!("../../migrations/data/0025_pinned_archived.sql"),
    include_str!("../../migrations/data/0026_snoozed.sql"),
    include_str!("../../migrations/data/0027_setup_command.sql"),
    include_str!("../../migrations/data/0028_side_answers.sql"),
    include_str!("../../migrations/data/0029_schedules.sql"),
    include_str!("../../migrations/data/0030_approved_skills.sql"),
    include_str!("../../migrations/data/0031_no_project.sql"),
    include_str!("../../migrations/data/0032_unsent_messages.sql"),
    include_str!("../../migrations/data/0033_run_commands.sql"),
    include_str!("../../migrations/data/0034_summaries.sql"),
    include_str!("../../migrations/data/0035_tool_updates.sql"),
    include_str!("../../migrations/data/0036_duels.sql"),
    include_str!("../../migrations/data/0037_relayed.sql"),
    include_str!("../../migrations/data/0038_page_tests.sql"),
    include_str!("../../migrations/data/0039_page_test_fresh.sql"),
    include_str!("../../migrations/data/0040_antigravity.sql"),
    include_str!("../../migrations/data/0041_preferred.sql"),
    include_str!("../../migrations/data/0042_local_only.sql"),
    include_str!("../../migrations/data/0043_project_folders.sql"),
    include_str!("../../migrations/data/0044_review.sql"),
    include_str!("../../migrations/data/0045_duel_results.sql"),
];

pub const CONFIG_FILE: &str = "config.db";
pub const DATA_FILE: &str = "data.db";

/// One SQLite database file with its migrated connection.
pub struct Db {
    conn: Mutex<Connection>,
    path: PathBuf,
}

impl Db {
    fn open(path: PathBuf, name: &'static str, migrations: &[&str]) -> Result<Self> {
        let mut conn = Connection::open(&path)?;
        configure(&conn)?;
        migrate::migrate(&mut conn, name, migrations)?;
        Ok(Self { conn: Mutex::new(conn), path })
    }

    /// Locks the connection. A poisoned lock (panic while holding it) is reported as an
    /// error instead of propagating the panic.
    pub fn conn(&self) -> Result<MutexGuard<'_, Connection>> {
        self.conn
            .lock()
            .map_err(|_| CoreError::Internal("database lock poisoned".into()))
    }

    /// What `write` commits is on the disk when this returns, even if the power goes out: with
    /// `NORMAL` (see `configure`), the last commits may be lost then.
    pub(crate) fn synced<T>(&self, write: impl FnOnce(&mut Connection) -> Result<T>) -> Result<T> {
        let mut conn = self.conn()?;
        conn.pragma_update(None, "synchronous", "FULL")?;
        let result = write(&mut conn);
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        result
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

fn configure(conn: &Connection) -> Result<()> {
    // WAL: readers do not block the writer; better crash resilience.
    let mode: String =
        conn.pragma_update_and_check(None, "journal_mode", "wal", |r| r.get(0))?;
    if !mode.eq_ignore_ascii_case("wal") {
        return Err(CoreError::Internal(format!("could not enable WAL (got {mode})")));
    }
    conn.pragma_update(None, "foreign_keys", true)?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    conn.busy_timeout(Duration::from_secs(5))?;
    Ok(())
}

/// Both databases of the application.
pub struct Storage {
    pub config: Db,
    pub data: Db,
    /// Folder of the user, where their skills are.
    pub home: Option<PathBuf>,
}

impl Storage {
    /// Opens (creating if needed) and migrates `config.db` and `data.db` in `dir`.
    pub fn open(dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(dir)?;
        let config = Db::open(dir.join(CONFIG_FILE), "config", CONFIG_MIGRATIONS)?;
        crate::agents::add_presets(&config)?;
        Ok(Self { config, data: Db::open(dir.join(DATA_FILE), "data", DATA_MIGRATIONS)?, home: std::env::home_dir() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_creates_two_separate_migrated_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("nested").join("Kryn");
        let st = Storage::open(&root).unwrap();

        assert!(root.join(CONFIG_FILE).is_file());
        assert!(root.join(DATA_FILE).is_file());

        let c = st.config.conn().unwrap();
        let d = st.data.conn().unwrap();
        assert_eq!(migrate::user_version(&c).unwrap(), CONFIG_MIGRATIONS.len() as u32);
        assert_eq!(migrate::user_version(&d).unwrap(), DATA_MIGRATIONS.len() as u32);

        // Separation: config tables are not in data.db and vice versa.
        let has = |c: &Connection, t: &str| -> bool {
            c.query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='table' AND name=?1",
                [t],
                |r| r.get::<_, i64>(0),
            )
            .unwrap()
                == 1
        };
        assert!(has(&c, "settings") && !has(&d, "settings"));
        assert!(has(&d, "events") && !has(&c, "events"));
    }

    #[test]
    fn pragmas_are_applied() {
        let dir = tempfile::tempdir().unwrap();
        let st = Storage::open(dir.path()).unwrap();
        let c = st.data.conn().unwrap();
        let mode: String = c.pragma_query_value(None, "journal_mode", |r| r.get(0)).unwrap();
        let fk: bool = c.pragma_query_value(None, "foreign_keys", |r| r.get(0)).unwrap();
        assert_eq!(mode, "wal");
        assert!(fk);
    }

    #[test]
    fn reopen_keeps_data_and_does_not_remigrate() {
        let dir = tempfile::tempdir().unwrap();
        {
            let st = Storage::open(dir.path()).unwrap();
            settings::set(&st.config, "k", &serde_json::json!(1)).unwrap();
        }
        let st = Storage::open(dir.path()).unwrap();
        assert_eq!(settings::get(&st.config, "k").unwrap(), Some(serde_json::json!(1)));
    }

    /// The table of the providers changes: what depends on it must not be lost.
    #[test]
    fn the_settings_of_the_providers_survive_step_4_4() {
        let dir = tempfile::tempdir().unwrap();
        {
            let mut c = Connection::open(dir.path().join(CONFIG_FILE)).unwrap();
            c.pragma_update(None, "foreign_keys", true).unwrap();
            migrate::migrate(&mut c, "config", &CONFIG_MIGRATIONS[..8]).unwrap();
            c.execute_batch(
                "INSERT INTO providers (id, kind, name, base_url, secret_ref, max_parallel) VALUES (7, 'ollama', 'O', 'http://h', 'provider:7', 2);
                 INSERT INTO model_params (provider_id, model, params) VALUES (7, 'm', '{\"topP\":0.5}');
                 INSERT INTO agents (name, role, description, system_prompt, provider_id, model, tools, permission_level)
                 VALUES ('A', 'code', '', '', 7, 'm', '[]', 'readonly');",
            )
            .unwrap();
        }
        let st = Storage::open(dir.path()).unwrap();
        let p = crate::providers::get(&st.config, 7).unwrap();
        assert_eq!((p.kind, p.secret_ref.as_deref(), p.max_parallel), (crate::providers::ProviderKind::Ollama, Some("provider:7"), Some(2)));
        assert_eq!(crate::model_params::get(&st.config, 7, "m").unwrap().top_p, Some(0.5));
        let c = st.config.conn().unwrap();
        let of_agent: Option<i64> = c.query_row("SELECT provider_id FROM agents WHERE name = 'A'", [], |r| r.get(0)).unwrap();
        assert_eq!(of_agent, Some(7));
        assert!(c.execute("UPDATE providers SET kind = 'unknown'", []).is_err());
    }

    #[test]
    fn the_presets_get_the_new_tools() {
        use crate::agents::{list, presets};
        let dir = tempfile::tempdir().unwrap();
        let old = ["move_file", "delete_file", "web_preview", "web_preview_act", "read_web_page", "use_skill"];
        {
            let mut c = Connection::open(dir.path().join(CONFIG_FILE)).unwrap();
            migrate::migrate(&mut c, "config", &CONFIG_MIGRATIONS[..12]).unwrap();
            let add = |name: &str, tools: &[&str], prompt: &str, preset: Option<&str>| {
                c.execute(
                    "INSERT INTO agents (name, role, description, system_prompt, tools, permission_level, preset) VALUES (?1, 'coder', '', ?2, ?3, 'confirm', ?4)",
                    (name, prompt, serde_json::to_string(tools).unwrap(), preset),
                )
                .unwrap();
            };
            for p in presets() {
                let mut first: Vec<&str> = p.tools.iter().map(String::as_str).filter(|t| !old.contains(t)).collect();
                match p.name.as_str() {
                    // One tool taken away by the user, and one added.
                    "Tester" => first.retain(|t| *t != "run_command"),
                    "Debugger" => first.push("mcp__files__read"),
                    _ => {}
                }
                let prompt = "Mine. You have no access to the internet: say so if the answer is not in the project.";
                add(&p.name, &first, prompt, Some(p.role.as_str()));
            }
            add("Own", &["list_dir", "read_file", "search_code", "git_diff"], "", None);
        }
        let st = Storage::open(dir.path()).unwrap();
        let all = list(&st.config).unwrap();
        for (a, p) in all.iter().zip(presets()) {
            let sorted = |tools: &[String]| {
                let mut t = tools.to_vec();
                t.sort();
                t
            };
            match p.name.as_str() {
                "Tester" => assert!(!a.spec.tools.iter().any(|t| old.contains(&t.as_str())), "{:?}", a.spec.tools),
                "Debugger" => {
                    // Moving and deleting may have been taken away since.
                    let mut wanted = p.tools.clone();
                    wanted.retain(|t| !["move_file", "delete_file"].contains(&t.as_str()));
                    wanted.push("mcp__files__read".into());
                    assert_eq!(sorted(&a.spec.tools), sorted(&wanted));
                }
                _ => assert_eq!(sorted(&a.spec.tools), sorted(&p.tools), "{}", p.name),
            }
            assert_eq!(a.spec.system_prompt.contains("no access to the internet"), p.name != "Researcher");
            assert!(a.spec.system_prompt.starts_with("Mine."));
        }
        assert_eq!((all.len(), all[6].spec.tools.len()), (7, 4));
    }

    #[test]
    fn the_duels_already_won_have_their_results() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = Connection::open(dir.path().join(DATA_FILE)).unwrap();
        migrate::migrate(&mut c, "data", &DATA_MIGRATIONS[..44]).unwrap();
        c.execute_batch(
            r#"INSERT INTO projects (id, name, path) VALUES (1, 'P', 'C:/p');
               INSERT INTO duels (id, project_id, title, request, start_commit, winner) VALUES (1, 1, 'D', 'r', 'c', 2), (2, 1, 'E', 'r', 'c', NULL);
               INSERT INTO contestants (duel_id, number, provider_id, provider_name, model, status, worked_ms, check_run) VALUES
                 (1, 1, 1, 'O', 'a', 'done', 5, '{"passed":true,"ending":"exited"}'),
                 (1, 2, 1, 'O', 'b', 'error', 6, '{"passed":false,"ending":"stopped"}'),
                 (1, 3, 1, 'O', 'c', 'cancelled', 7, NULL),
                 (1, 4, 1, 'O', 'd', 'done', 8, '{"passed":false,"ending":"timedOut"}'),
                 (2, 1, 1, 'O', 'a', 'done', 9, NULL);"#,
        )
        .unwrap();
        drop(c);
        let st = Storage::open(dir.path()).unwrap();
        let got: Vec<_> = crate::duels::results(&st.data, 1).unwrap().into_iter().map(|r| (r.model, r.kept, r.passed, r.worked_ms, r.uses)).collect();
        assert_eq!(got, [("a".into(), false, Some(true), 5, None), ("b".into(), true, None, 6, None), ("d".into(), false, Some(false), 8, None)]);
    }

    /// The project of a session may be missing from v31: nothing that depends on it is lost.
    #[test]
    fn the_sessions_survive_without_their_constraint() {
        const TABLES: &[&str] = &["projects", "sessions", "messages", "tool_calls", "file_changes", "tasks", "approved_skills"];
        let count = |c: &Connection| TABLES.iter().map(|t| c.query_row(&format!("SELECT count(*) FROM {t}"), [], |r| r.get(0)).unwrap()).collect::<Vec<i64>>();
        let dir = tempfile::tempdir().unwrap();
        let before = {
            let mut c = Connection::open(dir.path().join(DATA_FILE)).unwrap();
            c.pragma_update(None, "foreign_keys", true).unwrap();
            migrate::migrate(&mut c, "data", &DATA_MIGRATIONS[..30]).unwrap();
            c.execute_batch(
                "INSERT INTO projects (id, name, path) VALUES (1, 'P', 'C:/p'), (2, 'Q', 'C:/q');
                 INSERT INTO sessions (id, project_id, title, provider_id, provider_name, model) VALUES (1, 1, 'S', 1, 'O', 'm'), (2, 2, 'T', 1, 'O', 'm');
                 INSERT INTO messages (id, session_id, role, content, status) VALUES (1, 1, 'user', 'x', 'done'), (2, 1, 'assistant', 'y', 'done');
                 INSERT INTO tool_calls (id, session_id, message_id, call_id, tool, args) VALUES (1, 1, 2, 'c', 'write_file', '{}');
                 INSERT INTO file_changes (tool_call_id, path, after_text) VALUES (1, 'a', 'b');
                 INSERT INTO sessions (id, project_id, title, provider_id, provider_name, model, parent_id, parent_call, root_id, root_call)
                 VALUES (3, 1, 'Asked', 1, 'O', 'm', 1, 1, 1, 1);
                 INSERT INTO approved_skills VALUES (1, 'f', 'x');",
            )
            .unwrap();
            assert!(c.execute("UPDATE sessions SET project_id = NULL", []).is_err());
            count(&c)
        };
        let st = Storage::open(dir.path()).unwrap();
        let c = st.data.conn().unwrap();
        assert_eq!(count(&c), before);
        let sound = |c: &Connection| {
            assert_eq!(c.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0)).unwrap(), "ok");
            assert!(!c.prepare("PRAGMA foreign_key_check").unwrap().exists([]).unwrap());
        };
        sound(&c);
        c.execute("INSERT INTO sessions (project_id, title, provider_id, provider_name, model) VALUES (NULL, 'Alone', 1, 'O', 'm')", []).unwrap();
        // What is left of the column still holds: a project that exists, and its end takes its sessions.
        assert!(c.execute("INSERT INTO sessions (project_id, title, provider_id, provider_name, model) VALUES (9, 'x', 1, 'O', 'm')", []).is_err());
        assert!(c.execute("UPDATE sessions SET title = NULL", []).is_err());
        c.execute("DELETE FROM projects WHERE id = 1", []).unwrap();
        let left: String = c.query_row("SELECT group_concat(title, ',' ORDER BY id) FROM sessions", [], |r| r.get(0)).unwrap();
        assert_eq!(left, "T,Alone");
        assert_eq!(c.query_row("SELECT count(*) FROM messages", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
        sound(&c);
    }

    #[test]
    fn refuses_to_open_newer_database() {
        let dir = tempfile::tempdir().unwrap();
        drop(Storage::open(dir.path()).unwrap());
        {
            let c = Connection::open(dir.path().join(DATA_FILE)).unwrap();
            c.pragma_update(None, "user_version", 999).unwrap();
        }
        let err = Storage::open(dir.path()).err().expect("must refuse");
        assert_eq!(err.code(), "schema_too_new");
    }
}
