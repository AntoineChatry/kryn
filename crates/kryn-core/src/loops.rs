//! "Until it passes": after each answer Kryn runs the check of the project, and gives its failure
//! back to the agent, until it passes or a limit is reached. Only kept in memory: nothing goes on
//! after a restart.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::LazyLock;

use regex::Regex;
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};

use crate::checks::{self, Check, CheckRun, Ending};
use crate::error::{CoreError, Result};
use crate::permissions::PermissionLevel;
use crate::storage::{Db, Storage};
use crate::{providers, sessions};

pub const MAX_FIXES: u32 = 20;
/// Models that can take over, one after the other.
const MAX_RELAY: usize = 3;
/// The same failure this many times in a row: the agent makes no progress.
const SAME_FAILURE: usize = 3;
/// Characters of output given to the agent: the end, where the errors usually are.
const OUTPUT_FOR_AGENT: usize = 8000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    /// The agent works, or its message is about to be sent.
    Answering,
    Checking,
    Passed,
    /// All the fixes allowed were used.
    LimitReached,
    /// The same failure came back.
    Stuck,
    Stopped,
    Failed,
}

/// Message to the agent, in the language of the interface. `message` holds `{command}`, `{ending}`,
/// `{fence}` and `{output}`; `exit_code` holds `{code}`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Texts {
    pub message: String,
    pub exit_code: String,
    pub timed_out: String,
    /// Before the failure, for a model that takes over.
    pub take_over: String,
}

/// A model that takes over when the one before makes no progress, or used its fixes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub provider_id: i64,
    pub model: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Loop {
    pub session_id: i64,
    /// The one of the project when the loop started.
    pub check: Check,
    pub state: State,
    /// Failures given so far to the model at work, `max_fixes` at most for each.
    pub fixes: u32,
    pub max_fixes: u32,
    /// Those given to the models before it.
    pub earlier_fixes: u32,
    pub relay: Vec<Step>,
    /// How many of `relay` took over: 0, the model of the session is at work.
    pub taken: usize,
    pub result: Option<CheckRun>,
    pub error: Option<String>,
    /// Tests and settings of tests the agent changed meanwhile.
    pub tests_changed: Vec<String>,
    /// Who answered last, when the user chose another agent than that of the session.
    #[serde(skip)]
    pub agent_id: Option<i64>,
    #[serde(skip)]
    texts: Texts,
    /// Number of the last check, never used twice: what an older one says late does not count.
    #[serde(skip)]
    run: u64,
    #[serde(skip)]
    failures: Vec<String>,
    /// Last call before the loop.
    #[serde(skip)]
    after_call: i64,
}

fn bad(msg: impl Into<String>) -> CoreError {
    CoreError::InvalidInput(msg.into())
}

/// A loop that waits for the next answer of this session.
pub fn start(st: &Storage, session: i64, max_fixes: u32, relay: Vec<Step>, texts: Texts) -> Result<Loop> {
    let db = &st.data;
    if !(1..=MAX_FIXES).contains(&max_fixes) {
        return Err(bad(format!("From 1 to {MAX_FIXES} fixes.")));
    }
    let s = sessions::get(db, session)?;
    sessions::check_own(&s)?;
    let project = s.project_id.ok_or_else(sessions::no_project)?;
    if s.permission_level == PermissionLevel::ReadOnly {
        return Err(bad("The agent can only read in this session: let it change files first."));
    }
    if relay.len() > MAX_RELAY {
        return Err(bad(format!("{MAX_RELAY} models at most can take over.")));
    }
    for (i, step) in relay.iter().enumerate() {
        providers::check_enabled(&providers::get(&st.config, step.provider_id)?)?;
        if step.model.trim().is_empty() {
            return Err(bad("Choose a model."));
        }
        if (step.provider_id, &step.model) == (s.provider_id, &s.model) || relay[..i].contains(step) {
            return Err(bad(format!("The model “{}” is there twice: it would not do better the second time.", step.model)));
        }
    }
    let check = checks::get(db, project)?.ok_or_else(|| bad("No check command for this project."))?;
    let conn = db.conn()?;
    let elsewhere: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM contestants WHERE session_id = ?1 AND status IN ('running', 'checking'))
             OR EXISTS (SELECT 1 FROM tasks WHERE session_id = ?1 AND status = 'running')",
        [session],
        |r| r.get(0),
    )?;
    if elsewhere {
        return Err(bad("This session is at work for a duel or a plan: wait for its end."));
    }
    let after_call = conn.query_row("SELECT COALESCE(max(id), 0) FROM tool_calls", [], |r| r.get(0))?;
    Ok(Loop {
        session_id: session,
        check,
        state: State::Answering,
        fixes: 0,
        max_fixes,
        earlier_fixes: 0,
        relay,
        taken: 0,
        result: None,
        error: None,
        tests_changed: vec![],
        agent_id: None,
        texts,
        run: 0,
        failures: vec![],
        after_call,
    })
}

/// How the last answer of the session ended (`sessions.status`).
pub fn status(db: &Db, session: i64) -> Result<Option<String>> {
    Ok(db.conn()?.query_row("SELECT status FROM sessions WHERE id = ?1", [session], |r| r.get(0)).optional()?)
}

impl Loop {
    pub fn active(&self) -> bool {
        matches!(self.state, State::Answering | State::Checking)
    }

    /// The model at work, if it is not that of the session.
    pub fn step(&self) -> Option<&Step> {
        self.taken.checked_sub(1).and_then(|i| self.relay.get(i))
    }

    pub fn stop(&mut self) {
        if self.active() {
            self.state = State::Stopped;
        }
    }

    pub fn fail(&mut self, error: String) {
        if self.active() {
            (self.state, self.error) = (State::Failed, Some(error));
        }
    }

    /// Number of the check to run now.
    pub fn check_now(&mut self) -> u64 {
        static LAST: AtomicU64 = AtomicU64::new(0);
        self.state = State::Checking;
        self.run = LAST.fetch_add(1, Ordering::Relaxed) + 1;
        self.run
    }

    /// Whether check `run` must still run.
    pub fn wants(&self, run: u64) -> bool {
        self.state == State::Checking && self.run == run
    }

    /// An answer of the session ended. `stopped`: the user stopped it, even too late for the answer
    /// to be cut. Returns the number of the check to run, if one must.
    pub fn answered(&mut self, status: Option<&str>, failed: Option<String>, stopped: bool) -> Option<u64> {
        if stopped {
            self.stop();
        }
        if !self.active() {
            return None;
        }
        match (failed, status) {
            (Some(e), _) => self.fail(e),
            // Even cut or without a word: the check says what the work is worth.
            (None, Some("idle")) => return Some(self.check_now()),
            (None, Some("cancelled")) => self.stop(),
            (None, _) => self.fail(bad("The answer did not end well.").to_string()),
        }
        None
    }

    /// The end of check `run`. `busy`: the user sent a message meanwhile, whose answer changes
    /// what was checked. Returns the message to send to the agent, if it has to go on.
    pub fn checked(&mut self, run: u64, result: std::result::Result<CheckRun, String>, busy: bool) -> Option<String> {
        if !self.wants(run) {
            return None;
        }
        if busy {
            self.state = State::Answering;
            return None;
        }
        let r = match result {
            Ok(r) => r,
            Err(e) => {
                self.fail(e);
                return None;
            }
        };
        self.result = Some(r.clone());
        if r.passed || r.ending == Ending::Stopped {
            self.state = if r.passed { State::Passed } else { State::Stopped };
            return None;
        }
        self.failures.push(signature(&r));
        let last = &self.failures[self.failures.len().saturating_sub(SAME_FAILURE)..];
        let stuck = last.len() == SAME_FAILURE && last.iter().all(|f| *f == last[0]);
        let mut text = message(&self.texts, &r);
        if stuck || self.fixes >= self.max_fixes {
            if self.taken == self.relay.len() {
                self.state = if stuck { State::Stuck } else { State::LimitReached };
                return None;
            }
            self.taken += 1;
            self.earlier_fixes += self.fixes;
            self.fixes = 0;
            // The next one finds this failure: it counts as its first.
            self.failures.drain(..self.failures.len() - 1);
            text = format!("{}\n\n{text}", self.texts.take_over);
        }
        self.fixes += 1;
        self.state = State::Answering;
        Some(text)
    }

    /// Tests, and files that decide which tests run, changed since the loop started: by the agent
    /// or those it asked. What a command changes is only known when Kryn kept its files.
    pub fn find_tests_changed(&self, db: &Db) -> Result<Vec<String>> {
        let conn = db.conn()?;
        let mut st = conn.prepare(
            "SELECT DISTINCT f.path FROM tool_calls c JOIN sessions s ON s.id = c.session_id
             JOIN (SELECT tool_call_id, path, 0 AS by_command FROM file_changes WHERE undone_at IS NULL
                   UNION ALL SELECT tool_call_id, path, 1 FROM call_files WHERE undone_at IS NULL) f ON f.tool_call_id = c.id
             -- A change is stored before the user decides; a command that failed may have changed files.
             WHERE (f.by_command OR c.status = 'done' OR (c.status = 'interrupted' AND c.started_at IS NOT NULL))
               AND c.id > ?1 AND (s.id = ?2 OR s.root_id = ?2) ORDER BY f.path",
        )?;
        let paths = st.query_map([self.after_call, self.session_id], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        // A script named by the command decides by itself.
        let named: Vec<String> = checks::words(&self.check.command)?.iter().map(|w| w.replace('\\', "/").trim_start_matches("./").to_lowercase()).collect();
        Ok(paths.into_iter().filter(|p| about_tests(p) || named.contains(&p.replace('\\', "/").to_lowercase())).collect())
    }
}

fn about_tests(path: &str) -> bool {
    let path = path.replace('\\', "/");
    // `FooTest.java`, `FooTests.cs`: the capital tells them from `contest.js`.
    let class = path.rsplit('/').next().and_then(|n| n.split('.').next()).is_some_and(|s| ["Test", "Tests", "Spec"].iter().any(|e| s.ends_with(e)));
    let path = path.to_lowercase();
    let mut parts: Vec<&str> = path.split('/').collect();
    let name = parts.pop().unwrap_or_default();
    if parts.iter().any(|p| ["__pycache__", "node_modules", "target", ".pytest_cache"].contains(p)) {
        return false;
    }
    let stem = name.split('.').next().unwrap_or_default();
    class
        || parts.iter().any(|p| ["test", "tests", "__tests__", "spec", "specs", "__snapshots__"].contains(p) || p.ends_with(".tests") || p.ends_with(".test"))
        || [".test.", ".spec.", "_test.", "_tests.", "_spec.", "-test.", "-spec."].iter().any(|m| name.contains(m))
        || name.starts_with("test_")
        || ["test", "tests", "conftest"].contains(&stem)
        // They choose the tests, or hold the command itself.
        || ["package.json", "pytest.ini", "pyproject.toml", "setup.cfg", "tox.ini", "makefile"].contains(&name)
        || ["vitest.config.", "vite.config.", "jest.config.", "playwright.config."].iter().any(|m| name.starts_with(m))
}

/// What a failure is about: its lines in any order, without what changes at each run
/// (durations, hours, addresses, numbers of threads).
fn signature(r: &CheckRun) -> String {
    static VARIES: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b\d+(?:[.,]\d+)?\s?(?:ns|µs|us|ms|s|secs?|seconds?)\b|\b\d{1,2}:\d{2}(?::\d{2})?\b|\b0x[0-9a-f]+\b|\(\d{4,}\)").unwrap()
    });
    let text = VARIES.replace_all(&r.output, "");
    let mut lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    lines.sort_unstable();
    lines.dedup();
    format!("{:?} {:?}\n{}", r.ending, r.exit_code, lines.join("\n"))
}

/// End of the output, cut at the start of a line when it is too long.
fn end_of(output: &str) -> String {
    let text = output.trim();
    let Some((at, _)) = text.char_indices().rev().nth(OUTPUT_FOR_AGENT - 1).filter(|(at, _)| *at > 0) else {
        return text.to_owned();
    };
    let end = &text[at..];
    let end = end.split_once('\n').filter(|(first, _)| first.len() < 200).map_or(end, |(_, rest)| rest);
    format!("[…]\n{end}")
}

fn message(texts: &Texts, r: &CheckRun) -> String {
    let ending = match r.exit_code {
        Some(code) => texts.exit_code.replace("{code}", &code.to_string()),
        None => texts.timed_out.clone(),
    };
    let output = end_of(&r.output);
    // Longer than any run of backticks of the output, which would end the block.
    let longest = output.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    // The output last: what it holds is not replaced.
    texts
        .message
        .replace("{command}", &r.command)
        .replace("{ending}", &ending)
        .replace("{fence}", &"`".repeat(longest.max(2) + 1))
        .replace("{output}", &output)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts() -> Texts {
        Texts { message: "{command} ({ending})\n{fence}\n{output}\n{fence}".into(), exit_code: "code {code}".into(), timed_out: "too long".into(), take_over: "Your turn.".into() }
    }

    fn new(max_fixes: u32) -> Loop {
        Loop {
            session_id: 1,
            check: Check { command: "npm test".into(), timeout_s: 60 },
            state: State::Answering,
            fixes: 0,
            max_fixes,
            earlier_fixes: 0,
            relay: vec![],
            taken: 0,
            result: None,
            error: None,
            tests_changed: vec![],
            agent_id: None,
            texts: texts(),
            run: 0,
            failures: vec![],
            after_call: 0,
        }
    }

    fn run(code: i32, output: &str) -> std::result::Result<CheckRun, String> {
        Ok(CheckRun { command: "npm test".into(), passed: code == 0, ending: Ending::Exited, exit_code: Some(code), duration_ms: 5, output: output.into() })
    }

    #[test]
    fn a_failure_goes_back_to_the_agent_until_it_passes() {
        let mut l = new(5);
        let n = l.answered(Some("idle"), None, false).unwrap();
        assert_eq!(l.state, State::Checking);
        assert_eq!(l.checked(n, run(1, "bad {command} ```"), false).unwrap(), "npm test (code 1)\n````\nbad {command} ```\n````");
        assert_eq!((l.state, l.fixes), (State::Answering, 1));
        let n = l.answered(Some("idle"), None, false).unwrap();
        assert_eq!(l.checked(n, run(0, "ok"), false), None);
        assert_eq!((l.state, l.fixes), (State::Passed, 1));
        // What the user asks afterwards is not checked.
        assert_eq!(l.answered(Some("idle"), None, false), None);
        assert_eq!(l.state, State::Passed);
    }

    #[test]
    fn it_ends_at_the_limit_or_when_nothing_changes() {
        let mut l = new(2);
        for i in 0..3 {
            let n = l.answered(Some("idle"), None, false).unwrap();
            assert_eq!(l.checked(n, run(1, &format!("failure {i}")), false).is_some(), i < 2);
        }
        assert_eq!((l.state, l.fixes), (State::LimitReached, 2));

        let mut l = new(9);
        for (i, out) in ["b (12345)\na took 1.2 s", "a took 340 ms\nb (99999)", "a took 3s\nb (54321)"].iter().enumerate() {
            let n = l.answered(Some("idle"), None, false).unwrap();
            assert_eq!(l.checked(n, run(1, out), false).is_some(), i < 2);
        }
        assert_eq!((l.state, l.fixes), (State::Stuck, 2));
        // Another value is progress.
        assert_ne!(signature(&run(1, "expected 3 got 4").unwrap()), signature(&run(1, "expected 3 got 5").unwrap()));
    }

    #[test]
    fn the_next_model_takes_over_when_one_is_stuck_or_used_its_fixes() {
        let step = |model: &str| Step { provider_id: 1, model: model.into() };
        let mut l = Loop { relay: vec![step("b"), step("c")], ..new(3) };
        let mut turn = |out: &str| {
            let n = l.answered(Some("idle"), None, false).unwrap();
            let text = l.checked(n, run(1, out), false);
            (text.map(|t| t.starts_with("Your turn.\n\nnpm test (code 1)")), l.step().map(|s| s.model.clone()), l.fixes, l.earlier_fixes, l.state)
        };
        let (b, c) = (Some("b".to_owned()), Some("c".to_owned()));
        assert_eq!(turn("same"), (Some(false), None, 1, 0, State::Answering));
        assert_eq!(turn("same"), (Some(false), None, 2, 0, State::Answering));
        // Stuck after two fixes: the next one has all of its own, and two without progress too.
        assert_eq!(turn("same"), (Some(true), b.clone(), 1, 2, State::Answering));
        assert_eq!(turn("same"), (Some(false), b.clone(), 2, 2, State::Answering));
        assert_eq!(turn("new"), (Some(false), b, 3, 2, State::Answering));
        // Its fixes are used.
        assert_eq!(turn("other"), (Some(true), c.clone(), 1, 5, State::Answering));
        assert_eq!(turn("other"), (Some(false), c.clone(), 2, 5, State::Answering));
        assert_eq!(turn("other"), (None, c, 2, 5, State::Stuck));
    }

    #[test]
    fn a_stop_an_error_and_a_late_check_do_not_send_anything() {
        let mut l = new(5);
        assert_eq!(l.answered(Some("cancelled"), None, false), None);
        assert_eq!(l.state, State::Stopped);

        // Stopped when the answer had just ended.
        let mut l = new(5);
        assert_eq!(l.answered(Some("idle"), None, true), None);
        assert_eq!(l.state, State::Stopped);

        let mut l = new(5);
        assert_eq!(l.answered(Some("idle"), Some("no server".into()), false), None);
        assert_eq!((l.state, l.error.as_deref()), (State::Failed, Some("no server")));

        // The user sent a message while the check ran: its answer is checked again.
        let mut l = new(5);
        let old = l.answered(Some("idle"), None, false).unwrap();
        let n = l.answered(Some("idle"), None, false).unwrap();
        assert_eq!(l.checked(old, run(1, "old"), false), None);
        assert_eq!(l.checked(n, run(0, "ok"), true), None);
        assert_eq!((l.state, l.fixes), (State::Answering, 0));

        let n = l.answered(Some("idle"), None, false).unwrap();
        l.stop();
        assert_eq!(l.checked(n, run(1, "late"), false), None);
        assert_eq!(l.state, State::Stopped);
    }

    #[test]
    fn a_long_output_keeps_its_end() {
        let text = format!("first\n{}", "é line\n".repeat(3000));
        let end = end_of(&text);
        assert!(end.starts_with("[…]\né line\n") && end.ends_with("é line") && end.chars().count() <= OUTPUT_FOR_AGENT + 4);
        assert_eq!(end_of(" short\n"), "short");
    }

    #[test]
    fn the_files_of_the_tests_are_known() {
        for p in ["src/a.test.ts", "tests\\api.rs", "pkg/x_test.go", "test_a.py", "package.json", "test.js", "a/__tests__/b.js", "vitest.config.ts", "src/FooTest.java", "App.Tests/Foo.cs", "a-test.js", "pyproject.toml"] {
            assert!(about_tests(p), "{p}");
        }
        for p in ["src/latest.ts", "src/contest/a.rs", "contest.js", "tests/__pycache__/a.pyc", "README.md", "target/test/x"] {
            assert!(!about_tests(p), "{p}");
        }
    }

    #[test]
    fn it_starts_only_where_the_agent_can_work_and_tells_the_tests_it_changed() {
        let dir = tempfile::tempdir().unwrap();
        let st = Storage::open(dir.path()).unwrap();
        let db = &st.data;
        let sql = |s: &str| db.conn().unwrap().execute_batch(s).unwrap();
        sql(
            "INSERT INTO projects (id, name, path) VALUES (1, 'p', 'C:/p');
             INSERT INTO sessions (id, project_id, provider_id, provider_name, model, title) VALUES (1, 1, 1, 'x', 'm', 't'), (2, NULL, 1, 'x', 'm', 't');",
        );
        let with = |session, max, relay| start(&st, session, max, relay, texts()).map_err(|e| e.to_string());
        let begin = |session, max| with(session, max, vec![]);
        assert!(begin(1, 5).unwrap_err().contains("No check command"));
        checks::set(db, 1, Some(Check { command: "npm test".into(), timeout_s: 60 })).unwrap();
        assert!(begin(1, 0).unwrap_err().contains("From 1 to 20"));
        assert!(begin(2, 5).is_err());
        let l = begin(1, 5).unwrap();
        assert_eq!(l.find_tests_changed(db).unwrap(), Vec::<String>::new());
        let provider = |name: &str, enabled| {
            let input = providers::ProviderInput { id: None, kind: providers::ProviderKind::Ollama, name: name.into(), base_url: "http://127.0.0.1:1".into(), enabled, max_parallel: None };
            providers::upsert(&st.config, &input).unwrap().id
        };
        let (on, off) = (provider("on", true), provider("off", false));
        sql(&format!("UPDATE sessions SET provider_id = {on} WHERE id = 1"));
        let step = |provider_id, model: &str| Step { provider_id, model: model.into() };
        assert_eq!(with(1, 5, vec![step(on, "b"), step(on, "c")]).unwrap().relay.len(), 2);
        for (relay, why) in [
            (vec![step(off, "b")], "turned off"),
            (vec![step(99, "b")], "not found"),
            (vec![step(on, "m")], "there twice"),
            (vec![step(on, "b"), step(on, "b")], "there twice"),
            (vec![step(on, " ")], "Choose a model"),
            ((0..4).map(|i| step(on, &i.to_string())).collect(), "3 models at most"),
        ] {
            assert!(with(1, 5, relay).unwrap_err().contains(why), "{why}");
        }
        sql(
            "INSERT INTO messages (id, session_id, role, content, status) VALUES (1, 1, 'assistant', '', 'done');
             INSERT INTO tool_calls (id, session_id, message_id, call_id, tool, args, status) VALUES (1, 1, 1, 'a', 'write_file', '{}', 'done'), (2, 1, 1, 'b', 'write_file', '{}', 'done'),
                 (3, 1, 1, 'c', 'write_file', '{}', 'denied'), (4, 1, 1, 'd', 'write_file', '{}', 'done'), (5, 1, 1, 'e', 'run_command', '{}', 'error');
             INSERT INTO file_changes (tool_call_id, path, after_text) VALUES (1, 'src/a.ts', ''), (2, 'src/a.test.ts', ''), (3, 'src/refused.test.ts', ''), (4, 'scripts/verify.js', '');
             INSERT INTO call_files (tool_call_id, path, kind, kept) VALUES (5, 'src/b.test.ts', 'changed', 0);",
        );
        assert_eq!(l.find_tests_changed(db).unwrap(), ["src/a.test.ts", "src/b.test.ts"]);
        let l = Loop { check: Check { command: "node ./scripts/Verify.js".into(), timeout_s: 60 }, ..l };
        assert_eq!(l.find_tests_changed(db).unwrap(), ["scripts/verify.js", "src/a.test.ts", "src/b.test.ts"]);
        sql("UPDATE sessions SET permission_level = 'readonly' WHERE id = 1");
        assert!(begin(1, 5).unwrap_err().contains("only read"));
    }
}
