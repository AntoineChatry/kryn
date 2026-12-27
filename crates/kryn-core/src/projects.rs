//! Projects: local folders registered in `data.db`.
//! Removing a project only deletes the database row, never the folder.

use std::path::{Path, PathBuf};

use rusqlite::{OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::{CoreError, Result};
use crate::llm::{self, Endpoint, HttpClient};
use crate::providers::ProviderConfig;
use crate::storage::{events, Db, Storage};
use crate::{agents, providers};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreferredModel {
    pub provider_id: i64,
    pub model: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: i64,
    pub name: String,
    pub path: String,
    pub created_at: String,
    pub last_opened_at: Option<String>,
    /// Typed in a terminal opened in each new copy of the project, chosen by the user.
    pub setup_command: Option<String>,
    /// Proposed first for a new session; `None`: the assistant.
    pub preferred_agent_id: Option<i64>,
    /// Proposed instead of the default model.
    pub preferred_model: Option<PreferredModel>,
    /// Its text only goes to models of this computer or the local network (see `check_model`).
    pub local_only: bool,
}

fn from_row(r: &Row<'_>) -> rusqlite::Result<Project> {
    Ok(Project {
        id: r.get(0)?,
        name: r.get(1)?,
        path: r.get(2)?,
        created_at: r.get(3)?,
        last_opened_at: r.get(4)?,
        setup_command: r.get(5)?,
        preferred_agent_id: r.get(6)?,
        preferred_model: r.get::<_, Option<i64>>(7)?.zip(r.get(8)?).map(|(provider_id, model)| PreferredModel { provider_id, model }),
        local_only: r.get(9)?,
    })
}

const COLUMNS: &str = "id, name, path, created_at, last_opened_at, setup_command, preferred_agent_id, preferred_provider_id, preferred_model, local_only";
/// More than any command typed by hand.
const MAX_SETUP: usize = 2000;

/// Canonical, user-readable form of a folder path.
///
/// `canonicalize` resolves `..`, symlinks/junctions and letter case, but on Windows it
/// returns a verbatim path (`\\?\C:\…`, `\\?\UNC\server\share\…`), which we turn back
/// into the usual form so it can be displayed and compared.
pub fn normalize_dir(input: &Path) -> Result<PathBuf> {
    if input.as_os_str().is_empty() {
        return Err(CoreError::InvalidInput("Empty path.".into()));
    }
    let canon = std::fs::canonicalize(input).map_err(|e| {
        CoreError::InvalidInput(format!("Folder not found: {} ({e})", input.display()))
    })?;
    if !canon.is_dir() {
        return Err(CoreError::InvalidInput(format!(
            "Not a folder: {}",
            input.display()
        )));
    }
    Ok(strip_verbatim(canon))
}

pub(crate) fn strip_verbatim(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        p
    }
}

fn folder_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        // A drive root ("D:\") has no file name.
        .unwrap_or_else(|| p.to_string_lossy().into_owned())
}

pub fn add(db: &Db, path: &Path) -> Result<Project> {
    let dir = normalize_dir(path)?;
    let path_str = dir.to_string_lossy().into_owned();
    let name = folder_name(&dir);

    let project = {
        let conn = db.conn()?;
        let existing: Option<String> = conn
            .query_row("SELECT name FROM projects WHERE path = ?1", [&path_str], |r| r.get(0))
            .optional()?;
        if let Some(n) = existing {
            return Err(CoreError::AlreadyExists(format!(
                "This folder is already registered (project “{n}”)."
            )));
        }
        conn.query_row(
            &format!("INSERT INTO projects (name, path) VALUES (?1, ?2) RETURNING {COLUMNS}"),
            (&name, &path_str),
            from_row,
        )?
    };
    events::append(db, None, "project.added", &json!({ "id": project.id, "name": name, "path": path_str }))?;
    Ok(project)
}

/// Most recently opened first, then most recently added.
pub fn list(db: &Db) -> Result<Vec<Project>> {
    let conn = db.conn()?;
    let mut st = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM projects
         ORDER BY last_opened_at IS NULL, last_opened_at DESC, id DESC"
    ))?;
    let rows = st.query_map([], from_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn get(db: &Db, id: i64) -> Result<Project> {
    let conn = db.conn()?;
    conn.query_row(&format!("SELECT {COLUMNS} FROM projects WHERE id = ?1"), [id], from_row)
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("Project {id} not found.")))
}

/// Removes the project from the list. The folder and its files are left untouched.
pub fn remove(db: &Db, id: i64) -> Result<()> {
    let project = get(db, id)?;
    let copies: bool = db.conn()?.query_row(
        "SELECT EXISTS (SELECT 1 FROM sessions WHERE project_id = ?1 AND worktree IS NOT NULL)",
        [id],
        |r| r.get(0),
    )?;
    if copies {
        return Err(CoreError::InvalidInput(
            "Sessions of this project have their own copy of it: delete these sessions first.".into(),
        ));
    }
    db.conn()?.execute("DELETE FROM projects WHERE id = ?1", [id])?;
    events::append(
        db,
        None,
        "project.removed",
        &json!({ "id": id, "name": project.name, "path": project.path }),
    )?;
    Ok(())
}

/// Marks the project as opened now.
/// Command typed in the terminal opened in each new copy of the project; `None` or empty: none.
pub fn set_setup(db: &Db, id: i64, command: Option<&str>) -> Result<Project> {
    let command = command.map(str::trim).filter(|c| !c.is_empty());
    if let Some(c) = command {
        if c.contains(['\n', '\r']) {
            return Err(CoreError::InvalidInput("The command of preparation holds on one line.".into()));
        }
        // Run as a check for the tasks of a plan: the same command must work there.
        crate::checks::words(c)?;
        if c.chars().count() > MAX_SETUP {
            return Err(CoreError::InvalidInput(format!("The command of preparation is too long (maximum {MAX_SETUP} characters).")));
        }
    }
    db.conn()?
        .query_row(&format!("UPDATE projects SET setup_command = ?1 WHERE id = ?2 RETURNING {COLUMNS}"), (command, id), from_row)
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("Project {id} not found.")))
}

/// Agent and model proposed first in this project.
pub fn set_preferred(st: &Storage, id: i64, agent_id: Option<i64>, model: Option<&PreferredModel>) -> Result<Project> {
    if let Some(a) = agent_id {
        agents::get(&st.config, a)?;
    }
    if let Some(m) = model {
        check_provider(&st.data, id, &providers::get(&st.config, m.provider_id)?)?;
        if m.model.trim().is_empty() {
            return Err(CoreError::InvalidInput("Choose a model.".into()));
        }
    }
    let conn = st.data.conn()?;
    conn.query_row(
        &format!(
            "UPDATE projects SET preferred_agent_id = ?1, preferred_provider_id = ?2, preferred_model = ?3
             WHERE id = ?4 RETURNING {COLUMNS}"
        ),
        (agent_id, model.map(|m| m.provider_id), model.map(|m| &m.model), id),
        from_row,
    )
    .optional()?
    .ok_or_else(|| CoreError::NotFound(format!("Project {id} not found.")))
}

/// From the next request, also for the answers in progress.
pub fn set_local_only(db: &Db, id: i64, on: bool) -> Result<Project> {
    db.conn()?
        .query_row(&format!("UPDATE projects SET local_only = ?1 WHERE id = ?2 RETURNING {COLUMNS}"), (on, id), from_row)
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("Project {id} not found.")))
}

fn not_local(project: &Project, what: &str) -> CoreError {
    CoreError::InvalidInput(format!(
        "The project “{}” only uses local models: “{what}” does not run on this computer or its local network. Choose another model, or change this in Projects.",
        project.name
    ))
}

/// Refuses a remote provider early, where it is chosen. `check_model` is what protects the text.
pub fn check_provider(db: &Db, project: impl Into<Option<i64>>, p: &ProviderConfig) -> Result<()> {
    let Some(id) = project.into() else { return Ok(()) };
    if p.local {
        return Ok(());
    }
    let project = get(db, id)?;
    if project.local_only { Err(not_local(&project, &p.name)) } else { Ok(()) }
}

/// The same for a conversation of Antigravity, which cannot change its model.
pub(crate) fn check_antigravity(db: &Db, project: Option<i64>) -> Result<()> {
    let Some(id) = project else { return Ok(()) };
    let project = get(db, id)?;
    if !project.local_only {
        return Ok(());
    }
    Err(CoreError::InvalidInput(format!(
        "The project “{}” only uses local models, and Antigravity works with the servers of Google. Create a new session with a local model, or change this in Projects.",
        project.name
    )))
}

/// To call just before any text of a project goes to a model. Read again each time: the user may
/// have changed it since.
pub async fn check_model(db: &Db, client: &HttpClient, project: Option<i64>, ep: &Endpoint, model: &str) -> Result<()> {
    if ep.kind == providers::ProviderKind::Antigravity {
        return check_antigravity(db, project);
    }
    let Some(id) = project else { return Ok(()) };
    let project = get(db, id)?;
    if project.local_only && llm::runs_elsewhere(client, ep, model).await? {
        return Err(not_local(&project, model));
    }
    Ok(())
}

/// The agent was deleted.
pub fn forget_agent(db: &Db, agent: i64) -> Result<()> {
    db.conn()?.execute("UPDATE projects SET preferred_agent_id = NULL WHERE preferred_agent_id = ?1", [agent])?;
    Ok(())
}

/// The provider was deleted.
pub fn forget_provider(db: &Db, provider: i64) -> Result<()> {
    db.conn()?.execute(
        "UPDATE projects SET preferred_provider_id = NULL, preferred_model = NULL WHERE preferred_provider_id = ?1",
        [provider],
    )?;
    Ok(())
}

pub fn mark_opened(db: &Db, id: i64) -> Result<Project> {
    let project = {
        let conn = db.conn()?;
        conn.query_row(
            &format!(
                "UPDATE projects SET last_opened_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
                 WHERE id = ?1 RETURNING {COLUMNS}"
            ),
            [id],
            from_row,
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("Project {id} not found.")))?
    };
    events::append(db, None, "project.opened", &json!({ "id": id, "name": project.name }))?;
    Ok(project)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Storage;

    fn setup() -> (tempfile::TempDir, Storage, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let st = Storage::open(&tmp.path().join("appdata")).unwrap();
        let proj = tmp.path().join("My Project");
        std::fs::create_dir(&proj).unwrap();
        (tmp, st, proj)
    }

    #[test]
    fn command_of_preparation() {
        let (_t, st, proj) = setup();
        let p = add(&st.data, &proj).unwrap();
        assert_eq!(p.setup_command, None);
        assert_eq!(set_setup(&st.data, p.id, Some("  npm install ")).unwrap().setup_command.as_deref(), Some("npm install"));
        assert_eq!(get(&st.data, p.id).unwrap().setup_command.as_deref(), Some("npm install"));
        assert!(set_setup(&st.data, p.id, Some("npm install\nnpm test")).is_err());
        assert!(set_setup(&st.data, p.id, Some("npm install && npm test")).is_err());
        assert!(set_setup(&st.data, p.id, Some(&"x".repeat(2001))).is_err());
        assert_eq!(set_setup(&st.data, p.id, Some("  ")).unwrap().setup_command, None);
        assert!(set_setup(&st.data, p.id + 1, None).is_err());
    }

    #[test]
    fn preferred_agent_and_model() {
        let (_t, st, proj) = setup();
        let p = add(&st.data, &proj).unwrap();
        assert_eq!((p.preferred_agent_id, &p.preferred_model), (None, &None));
        let agent = agents::list(&st.config).unwrap()[0].id;
        let input = serde_json::from_value(json!({ "kind": "ollama", "name": "o", "baseUrl": "http://localhost:11434", "enabled": true })).unwrap();
        let m = PreferredModel { provider_id: providers::upsert(&st.config, &input).unwrap().id, model: "m:1b".into() };

        let set = set_preferred(&st, p.id, Some(agent), Some(&m)).unwrap();
        assert_eq!((set.preferred_agent_id, set.preferred_model.as_ref()), (Some(agent), Some(&m)));
        assert_eq!(get(&st.data, p.id).unwrap(), set);
        assert!(set_preferred(&st, p.id, Some(999), None).is_err());
        assert!(set_preferred(&st, p.id, None, Some(&PreferredModel { provider_id: 999, model: "x".into() })).is_err());
        assert!(set_preferred(&st, p.id, None, Some(&PreferredModel { model: " ".into(), ..m.clone() })).is_err());
        assert_eq!(set_preferred(&st, 999, None, None).unwrap_err().code(), "not_found");
        assert_eq!(get(&st.data, p.id).unwrap(), set);

        // Deleted elsewhere: only what used it is cleared.
        forget_agent(&st.data, agent + 1).unwrap();
        forget_provider(&st.data, m.provider_id + 1).unwrap();
        assert_eq!(get(&st.data, p.id).unwrap(), set);
        forget_agent(&st.data, agent).unwrap();
        let left = get(&st.data, p.id).unwrap();
        assert_eq!((left.preferred_agent_id, left.preferred_model.as_ref()), (None, Some(&m)));
        forget_provider(&st.data, m.provider_id).unwrap();
        assert_eq!(get(&st.data, p.id).unwrap().preferred_model, None);
    }

    #[tokio::test]
    async fn local_models_only() {
        let (_t, st, proj) = setup();
        let p = add(&st.data, &proj).unwrap();
        assert!(!p.local_only);
        let provider = |kind: &str, url: &str| {
            let input = serde_json::from_value(json!({ "kind": kind, "name": url, "baseUrl": url, "enabled": true })).unwrap();
            providers::upsert(&st.config, &input).unwrap()
        };
        let here = provider("ollama", "http://127.0.0.1:1");
        let far = provider("openai", "https://models.example.com/v1");
        assert_eq!((here.local, far.local), (true, false));
        let ep = |kind, url: &str| Endpoint { kind, base_url: url.into(), api_key: None };
        let client = llm::http_client();
        let remote = ep(providers::ProviderKind::Openai, "https://models.example.com/v1");
        // Its address has no dot.
        let agy = ep(providers::ProviderKind::Antigravity, crate::antigravity::ADDRESS);

        for e in [&remote, &agy] {
            check_model(&st.data, &client, Some(p.id), e, "m").await.unwrap();
        }
        check_provider(&st.data, p.id, &far).unwrap();
        assert!(set_local_only(&st.data, p.id, true).unwrap().local_only);
        for (e, why) in [(&remote, "“My Project” only uses local models: “m”"), (&agy, "Create a new session with a local model")] {
            let error = check_model(&st.data, &client, Some(p.id), e, "m").await.unwrap_err().to_string();
            assert!(error.contains(why), "{error}");
            check_model(&st.data, &client, None, e, "m").await.unwrap();
        }
        assert!(check_provider(&st.data, p.id, &far).is_err());
        check_provider(&st.data, None, &far).unwrap();
        check_provider(&st.data, p.id, &here).unwrap();
        assert!(set_preferred(&st, p.id, None, Some(&PreferredModel { provider_id: far.id, model: "m".into() })).is_err());
        set_preferred(&st, p.id, None, Some(&PreferredModel { provider_id: here.id, model: "m".into() })).unwrap();
        // Without an answer of Ollama, nothing says where the model runs.
        assert!(check_model(&st.data, &client, Some(p.id), &ep(here.kind, &here.base_url), "m").await.is_err());
        assert!(!set_local_only(&st.data, p.id, false).unwrap().local_only);
        assert_eq!(set_local_only(&st.data, 999, true).unwrap_err().code(), "not_found");
    }

    #[test]
    fn add_normalizes_path_and_uses_folder_name() {
        let (_t, st, proj) = setup();
        // Non-canonical input: trailing component and "..".
        let messy = proj.join("sub").join("..");
        std::fs::create_dir(proj.join("sub")).unwrap();
        let p = add(&st.data, &messy).unwrap();
        assert_eq!(p.name, "My Project");
        assert!(!p.path.starts_with(r"\\?\"), "verbatim prefix must be stripped: {}", p.path);
        assert!(!p.path.contains(".."));
        assert!(Path::new(&p.path).is_dir());
        assert!(p.last_opened_at.is_none());
    }

    #[test]
    fn rejects_missing_path_file_and_empty() {
        let (_t, st, proj) = setup();
        let file = proj.join("a.txt");
        std::fs::write(&file, "x").unwrap();
        for bad in [proj.join("nope"), file, PathBuf::new()] {
            let err = add(&st.data, &bad).unwrap_err();
            assert_eq!(err.code(), "invalid_input", "{bad:?}: {err}");
        }
        assert!(list(&st.data).unwrap().is_empty());
    }

    #[test]
    fn rejects_duplicates_even_with_different_case() {
        let (_t, st, proj) = setup();
        add(&st.data, &proj).unwrap();
        let upper = PathBuf::from(proj.to_string_lossy().to_uppercase());
        // On Windows the upper-case path resolves to the same folder.
        if upper.is_dir() {
            assert_eq!(add(&st.data, &upper).unwrap_err().code(), "already_exists");
        }
        assert_eq!(add(&st.data, &proj).unwrap_err().code(), "already_exists");
        assert_eq!(list(&st.data).unwrap().len(), 1);
    }

    #[test]
    fn remove_keeps_files_on_disk() {
        let (_t, st, proj) = setup();
        std::fs::write(proj.join("keep.txt"), "important").unwrap();
        let p = add(&st.data, &proj).unwrap();
        remove(&st.data, p.id).unwrap();
        assert!(list(&st.data).unwrap().is_empty());
        assert_eq!(std::fs::read_to_string(proj.join("keep.txt")).unwrap(), "important");
        assert_eq!(remove(&st.data, p.id).unwrap_err().code(), "not_found");
    }

    #[test]
    fn list_orders_by_last_opened_then_newest() {
        let (t, st, a) = setup();
        let b = t.path().join("B");
        let c = t.path().join("C");
        std::fs::create_dir(&b).unwrap();
        std::fs::create_dir(&c).unwrap();
        let pa = add(&st.data, &a).unwrap();
        let pb = add(&st.data, &b).unwrap();
        let pc = add(&st.data, &c).unwrap();
        mark_opened(&st.data, pa.id).unwrap();
        let names: Vec<_> = list(&st.data).unwrap().into_iter().map(|p| p.id).collect();
        // Opened first, then never-opened by newest id.
        assert_eq!(names, [pa.id, pc.id, pb.id]);
        assert!(get(&st.data, pa.id).unwrap().last_opened_at.is_some());
        assert_eq!(mark_opened(&st.data, 999).unwrap_err().code(), "not_found");
    }

    #[test]
    fn actions_are_journaled() {
        let (_t, st, proj) = setup();
        let p = add(&st.data, &proj).unwrap();
        mark_opened(&st.data, p.id).unwrap();
        remove(&st.data, p.id).unwrap();
        let kinds: Vec<_> = events::recent(&st.data, 10).unwrap().into_iter().map(|e| e.kind).collect();
        assert_eq!(kinds, ["project.removed", "project.opened", "project.added"]);
    }

    #[test]
    fn strip_verbatim_handles_disk_and_unc() {
        assert_eq!(strip_verbatim(PathBuf::from(r"\\?\C:\a\b")), PathBuf::from(r"C:\a\b"));
        assert_eq!(
            strip_verbatim(PathBuf::from(r"\\?\UNC\srv\share\x")),
            PathBuf::from(r"\\srv\share\x")
        );
        assert_eq!(strip_verbatim(PathBuf::from(r"D:\x")), PathBuf::from(r"D:\x"));
    }
}
