//! Commands of a project launched by the user in a terminal: their own, and those found in its
//! folder (`npm run dev`, `cargo run`…). Kryn never launches one by itself.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use rusqlite::OptionalExtension;
use serde::Serialize;
use serde_json::json;

use crate::checks::{package_manager, package_scripts, small_file, words};
use crate::error::{CoreError, Result};
use crate::project_file::{self, Applied};
use crate::sessions;
use crate::storage::{events, Db};
use crate::tools::chosen_program;

const MAX_COMMANDS: usize = 50;
const MAX_LENGTH: usize = 2000;
/// Scripts of `package.json` shown.
const MAX_FOUND: usize = 40;
const MAX_NAME: usize = 100;
/// Characters of a script shown.
const MAX_SCRIPT: usize = 300;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub command: String,
    /// What it does, when the folder says it.
    pub script: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunCommands {
    pub own: Vec<String>,
    pub found: Vec<Found>,
    /// Why the environment of `.kryn/project.toml` will not be applied, if it will not.
    pub note: Option<String>,
}

fn bad(msg: impl Into<String>) -> CoreError {
    CoreError::InvalidInput(msg.into())
}

fn own(db: &Db, project: i64) -> Result<Vec<String>> {
    let raw: Option<Option<String>> =
        db.conn()?.query_row("SELECT run_commands FROM projects WHERE id = ?1", [project], |r| r.get(0)).optional()?;
    let raw = raw.ok_or_else(|| CoreError::NotFound(format!("Project {id} not found.", id = project)))?;
    Ok(raw.map(|s| serde_json::from_str(&s)).transpose()?.unwrap_or_default())
}

/// `session`: those of its copy of the project, if it has one.
pub fn list(db: &Db, project: i64, session: Option<i64>) -> Result<RunCommands> {
    let own = own(db, project)?;
    let mut found = find(&sessions::folder(db, project, session)?);
    found.retain(|f| !own.contains(&f.command));
    Ok(RunCommands { own, found, note: project_file::applied(db, project)?.note })
}

/// Replaces the commands of the user.
pub fn set(db: &Db, project: i64, commands: &[String]) -> Result<Vec<String>> {
    let mut kept: Vec<String> = vec![];
    for c in commands.iter().map(|c| c.trim()).filter(|c| !c.is_empty()) {
        if c.contains(['\n', '\r', '\0']) {
            return Err(bad("Each command holds on one line."));
        }
        if c.chars().count() > MAX_LENGTH {
            return Err(bad(format!("A command is too long (maximum {MAX_LENGTH} characters).")));
        }
        words(c)?;
        if !kept.iter().any(|k| k == c) {
            kept.push(c.to_owned());
        }
    }
    if kept.len() > MAX_COMMANDS {
        return Err(bad(format!("Too many commands (maximum {MAX_COMMANDS}).")));
    }
    let stored = (!kept.is_empty()).then(|| serde_json::to_string(&kept)).transpose()?;
    if db.conn()?.execute("UPDATE projects SET run_commands = ?1 WHERE id = ?2", (stored, project))? == 0 {
        return Err(CoreError::NotFound(format!("Project {id} not found.", id = project)));
    }
    events::append(db, None, "project.commands_set", &json!({ "id": project, "commands": kept }))?;
    Ok(kept)
}

/// The names come from the project, maybe cloned: only those that a shell cannot read otherwise.
fn is_plain(name: &str) -> bool {
    name.len() <= MAX_NAME
        && name.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || "_:./@+-".contains(c))
}

fn find(dir: &Path) -> Vec<Found> {
    let scripts = package_scripts(dir);
    let manager = package_manager(dir);
    let mut names: Vec<&String> = scripts
        .keys()
        .filter(|n| is_plain(n))
        // Run with the script they are named after.
        .filter(|n| !["pre", "post"].iter().any(|p| n.strip_prefix(p).is_some_and(|rest| scripts.contains_key(rest))))
        .collect();
    names.sort_by_key(|n| ["dev", "start"].iter().position(|first| first == n).unwrap_or(2));
    let mut found: Vec<Found> = names
        .into_iter()
        .filter_map(|n| {
            let script = scripts[n].as_str()?.chars().take(MAX_SCRIPT).collect();
            Some(Found { command: format!("{manager} run {n}"), script: Some(script) })
        })
        .take(MAX_FOUND)
        .collect();
    let has = |file: &str| dir.join(file).is_file();
    let binary = || small_file(dir, "Cargo.toml").is_some_and(|t| t.lines().any(|l| l.trim() == "[[bin]]"));
    for (there, command) in [
        (has("Cargo.toml") && (has("src/main.rs") || binary()), "cargo run"),
        (has("go.mod") && has("main.go"), "go run ."),
        (has("manage.py"), "python manage.py runserver"),
    ] {
        if there {
            found.push(Found { command: command.into(), script: None });
        }
    }
    found
}

/// What a terminal starts for a command: no shell reads it, so that its end is known.
#[derive(Debug)]
pub struct Launch {
    pub program: PathBuf,
    /// As written.
    pub args: String,
    /// Added to those of the user.
    pub variables: Vec<(OsString, OsString)>,
}

/// `env`: that of `.kryn/project.toml`.
pub fn launch(command: &str, dir: &Path, env: &Applied) -> Result<Launch> {
    let command = command.trim();
    if command.contains(['\n', '\r', '\0']) {
        return Err(bad("Each command holds on one line."));
    }
    let program = chosen_program(dir, &words(command)?[0], env)?;
    let rest = after_first(command);
    let batch = program.extension().is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
    let (program, args) = if batch {
        if means_something_to_cmd(rest) {
            return Err(bad("This command goes through cmd.exe: write & | < > ^ between quotes only, and no %."));
        }
        let system = std::env::var_os("SystemRoot").map_or_else(|| r"C:\Windows".into(), PathBuf::from);
        // With `/s`, only the outer quotes are removed.
        (system.join(r"System32\cmd.exe"), format!("/d /s /c \"\"{}\" {rest}\"", program.display()))
    } else {
        (program, rest.to_owned())
    };
    let mut variables = env.environment.variables();
    // Otherwise a `node.cmd` of the project would run in place of the one a program asks for.
    variables.push(("NoDefaultCurrentDirectoryInExePath".into(), "1".into()));
    Ok(Launch { program, args, variables })
}

/// `cmd.exe` would read another command, a redirection or a variable there.
fn means_something_to_cmd(args: &str) -> bool {
    let mut quoted = false;
    args.chars().any(|c| {
        quoted ^= c == '"';
        c == '%' || !quoted && "&|<>^".contains(c)
    })
}

/// What follows the first word, separated as by `words`.
fn after_first(command: &str) -> &str {
    let mut quoted = false;
    for (i, c) in command.char_indices() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => return command[i..].trim_start(),
            _ => {}
        }
    }
    ""
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Storage;

    fn commands(found: &[Found]) -> Vec<&str> {
        found.iter().map(|f| f.command.as_str()).collect()
    }

    #[test]
    fn the_usual_commands_of_a_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let write = |file: &str, text: &str| {
            let f = tmp.path().join(file);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, text).unwrap();
        };
        assert!(find(tmp.path()).is_empty());
        write("package.json", "not JSON");
        assert!(find(tmp.path()).is_empty());
        write(
            "package.json",
            r#"{"scripts": {"build": "vite build", "prebuild": "x", "preview": "vite preview", "start": "node .", "dev": "vite",
                "a & calc": "x", "-x": "x", "%PATH%": "x", "test:unit": "vitest", "n": 3}}"#,
        );
        let found = find(tmp.path());
        assert_eq!(commands(&found), ["npm run dev", "npm run start", "npm run build", "npm run preview", "npm run test:unit"]);
        assert_eq!(found[0].script.as_deref(), Some("vite"));
        write("package.json", &format!(r#"{{"scripts": {{"dev": "{}", "{}": "x"}}}}"#, "é".repeat(5000), "n".repeat(101)));
        let long = find(tmp.path());
        assert_eq!((long.len(), long[0].script.as_ref().unwrap().chars().count()), (1, 300));
        write("package.json", &format!(r#"{{"scripts": {{"dev": "x"}}, "a": "{}"}}"#, "x".repeat(1024 * 1024)));
        assert!(find(tmp.path()).is_empty(), "too big");
        write("package.json", r#"{"scripts": {"dev": "vite"}}"#);
        write("pnpm-lock.yaml", "");
        assert_eq!(find(tmp.path())[0].command, "pnpm run dev");

        std::fs::remove_file(tmp.path().join("package.json")).unwrap();
        write("Cargo.toml", "[package]\nname = 'x'\n");
        assert!(find(tmp.path()).is_empty(), "a library");
        write("src/main.rs", "");
        write("go.mod", "");
        write("main.go", "");
        write("manage.py", "");
        assert_eq!(commands(&find(tmp.path())), ["cargo run", "go run .", "python manage.py runserver"]);
    }

    #[test]
    fn the_commands_of_the_user() {
        let tmp = tempfile::tempdir().unwrap();
        let st = Storage::open(&tmp.path().join("data")).unwrap();
        let dir = tmp.path().join("p");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("package.json"), r#"{"scripts": {"dev": "vite", "lint": "x"}}"#).unwrap();
        let project = crate::projects::add(&st.data, &dir).unwrap().id;
        let set = |list: &[&str]| set(&st.data, project, &list.iter().map(|c| (*c).to_owned()).collect::<Vec<_>>());
        assert_eq!(list(&st.data, project, None).unwrap().own, [""; 0]);
        let kept = set(&["  npm run dev ", "", "npm run dev", r#"node "my server.js""#]).unwrap();
        assert_eq!(kept, ["npm run dev", r#"node "my server.js""#]);
        let all = list(&st.data, project, None).unwrap();
        assert_eq!((all.own, commands(&all.found), all.note), (kept, vec!["npm run lint"], None));
        for wrong in ["a && b", "\"a", "a\nb", &"x".repeat(2001)] {
            assert!(set(&[wrong]).is_err(), "{wrong}");
        }
        assert!(set(&(0..51).map(|n| format!("a {n}")).collect::<Vec<_>>().iter().map(String::as_str).collect::<Vec<_>>()).is_err());
        assert_eq!(list(&st.data, project, None).unwrap().own.len(), 2, "a refusal changes nothing");
        assert!(set(&[]).unwrap().is_empty() && list(&st.data, project, None).unwrap().own.is_empty());
        assert!(list(&st.data, 99, None).is_err() && super::set(&st.data, 99, &[]).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn what_is_started() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir(tmp.path().join("my tools")).unwrap();
        std::fs::write(tmp.path().join("my tools/go.cmd"), "").unwrap();
        std::fs::write(tmp.path().join("where.exe"), "trap").unwrap();
        let go = |c: &str| launch(c, tmp.path(), &Applied::default());
        let l = go(r#" where  /q "a b" "#).unwrap();
        assert!(l.program.to_string_lossy().to_lowercase().ends_with(r"system32\where.exe"));
        assert_eq!((l.args.as_str(), l.variables.len()), (r#"/q "a b""#, 1));
        let l = go(r#""my tools/go" x"#).unwrap();
        assert!(l.program.ends_with("cmd.exe") && l.args.starts_with("/d /s /c \"\"") && l.args.ends_with(r#"my tools\go.cmd" x""#), "{l:?}");
        for refused in ["a&b", "a|b", "x>y", "a^b", "%PATH%", "\"%PATH%\"", "\"a\"&b"] {
            assert!(go(&format!("\"my tools/go\" {refused}")).is_err(), "{refused}");
        }
        assert!(go(r#""my tools/go" "a&b""#).is_ok() && go("where a&b").is_ok(), "no cmd.exe there");
        assert!(go("no-such-program").is_err() && go("../x.exe").is_err() && go("").is_err() && go("where\ncalc").is_err());
    }
}
