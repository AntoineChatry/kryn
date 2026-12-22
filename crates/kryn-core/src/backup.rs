//! Backup of the data of Kryn in one file, and its restoration.
//!
//! - The file is a copy of `data.db` made by SQLite, with `config.db` in a table of its own. No
//!   secret is in it: the databases only hold references to the vault.
//! - Databases cannot be replaced while they are open. A backup is first made ready in a folder
//!   of its own (`prepare`, `commit`), then takes their place at the next start (`apply`).
//!
//! Calls are blocking: run them on a blocking thread from async code.

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};
use crate::sensitive::TEMP_PREFIX;
use crate::storage::{Db, Storage, CONFIG_FILE, DATA_FILE};

pub const EXTENSION: &str = "krynbackup";
const FORMAT: i64 = 1;
/// Backup being made ready, checked but not asked for yet.
const DRAFT: &str = "restore.tmp";
/// Complete: takes the place of the databases at the next start.
const READY: &str = "restore";
/// In `READY`: the files it replaces.
const REPLACED: &str = "replaced";
const PLAN: &str = "plan.json";
/// What was there before each restoration. Never emptied by Kryn.
const BACKUPS: &str = "backups";
/// A database and what SQLite keeps next to it.
const PARTS: [&str; 3] = ["", "-wal", "-shm"];
/// The Kryn that restarts may still be closing.
const WAIT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    pub created_at: String,
    /// Kryn that made it.
    pub version: String,
    pub projects: i64,
    pub sessions: i64,
}

#[derive(Serialize, Deserialize)]
struct Plan {
    created_at: String,
    /// Backup of what is replaced. `None`: it could not be made, the files are kept instead.
    before: Option<PathBuf>,
    stamp: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Restored {
    pub created_at: String,
    /// What was there before: a backup, or the folder of the files when they could not be read.
    pub before: PathBuf,
    pub readable: bool,
}

fn bad(message: &str) -> CoreError {
    CoreError::InvalidInput(message.into())
}

fn newer() -> CoreError {
    bad("This backup was made by a newer version of Kryn: update Kryn first.")
}

/// Current time in the format of SQLite `strftime`.
pub fn now(format: &str) -> Result<String> {
    Ok(Connection::open_in_memory()?.query_row("SELECT strftime(?1, 'now', 'localtime')", [format], |r| r.get(0))?)
}

/// Saves everything in one file, replaced only once the new one is complete and checked.
pub fn save(st: &Storage, to: &Path) -> Result<()> {
    let folder = to.parent().ok_or_else(|| bad("Choose a file."))?;
    let temp = |dir: &Path| tempfile::Builder::new().prefix(TEMP_PREFIX).suffix(".tmp").tempfile_in(dir);
    let config = temp(st.config.path().parent().unwrap_or(folder))?;
    copy(&st.config, config.path())?;
    let file = temp(folder)?;
    copy(&st.data, file.path())?;
    let c = Connection::open(file.path())?;
    c.execute_batch("CREATE TABLE kryn_backup (format INTEGER NOT NULL, version TEXT NOT NULL, created_at TEXT NOT NULL, config BLOB NOT NULL);")?;
    c.execute(
        "INSERT INTO kryn_backup VALUES (?1, ?2, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), ?3)",
        (FORMAT, crate::VERSION, std::fs::read(config.path())?),
    )?;
    check(&c)?;
    c.close().map_err(|(_, e)| e)?;
    file.as_file().sync_all()?;
    file.persist(to).map_err(|e| e.error)?;
    Ok(())
}

/// Copy of a database, without what was deleted from it. From a connection of its own: Kryn goes
/// on working meanwhile.
fn copy(db: &Db, to: &Path) -> Result<()> {
    let c = Connection::open(db.path())?;
    c.busy_timeout(Duration::from_secs(5))?;
    c.execute("VACUUM INTO ?1", [to.to_str().ok_or_else(|| bad("Unsupported path."))?])?;
    Ok(())
}

fn check(c: &Connection) -> Result<()> {
    let found: String = c.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
    if found == "ok" { Ok(()) } else { Err(CoreError::InvalidInput(format!("The file is damaged: {found}"))) }
}

fn clear(dir: &Path) -> Result<()> {
    match std::fs::remove_dir_all(dir) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// Checks a backup and makes it ready in `dir`, the data folder. Nothing is replaced yet.
/// `current`: `None` when the databases do not open.
pub fn prepare(dir: &Path, current: Option<&Storage>, from: &Path) -> Result<Info> {
    let draft = dir.join(DRAFT);
    clear(&draft)?;
    std::fs::create_dir_all(&draft)?;
    let info = fill(&draft, current, from);
    if info.is_err() {
        let _ = clear(&draft);
    }
    info
}

fn fill(draft: &Path, current: Option<&Storage>, from: &Path) -> Result<Info> {
    let (format, version, created_at) = Connection::open_with_flags(from, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .and_then(|c| c.query_row("SELECT format, version, created_at FROM kryn_backup", [], |r| Ok((r.get::<_, i64>(0)?, r.get(1)?, r.get(2)?))))
        .map_err(|_| bad("This file is not a backup of Kryn."))?;
    if format > FORMAT {
        return Err(newer());
    }
    let (data, config) = (draft.join(DATA_FILE), draft.join(CONFIG_FILE));
    // Not `fs::copy`: the copy of a read-only file would be one too.
    std::io::copy(&mut File::open(from)?, &mut File::create(&data)?)?;
    let c = Connection::open(&data)?;
    check(&c)?;
    std::fs::write(&config, c.query_row("SELECT config FROM kryn_backup", [], |r| r.get::<_, Vec<u8>>(0))?)?;
    c.execute_batch("DROP TABLE kryn_backup;")?;
    c.close().map_err(|(_, e)| e)?;
    check(&Connection::open(&config)?)?;

    // Opened as the next start will: an older backup is brought up to date here, where a failure
    // costs nothing.
    let st = Storage::open(draft).map_err(|e| if matches!(e, CoreError::SchemaTooNew { .. }) { newer() } else { e })?;
    if let Some(current) = current {
        keep_numbers(&current.data, &st.data)?;
        keep_numbers(&current.config, &st.config)?;
    }
    let count = |sql: &str| -> Result<i64> { Ok(st.data.conn()?.query_row(sql, [], |r| r.get(0))?) };
    let info = Info {
        created_at,
        version,
        projects: count("SELECT count(*) FROM projects")?,
        sessions: count("SELECT count(*) FROM sessions WHERE parent_id IS NULL")?,
    };
    for db in [&st.data, &st.config] {
        // Everything in the file itself: it is moved alone.
        let mode: String = db.conn()?.pragma_update_and_check(None, "journal_mode", "delete", |r| r.get(0))?;
        if mode != "delete" {
            return Err(CoreError::Internal(format!("the backup could not be made ready (journal mode {mode})")));
        }
    }
    drop(st);
    for path in [data, config] {
        File::options().write(true).open(path)?.sync_all()?;
    }
    write_plan(draft, &Plan { created_at: info.created_at.clone(), before: None, stamp: now("%Y-%m-%d-%H%M%S")? })?;
    Ok(info)
}

fn write_plan(folder: &Path, plan: &Plan) -> Result<()> {
    let mut file = File::create(folder.join(PLAN))?;
    file.write_all(&serde_json::to_vec(plan)?)?;
    Ok(file.sync_all()?)
}

fn read_plan(folder: &Path) -> Result<Plan> {
    Ok(serde_json::from_slice(&std::fs::read(folder.join(PLAN))?)?)
}

/// The numbers already given are not given again: files on the disk are named after some of them
/// (`removed\<call>`), as are the secrets of the vault.
fn keep_numbers(from: &Db, to: &Db) -> Result<()> {
    let numbers: Vec<(String, i64)> =
        from.conn()?.prepare("SELECT name, seq FROM sqlite_sequence")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    let to = to.conn()?;
    for (name, seq) in numbers {
        let there: Option<i64> = to.query_row("SELECT seq FROM sqlite_sequence WHERE name = ?1", [&name], |r| r.get(0)).optional()?;
        match there {
            None => to.execute("INSERT INTO sqlite_sequence (name, seq) VALUES (?1, ?2)", (&name, seq))?,
            Some(n) if n < seq => to.execute("UPDATE sqlite_sequence SET seq = ?2 WHERE name = ?1", (&name, seq))?,
            Some(_) => 0,
        };
    }
    Ok(())
}

/// The backup checked by `prepare` will take the place of the databases at the next start. What
/// they hold now is saved before.
pub fn commit(dir: &Path, current: Option<&Storage>) -> Result<()> {
    let draft = dir.join(DRAFT);
    let mut plan = read_plan(&draft).map_err(|_| bad("Choose the backup again."))?;
    plan.before = current.and_then(|st| {
        let file = dir.join(BACKUPS).join(format!("before-restore-{}.{EXTENSION}", plan.stamp));
        let saved = std::fs::create_dir_all(dir.join(BACKUPS)).map_err(CoreError::from).and_then(|()| save(st, &file));
        // A damaged database: the reason to restore, maybe. Its files are kept as they are.
        saved.inspect_err(|e| eprintln!("no backup before the restoration: {e}")).is_ok().then_some(file)
    });
    write_plan(&draft, &plan)?;
    clear(&dir.join(READY))?;
    Ok(std::fs::rename(draft, dir.join(READY))?)
}

/// To call at startup, before the databases are opened. An error: they are as before, unless
/// `unfinished`.
pub fn apply(dir: &Path) -> Result<Option<Restored>> {
    apply_within(dir, WAIT)
}

/// The databases were left half replaced: they must not be opened. The next start goes on.
pub fn unfinished(dir: &Path) -> bool {
    dir.join(READY).join(PLAN).exists()
}

fn apply_within(dir: &Path, wait: Duration) -> Result<Option<Restored>> {
    let _ = clear(&dir.join(DRAFT));
    let ready = dir.join(READY);
    if !unfinished(dir) {
        return Ok(None);
    }
    let old = ready.join(REPLACED);
    std::fs::create_dir_all(&old)?;
    let plan = match read_plan(&ready).and_then(|plan| swap(dir, &ready, &old, Instant::now() + wait).map(|()| plan)) {
        Ok(plan) => plan,
        Err(e) => {
            if put_back(dir, &ready, &old).is_ok() {
                let _ = clear(&ready);
            }
            return Err(e);
        }
    };
    let readable = plan.before.is_some();
    let before = plan.before.unwrap_or_else(|| dir.join(BACKUPS).join(format!("replaced-{}", plan.stamp)));
    if !readable && !before.exists() {
        std::fs::create_dir_all(dir.join(BACKUPS))?;
        std::fs::rename(&old, &before)?;
    }
    let _ = clear(&ready);
    Ok(Some(Restored { created_at: plan.created_at, before, readable }))
}

/// Each step can be done again by the next start if this one is interrupted.
fn swap(dir: &Path, ready: &Path, old: &Path, until: Instant) -> Result<()> {
    for file in [DATA_FILE, CONFIG_FILE] {
        // Already in its place.
        if !ready.join(file).exists() {
            continue;
        }
        // All its parts: SQLite would apply those of the old one to the new one.
        for name in PARTS.map(|p| format!("{file}{p}")) {
            if dir.join(&name).exists() {
                rename_when_free(&dir.join(&name), &old.join(&name), until)?;
            }
        }
        rename_when_free(&ready.join(file), &dir.join(file), until)?;
    }
    Ok(())
}

/// Undoes `swap`, also when an earlier start did a part of it.
fn put_back(dir: &Path, ready: &Path, old: &Path) -> Result<()> {
    for file in [DATA_FILE, CONFIG_FILE] {
        if !ready.join(file).exists() {
            std::fs::rename(dir.join(file), ready.join(file))?;
        }
        for name in PARTS.map(|p| format!("{file}{p}")) {
            if old.join(&name).exists() {
                std::fs::rename(old.join(&name), dir.join(&name))?;
            }
        }
    }
    Ok(())
}

fn rename_when_free(from: &Path, to: &Path, until: Instant) -> Result<()> {
    loop {
        match std::fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) if Instant::now() >= until => {
                return Err(CoreError::InvalidInput(format!("The data of Kryn could not be replaced, another Kryn may be open: {e}")));
            }
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::settings;
    use serde_json::json;

    /// A Kryn with a setting, a project and `sessions` sessions.
    fn kryn(name: &str, sessions: i64) -> (tempfile::TempDir, Storage) {
        let dir = tempfile::tempdir().unwrap();
        let st = Storage::open(dir.path()).unwrap();
        settings::set(&st.config, "ui.name", &json!(name)).unwrap();
        fill_sessions(&st, name, 1, sessions);
        (dir, st)
    }

    fn fill_sessions(st: &Storage, name: &str, from: i64, to: i64) {
        let c = st.data.conn().unwrap();
        c.execute("INSERT OR IGNORE INTO projects (id, path, name) VALUES (1, 'C:\\p', ?1)", [name]).unwrap();
        for id in from..=to {
            c.execute("INSERT INTO sessions (id, project_id, title, provider_id, provider_name, model) VALUES (?1, 1, ?2, 1, 'p', 'm')", (id, format!("{name} {id}"))).unwrap();
        }
    }

    fn name(st: &Storage) -> String {
        settings::get(&st.config, "ui.name").unwrap().unwrap().as_str().unwrap().to_owned()
    }

    fn titles(st: &Storage) -> Vec<String> {
        let c = st.data.conn().unwrap();
        let mut q = c.prepare("SELECT title FROM sessions ORDER BY id").unwrap();
        q.query_map([], |r| r.get(0)).unwrap().map(|r| r.unwrap()).collect()
    }

    fn files(dir: &Path) -> Vec<String> {
        let mut all: Vec<String> = std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
        all.sort();
        all
    }

    const NOW: Duration = Duration::ZERO;

    #[test]
    fn a_backup_brings_everything_back() {
        let (dir, st) = kryn("before", 2);
        let out = tempfile::tempdir().unwrap();
        let file = out.path().join("é my backup.krynbackup");
        std::fs::write(&file, "an older one").unwrap();
        save(&st, &file).unwrap();
        assert_eq!((files(out.path()).len(), files(dir.path()).iter().any(|f| f.starts_with(TEMP_PREFIX))), (1, false));

        settings::set(&st.config, "ui.name", &json!("after")).unwrap();
        fill_sessions(&st, "after", 3, 5);
        let info = prepare(dir.path(), Some(&st), &file).unwrap();
        assert_eq!((info.projects, info.sessions, info.version.as_str()), (1, 2, crate::VERSION));
        // Nothing changes until it is asked for, then until the next start.
        assert_eq!(apply_within(dir.path(), NOW).unwrap(), None);
        assert!(!dir.path().join(DRAFT).exists());
        prepare(dir.path(), Some(&st), &file).unwrap();
        commit(dir.path(), Some(&st)).unwrap();
        assert_eq!((name(&st).as_str(), titles(&st).len()), ("after", 5));
        drop(st);

        let done = apply_within(dir.path(), NOW).unwrap().unwrap();
        assert!(done.readable && done.created_at == info.created_at && !dir.path().join(READY).exists());
        let st = Storage::open(dir.path()).unwrap();
        assert_eq!((name(&st).as_str(), titles(&st)), ("before", vec!["before 1".to_owned(), "before 2".to_owned()]));
        // Numbers 3 to 5 were given: never again.
        fill_sessions(&st, "x", 1, 0);
        st.data.conn().unwrap().execute("INSERT INTO sessions (project_id, title, provider_id, provider_name, model) VALUES (1, 'new', 1, 'p', 'm')", []).unwrap();
        assert_eq!(st.data.conn().unwrap().last_insert_rowid(), 6);
        assert_eq!(apply_within(dir.path(), NOW).unwrap(), None);

        // And back to what there was.
        assert_eq!(prepare(dir.path(), Some(&st), &done.before).unwrap().sessions, 5);
        commit(dir.path(), Some(&st)).unwrap();
        drop(st);
        apply_within(dir.path(), NOW).unwrap().unwrap();
        let st = Storage::open(dir.path()).unwrap();
        assert_eq!((name(&st).as_str(), titles(&st).len()), ("after", 5));
        assert_eq!(files(&dir.path().join(BACKUPS)).len(), 2);
    }

    #[test]
    fn what_is_not_a_good_backup_is_refused() {
        let (dir, st) = kryn("me", 1);
        let file = dir.path().join("b.krynbackup");
        let refused = |why: &str| {
            let e = prepare(dir.path(), Some(&st), &file).unwrap_err().to_string();
            assert!(e.contains(why), "{e}");
            assert!(!dir.path().join(DRAFT).exists());
            assert!(commit(dir.path(), Some(&st)).unwrap_err().to_string().contains("Choose the backup again"));
        };
        refused("not a backup");
        std::fs::write(&file, "text, not a database at all").unwrap();
        refused("not a backup");
        std::fs::remove_file(&file).unwrap();
        copy(&st.data, &file).unwrap();
        refused("not a backup");

        let change = |sql: &str| {
            save(&st, &file).unwrap();
            Connection::open(&file).unwrap().execute_batch(sql).unwrap();
        };
        change("UPDATE kryn_backup SET format = 2");
        refused("newer version");
        change("PRAGMA user_version = 999");
        refused("newer version");
        change("UPDATE kryn_backup SET config = x'00'");
        assert!(prepare(dir.path(), Some(&st), &file).is_err());

        // Cut in the middle.
        save(&st, &file).unwrap();
        let all = std::fs::read(&file).unwrap();
        std::fs::write(&file, &all[..all.len() / 2]).unwrap();
        assert!(prepare(dir.path(), Some(&st), &file).is_err());
        assert_eq!(name(&st), "me");

        // A read-only file is a good one.
        std::fs::write(&file, &all).unwrap();
        let mut p = std::fs::metadata(&file).unwrap().permissions();
        p.set_readonly(true);
        std::fs::set_permissions(&file, p.clone()).unwrap();
        prepare(dir.path(), Some(&st), &file).unwrap();
        #[allow(clippy::permissions_set_readonly_false)]
        p.set_readonly(false);
        std::fs::set_permissions(&file, p).unwrap();
    }

    #[test]
    fn an_older_backup_is_brought_up_to_date() {
        use crate::storage::{migrate, CONFIG_MIGRATIONS, DATA_MIGRATIONS};
        let (dir, st) = kryn("me", 0);
        let old = tempfile::tempdir().unwrap();
        let (data, config) = (old.path().join("b"), old.path().join("c"));
        migrate::migrate(&mut Connection::open(&config).unwrap(), "config", &CONFIG_MIGRATIONS[..5]).unwrap();
        let mut c = Connection::open(&data).unwrap();
        migrate::migrate(&mut c, "data", &DATA_MIGRATIONS[..5]).unwrap();
        c.execute_batch("CREATE TABLE kryn_backup (format, version, created_at, config);").unwrap();
        c.execute("INSERT INTO kryn_backup VALUES (1, '0.1.0', '2026-12-16T00:00:00.000Z', ?1)", [std::fs::read(&config).unwrap()]).unwrap();
        drop(c);
        prepare(dir.path(), Some(&st), &data).unwrap();
        let c = Connection::open(dir.path().join(DRAFT).join(DATA_FILE)).unwrap();
        assert_eq!(migrate::user_version(&c).unwrap() as usize, DATA_MIGRATIONS.len());
        assert_eq!(files(&dir.path().join(DRAFT)), [CONFIG_FILE, DATA_FILE, PLAN]);
    }

    #[test]
    fn databases_that_do_not_open_are_replaced_and_kept() {
        let (from, st) = kryn("good", 1);
        let file = from.path().join("b.krynbackup");
        save(&st, &file).unwrap();
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(DATA_FILE), "broken data").unwrap();
        assert!(Storage::open(dir.path()).is_err());
        std::fs::write(dir.path().join("data.db-wal"), "its journal").unwrap();
        prepare(dir.path(), None, &file).unwrap();
        commit(dir.path(), None).unwrap();
        let done = apply_within(dir.path(), NOW).unwrap().unwrap();
        assert!(!done.readable);
        assert_eq!(std::fs::read(done.before.join(DATA_FILE)).unwrap(), b"broken data");
        assert_eq!(std::fs::read(done.before.join("data.db-wal")).unwrap(), b"its journal");
        assert_eq!(titles(&Storage::open(dir.path()).unwrap()), ["good 1"]);
    }

    /// Another Kryn holds the databases: everything stays as it was.
    #[cfg(windows)]
    #[test]
    fn nothing_changes_when_the_databases_are_in_use() {
        let (dir, st) = kryn("mine", 1);
        let file = dir.path().join("b.krynbackup");
        save(&st, &file).unwrap();
        fill_sessions(&st, "mine", 2, 3);
        prepare(dir.path(), Some(&st), &file).unwrap();
        commit(dir.path(), Some(&st)).unwrap();
        // Only the second one is held: the first was already replaced.
        let Storage { config, data } = st;
        drop(data);
        let e = apply_within(dir.path(), NOW).unwrap_err().to_string();
        assert!(e.contains("another Kryn may be open"), "{e}");
        assert!(!unfinished(dir.path()) && !dir.path().join(READY).exists());
        drop(config);
        let st = Storage::open(dir.path()).unwrap();
        assert_eq!((name(&st).as_str(), titles(&st).len()), ("mine", 3));
    }

    /// The power went out while it was written, or in the middle of the replacement.
    #[test]
    fn a_plan_that_cannot_be_read_leaves_everything_as_it_was() {
        for moved in [false, true] {
            let (dir, st) = kryn("mine", 2);
            let file = dir.path().join("b.krynbackup");
            save(&st, &file).unwrap();
            fill_sessions(&st, "mine", 3, 3);
            prepare(dir.path(), Some(&st), &file).unwrap();
            commit(dir.path(), Some(&st)).unwrap();
            drop(st);
            let ready = dir.path().join(READY);
            if moved {
                std::fs::create_dir(ready.join(REPLACED)).unwrap();
                std::fs::rename(dir.path().join(DATA_FILE), ready.join(REPLACED).join(DATA_FILE)).unwrap();
                std::fs::rename(ready.join(DATA_FILE), dir.path().join(DATA_FILE)).unwrap();
            }
            std::fs::write(ready.join(PLAN), "").unwrap();
            assert!(apply_within(dir.path(), NOW).is_err());
            assert!(!unfinished(dir.path()) && !ready.exists());
            assert_eq!(titles(&Storage::open(dir.path()).unwrap()).len(), 3);
        }
    }

    /// Kryn stops after each step in turn: the next start finishes, or puts everything back.
    #[test]
    fn a_start_that_was_interrupted_is_finished_or_undone() {
        let (from, st) = kryn("old", 3);
        let file = from.path().join("b.krynbackup");
        save(&kryn("new", 1).1, &file).unwrap();
        prepare(from.path(), Some(&st), &file).unwrap();
        commit(from.path(), Some(&st)).unwrap();
        // The files as a Kryn that was killed leaves them, with their journals.
        let parts = || [DATA_FILE, CONFIG_FILE].into_iter().flat_map(|f| PARTS.map(|p| format!("{f}{p}")));
        let state: Vec<(PathBuf, Vec<u8>)> = parts()
            .filter(|n| !n.ends_with("-shm"))
            .map(PathBuf::from)
            .chain([DATA_FILE, CONFIG_FILE, PLAN].map(|n| Path::new(READY).join(n)))
            .map(|n| (n.clone(), std::fs::read(from.path().join(n)).unwrap()))
            .collect();
        assert_eq!(state.len(), 7);

        let mut done = 0;
        for (steps, undone) in (0..=6).flat_map(|n| [(n, false), (n, true)]) {
            let tmp = tempfile::tempdir().unwrap();
            let dir = tmp.path();
            let (ready, old) = (dir.join(READY), dir.join(READY).join(REPLACED));
            std::fs::create_dir_all(&old).unwrap();
            for (name, content) in &state {
                std::fs::write(dir.join(name), content).unwrap();
            }
            let all = [DATA_FILE, CONFIG_FILE].into_iter().flat_map(|f| {
                let away = PARTS.map(|p| (dir.join(format!("{f}{p}")), old.join(format!("{f}{p}"))));
                away.into_iter().chain([(ready.join(f), dir.join(f))])
            });
            let all: Vec<_> = all.filter(|(from, _)| from.exists() || from.parent() == Some(ready.as_path())).collect();
            assert_eq!(all.len(), 6);
            for (from, to) in all.iter().take(steps) {
                std::fs::rename(from, to).unwrap();
            }
            let expected = if undone {
                put_back(dir, &ready, &old).unwrap();
                clear(&ready).unwrap();
                ("old", 3)
            } else {
                apply_within(dir, NOW).unwrap().unwrap();
                ("new", 1)
            };
            let st = Storage::open(dir).unwrap();
            assert_eq!((name(&st).as_str(), titles(&st).len()), expected, "{steps} {undone}");
            done += 1;
        }
        assert_eq!(done, 14);
    }
}
