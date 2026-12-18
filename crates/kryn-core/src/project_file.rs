//! `.kryn/project.toml`: environment of the commands of a project (docs/ARCHITECTURE.md).
//!
//! Kryn reads it and applies it itself, to `run_command` and to the check of the project:
//! nothing of it is sent to the models. A cloned repository may bring this file, and it
//! changes which programs run: it applies only once the user has approved its exact
//! content, kept in data.db. Any change to the file asks again.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};
use crate::projects;
use crate::storage::Db;

pub const FILE: &str = ".kryn/project.toml";
/// More than any environment needs.
const MAX_SIZE: u64 = 64 * 1024;
/// Variables the safety of the commands depends on (see `process::safe_environment`).
const RESERVED: &[&str] = &["NoDefaultCurrentDirectoryInExePath", "ComSpec", "PATHEXT", "SystemRoot", "windir"];

/// Folders conda places first in PATH when it activates an environment on Windows.
const CONDA_FOLDERS: &[&str] = &["", "Library/mingw-w64/bin", "Library/usr/bin", "Library/bin", "Scripts", "bin"];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    environment: Section,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Section {
    conda: Option<String>,
    #[serde(default)]
    path: Vec<String>,
    #[serde(default)]
    variables: BTreeMap<String, String>,
}

/// What the commands of the project get, in addition to the environment of Kryn.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Environment {
    /// Placed first in PATH, in this order.
    pub folders: Vec<PathBuf>,
    pub variables: Vec<(String, String)>,
}

impl Environment {
    /// PATH of the commands: the folders, then that of Kryn.
    pub fn search_path(&self) -> OsString {
        let current = std::env::var_os("PATH").unwrap_or_default();
        let all = self.folders.iter().cloned().chain(std::env::split_paths(&current));
        // The folders were checked by `parse`.
        std::env::join_paths(all).unwrap_or(current)
    }

    /// Variables to set for the commands, PATH included when it changes.
    pub fn variables(&self) -> Vec<(OsString, OsString)> {
        let mut all: Vec<(OsString, OsString)> = self.variables.iter().map(|(k, v)| (k.into(), v.into())).collect();
        if !self.folders.is_empty() {
            all.push(("PATH".into(), self.search_path()));
        }
        all
    }
}

/// The environment the commands get, and why the file was not applied, if it was not.
#[derive(Debug, Clone, Default)]
pub struct Applied {
    pub environment: Environment,
    pub note: Option<String>,
}

fn bad(msg: String) -> CoreError {
    CoreError::InvalidInput(msg)
}

/// Content of the file in the folder of the project, if there is one. Without the byte
/// order mark of some editors, and with `\n` line ends: Git may change them on checkout.
pub fn read(project: &Path) -> Result<Option<String>> {
    let path = project.join(FILE);
    let meta = match std::fs::metadata(&path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(bad(format!("{FILE} cannot be read: {e}."))),
    };
    if !meta.is_file() {
        return Err(bad(format!("{FILE} is not a file.")));
    }
    if meta.len() > MAX_SIZE {
        return Err(bad(format!("{FILE} is too large (maximum {} KB).", MAX_SIZE / 1024)));
    }
    let text = std::fs::read_to_string(&path).map_err(|e| bad(format!("{FILE} cannot be read: {e}.")))?;
    Ok(Some(text.strip_prefix('\u{feff}').unwrap_or(&text).replace("\r\n", "\n")))
}

/// A folder that exists and that PATH can hold.
fn folder(path: PathBuf, written: &str) -> Result<PathBuf> {
    if !path.is_dir() {
        return Err(bad(format!("{FILE}: the folder “{written}” does not exist.")));
    }
    if std::env::join_paths([&path]).is_err() {
        return Err(bad(format!("{FILE}: the folder “{written}” cannot be placed in PATH.")));
    }
    Ok(path)
}

/// With the separator of Windows: `F:/envs/demo` would be shown as `F:/envs/demo\python.exe`.
fn native(written: &str) -> PathBuf {
    PathBuf::from(if cfg!(windows) { written.replace('/', "\\") } else { written.to_owned() })
}

/// `project`: folder of the project, against which relative folders are read.
pub fn parse(text: &str, project: &Path) -> Result<Environment> {
    let file: File = toml::from_str(text).map_err(|e| bad(format!("{FILE} is not valid: {}", e.message())))?;
    let section = file.environment;
    let mut env = Environment::default();
    if let Some(conda) = section.conda {
        let prefix = native(&conda);
        if !prefix.is_absolute() {
            return Err(bad(format!("{FILE}: “conda” must be the full path of the environment.")));
        }
        if !prefix.join("conda-meta").is_dir() {
            return Err(bad(format!("{FILE}: “{conda}” is not a conda environment (it has no conda-meta folder).")));
        }
        let prefix = folder(prefix, &conda)?;
        env.folders.extend(CONDA_FOLDERS.iter().map(|f| prefix.join(native(f))).filter(|p| p.is_dir()));
        env.variables.push(("CONDA_PREFIX".into(), prefix.to_string_lossy().into_owned()));
    }
    for written in &section.path {
        env.folders.push(folder(project.join(native(written)), written)?);
    }
    for (name, value) in section.variables {
        if name.is_empty() || name.contains(['=', '\0']) || value.contains('\0') {
            return Err(bad(format!("{FILE}: invalid variable “{name}”.")));
        }
        if name.eq_ignore_ascii_case("PATH") {
            return Err(bad(format!("{FILE}: put the folders of PATH in “path”, not in the variables.")));
        }
        if RESERVED.iter().any(|r| name.eq_ignore_ascii_case(r)) {
            return Err(bad(format!("{FILE}: the variable “{name}” is set by Kryn or Windows and cannot be changed here.")));
        }
        // The file is versioned, and the agents can read it.
        if crate::process::is_secret_variable(&name, &value) {
            return Err(bad(format!("{FILE}: “{name}” looks like a secret: keep secrets out of this file.")));
        }
        env.variables.push((name, value));
    }
    Ok(env)
}

/// Folders of `env` inside `project`, relative to it. A program placed there would run in
/// place of an installed one: the agents cannot write there without asking.
pub fn inside(env: &Environment, project: &Path) -> Vec<PathBuf> {
    let canonical = |p: &Path| std::fs::canonicalize(p).ok().map(|p| projects::strip_verbatim(p).to_string_lossy().into_owned());
    let Some(project) = canonical(project) else { return vec![] };
    env.folders
        .iter()
        .filter_map(|f| {
            let f = canonical(f)?;
            // ASCII only: the lengths stay the same.
            let rest = f.to_ascii_lowercase().strip_prefix(&project.to_ascii_lowercase())?.to_owned();
            (rest.is_empty() || rest.starts_with('\\')).then(|| PathBuf::from(f[project.len()..].trim_start_matches('\\')))
        })
        .collect()
}

/// `inside` for the environment applied now.
pub fn protected_folders(db: &Db, project: i64) -> Result<Vec<PathBuf>> {
    let dir = PathBuf::from(projects::get(db, project)?.path);
    Ok(inside(&applied(db, project)?.environment, &dir))
}

fn approved(db: &Db, id: i64) -> Result<Option<String>> {
    let conn = db.conn()?;
    let row = conn
        .query_row("SELECT approved_project_file FROM projects WHERE id = ?1", [id], |r| r.get::<_, Option<String>>(0))
        .optional()?;
    row.ok_or_else(|| CoreError::NotFound(format!("Project {id} not found.")))
}

/// What the screen of the project shows.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// Content of the file, if there is one.
    pub content: Option<String>,
    /// This exact content was approved by the user.
    pub approved: bool,
    /// Why the file cannot be applied, even approved.
    pub error: Option<String>,
    /// Folders of the environment inside the project: their programs come with it.
    pub inside: Vec<String>,
}

pub fn status(db: &Db, project: i64) -> Result<Status> {
    let dir = PathBuf::from(projects::get(db, project)?.path);
    let content = match read(&dir) {
        Ok(c) => c,
        Err(e) => return Ok(Status { content: None, approved: false, error: Some(e.to_string()), inside: vec![] }),
    };
    let Some(content) = content else {
        return Ok(Status { content: None, approved: false, error: None, inside: vec![] });
    };
    let approved = approved(db, project)?.as_deref() == Some(content.as_str());
    let (error, inside) = match parse(&content, &dir) {
        Ok(env) => (None, inside(&env, &dir).iter().map(|f| f.display().to_string()).collect()),
        Err(e) => (Some(e.to_string()), vec![]),
    };
    Ok(Status { content: Some(content), approved, error, inside })
}

/// `content`: the text the user was shown. Refused if the file has changed since.
pub fn approve(db: &Db, project: i64, content: &str) -> Result<()> {
    let dir = PathBuf::from(projects::get(db, project)?.path);
    let current = read(&dir)?.ok_or_else(|| bad(format!("The project no longer has a {FILE} file.")))?;
    if current != content {
        return Err(bad(format!("{FILE} has changed since it was shown: look at it again.")));
    }
    parse(&current, &dir)?;
    db.conn()?.execute("UPDATE projects SET approved_project_file = ?1 WHERE id = ?2", (current, project))?;
    Ok(())
}

/// The file no longer applies, until the user approves it again.
pub fn revoke(db: &Db, project: i64) -> Result<()> {
    approved(db, project)?;
    db.conn()?.execute("UPDATE projects SET approved_project_file = NULL WHERE id = ?1", [project])?;
    Ok(())
}

/// Read at each command: the file may have changed since the last one.
pub fn applied(db: &Db, project: i64) -> Result<Applied> {
    let dir = PathBuf::from(projects::get(db, project)?.path);
    let not_applied = |why: String| Applied {
        environment: Environment::default(),
        note: Some(format!("Note: the environment of {FILE} was not applied: {why}")),
    };
    let content = match read(&dir) {
        Ok(Some(c)) => c,
        Ok(None) => return Ok(Applied::default()),
        Err(e) => return Ok(not_applied(e.to_string())),
    };
    if approved(db, project)?.as_deref() != Some(content.as_str()) {
        return Ok(not_applied("the user has not approved this version of the file in Kryn.".into()));
    }
    Ok(match parse(&content, &dir) {
        Ok(environment) => Applied { environment, note: None },
        Err(e) => not_applied(e.to_string()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Storage;

    fn conda_env(root: &Path) -> PathBuf {
        let prefix = root.join("envs").join("demo");
        for f in ["conda-meta", "Scripts", "Library/bin"] {
            std::fs::create_dir_all(prefix.join(f)).unwrap();
        }
        prefix
    }

    #[test]
    fn the_file_gives_folders_and_variables() {
        let tmp = tempfile::tempdir().unwrap();
        let prefix = conda_env(tmp.path());
        std::fs::create_dir_all(tmp.path().join("tools/bin")).unwrap();
        let text = format!(
            "[environment]\nconda = '{}'\npath = ['tools/bin']\n[environment.variables]\nRUST_LOG = 'debug'\n",
            prefix.display()
        );
        let env = parse(&text, tmp.path()).unwrap();
        assert_eq!(env.folders, vec![prefix.join(""), prefix.join("Library/bin"), prefix.join("Scripts"), tmp.path().join("tools/bin")]);
        assert_eq!(
            env.variables,
            vec![("CONDA_PREFIX".into(), prefix.to_string_lossy().into_owned()), ("RUST_LOG".into(), "debug".into())]
        );
        let path = env.variables().into_iter().find(|(k, _)| k == "PATH").unwrap().1;
        assert_eq!(std::env::split_paths(&path).next(), Some(prefix.join("")));
        assert_eq!(parse("", tmp.path()).unwrap(), Environment::default());
        let slashes = parse(&text.replace('\\', "/"), tmp.path()).unwrap();
        assert!(slashes.folders.iter().all(|f| !f.to_string_lossy().contains('/')), "{:?}", slashes.folders);
    }

    #[test]
    fn mistakes_are_explained() {
        let tmp = tempfile::tempdir().unwrap();
        let refused = |text: &str, why: &str| {
            let e = parse(text, tmp.path()).unwrap_err().to_string();
            assert!(e.contains(why), "{text}: {e}");
        };
        refused("[environment]\nshell = 'x'", "not valid");
        refused("[environment]\nconda = 'envs/demo'", "full path");
        refused(&format!("[environment]\nconda = '{}'", tmp.path().display()), "conda-meta");
        refused("[environment]\npath = ['missing']", "does not exist");
        refused("[environment.variables]\nPath = 'x'", "in “path”");
        refused("[environment.variables]\n'A=B' = 'x'", "invalid variable");
        refused("[environment.variables]\nComSpec = 'x'", "set by Kryn or Windows");
        refused("[environment.variables]\nOPENAI_API_KEY = 'x'", "looks like a secret");
        refused("[environment.variables]\nDB = 'postgres://u:p@h/db'", "looks like a secret");
        // Written by the editors that add a byte order mark.
        let tmp2 = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(tmp2.path().join(".kryn")).unwrap();
        std::fs::write(tmp2.path().join(FILE), "\u{feff}[environment]\r\n").unwrap();
        assert_eq!(read(tmp2.path()).unwrap().as_deref(), Some("[environment]\n"));
    }

    #[test]
    fn only_the_approved_content_applies() {
        let tmp = tempfile::tempdir().unwrap();
        let storage = Storage::open(&tmp.path().join("app")).unwrap();
        let db = &storage.data;
        let dir = tmp.path().join("proj");
        std::fs::create_dir_all(dir.join("tools")).unwrap();
        let project = projects::add(db, &dir).unwrap().id;
        let write = |text: &str| {
            std::fs::create_dir_all(dir.join(".kryn")).unwrap();
            std::fs::write(dir.join(FILE), text).unwrap();
        };

        // No file: nothing to say.
        let a = applied(db, project).unwrap();
        assert_eq!((a.environment, a.note), (Environment::default(), None));
        assert_eq!(status(db, project).unwrap(), Status { content: None, approved: false, error: None, inside: vec![] });

        let first = "[environment]\npath = ['tools']\n";
        write(first);
        let a = applied(db, project).unwrap();
        assert!(a.environment.folders.is_empty());
        assert!(a.note.unwrap().contains("not approved"));
        assert!(!status(db, project).unwrap().approved);

        // What was shown must still be the file.
        assert!(approve(db, project, "[environment]\n").unwrap_err().to_string().contains("changed"));
        approve(db, project, first).unwrap();
        let s = status(db, project).unwrap();
        assert!(s.approved);
        assert_eq!(s.inside, vec!["tools".to_owned()]);
        assert_eq!(protected_folders(db, project).unwrap(), vec![PathBuf::from("tools")]);
        let a = applied(db, project).unwrap();
        assert_eq!((a.environment.folders, a.note), (vec![dir.join("tools")], None));

        // Line ends changed by Git: still the approved content.
        write(&first.replace('\n', "\r\n"));
        assert!(applied(db, project).unwrap().note.is_none());

        // Changed: asked again.
        let second = "[environment]\npath = ['tools', 'missing']\n";
        write(second);
        assert!(applied(db, project).unwrap().note.unwrap().contains("not approved"));
        let s = status(db, project).unwrap();
        assert!(!s.approved && s.error.unwrap().contains("does not exist"));
        assert!(approve(db, project, second).unwrap_err().to_string().contains("does not exist"));

        // Withdrawn.
        write(first);
        assert!(applied(db, project).unwrap().note.is_none());
        revoke(db, project).unwrap();
        assert!(!status(db, project).unwrap().approved);
        assert!(applied(db, project).unwrap().note.unwrap().contains("not approved"));
        approve(db, project, first).unwrap();

        // Approved, then no longer valid.
        std::fs::remove_dir(dir.join("tools")).unwrap();
        assert!(applied(db, project).unwrap().note.unwrap().contains("does not exist"));
    }
}
