//! "Until it passes": after each answer Kryn runs the check of the project, plays tests of its page
//! (`page_tests`), or both, and gives the first failure back to the agent, until all pass or a
//! limit is reached. Only kept in memory: nothing goes on
//! after a restart.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::LazyLock;

use regex::Regex;
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};

use crate::checks::{self, Check, CheckRun, Ending};
use crate::error::{CoreError, Result};
use crate::page_tests::{self, PageTest};
use crate::permissions::PermissionLevel;
use crate::storage::{Db, Storage};
use crate::web_preview::replay::{Failure, Replay, Why};
use crate::{projects, providers, sessions};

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
    /// For a test of the page: holds `{name}`, `{fence}` and `{report}`.
    pub page: String,
    /// Where it failed: `page_step` holds `{n}` and `{total}`.
    pub page_start: String,
    pub page_step: String,
    pub page_end: String,
    /// Before what the page shows.
    pub page_shown: String,
    /// Why, by the name of `replay::Why`.
    pub whys: HashMap<String, String>,
}

/// What the user chose to check: first the command of the project, then tests of its page.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Chosen {
    pub command: bool,
    pub page_tests: Vec<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageRun {
    pub test: PageTest,
    pub result: Replay,
}

/// What was run, in this order, up to the first failure.
#[derive(Debug, Clone, Default)]
pub struct Checked {
    pub command: Option<CheckRun>,
    /// The last one played.
    pub page: Option<PageRun>,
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
    /// The one of the project when the loop started, if it is part of what must pass.
    pub check: Option<Check>,
    /// As they were when the loop started.
    pub page_tests: Vec<PageTest>,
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
    pub page: Option<PageRun>,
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
pub fn start(st: &Storage, session: i64, max_fixes: u32, chosen: &Chosen, relay: Vec<Step>, texts: Texts) -> Result<Loop> {
    let db = &st.data;
    if !(1..=MAX_FIXES).contains(&max_fixes) {
        return Err(bad(format!("From 1 to {MAX_FIXES} fixes.")));
    }
    let s = sessions::get(db, session)?;
    sessions::check_own(&s)?;
    if s.antigravity {
        return Err(sessions::agy::not_with_it());
    }
    // If it still exists: the message to come tells it otherwise.
    if let Ok(p) = providers::get(&st.config, s.provider_id) {
        providers::check_alone(&p)?;
        projects::check_provider(db, s.project_id, &p)?;
    }
    let project = s.project_id.ok_or_else(sessions::no_project)?;
    if s.permission_level == PermissionLevel::ReadOnly {
        return Err(bad("The agent can only read in this session: let it change files first."));
    }
    if relay.len() > MAX_RELAY {
        return Err(bad(format!("{MAX_RELAY} models at most can take over.")));
    }
    for (i, step) in relay.iter().enumerate() {
        let provider = providers::get(&st.config, step.provider_id)?;
        providers::check_enabled(&provider)?;
        providers::check_alone(&provider)?;
        projects::check_provider(db, project, &provider)?;
        if step.model.trim().is_empty() {
            return Err(bad("Choose a model."));
        }
        if (step.provider_id, &step.model) == (s.provider_id, &s.model) || relay[..i].contains(step) {
            return Err(bad(format!("The model “{}” is there twice: it would not do better the second time.", step.model)));
        }
    }
    if !chosen.command && chosen.page_tests.is_empty() {
        return Err(bad("Choose what must pass."));
    }
    let check = if chosen.command { Some(checks::get(db, project)?.ok_or_else(|| bad("No check command for this project."))?) } else { None };
    let page_tests = chosen.page_tests.iter().map(|id| page_tests::get(db, *id)).collect::<Result<Vec<_>>>()?;
    if page_tests.iter().any(|t| t.project_id != project) {
        return Err(bad("This test is that of another project."));
    }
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
        page_tests,
        state: State::Answering,
        fixes: 0,
        max_fixes,
        earlier_fixes: 0,
        relay,
        taken: 0,
        result: None,
        page: None,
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
    pub fn checked(&mut self, run: u64, result: std::result::Result<Checked, String>, busy: bool) -> Option<String> {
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
        (self.result, self.page) = (r.command, r.page);
        let command = self.result.as_ref().filter(|c| !c.passed);
        let page = self.page.as_ref().and_then(|p| Some((&p.test, p.result.failure.as_ref()?)));
        // Maybe its server is down: another model would not start it either.
        let down = page.is_some_and(|(_, f)| f.why == Why::NotLoaded && f.step.is_none());
        let (failure, mut text) = match (command, page) {
            (Some(c), _) if c.ending == Ending::Stopped => {
                self.state = State::Stopped;
                return None;
            }
            (Some(c), _) => (signature(c), message(&self.texts, c)),
            (None, Some((_, f))) if f.why == Why::Stopped => {
                self.state = State::Stopped;
                return None;
            }
            (None, Some((test, f))) => {
                if let Some(why) = not_the_code(test, f, self.fixes + self.earlier_fixes == 0) {
                    self.fail(why.to_string());
                    return None;
                }
                // What the page shows may change each time: an hour, a number.
                (format!("{} {:?}", test.id, Failure { shown: None, ..f.clone() }), page_message(&self.texts, test, f))
            }
            (None, None) => {
                self.state = State::Passed;
                return None;
            }
        };
        self.failures.push(failure);
        let last = &self.failures[self.failures.len().saturating_sub(SAME_FAILURE)..];
        let stuck = last.len() == SAME_FAILURE && last.iter().all(|f| *f == last[0]);
        if stuck || self.fixes >= self.max_fixes {
            if down || self.taken == self.relay.len() {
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
        // The tests of the page are not files.
        let Some(check) = &self.check else { return Ok(vec![]) };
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
        let named: Vec<String> = checks::words(&check.command)?.iter().map(|w| w.replace('\\', "/").trim_start_matches("./").to_lowercase()).collect();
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

/// What the agent cannot do anything about. `first`: it was not given any failure yet.
fn not_the_code(test: &PageTest, f: &Failure, first: bool) -> Option<CoreError> {
    let name = &test.test.name;
    match f.why {
        Why::Closed => Some(bad(format!("The web preview was closed during the test “{name}”: open it on this project, then start again."))),
        Why::Already => Some(bad(format!("The page shows what the test “{name}” expects before its first step: it would prove nothing. Let it start from a clean page, or keep another one."))),
        Why::NotLoaded if first && f.step.is_none() => Some(bad(format!("The page of the test “{name}” does not load: start its server, then start again."))),
        _ => None,
    }
}

fn page_message(texts: &Texts, test: &PageTest, f: &Failure) -> String {
    let t = &test.test;
    let steps = t.steps.iter().enumerate().map(|(i, s)| format!("{}. {}", i + 1, s.told()));
    let place = match f.step {
        None => texts.page_start.clone(),
        Some(i) if i < t.steps.len() => texts.page_step.replace("{n}", &(i + 1).to_string()).replace("{total}", &t.steps.len().to_string()),
        Some(_) => texts.page_end.clone(),
    };
    let why = serde_json::to_value(f.why).ok().and_then(|w| texts.whys.get(w.as_str()?).cloned()).unwrap_or_else(|| format!("{:?}", f.why));
    // What follows ? may hold a secret.
    let address = match t.address.split_once('?') {
        Some((page, rest)) => format!("{page}?…{}", rest.find('#').map_or("", |i| &rest[i..])),
        None => t.address.clone(),
    };
    let mut report = vec![address];
    report.extend(steps);
    report.extend([String::new(), place, why]);
    report.extend(f.missing.iter().cloned());
    report.extend(f.detail.clone());
    if let Some(shown) = &f.shown {
        report.extend([String::new(), texts.page_shown.clone(), shown.clone()]);
    }
    let report = report.join("\n");
    // Written by the page for a part: last, as what it holds is not replaced.
    texts.page.replace("{name}", &t.name).replace("{fence}", &fence(&report)).replace("{report}", &report)
}

/// Longer than any run of backticks of the text, which would end the block.
fn fence(text: &str) -> String {
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    "`".repeat(longest.max(2) + 1)
}

fn message(texts: &Texts, r: &CheckRun) -> String {
    let ending = match r.exit_code {
        Some(code) => texts.exit_code.replace("{code}", &code.to_string()),
        None => texts.timed_out.clone(),
    };
    let output = end_of(&r.output);
    // The output last: what it holds is not replaced.
    texts
        .message
        .replace("{command}", &r.command)
        .replace("{ending}", &ending)
        .replace("{fence}", &fence(&output))
        .replace("{output}", &output)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts() -> Texts {
        Texts { message: "{command} ({ending})\n{fence}\n{output}\n{fence}".into(), exit_code: "code {code}".into(), timed_out: "too long".into(), take_over: "Your turn.".into(), page: "{name}\n{fence}\n{report}\n{fence}".into(), page_start: "start".into(), page_step: "step {n}/{total}".into(), page_end: "end".into(), page_shown: "shows".into(), whys: HashMap::from([("missing".into(), "Not shown:".into())]) }
    }

    fn new(max_fixes: u32) -> Loop {
        Loop {
            session_id: 1,
            check: Some(Check { command: "npm test".into(), timeout_s: 60 }),
            page_tests: vec![],
            state: State::Answering,
            fixes: 0,
            max_fixes,
            earlier_fixes: 0,
            relay: vec![],
            taken: 0,
            result: None,
            page: None,
            error: None,
            tests_changed: vec![],
            agent_id: None,
            texts: texts(),
            run: 0,
            failures: vec![],
            after_call: 0,
        }
    }

    fn run(code: i32, output: &str) -> std::result::Result<Checked, String> {
        Ok(Checked { command: Some(ran(code, output)), page: None })
    }

    fn ran(code: i32, output: &str) -> CheckRun {
        CheckRun { command: "npm test".into(), passed: code == 0, ending: Ending::Exited, exit_code: Some(code), duration_ms: 5, output: output.into() }
    }

    #[test]
    fn a_test_of_the_page_is_given_to_the_agent_unless_the_code_is_not_the_cause() {
        use crate::page_tests::{NewPageTest, Step, StepAction};
        let step = |action, element: &str, value: &str| Step { action, site: "http://a".into(), element: Some(element.into()), frame_of: None, value: Some(value.into()), page: None };
        let steps = vec![step(StepAction::Fill, "text field \"Name\"", "Bread"), step(StepAction::Fill, "password field \"Code\"", "hunter2")];
        let test = NewPageTest { name: "Add".into(), address: "http://a/?token=abc#/cart".into(), steps, expected: vec!["Total ```".into()], fresh: false };
        let test = PageTest { id: 7, project_id: 1, test };
        let played = |step, why, missing: &[&str]| {
            let failure = Some(Failure { step, why, detail: None, missing: missing.iter().map(|m| m.to_string()).collect(), shown: None });
            let result = Replay { passed: false, failure, duration_ms: 5 };
            Ok(Checked { command: Some(ran(0, "ok")), page: Some(PageRun { test: test.clone(), result }) })
        };
        let mut l = new(9);
        let mut turn = |r| {
            let n = l.answered(Some("idle"), None, false).unwrap();
            (l.checked(n, r, false), l.state, l.error.clone())
        };
        let (text, state, _) = turn(played(Some(2), Why::Missing, &["Total ```"]));
        let text = text.unwrap();
        assert_eq!(text, "Add\n````\nhttp://a/?…#/cart\n1. fill text field \"Name\" \"Bread\"\n2. fill password field \"Code\" •••\n\nend\nNot shown:\nTotal ```\n````");
        assert_eq!(state, State::Answering);
        // The agent may have broken it since.
        assert!(turn(played(None, Why::NotLoaded, &[])).0.unwrap().contains("start\nNotLoaded"));
        assert!(turn(played(Some(0), Why::NotFound, &[])).0.unwrap().contains("step 1/2"));
        // What the page shows is given, but does not make another failure of the same one.
        let mut same = new(9);
        for (shown, state) in [("It is 10:01", State::Answering), ("It is 10:02", State::Answering), ("It is 10:03", State::Stuck)] {
            let mut r = played(Some(2), Why::Missing, &["Total"]);
            r.as_mut().unwrap().page.as_mut().unwrap().result.failure.as_mut().unwrap().shown = Some(shown.into());
            let n = same.answered(Some("idle"), None, false).unwrap();
            let text = same.checked(n, r, false);
            assert!(text.is_none_or(|t| t.ends_with(&format!("Total\n\nshows\n{shown}\n```"))));
            assert_eq!(same.state, state);
        }
        let passed = Replay { passed: true, failure: None, duration_ms: 5 };
        assert_eq!(turn(Ok(Checked { command: None, page: Some(PageRun { test: test.clone(), result: passed }) })), (None, State::Passed, None));

        for (step, why, said) in [(None, Why::NotLoaded, "start its server"), (None, Why::Already, "prove nothing"), (Some(1), Why::Closed, "was closed")] {
            let mut l = new(9);
            let n = l.check_now();
            assert_eq!(l.checked(n, played(step, why, &[]), false), None);
            assert!(l.state == State::Failed && l.error.unwrap().contains(said), "{said}");
        }
        // Its server is down: no other model.
        let mut l = Loop { relay: vec![super::Step { provider_id: 1, model: "b".into() }], ..new(9) };
        let n = l.check_now();
        assert!(l.checked(n, played(Some(2), Why::Missing, &["x"]), false).is_some());
        for i in 0..3 {
            let n = l.check_now();
            assert_eq!(l.checked(n, played(None, Why::NotLoaded, &[]), false).is_some(), i < 2);
        }
        assert!(l.state == State::Stuck && l.taken == 0);
        let mut l = new(9);
        for i in 0..3 {
            let n = l.check_now();
            assert_eq!(l.checked(n, played(Some(2), Why::Missing, &["x"]), false).is_some(), i < 2);
        }
        assert_eq!(l.state, State::Stuck);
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
        assert_ne!(signature(&ran(1, "expected 3 got 4")), signature(&ran(1, "expected 3 got 5")));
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
        let with = |session, max, relay| start(&st, session, max, &Chosen { command: true, page_tests: vec![] }, relay, texts()).map_err(|e| e.to_string());
        let begin = |session, max| with(session, max, vec![]);
        assert!(begin(1, 5).unwrap_err().contains("No check command"));
        checks::set(db, 1, Some(Check { command: "npm test".into(), timeout_s: 60 })).unwrap();
        assert!(begin(1, 0).unwrap_err().contains("From 1 to 20"));
        assert!(begin(2, 5).is_err());
        let l = begin(1, 5).unwrap();
        sql("INSERT INTO projects (id, name, path) VALUES (2, 'q', 'C:/q');
             INSERT INTO page_tests (id, project_id, name, address, steps, expected) VALUES (1, 1, 'a', 'http://a/', '[]', '[]'), (2, 2, 'b', 'http://a/', '[]', '[]')");
        let page = |page_tests: &[i64]| start(&st, 1, 5, &Chosen { command: false, page_tests: page_tests.to_vec() }, vec![], texts()).map_err(|e| e.to_string());
        assert!(page(&[]).unwrap_err().contains("Choose what") && page(&[2]).unwrap_err().contains("another project") && page(&[9]).is_err());
        let only = page(&[1]).unwrap();
        assert!(only.check.is_none() && only.page_tests.len() == 1 && only.find_tests_changed(db).unwrap().is_empty());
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
        let input = providers::ProviderInput { id: None, kind: providers::ProviderKind::Openai, name: "far".into(), base_url: "https://models.example.com/v1".into(), enabled: true, max_parallel: None };
        let far = providers::upsert(&st.config, &input).unwrap().id;
        with(1, 5, vec![step(far, "b")]).unwrap();
        projects::set_local_only(db, 1, true).unwrap();
        assert!(with(1, 5, vec![step(far, "b")]).unwrap_err().contains("only uses local models"));
        with(1, 5, vec![step(on, "b")]).unwrap();
        sql(
            "INSERT INTO messages (id, session_id, role, content, status) VALUES (1, 1, 'assistant', '', 'done');
             INSERT INTO tool_calls (id, session_id, message_id, call_id, tool, args, status) VALUES (1, 1, 1, 'a', 'write_file', '{}', 'done'), (2, 1, 1, 'b', 'write_file', '{}', 'done'),
                 (3, 1, 1, 'c', 'write_file', '{}', 'denied'), (4, 1, 1, 'd', 'write_file', '{}', 'done'), (5, 1, 1, 'e', 'run_command', '{}', 'error');
             INSERT INTO file_changes (tool_call_id, path, after_text) VALUES (1, 'src/a.ts', ''), (2, 'src/a.test.ts', ''), (3, 'src/refused.test.ts', ''), (4, 'scripts/verify.js', '');
             INSERT INTO call_files (tool_call_id, path, kind, kept) VALUES (5, 'src/b.test.ts', 'changed', 0);",
        );
        assert_eq!(l.find_tests_changed(db).unwrap(), ["src/a.test.ts", "src/b.test.ts"]);
        let l = Loop { check: Some(Check { command: "node ./scripts/Verify.js".into(), timeout_s: 60 }), ..l };
        assert_eq!(l.find_tests_changed(db).unwrap(), ["scripts/verify.js", "src/a.test.ts", "src/b.test.ts"]);
        sql("UPDATE sessions SET permission_level = 'readonly' WHERE id = 1");
        assert!(begin(1, 5).unwrap_err().contains("only read"));
    }
}
