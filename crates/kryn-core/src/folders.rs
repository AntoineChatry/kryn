//! Folders outside a project that the user lets its agents reach, by their whole path.
//! How a path is checked: `paths::Reach`.

use std::path::{Component, Path, PathBuf, Prefix};

use rusqlite::{OptionalExtension, Row};
use serde::Serialize;

use crate::error::{CoreError, Result};
use crate::paths::{starts_with_ignore_case, OutsideFolder, Reach};
use crate::projects::{self, normalize_dir};
use crate::storage::Db;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectFolder {
    pub id: i64,
    pub path: String,
    /// Otherwise the agents only read it.
    pub can_write: bool,
}

fn from_row(r: &Row<'_>) -> rusqlite::Result<ProjectFolder> {
    Ok(ProjectFolder { id: r.get(0)?, path: r.get(1)?, can_write: r.get(2)? })
}

pub fn list(db: &Db, project: i64) -> Result<Vec<ProjectFolder>> {
    let conn = db.conn()?;
    let mut st = conn.prepare("SELECT id, path, can_write FROM project_folders WHERE project_id = ?1 ORDER BY path")?;
    let rows = st.query_map([project], from_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Read only at first.
pub fn add(db: &Db, project: i64, path: &Path) -> Result<ProjectFolder> {
    let folder = normalize_dir(path)?;
    let shown = folder.display().to_string();
    let root = projects::get(db, project)?.path;
    if starts_with_ignore_case(&folder, Path::new(&root)) {
        return Err(CoreError::InvalidInput(format!("“{shown}” is already in the project.")));
    }
    if is_system(&folder, |name| std::env::var_os(name).map(PathBuf::from)) {
        return Err(CoreError::InvalidInput(format!(
            "“{shown}” is a folder of Windows or of the programs, or holds one: choose a more precise folder."
        )));
    }
    db.conn()?
        .query_row(
            "INSERT INTO project_folders (project_id, path) VALUES (?1, ?2) ON CONFLICT DO NOTHING RETURNING id, path, can_write",
            (project, &shown),
            from_row,
        )
        .optional()?
        .ok_or_else(|| CoreError::AlreadyExists(format!("“{shown}” is already in the list.")))
}

pub fn set_write(db: &Db, id: i64, on: bool) -> Result<()> {
    db.conn()?.execute("UPDATE project_folders SET can_write = ?1 WHERE id = ?2", (on, id))?;
    Ok(())
}

/// Takes it off the list. The folder and its files are left untouched.
pub fn remove(db: &Db, id: i64) -> Result<()> {
    db.conn()?.execute("DELETE FROM project_folders WHERE id = ?1", [id])?;
    Ok(())
}

/// Windows, the programs and their data, whole or with what is around them.
fn is_system(folder: &Path, var: impl Fn(&str) -> Option<PathBuf>) -> bool {
    if let Some(Component::Prefix(p)) = folder.components().next()
        && let Prefix::UNC(_, share) = p.kind()
    {
        // `C$`, `ADMIN$`: the disks of a computer, given to its administrators.
        return share.to_string_lossy().ends_with('$');
    }
    const INSIDE: &[&str] = &["SystemRoot", "ProgramFiles", "ProgramFiles(x86)", "ProgramW6432", "ProgramData", "APPDATA", "LOCALAPPDATA"];
    let known = |name: &&str| var(name).filter(|p| p.is_absolute());
    INSIDE.iter().filter_map(known).any(|s| starts_with_ignore_case(folder, &s) || starts_with_ignore_case(&s, folder))
        || known(&"USERPROFILE").is_some_and(|home| starts_with_ignore_case(&home, folder))
}

/// The tools that can go there.
pub(crate) const USED_BY: &[&str] = &["list_dir", "read_file", "search_code", "edit_file", "write_file", "move_file", "delete_file"];

/// Where the tools of a session of this project can go. `root`: folder the session works in.
pub(crate) fn reach(db: &Db, project: i64, root: &Path) -> Result<Reach> {
    let folders = list(db, project)?.into_iter().map(|f| OutsideFolder { path: f.path.into(), can_write: f.can_write }).collect();
    Ok(Reach { root: root.to_owned(), folders })
}

/// What the model is told of them, after the system prompt. Empty if there is none.
pub(crate) fn note(db: &Db, project: Option<i64>) -> Result<String> {
    let Some(project) = project else { return Ok(String::new()) };
    let folders = list(db, project)?;
    if folders.is_empty() {
        return Ok(String::new());
    }
    let lines: Vec<String> =
        folders.iter().map(|f| format!("- {}{}", f.path, if f.can_write { "" } else { " (read only)" })).collect();
    Ok(format!(
        "\n\nThe user also lets the tools for files reach these folders outside the project. Give whole paths for them:\n{}",
        lines.join("\n")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Storage;

    #[test]
    fn the_list_of_a_project() {
        let tmp = tempfile::tempdir().unwrap();
        for d in ["p/in", "docs", "data"] {
            std::fs::create_dir_all(tmp.path().join(d)).unwrap();
        }
        let st = Storage::open(&tmp.path().join("data")).unwrap();
        let db = &st.data;
        let project = projects::add(db, &tmp.path().join("p")).unwrap().id;
        assert_eq!(note(db, Some(project)).unwrap(), "");

        let docs = add(db, project, &tmp.path().join("docs")).unwrap();
        assert!(!docs.can_write);
        assert!(note(db, Some(project)).unwrap().ends_with(&format!("- {} (read only)", docs.path)));
        assert_eq!(add(db, project, &tmp.path().join("DOCS")).unwrap_err().code(), "already_exists");
        for wrong in ["p", "p/in", "missing"] {
            assert!(add(db, project, &tmp.path().join(wrong)).is_err(), "{wrong}");
        }

        set_write(db, docs.id, true).unwrap();
        assert!(list(db, project).unwrap()[0].can_write);
        assert!(!note(db, Some(project)).unwrap().contains("read only"));
        remove(db, docs.id).unwrap();
        assert!(list(db, project).unwrap().is_empty());

        add(db, project, &tmp.path().join("docs")).unwrap();
        projects::remove(db, project).unwrap();
        assert!(list(db, project).unwrap().is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn what_the_tools_do_there() {
        use crate::permissions::Risk;
        use crate::tools::{prepare, Action};
        use serde_json::{json, Value};

        let tmp = tempfile::tempdir().unwrap();
        let base = normalize_dir(tmp.path()).unwrap();
        for d in ["all/p/src", "all/docs/open", "all/docs/.ssh", "all/other", "docs2"] {
            std::fs::create_dir_all(base.join(d)).unwrap();
        }
        for (f, text) in [("all/p/src/a.txt", "needle"), ("all/docs/read.txt", "needle"), ("all/docs/open/w.txt", "needle"), ("all/docs/.env", "K=needle"), ("docs2/x.txt", "x")] {
            std::fs::write(base.join(f), text).unwrap();
        }
        let whole = |p: &str| base.join(p.replace('/', "\\")).display().to_string();
        let reach = Reach {
            root: base.join("all/p"),
            folders: vec![
                OutsideFolder { path: whole("all/docs").into(), can_write: false },
                OutsideFolder { path: whole("all/docs/open").into(), can_write: true },
            ],
        };
        let get = |tool: &str, args: Value| prepare(tool, &args, reach.clone(), &Default::default());
        let run = |tool: &str, args: Value| get(tool, args).and_then(|p| p.action.execute(false, &Default::default(), &|_| {}));
        let err = |tool: &str, args: Value| run(tool, args.clone()).expect_err(&args.to_string()).to_string();

        // Read, listed and searched by their whole path, which the results give.
        let read = whole("all/docs/read.txt");
        assert_eq!(run("read_file", json!({ "path": read.to_uppercase() })).unwrap(), format!("{read}, lines 1-1 of 1\nneedle"));
        assert!(run("list_dir", json!({ "path": whole("all/docs") })).unwrap().contains("open/"));
        let found = run("search_code", json!({ "pattern": "needle", "path": whole("all/docs") })).unwrap();
        assert!(found.contains(&format!("{read}:1: needle")) && found.contains("1 file(s) that may hold secrets"), "{found}");
        assert!(!found.contains("K="));
        assert_eq!(run("search_code", json!({ "pattern": "needle", "path": read })).unwrap(), format!("{read}:1: needle"));
        // The project is as before.
        assert_eq!(run("search_code", json!({ "pattern": "needle" })).unwrap(), "src/a.txt:1: needle");
        assert!(run("read_file", json!({ "path": whole("all/p/src/a.txt") })).unwrap().starts_with("src/a.txt,"));

        // Nowhere else, even with `..` or a link.
        let link = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(base.join("all\\docs\\open\\link")).arg(base.join("docs2")).output().unwrap();
        assert!(link.status.success());
        for p in [whole("docs2/x.txt"), format!("{}\\..\\..\\docs2\\x.txt", whole("all/docs")), whole("all/docs/open/link/x.txt"), "../docs/read.txt".into()] {
            assert!(err("read_file", json!({ "path": p })).contains("outside"), "{p}");
        }
        assert!(err("run_command", json!({ "program": "where", "cwd": whole("all/docs/open") })).contains("outside"));

        // Only changed where the user allows it, the closest folder decides.
        for (tool, args) in [
            ("write_file", json!({ "path": whole("all/docs/new.txt"), "content": "x" })),
            ("edit_file", json!({ "path": read, "old_text": "needle", "new_text": "x" })),
            ("delete_file", json!({ "path": read })),
            ("move_file", json!({ "from": read, "to": "stolen.txt" })),
            ("move_file", json!({ "from": "src/a.txt", "to": whole("all/docs/a.txt") })),
        ] {
            assert!(err(tool, args).contains("only allows reading"), "{tool}");
        }
        let w = whole("all/docs/open/w.txt");
        run("edit_file", json!({ "path": w, "old_text": "needle", "new_text": "thread" })).unwrap();
        assert_eq!(std::fs::read_to_string(&w).unwrap(), "thread");
        run("move_file", json!({ "from": w, "to": "src/w.txt" })).unwrap();
        run("move_file", json!({ "from": "src/w.txt", "to": whole("all/docs/open/new/w.txt") })).unwrap();
        assert_eq!(std::fs::read_to_string(whole("all/docs/open/new/w.txt")).unwrap(), "thread");

        // A folder that holds the project does not change the rules of the project.
        let around = Reach { root: reach.root.clone(), folders: vec![OutsideFolder { path: whole("all").into(), can_write: true }] };
        let file = around.resolve_existing(&whole("all/p/src/a.txt")).unwrap();
        assert_eq!(file.display(), "src/a.txt");
        // Protected and secret files stay so.
        let write = |p: String| {
            let p = prepare("write_file", &json!({ "path": p, "content": "x" }), around.clone(), &Default::default()).unwrap();
            let Action::Change(c) = &p.action else { panic!() };
            assert!(c.file.rel.is_absolute());
            crate::permissions::effective_risk(&Default::default(), p.risk, p.action.target())
        };
        assert_eq!(write(whole("all/other/.git/hooks/pre-commit")), Risk::Critical);
        assert_eq!(write(whole("all/other/new.txt")), Risk::Write);
        let key = get("read_file", json!({ "path": whole("all/docs/.env") })).unwrap();
        assert!(matches!(key.action.target(), crate::permissions::Target::Secret(_)));
    }

    #[cfg(windows)]
    #[test]
    fn a_folder_on_a_share() {
        let tmp = tempfile::tempdir().unwrap();
        let base = normalize_dir(tmp.path()).unwrap().display().to_string();
        std::fs::create_dir_all(tmp.path().join("p")).unwrap();
        std::fs::create_dir_all(tmp.path().join("docs/ro")).unwrap();
        std::fs::write(tmp.path().join("docs/a.txt"), "a").unwrap();
        let on = |server: &str| format!(r"\\{server}\{}$\{}", &base[..1], &base[3..]);
        let Ok(docs) = normalize_dir(Path::new(&format!(r"{}\docs", on("localhost")))) else { return eprintln!("no access to the share: not tried") };
        let folder = |path: PathBuf, can_write| OutsideFolder { path, can_write };
        let ro = PathBuf::from(format!(r"{}\docs\ro", on("LOCALHOST")));
        // One that does not answer does not count.
        let reach = Reach { root: tmp.path().join("p"), folders: vec![folder(docs.clone(), true), folder(ro, false), folder(r"\\nothing.invalid\x".into(), true)] };
        for given in [format!(r"{}\docs\a.txt", on("localhost")), format!(r"{}\DOCS\a.txt", on("LocalHost")), format!("{}/docs/ro/../a.txt", on("LOCALHOST").replace('\\', "/"))] {
            assert_eq!(reach.resolve_existing(&given).unwrap().rel, docs.join("a.txt"), "{given}");
            assert_eq!(reach.resolve_for_write(&given).unwrap().rel, docs.join("a.txt"), "{given}");
        }
        assert!(reach.resolve_for_write(&format!(r"{}\docs\ro\new.txt", on("localhost"))).unwrap_err().to_string().contains("only allows reading"));
        assert!(reach.resolve_existing(&format!(r"{}\docs\..\p", on("localhost"))).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn folders_of_the_system() {
        let var = |name: &str| {
            Some(PathBuf::from(match name {
                "SystemRoot" => r"C:\Windows",
                "ProgramFiles" => r"C:\Program Files",
                "APPDATA" => r"C:\Users\me\AppData\Roaming",
                "USERPROFILE" => r"C:\Users\me",
                _ => return None,
            }))
        };
        for refused in [
            r"C:\", r"c:\windows", r"C:\Windows\System32", r"C:\Program Files\App", r"C:\Users", r"C:\Users\me", r"C:\Users\me\AppData",
            r"C:\Users\me\AppData\Roaming\dev.kryn.app", r"\\pc\C$\Windows", r"\\pc\admin$",
        ] {
            assert!(is_system(Path::new(refused), var), "{refused}");
        }
        for good in [r"D:\", r"C:\Windows2", r"C:\Users\me\Documents", r"C:\work", r"\\NAS\file"] {
            assert!(!is_system(Path::new(good), var), "{good}");
        }
    }
}
