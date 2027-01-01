//! Check of a project: one command chosen by the user (its tests, its build…), run only when
//! they click "Check", in the folder of the session. Kryn only runs one by itself where the user
//! agreed to it: in the copies of a duel (`duels`), and "until it passes" (`loops`).

use std::path::Path;

use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio_util::sync::CancellationToken;

use crate::error::{CoreError, Result};
use crate::process::End;
use crate::storage::{events, Db};
use crate::project_file::Applied;
use crate::tools::RunCommand;

pub const DEFAULT_TIMEOUT: u64 = 600;
/// Installing the dependencies of a project may be long.
const SETUP_TIMEOUT: u64 = 1800;
/// End of the output of a preparation that failed, kept in the error of its task.
const SETUP_TAIL: usize = 2000;
const MAX_TIMEOUT: u64 = 1800;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    /// A program and its arguments, as the user wrote them.
    pub command: String,
    pub timeout_s: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Ending {
    Exited,
    TimedOut,
    Stopped,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckRun {
    pub command: String,
    pub passed: bool,
    pub ending: Ending,
    pub exit_code: Option<i32>,
    pub duration_ms: u64,
    /// Beginning and end of the output, if it is long.
    pub output: String,
}

fn bad(msg: impl Into<String>) -> CoreError {
    CoreError::InvalidInput(msg.into())
}

/// Words of a command: separated by spaces, grouped by double quotes. There is no shell.
pub fn words(command: &str) -> Result<Vec<String>> {
    let mut words = Vec::new();
    let mut word = String::new();
    let (mut quoted, mut started) = (false, false);
    for c in command.chars() {
        match c {
            '"' => (quoted, started) = (!quoted, true),
            c if c.is_whitespace() && !quoted => {
                if started {
                    words.push(std::mem::take(&mut word));
                }
                started = false;
            }
            c => {
                word.push(c);
                started = true;
            }
        }
    }
    if quoted {
        return Err(bad("A quote is not closed."));
    }
    if started {
        words.push(word);
    }
    if words.is_empty() {
        return Err(bad("The command is empty."));
    }
    if words.iter().any(|w| ["&&", "||", "|", "&", ";", ">", ">>", "<", "2>", "2>&1"].contains(&w.as_str())) {
        return Err(bad("No shell here: one program and its arguments. To run several commands, write a script in the project."));
    }
    Ok(words)
}

pub(crate) fn validate(check: &Check) -> Result<()> {
    words(&check.command)?;
    if !(1..=MAX_TIMEOUT).contains(&check.timeout_s) {
        return Err(bad(format!("Time limit from 1 to {MAX_TIMEOUT} seconds.")));
    }
    Ok(())
}

pub fn get(db: &Db, project: i64) -> Result<Option<Check>> {
    let raw: Option<Option<String>> = db
        .conn()?
        .query_row("SELECT check_command FROM projects WHERE id = ?1", [project], |r| r.get(0))
        .optional()?;
    let raw = raw.ok_or_else(|| CoreError::NotFound(format!("Project {id} not found.", id = project)))?;
    Ok(raw.map(|s| serde_json::from_str(&s)).transpose()?)
}

/// `None` removes the check.
pub fn set(db: &Db, project: i64, check: Option<Check>) -> Result<Option<Check>> {
    let check = check.map(|c| Check { command: c.command.trim().to_owned(), ..c });
    if let Some(c) = &check {
        validate(c)?;
    }
    let stored = check.as_ref().map(serde_json::to_string).transpose()?;
    let changed = db.conn()?.execute("UPDATE projects SET check_command = ?1 WHERE id = ?2", (stored, project))?;
    if changed == 0 {
        return Err(CoreError::NotFound(format!("Project {id} not found.", id = project)));
    }
    events::append(db, None, "project.check_set", &json!({ "id": project, "check": check }))?;
    Ok(check)
}

/// Bytes read of a file that describes a project.
const MAX_FILE: u64 = 1024 * 1024;

/// Text of a file of `dir`, read each time a menu opens: a bigger one counts as missing.
pub(crate) fn small_file(dir: &Path, name: &str) -> Option<String> {
    let file = dir.join(name);
    std::fs::metadata(&file).is_ok_and(|m| m.is_file() && m.len() <= MAX_FILE).then(|| std::fs::read_to_string(file).ok())?
}

/// Scripts of the `package.json` of `dir`. An invalid file has none.
pub(crate) fn package_scripts(dir: &Path) -> serde_json::Map<String, serde_json::Value> {
    let text = small_file(dir, "package.json").unwrap_or_default();
    let file = serde_json::from_str::<serde_json::Value>(&text).unwrap_or_default();
    file.get("scripts").and_then(|s| s.as_object()).cloned().unwrap_or_default()
}

/// The program that runs them.
pub(crate) fn package_manager(dir: &Path) -> &'static str {
    [("pnpm-lock.yaml", "pnpm"), ("yarn.lock", "yarn"), ("bun.lock", "bun"), ("bun.lockb", "bun")]
        .iter()
        .find(|(lock, _)| dir.join(lock).is_file())
        .map_or("npm", |(_, m)| m)
}

/// A usual command for the kind of project in `dir`, to propose to the user.
pub fn suggest(dir: &Path) -> Option<String> {
    let scripts = package_scripts(dir);
    let script = ["check", "test"].into_iter().find(|name| {
        // What `npm init` writes when there are no tests.
        scripts.get(*name).and_then(|s| s.as_str()).is_some_and(|s| !s.contains("no test specified"))
    });
    if let Some(script) = script {
        return Some(format!("{} run {script}", package_manager(dir)));
    }
    if dir.join("Cargo.toml").is_file() {
        return Some("cargo test".into());
    }
    if dir.join("go.mod").is_file() {
        return Some("go test ./...".into());
    }
    let pytest = dir.join("pytest.ini").is_file()
        || std::fs::read_to_string(dir.join("pyproject.toml")).is_ok_and(|t| t.contains("[tool.pytest"));
    pytest.then(|| "python -m pytest".into())
}

/// Blocking. Runs the check in `dir` with everything it starts under control
/// (see `process`); `live` gets the output kept so far.
/// `env`: that of `.kryn/project.toml`; why it was not applied comes first in the output.
pub fn run(check: &Check, dir: &Path, env: &Applied, stop: &CancellationToken, live: &dyn Fn(String)) -> Result<CheckRun> {
    validate(check)?;
    let mut words = words(&check.command)?;
    let program = words.remove(0);
    let command = RunCommand::at(dir, program, words, check.timeout_s, env)?;
    let with_note = |output: String| match &env.note {
        Some(note) => format!("{note}\n{output}"),
        None => output,
    };
    let o = command.run(stop, &|text| live(with_note(text)))?;
    let (ending, exit_code) = match o.end {
        End::Exited(code) => (Ending::Exited, Some(code)),
        End::TimedOut => (Ending::TimedOut, None),
        End::Stopped => (Ending::Stopped, None),
    };
    Ok(CheckRun {
        command: check.command.clone(),
        passed: exit_code == Some(0),
        ending,
        exit_code,
        duration_ms: u64::try_from(o.duration.as_millis()).unwrap_or(u64::MAX),
        output: with_note(o.output),
    })
}

/// Blocking. Prepares a new copy of the project (`projects.setup_command`) before an agent
/// works in it, as a check: no shell, everything it starts under control. Its error holds
/// the end of the output.
pub fn prepare_copy(command: &str, dir: &Path, env: &Applied, stop: &CancellationToken) -> Result<()> {
    let check = Check { command: command.to_owned(), timeout_s: SETUP_TIMEOUT };
    let run = run(&check, dir, env, stop, &|_| {})?;
    let output = run.output.trim();
    let detail = format!("{command}\n{}", &output[output.char_indices().rev().nth(SETUP_TAIL).map_or(0, |(i, _)| i)..]);
    Err(match (run.ending, run.exit_code) {
        (Ending::Exited, Some(0)) => return Ok(()),
        (Ending::Exited, code) => {
            let code = code.map_or("?".into(), |c| c.to_string());
            bad(format!("The preparation of the copy failed (exit code {code}): {detail}"))
        }
        (Ending::TimedOut, _) => {
            bad(format!("The preparation of the copy took more than {} minutes: {detail}", SETUP_TIMEOUT / 60))
        }
        (Ending::Stopped, _) => bad("The preparation of the copy was stopped."),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Storage;

    #[test]
    fn words_follow_spaces_and_quotes_and_refuse_a_shell() {
        assert_eq!(words("  npm   run check ").unwrap(), ["npm", "run", "check"]);
        assert_eq!(words(r#"pytest "tests/my dir" -k "a or b""#).unwrap(), ["pytest", "tests/my dir", "-k", "a or b"]);
        assert_eq!(words(r#"echo """#).unwrap(), ["echo", ""]);
        assert_eq!(words(r#"a"b c"d"#).unwrap(), ["ab cd"]);
        for (bad, why) in [("", "empty"), ("   ", "empty"), (r#"a "b"#, "quote"), ("npm test && cargo test", "No shell"), ("cargo test > out.txt", "No shell")] {
            let e = words(bad).unwrap_err().to_string();
            assert!(e.contains(why), "{bad:?}: {e}");
        }
    }

    #[test]
    #[cfg(windows)]
    fn a_copy_is_prepared_or_says_why_not() {
        let tmp = tempfile::tempdir().unwrap();
        let (env, stop) = (Applied::default(), CancellationToken::new());
        prepare_copy("cmd /c echo ready> ready.txt", tmp.path(), &env, &stop).unwrap();
        assert_eq!(std::fs::read_to_string(tmp.path().join("ready.txt")).unwrap().trim(), "ready");
        let e = prepare_copy("cmd /c echo missing package& exit 3", tmp.path(), &env, &stop).unwrap_err().to_string();
        assert!(e.starts_with("The preparation of the copy failed (exit code 3): cmd /c"), "{e}");
        assert!(e.ends_with("missing package"), "{e}");
        stop.cancel();
        let e = prepare_copy("cmd /c ping -n 30 127.0.0.1", tmp.path(), &env, &stop).unwrap_err().to_string();
        assert_eq!(e, "The preparation of the copy was stopped.");
    }

    #[test]
    fn the_check_is_kept_per_project() {
        let tmp = tempfile::tempdir().unwrap();
        let st = Storage::open(&tmp.path().join("appdata")).unwrap();
        let (a, b) = (tmp.path().join("a"), tmp.path().join("b"));
        std::fs::create_dir(&a).unwrap();
        std::fs::create_dir(&b).unwrap();
        let a = crate::projects::add(&st.data, &a).unwrap().id;
        let b = crate::projects::add(&st.data, &b).unwrap().id;
        assert_eq!(get(&st.data, a).unwrap(), None);

        let c = Check { command: "  cargo test ".into(), timeout_s: 60 };
        let saved = set(&st.data, a, Some(c)).unwrap().unwrap();
        assert_eq!(saved.command, "cargo test");
        assert_eq!(get(&st.data, a).unwrap(), Some(saved));
        assert_eq!(get(&st.data, b).unwrap(), None);

        for wrong in [Check { command: "x".into(), timeout_s: 0 }, Check { command: "x".into(), timeout_s: 1801 }, Check { command: "a | b".into(), timeout_s: 9 }] {
            assert!(set(&st.data, a, Some(wrong)).is_err());
        }
        assert_eq!(get(&st.data, a).unwrap().unwrap().command, "cargo test");
        assert_eq!(set(&st.data, a, None).unwrap(), None);
        assert_eq!(get(&st.data, a).unwrap(), None);
        assert_eq!(get(&st.data, 999).unwrap_err().code(), "not_found");
        assert_eq!(set(&st.data, 999, None).unwrap_err().code(), "not_found");
    }

    #[test]
    fn suggestions_follow_the_files_of_the_project() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let write = |name: &str, text: &str| std::fs::write(dir.join(name), text).unwrap();
        assert_eq!(suggest(dir), None);
        write("pyproject.toml", "[project]\nname='x'\n");
        assert_eq!(suggest(dir), None);
        write("pyproject.toml", "[tool.pytest.ini_options]\n");
        assert_eq!(suggest(dir).as_deref(), Some("python -m pytest"));
        write("go.mod", "module x\n");
        assert_eq!(suggest(dir).as_deref(), Some("go test ./..."));
        write("Cargo.toml", "[package]\n");
        assert_eq!(suggest(dir).as_deref(), Some("cargo test"));
        write("package.json", "{ not json");
        assert_eq!(suggest(dir).as_deref(), Some("cargo test"));
        // The default of `npm init` is not a test.
        write("package.json", r#"{"scripts":{"test":"echo \"Error: no test specified\" && exit 1"}}"#);
        assert_eq!(suggest(dir).as_deref(), Some("cargo test"));
        write("package.json", r#"{"scripts":{"test":"vitest run"}}"#);
        assert_eq!(suggest(dir).as_deref(), Some("npm run test"));
        write("package.json", r#"{"scripts":{"test":"vitest run","check":"tsc && vitest run"}}"#);
        write("pnpm-lock.yaml", "");
        assert_eq!(suggest(dir).as_deref(), Some("pnpm run check"));
    }

    #[cfg(windows)]
    #[test]
    fn a_check_passes_fails_or_is_stopped() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let go = |command: &str, stop: &CancellationToken| {
            run(&Check { command: command.into(), timeout_s: 30 }, dir, &Applied::default(), stop, &|_| {})
        };
        // Only in this folder: all those of PATH may take long on a busy disk.
        let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let ok = go(&format!(r"where {system}\System32:where.exe"), &CancellationToken::new()).unwrap();
        assert!(ok.passed && ok.ending == Ending::Exited && ok.exit_code == Some(0), "{ok:?}");
        assert!(ok.output.to_lowercase().contains("where.exe"), "{}", ok.output);

        let failed = go(&format!(r"where {system}\System32:no-such-program-for-kryn"), &CancellationToken::new()).unwrap();
        assert!(!failed.passed && failed.exit_code == Some(1), "{failed:?}");

        let stop = CancellationToken::new();
        stop.cancel();
        let stopped = go("ping -n 20 127.0.0.1", &stop).unwrap();
        assert!(!stopped.passed && stopped.ending == Ending::Stopped && stopped.exit_code.is_none(), "{stopped:?}");

        let e = go("no-such-program-for-kryn", &CancellationToken::new()).unwrap_err().to_string();
        assert!(e.contains("not found"), "{e}");

        // A full path, outside the folder: chosen by the user, so accepted (not for the agent).
        for program in [format!(r"{system}\System32\where.exe"), format!(r"{system}\System32\where"), format!(r#""{system}\System32\where.exe""#)] {
            let r = go(&format!(r"{program} {system}\System32:where.exe"), &CancellationToken::new()).unwrap();
            assert!(r.passed, "{program}: {r:?}");
        }
        let e = go(&format!(r"{system}\System32\no-such-program.exe"), &CancellationToken::new()).unwrap_err().to_string();
        assert!(e.contains("not found"), "{e}");
    }
}
