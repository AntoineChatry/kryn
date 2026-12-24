//! Backup of the data of Kryn in one file, and its restoration.
//!
//! - The file is a copy of `data.db` made by SQLite, with `config.db` in a table of its own. No
//!   secret is in it: the databases only hold references to the vault.
//! - Databases cannot be replaced while they are open. A backup is first made ready in a folder
//!   of its own (`prepare`, `commit`), then takes their place at the next start (`apply`).
//! - A new version of Kryn saves the databases before it opens them (`open`): it may change their
//!   format, which the previous one could not read any more.
//! - Once a day if the user asked for it (`Auto`), in a folder of their choice.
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
use crate::storage::{settings, Db, Storage, CONFIG_FILE, CONFIG_MIGRATIONS, DATA_FILE, DATA_MIGRATIONS};

pub const EXTENSION: &str = "krynbackup";
const FORMAT: i64 = 1;
/// Backup being made ready, checked but not asked for yet.
const DRAFT: &str = "restore.tmp";
/// Complete: takes the place of the databases at the next start.
const READY: &str = "restore";
/// In `READY`: the files it replaces.
const REPLACED: &str = "replaced";
const PLAN: &str = "plan.json";
/// What was there before each restoration, never deleted by Kryn, and before the last updates.
const BACKUPS: &str = "backups";
const BEFORE_UPDATE: &str = "before-update-";
/// Said in Settings (`backup.auto`).
const UPDATES_KEPT: usize = 3;
const AUTO: &str = "Kryn auto";
/// Said in Settings (`backup.dailyHint`).
const AUTO_KEPT: usize = 7;
const AUTO_SETTING: &str = "backup.auto";
/// In the names of the files: in the order of their dates.
const STAMP: &str = "%Y-%m-%d-%H%M%S";
/// The version of Kryn that had the databases last, then the format it left them in.
const LAST: &str = "version";
/// It wrote no `LAST`.
const UNKNOWN: &str = "≤ 0.3.0";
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

/// Same, as the databases keep their dates.
fn utc() -> Result<String> {
    Ok(Connection::open_in_memory()?.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%fZ', 'now')", [], |r| r.get(0))?)
}

/// Saves everything in one file, replaced only once the new one is complete and checked.
pub fn save(st: &Storage, to: &Path) -> Result<()> {
    write(st.data.path(), st.config.path(), crate::VERSION, to)
}

/// `version`: the Kryn these databases come from.
fn write(data: &Path, config: &Path, version: &str, to: &Path) -> Result<()> {
    let folder = to.parent().ok_or_else(|| bad("Choose a file."))?;
    let temp = |dir: &Path| tempfile::Builder::new().prefix(TEMP_PREFIX).suffix(".tmp").tempfile_in(dir);
    let settings = temp(config.parent().unwrap_or(folder))?;
    copy(config, settings.path())?;
    let file = temp(folder)?;
    copy(data, file.path())?;
    let c = Connection::open(file.path())?;
    c.execute_batch("CREATE TABLE kryn_backup (format INTEGER NOT NULL, version TEXT NOT NULL, created_at TEXT NOT NULL, config BLOB NOT NULL);")?;
    c.execute(
        "INSERT INTO kryn_backup VALUES (?1, ?2, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), ?3)",
        (FORMAT, version, std::fs::read(settings.path())?),
    )?;
    check(&c)?;
    c.close().map_err(|(_, e)| e)?;
    file.as_file().sync_all()?;
    file.persist(to).map_err(|e| e.error)?;
    Ok(())
}

/// Copy of a database, without what was deleted from it. From a connection of its own: Kryn goes
/// on working meanwhile.
fn copy(db: &Path, to: &Path) -> Result<()> {
    // Never created here: an empty one is no copy.
    let c = Connection::open_with_flags(db, OpenFlags::default() & !OpenFlags::SQLITE_OPEN_CREATE)?;
    c.busy_timeout(Duration::from_secs(5))?;
    c.execute("VACUUM INTO ?1", [to.to_str().ok_or_else(|| bad("Unsupported path."))?])?;
    Ok(())
}

fn check(c: &Connection) -> Result<()> {
    let found: String = c.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
    if found == "ok" { Ok(()) } else { Err(CoreError::InvalidInput(format!("The file is damaged: {found}"))) }
}

/// The plan goes first: a folder half deleted must not be taken for a restoration to finish.
fn clear(dir: &Path) -> Result<()> {
    let gone = |removed: std::io::Result<()>| match removed {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    };
    gone(std::fs::remove_file(dir.join(PLAN)))?;
    Ok(gone(std::fs::remove_dir_all(dir))?)
}

/// Opens the databases at startup. If another version of Kryn had them last, or the same one built
/// before their format changed, they are first saved as it left them. Also gives why they were
/// opened without being saved.
pub fn open(dir: &Path) -> (Result<Storage>, Option<CoreError>) {
    open_as(dir, crate::VERSION)
}

fn open_as(dir: &Path, version: &str) -> (Result<Storage>, Option<CoreError>) {
    let last = std::fs::read_to_string(dir.join(LAST)).ok();
    let mark = format!("{version}\n{}.{}", DATA_MIGRATIONS.len(), CONFIG_MIGRATIONS.len());
    if last.as_deref() == Some(&mark) {
        return (Storage::open(dir), None);
    }
    let saved = if dir.join(DATA_FILE).exists() { before_update(dir, last.as_deref().and_then(|l| l.lines().next()).unwrap_or(UNKNOWN), version) } else { Ok(()) };
    let opened = Storage::open(dir);
    // Neither saved nor opened: the next start tries again. Saved but not opened: once is enough,
    // or the starts that fail would push out the older ones.
    if (saved.is_ok() || opened.is_ok())
        && let Err(e) = std::fs::write(dir.join(LAST), mark)
    {
        eprintln!("the version of Kryn could not be noted: {e}");
    }
    let unsaved = saved.err().filter(|_| opened.is_ok());
    (opened, unsaved)
}

fn before_update(dir: &Path, from: &str, to: &str) -> Result<()> {
    let folder = dir.join(BACKUPS);
    std::fs::create_dir_all(&folder)?;
    // Left by a start that was stopped, as large as the database.
    for left in std::fs::read_dir(&folder)?.flatten() {
        if left.file_name().to_string_lossy().starts_with(TEMP_PREFIX) {
            let _ = std::fs::remove_file(left.path());
        }
    }
    let file = folder.join(format!("{BEFORE_UPDATE}{}-{to}.{EXTENSION}", now(STAMP)?));
    write(&dir.join(DATA_FILE), &dir.join(CONFIG_FILE), from, &file)?;
    keep_last(&folder, &file, UPDATES_KEPT, |name| name.starts_with(BEFORE_UPDATE).then(|| name.to_string()))
}

/// Deletes the oldest backups. `group`, from a name without its extension: `None` when it is not
/// one of ours, else what only the last one is kept of. The names are in the order of their dates.
/// `new` stays, even if the clock went back.
fn keep_last(folder: &Path, new: &Path, kept: usize, group: impl Fn(&str) -> Option<String>) -> Result<()> {
    let group = |p: &Path| p.file_stem().and_then(|n| n.to_str()).and_then(&group);
    let mut others: Vec<PathBuf> = std::fs::read_dir(folder)?
        .filter_map(|f| f.ok().map(|f| f.path()))
        .filter(|p| p.extension().is_some_and(|e| e == EXTENSION) && p != new)
        .collect();
    others.sort();
    let mut seen: Vec<String> = group(new).into_iter().collect();
    for old in others.iter().rev() {
        let Some(group) = group(old) else { continue };
        if seen.len() < kept && !seen.contains(&group) {
            seen.push(group);
        } else if let Err(e) = std::fs::remove_file(old) {
            eprintln!("an old backup could not be deleted: {e}");
        }
    }
    Ok(())
}

/// Backup made once a day while Kryn is open. Kept in the settings.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Auto {
    pub on: bool,
    /// `None`: `backups`, in the data folder.
    pub folder: Option<PathBuf>,
    pub last: Option<LastAuto>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LastAuto {
    pub at: String,
    pub path: PathBuf,
}

pub fn auto(st: &Storage) -> Result<Auto> {
    Ok(settings::get(&st.config, AUTO_SETTING)?.map(serde_json::from_value).transpose()?.unwrap_or_default())
}

pub fn set_auto(st: &Storage, auto: &Auto) -> Result<()> {
    settings::set(&st.config, AUTO_SETTING, &serde_json::to_value(auto)?)
}

pub fn auto_folder(dir: &Path, auto: &Auto) -> PathBuf {
    auto.folder.clone().unwrap_or_else(|| dir.join(BACKUPS))
}

/// None was made today in this folder. By day and not every 24 hours: Kryn may be open a few minutes each morning.
pub fn auto_due(st: &Storage, dir: &Path) -> Result<bool> {
    let auto = auto(st)?;
    let folder = auto_folder(dir, &auto);
    let Some(last) = auto.last.filter(|_| auto.on) else { return Ok(auto.on) };
    if last.path.parent() != Some(folder.as_path()) {
        return Ok(true);
    }
    let sql = "SELECT date(?1, 'localtime') IS NOT date('now', 'localtime')";
    Ok(Connection::open_in_memory()?.query_row(sql, [last.at], |r| r.get(0))?)
}

/// Makes the one of the day, and deletes the oldest ones of this computer.
pub fn save_auto(st: &Storage, dir: &Path) -> Result<()> {
    let mut auto = auto(st)?;
    let folder = auto_folder(dir, &auto);
    if auto.folder.is_none() {
        std::fs::create_dir_all(&folder)?;
    } else if !folder.is_dir() {
        // Not created: another drive may have taken the letter of the one chosen.
        return Err(CoreError::InvalidInput(format!("The folder of the backups was not found, its drive may not be connected: {}", folder.display())));
    }
    // Left by a Kryn that was closed meanwhile. Not the recent ones: they may be under way.
    for left in std::fs::read_dir(&folder)?.chain(std::fs::read_dir(dir)?).flatten() {
        let old = || left.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|age| age > Duration::from_secs(24 * 3600)));
        if left.file_name().to_string_lossy().starts_with(TEMP_PREFIX) && old() {
            let _ = std::fs::remove_file(left.path());
        }
    }
    // Several computers or accounts may share a folder: each one only deletes its own.
    let part = |name: &str| -> String { std::env::var(name).unwrap_or_default().chars().filter(|c| c.is_alphanumeric() || "-_".contains(*c)).collect() };
    let prefix = format!("{AUTO} {} {} ", part("COMPUTERNAME"), part("USERNAME"));
    let file = folder.join(format!("{prefix}{}.{EXTENSION}", now(STAMP)?));
    save(st, &file)?;
    auto.last = Some(LastAuto { at: utc()?, path: file.clone() });
    if let Err(e) = set_auto(st, &auto) {
        // Not noted, it would be made again and again.
        let _ = std::fs::remove_file(&file);
        return Err(e);
    }
    // One by day: those made by turning it off and on do not push out the days before. A file
    // renamed by the user is not one of them any more.
    let day = |name: &str| name.strip_prefix(&prefix).filter(|stamp| is_stamp(stamp)).map(|stamp| stamp[..10].to_string());
    if let Err(e) = keep_last(&folder, &file, AUTO_KEPT, day) {
        eprintln!("the old backups could not be listed: {e}");
    }
    Ok(())
}

fn is_stamp(text: &str) -> bool {
    text.len() == 17 && text.bytes().enumerate().all(|(i, b)| if matches!(i, 4 | 7 | 10) { b == b'-' } else { b.is_ascii_digit() })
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
        // It belongs to this computer: neither turned off by an older backup, nor sent to a folder
        // of another one.
        match settings::get(&current.config, AUTO_SETTING)? {
            Some(auto) => settings::set(&st.config, AUTO_SETTING, &auto)?,
            None => settings::delete(&st.config, AUTO_SETTING).map(|_| ())?,
        }
    }
    // Their copy was being made during the backup. It has been used since, maybe: the next start
    // would delete it, with its branch, as one that was not finished.
    st.data.conn()?.execute("DELETE FROM sessions WHERE worktree ->> 'path' = ''", [])?;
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
    write_plan(draft, &Plan { created_at: info.created_at.clone(), before: None, stamp: now(STAMP)? })?;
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
    let ready = dir.join(READY);
    let old = ready.join(REPLACED);
    // `swap` ends with this file: a restoration that did not go so far is undone.
    if unfinished(dir) && ready.join(CONFIG_FILE).exists() {
        put_back(dir, &ready, &old)?;
    }
    // Left by one that replaced everything: the only copy of what was there, maybe.
    if std::fs::read_dir(&old).is_ok_and(|mut files| files.next().is_some()) {
        std::fs::create_dir_all(dir.join(BACKUPS))?;
        std::fs::rename(&old, dir.join(BACKUPS).join(format!("replaced-{}-earlier", plan.stamp)))?;
    }
    clear(&ready)?;
    Ok(std::fs::rename(draft, ready)?)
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
        rename_when_free(&old, &before, Instant::now() + wait)?;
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
        copy(st.data.path(), &file).unwrap();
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
        use crate::storage::migrate;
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

    /// The backup of `dir` made before an update, when there is only one.
    fn made(dir: &Path) -> PathBuf {
        let [name] = &files(&dir.join(BACKUPS))[..] else { panic!("{:?}", files(&dir.join(BACKUPS))) };
        assert!(name.starts_with(BEFORE_UPDATE), "{name}");
        dir.join(BACKUPS).join(name)
    }

    #[test]
    fn a_new_version_saves_the_data_before_opening_it() {
        use crate::storage::{migrate, CONFIG_MIGRATIONS, DATA_MIGRATIONS};
        let dir = tempfile::tempdir().unwrap();
        // First start: nothing to save.
        let (st, unsaved) = open_as(dir.path(), "1.0.0");
        assert!(st.is_ok() && unsaved.is_none() && !dir.path().join(BACKUPS).exists());
        drop(st);
        // Databases of an older format, as the previous version left them.
        for f in files(dir.path()) {
            std::fs::remove_file(dir.path().join(f)).unwrap();
        }
        migrate::migrate(&mut Connection::open(dir.path().join(CONFIG_FILE)).unwrap(), "config", &CONFIG_MIGRATIONS[..5]).unwrap();
        let mut c = Connection::open(dir.path().join(DATA_FILE)).unwrap();
        migrate::migrate(&mut c, "data", &DATA_MIGRATIONS[..5]).unwrap();
        c.execute("INSERT INTO projects (id, path, name) VALUES (1, 'C:\\p', 'old')", []).unwrap();
        drop(c);
        std::fs::write(dir.path().join(LAST), "1.0.0").unwrap();

        let (st, unsaved) = open_as(dir.path(), "1.1.0");
        let st = st.unwrap();
        assert!(unsaved.is_none());
        let file = made(dir.path());
        assert!(file.to_str().unwrap().ends_with("-1.1.0.krynbackup"));
        let version = |path: &Path| migrate::user_version(&Connection::open(path).unwrap()).unwrap() as usize;
        assert_eq!((version(&file), version(st.data.path())), (5, DATA_MIGRATIONS.len()));
        let info = prepare(dir.path(), Some(&st), &file).unwrap();
        assert_eq!((info.version.as_str(), info.projects), ("1.0.0", 1));
        drop(st);
        // The same version again: nothing more.
        assert!(open_as(dir.path(), "1.1.0").0.is_ok());
        assert_eq!(made(dir.path()), file);
        // The same version, built before the format changed: its mark had no format, or an older one.
        for mark in ["1.1.0", "1.1.0\n33.10"] {
            std::fs::remove_file(made(dir.path())).unwrap();
            std::fs::write(dir.path().join(LAST), mark).unwrap();
            assert!(open_as(dir.path(), "1.1.0").1.is_none());
            assert_eq!(prepare(dir.path(), None, &made(dir.path())).unwrap().version, "1.1.0");
            assert!(open_as(dir.path(), "1.1.0").0.is_ok());
            made(dir.path());
        }
    }

    /// The next start deletes the copies that were not finished, but this one may have been since.
    #[test]
    fn a_copy_being_made_during_the_backup_is_left_alone() {
        let (dir, st) = kryn("me", 2);
        let unfinished = |st: &Storage| -> i64 { st.data.conn().unwrap().query_row("SELECT count(*) FROM sessions WHERE worktree ->> 'path' = ''", [], |r| r.get(0)).unwrap() };
        let plan = r#"{"path":"","top":"C:\\p\\.kryn-wt\\s1","branch":"agent/s1"}"#;
        st.data.conn().unwrap().execute("UPDATE sessions SET worktree = ?1 WHERE id = (SELECT min(id) FROM sessions)", [plan]).unwrap();
        assert_eq!(unfinished(&st), 1);
        let file = dir.path().join("b.krynbackup");
        save(&st, &file).unwrap();
        assert_eq!(prepare(dir.path(), Some(&st), &file).unwrap().sessions, 1);
        commit(dir.path(), Some(&st)).unwrap();
        drop(st);
        apply(dir.path()).unwrap().unwrap();
        let st = Storage::open(dir.path()).unwrap();
        assert_eq!((unfinished(&st), titles(&st).len()), (0, 1));
    }

    #[test]
    fn what_an_unfinished_restoration_replaced_is_kept() {
        let (dir, st) = kryn("me", 1);
        let file = dir.path().join("b.krynbackup");
        save(&st, &file).unwrap();
        drop(st);
        let old = dir.path().join(READY).join(REPLACED);
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join(DATA_FILE), "damaged").unwrap();
        prepare(dir.path(), None, &file).unwrap();
        commit(dir.path(), None).unwrap();
        let restored = apply(dir.path()).unwrap().unwrap();
        let folders = files(&dir.path().join(BACKUPS));
        let earlier = folders.iter().find(|f| f.ends_with("-earlier")).unwrap();
        assert_eq!(std::fs::read(dir.path().join(BACKUPS).join(earlier).join(DATA_FILE)).unwrap(), b"damaged");
        assert!(folders.len() == 2 && restored.before.join(DATA_FILE).exists());
    }

    /// Another backup chosen while a restoration is half done, `config.db` still being held.
    #[cfg(windows)]
    #[test]
    fn a_half_done_restoration_is_undone_before_another() {
        let (dir, st) = kryn("mine", 3);
        let file = dir.path().join("b.krynbackup");
        save(&kryn("other", 1).1, &file).unwrap();
        prepare(dir.path(), Some(&st), &file).unwrap();
        commit(dir.path(), Some(&st)).unwrap();
        let Storage { config, data, .. } = st;
        drop(data);
        let (ready, old) = (dir.path().join(READY), dir.path().join(READY).join(REPLACED));
        std::fs::create_dir(&old).unwrap();
        std::fs::rename(dir.path().join(DATA_FILE), old.join(DATA_FILE)).unwrap();
        std::fs::rename(ready.join(DATA_FILE), dir.path().join(DATA_FILE)).unwrap();

        prepare(dir.path(), None, &file).unwrap();
        commit(dir.path(), None).unwrap();
        let count = || -> i64 { Connection::open(dir.path().join(DATA_FILE)).unwrap().query_row("SELECT count(*) FROM sessions", [], |r| r.get(0)).unwrap() };
        // Already, so that a stop from here on loses nothing.
        assert_eq!(count(), 3);
        assert!(apply_within(dir.path(), NOW).is_err());
        assert_eq!((count(), unfinished(dir.path())), (3, false));
        drop(config);
        assert_eq!(name(&Storage::open(dir.path()).unwrap()), "mine");
    }

    /// A file of the folder is held: half of it must not be taken for a restoration to finish.
    #[cfg(windows)]
    #[test]
    fn a_restoration_half_deleted_is_not_applied() {
        use std::os::windows::fs::OpenOptionsExt;
        for held in [DATA_FILE, CONFIG_FILE, PLAN] {
            let (dir, st) = kryn("mine", 3);
            let file = dir.path().join("b.krynbackup");
            save(&kryn("other", 1).1, &file).unwrap();
            prepare(dir.path(), Some(&st), &file).unwrap();
            commit(dir.path(), Some(&st)).unwrap();
            prepare(dir.path(), Some(&st), &file).unwrap();
            let hold = File::options().read(true).share_mode(0).open(dir.path().join(READY).join(held)).unwrap();
            assert!(commit(dir.path(), Some(&st)).is_err());
            drop((hold, st));
            // The plan itself is held: nothing is deleted, and the first choice stays whole.
            let whole = held == PLAN;
            assert_eq!(apply_within(dir.path(), NOW).unwrap().is_some(), whole, "{held}");
            let st = Storage::open(dir.path()).unwrap();
            assert_eq!((name(&st).as_str(), titles(&st).len()), if whole { ("other", 1) } else { ("mine", 3) }, "{held}");
        }
    }

    /// What is left of a folder half deleted says nothing about the databases.
    #[test]
    fn the_databases_stay_when_the_rest_of_a_restoration_is_cleared() {
        for left in [DATA_FILE, CONFIG_FILE] {
            let (dir, st) = kryn("mine", 3);
            let file = dir.path().join("b.krynbackup");
            save(&kryn("other", 1).1, &file).unwrap();
            drop(st);
            std::fs::create_dir(dir.path().join(READY)).unwrap();
            std::fs::write(dir.path().join(READY).join(left), "rest").unwrap();
            prepare(dir.path(), None, &file).unwrap();
            commit(dir.path(), None).unwrap();
            let st = Storage::open(dir.path()).unwrap();
            assert_eq!((name(&st).as_str(), titles(&st).len()), ("mine", 3), "{left}");
        }
    }

    #[test]
    fn the_last_backups_before_an_update_are_kept() {
        let (dir, st) = kryn("me", 1);
        drop(st);
        let folder = dir.path().join(BACKUPS);
        std::fs::create_dir(&folder).unwrap();
        for name in ["before-update-2026-01-01-000000-9.0.0", "before-update-2026-01-03-000000-0.1.0", "before-update-2026-01-02-000000-0.2.0", "before-restore-2025-01-01-000000", "mine"] {
            std::fs::write(folder.join(format!("{name}.{EXTENSION}")), "").unwrap();
        }
        std::fs::write(folder.join("before-update-notes.txt"), "").unwrap();
        // Of a start that was stopped.
        std::fs::write(folder.join(format!("{TEMP_PREFIX}x.tmp")), "").unwrap();
        // A Kryn that did not note its version.
        assert!(open_as(dir.path(), "1.0.0").1.is_none());
        let left = files(&folder);
        assert!(left.len() == 6 && !left.iter().any(|f| f.contains("2026-01-01")), "{left:?}");
        let new = left.iter().find(|f| f.ends_with("-1.0.0.krynbackup")).unwrap();
        assert_eq!(prepare(dir.path(), None, &folder.join(new)).unwrap().version, UNKNOWN);

        // The clock went back: the new one is not taken for the oldest.
        for year in ["2098", "2099"] {
            std::fs::write(folder.join(format!("before-update-{year}-01-01-000000-1.0.0.{EXTENSION}")), "").unwrap();
        }
        assert!(open_as(dir.path(), "1.1.0").1.is_none());
        let left: Vec<String> = files(&folder).into_iter().filter(|f| f.starts_with(BEFORE_UPDATE) && f.ends_with(EXTENSION)).collect();
        assert!(left.len() == 3 && left[0].ends_with("-1.1.0.krynbackup") && left[1].contains("2098"), "{left:?}");
    }

    #[test]
    fn a_backup_is_made_once_a_day_if_asked_for() {
        let (dir, st) = kryn("me", 2);
        assert!(!auto_due(&st, dir.path()).unwrap());
        set_auto(&st, &Auto { on: true, ..Auto::default() }).unwrap();
        assert!(auto_due(&st, dir.path()).unwrap());
        save_auto(&st, dir.path()).unwrap();
        assert!(!auto_due(&st, dir.path()).unwrap());
        let made = auto(&st).unwrap().last.unwrap();
        assert_eq!(made.path.parent().unwrap(), dir.path().join(BACKUPS));
        assert_eq!(prepare(dir.path(), Some(&st), &made.path).unwrap().sessions, 2);

        // Yesterday, or a clock that went back.
        for at in ["2020-01-01T00:00:00.000Z", "2099-01-01T00:00:00.000Z"] {
            let last = Some(LastAuto { at: at.into(), path: made.path.clone() });
            set_auto(&st, &Auto { on: true, folder: None, last: last.clone() }).unwrap();
            assert!(auto_due(&st, dir.path()).unwrap());
            set_auto(&st, &Auto { on: false, folder: None, last }).unwrap();
            assert!(!auto_due(&st, dir.path()).unwrap());
        }
    }

    #[test]
    fn only_the_oldest_daily_backups_of_this_computer_are_deleted() {
        let (dir, st) = kryn("me", 1);
        let out = tempfile::tempdir().unwrap();
        set_auto(&st, &Auto { on: true, folder: Some(out.path().into()), last: None }).unwrap();
        save_auto(&st, dir.path()).unwrap();
        let first = auto(&st).unwrap().last.unwrap().path;
        let name = first.file_stem().unwrap().to_str().unwrap();
        let prefix = &name[..name.len() - 17];
        std::fs::remove_file(&first).unwrap();
        for day in 1..=8 {
            for hour in ["08", "09"] {
                std::fs::write(out.path().join(format!("{prefix}2020-01-0{day}-{hour}0000.{EXTENSION}")), "").unwrap();
            }
        }
        let others = [
            format!("{prefix}2019-01-01-000000 to keep.{EXTENSION}"),
            format!("Kryn auto other-pc 2019-01-01-000000.{EXTENSION}"),
            format!("Kryn 2019-01-01.{EXTENSION}"),
            format!("before-update-2019-01-01-000000-0.1.0.{EXTENSION}"),
            format!("{prefix}2019-01-01-000000.txt"),
            // Under way, maybe.
            format!("{TEMP_PREFIX}new.tmp"),
        ];
        for name in &others {
            std::fs::write(out.path().join(name), "").unwrap();
        }
        let old = out.path().join(format!("{TEMP_PREFIX}old.tmp"));
        std::fs::write(&old, "").unwrap();
        File::options().write(true).open(&old).unwrap().set_modified(std::time::SystemTime::now() - Duration::from_secs(3 * 24 * 3600)).unwrap();

        save_auto(&st, dir.path()).unwrap();
        let left = files(out.path());
        assert!(others.iter().all(|name| left.contains(name)) && !old.exists(), "{left:?}");
        assert_eq!(left.len(), others.len() + AUTO_KEPT, "{left:?}");
        assert!(!left.iter().any(|f| f.contains("2020-01-01") || f.contains("2020-01-02") || f.ends_with("-080000.krynbackup")), "{left:?}");

        // Made again the same day: the days before stay.
        let days = |left: Vec<String>| left.into_iter().filter(|f| f.contains("2020-")).collect::<Vec<_>>();
        for _ in 0..3 {
            save_auto(&st, dir.path()).unwrap();
        }
        assert_eq!(days(files(out.path())), days(left));
    }

    #[test]
    fn a_daily_backup_that_fails_deletes_nothing_and_is_made_later() {
        let (dir, st) = kryn("me", 1);
        let out = tempfile::tempdir().unwrap();
        let gone = out.path().join("usb");
        set_auto(&st, &Auto { on: true, folder: Some(gone.clone()), last: None }).unwrap();
        let error = save_auto(&st, dir.path()).unwrap_err().to_string();
        assert!(error.contains("was not found") && !gone.exists() && auto_due(&st, dir.path()).unwrap(), "{error}");
        std::fs::create_dir(&gone).unwrap();
        save_auto(&st, dir.path()).unwrap();
        assert!(!auto_due(&st, dir.path()).unwrap() && files(&gone).len() == 1);

        // Another folder, that does not suit, on the same day.
        let other = out.path().join("other");
        let last = auto(&st).unwrap().last;
        set_auto(&st, &Auto { on: true, folder: Some(other.clone()), last }).unwrap();
        assert!(save_auto(&st, dir.path()).is_err() && auto_due(&st, dir.path()).unwrap());

        // Not noted: not left either.
        std::fs::create_dir(&other).unwrap();
        st.config.conn().unwrap().execute_batch("CREATE TRIGGER t BEFORE UPDATE ON settings BEGIN SELECT RAISE(ABORT, 'no'); END;").unwrap();
        assert!(save_auto(&st, dir.path()).is_err() && files(&other).is_empty());
    }

    #[test]
    fn a_restoration_leaves_the_daily_backup_of_this_computer_as_it_is() {
        let (dir, st) = kryn("me", 1);
        let (_other_dir, other) = kryn("other", 1);
        let file = dir.path().join("b.krynbackup");
        let on = Auto { on: true, folder: Some("D:\\Backups".into()), last: None };
        let restored = |from: &Storage, current: &Storage| {
            save(from, &file).unwrap();
            prepare(dir.path(), Some(current), &file).unwrap();
            auto(&Storage::open(&dir.path().join(DRAFT)).unwrap()).unwrap()
        };
        set_auto(&st, &on).unwrap();
        assert_eq!(restored(&other, &st), on);
        assert_eq!(restored(&st, &other), Auto::default());
    }

    #[test]
    fn data_that_cannot_be_saved_is_opened_and_said() {
        let (dir, st) = kryn("me", 1);
        drop(st);
        let last = || std::fs::read_to_string(dir.path().join(LAST)).ok().and_then(|l| l.lines().next().map(str::to_owned));
        // A file where the folder should be.
        std::fs::write(dir.path().join(BACKUPS), "").unwrap();
        let (st, unsaved) = open_as(dir.path(), "1.0.0");
        assert_eq!(titles(&st.unwrap()).len(), 1);
        assert!(unsaved.is_some() && last().as_deref() == Some("1.0.0"));

        // Neither saved nor opened: only the second is said, and the next start tries again.
        std::fs::remove_file(dir.path().join(BACKUPS)).unwrap();
        let whole = std::fs::read(dir.path().join(DATA_FILE)).unwrap();
        std::fs::write(dir.path().join(DATA_FILE), "broken").unwrap();
        let (st, unsaved) = open_as(dir.path(), "1.1.0");
        assert!(st.is_err() && unsaved.is_none() && last().as_deref() == Some("1.0.0"));
        assert!(files(&dir.path().join(BACKUPS)).is_empty());
        std::fs::write(dir.path().join(DATA_FILE), whole).unwrap();
        assert!(open_as(dir.path(), "1.1.0").1.is_none());
        made(dir.path());

        // Saved but not opened (made by a newer Kryn): saved once, not at each start.
        Connection::open(dir.path().join(DATA_FILE)).unwrap().pragma_update(None, "user_version", 999).unwrap();
        let before = dir.path().join("b.krynbackup");
        std::fs::rename(made(dir.path()), &before).unwrap();
        for _ in 0..2 {
            assert!(open_as(dir.path(), "1.0.0").0.is_err());
            made(dir.path());
        }
        // The way back to the earlier version: what was saved before the update.
        prepare(dir.path(), None, &before).unwrap();
        commit(dir.path(), None).unwrap();
        assert!(!apply_within(dir.path(), NOW).unwrap().unwrap().readable);
        assert_eq!(titles(&open_as(dir.path(), "1.0.0").0.unwrap()).len(), 1);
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
        let Storage { config, data, .. } = st;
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
