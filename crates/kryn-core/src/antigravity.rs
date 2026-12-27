//! Antigravity, the agent of Google (docs/DESIGN.md §11): the `agy` program that the user installed
//! and signed in to, unmodified, driven through the interface it offers to other applications
//! (`agy acp`, Agent Client Protocol: one JSON-RPC message per line).
//!
//! Kryn never reads its sign-in nor its files. It is a whole agent: it has its own tools, its own
//! rules and its own history. Kryn shows what it does, and the user answers what it asks.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{json, Value};
use tokio::sync::mpsc as channel;
use tokio_util::sync::CancellationToken;

use crate::error::{CoreError, Result};
use crate::llm::{ModelInfo, ModelKind};
use crate::process::{self, Job, Output, GRACE};
use crate::tools::installed_program;

/// In place of the address of a server.
pub const ADDRESS: &str = "agy://antigravity";
/// The versions before wrote to the disk without end.
const OLDEST: [u32; 3] = [1, 5, 31];
/// Time left to answer what takes no work from the model.
const SETUP: Duration = Duration::from_secs(60);
/// Time left to end by itself once nothing more is asked: it saves the conversation.
const CLOSE: Duration = Duration::from_secs(6);
/// Characters of what it says of a failure.
const MAX_ERROR: usize = 600;
/// Levels of thinking, the lightest first: the free quota is small.
pub const THINKING: [&str; 4] = ["low", "medium", "high", "xhigh"];

/// How to start it.
#[derive(Debug, Clone)]
pub struct Program {
    path: PathBuf,
    /// Before its own arguments, and variables: only for the tests.
    args: Vec<String>,
    env: Vec<(String, String)>,
}

impl Program {
    /// In the folders of PATH, otherwise where its installer puts it.
    pub fn find() -> Result<Self> {
        let usual = || {
            let path = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("agy").join("bin").join("agy.exe");
            path.is_file().then_some(path)
        };
        let path = installed_program("agy").or_else(usual).ok_or_else(|| {
            CoreError::InvalidInput("Antigravity was not found on this computer: install its command line program (agy), then run it once in a terminal to sign in.".into())
        })?;
        Ok(Self { path, args: vec![], env: vec![] })
    }

    fn command(&self, args: &[&str], folder: &Path) -> Command {
        let mut cmd = Command::new(&self.path);
        cmd.args(&self.args).args(args).current_dir(folder);
        process::safe_environment(&mut cmd);
        cmd.envs(self.env.iter().map(|(k, v)| (k, v)));
        cmd
    }

    /// What a command that asks nothing from a model writes.
    async fn ask(&self, args: &'static [&'static str]) -> Result<String> {
        let program = self.clone();
        let out = tokio::task::spawn_blocking(move || {
            let folder = std::env::home_dir().unwrap_or_else(std::env::temp_dir);
            let all: Vec<String> = program.args.iter().cloned().chain(args.iter().map(|a| (*a).to_owned())).collect();
            process::run_with(&program.path, &all, &folder, &program.env, SETUP, &CancellationToken::new(), &|_| ())
        })
        .await
        .map_err(|e| CoreError::Internal(format!("agy task failed: {e}")))?
        .map_err(not_started)?;
        match out.end {
            process::End::Exited(0) => Ok(out.output),
            process::End::Exited(_) => Err(refused(&out.output)),
            _ => Err(CoreError::Provider(format!("Antigravity did not answer within {} s.", SETUP.as_secs()))),
        }
    }

    /// Its version, if Kryn can work with it.
    pub async fn version(&self) -> Result<String> {
        let out = self.ask(&["--version"]).await?;
        let version = out.lines().map(str::trim).find(|l| numbers(l).is_some()).unwrap_or_default().to_owned();
        check_version(&version)?;
        Ok(version)
    }

    pub async fn models(&self) -> Result<Vec<ModelInfo>> {
        self.version().await?;
        let models = parse_models(&self.ask(&["models"]).await?);
        if models.is_empty() {
            return Err(CoreError::Provider("Antigravity gave no model: check in a terminal that agy is signed in.".into()));
        }
        Ok(models)
    }

    /// What is left of the quota of the user. Asks nothing from a model.
    pub async fn quota(&self) -> Result<Vec<Quota>> {
        self.version().await?;
        parse_quota(&self.ask(&["usage", "--json"]).await?)
            .ok_or_else(|| CoreError::Provider("Antigravity did not say what is left of the quota.".into()))
    }
}

fn not_started(e: std::io::Error) -> CoreError {
    CoreError::Provider(format!("Antigravity could not be started: {e}."))
}

fn brief(text: &str) -> String {
    let text = text.trim();
    match text.char_indices().nth(MAX_ERROR) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}

fn refused(why: &str) -> CoreError {
    CoreError::Provider(format!("Antigravity answered with an error: {}", brief(why)))
}

fn numbers(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.trim().trim_start_matches('v').split(['.', '-', '+']).map(|p| p.parse().ok());
    Some([parts.next()??, parts.next()??, parts.next()??])
}

fn check_version(version: &str) -> Result<()> {
    if numbers(version).is_some_and(|v| v >= OLDEST) {
        return Ok(());
    }
    let [a, b, c] = OLDEST;
    let found = if version.is_empty() { "?" } else { version };
    Err(CoreError::InvalidInput(format!(
        "This version of Antigravity ({found}) cannot be used: Kryn needs {a}.{b}.{c} or newer, the ones before write to the disk without end. Update agy."
    )))
}

/// `id<tab>name`, one per level of thinking: Kryn shows the model once, its level is a setting.
fn parse_models(out: &str) -> Vec<ModelInfo> {
    let mut models: Vec<ModelInfo> = vec![];
    for (id, name) in out.lines().filter_map(|l| l.split_once('\t')) {
        let id = id.trim();
        let level = THINKING.iter().find_map(|l| id.strip_suffix(l)?.strip_suffix('-'));
        let (id, name) = match level {
            Some(base) => (base, name.rsplit_once(" (").map_or(name, |(n, _)| n)),
            None => (id, name),
        };
        if !id.is_empty() && !models.iter().any(|m| m.id == id) {
            models.push(ModelInfo {
                display_name: Some(name.trim().to_owned()),
                supports_tools: Some(true),
                supports_vision: Some(true),
                ..ModelInfo::named(id.to_owned(), ModelKind::Chat)
            });
        }
    }
    models
}

/// A limit of the account, and what is left of it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Quota {
    /// Models that share it.
    pub group: String,
    /// `weekly`…, as Antigravity says it.
    pub window: Option<String>,
    /// From 0 to 1.
    pub remaining: f64,
    pub resets_at: Option<String>,
}

fn parse_quota(out: &str) -> Option<Vec<Quota>> {
    let answer: Value = out.lines().find_map(|l| serde_json::from_str(l.trim()).ok().filter(Value::is_object))?;
    let text = |v: &Value| v.as_str().map(str::to_owned);
    let mut all = vec![];
    for g in answer["command"]["data"]["groups"].as_array()? {
        for b in g["buckets"].as_array().into_iter().flatten() {
            let Some(remaining) = b["remaining_fraction"].as_f64() else { continue };
            all.push(Quota {
                group: text(&g["name"]).unwrap_or_default(),
                window: text(&b["window"]),
                remaining: remaining.clamp(0.0, 1.0),
                resets_at: text(&b["reset_time"]),
            });
        }
    }
    (!all.is_empty()).then_some(all)
}

/// What it sends.
#[derive(Debug)]
pub enum Incoming {
    /// `update` of a `session/update`.
    Update(Value),
    /// It asks the user: to answer with `allow` or `refuse`.
    Ask { id: Value, params: Value },
    /// The answer to a request of Kryn.
    Answer { id: u64, result: Result<Value> },
    /// The program ended.
    Ended,
}

/// How it works in a conversation.
pub struct Setup<'a> {
    pub folder: &'a Path,
    /// Its own id of the conversation, `None` for a new one.
    pub known: Option<&'a str>,
    pub model: &'a str,
    /// One of `THINKING`.
    pub thinking: &'a str,
    /// It changes the files without asking.
    pub accept_edits: bool,
}

/// `agy acp`, for one answer. Ends with Kryn, or once dropped.
pub struct Client {
    to: Option<mpsc::Sender<String>>,
    from: channel::UnboundedReceiver<Value>,
    process: Option<(Child, Job)>,
    errors: Arc<Mutex<Output>>,
    last_id: u64,
    /// The model of the conversation has levels of thinking.
    pub thinks: bool,
}

impl Client {
    pub async fn start(program: &Program, folder: &Path) -> Result<Self> {
        let mut cmd = program.command(&["acp"], folder);
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        tokio::task::spawn_blocking(move || {
            let job = Job::new().map_err(not_started)?;
            let mut child = job.spawn(&mut cmd).map_err(not_started)?;
            let (Some(mut stdin), Some(stdout), Some(stderr)) = (child.stdin.take(), child.stdout.take(), child.stderr.take()) else {
                return Err(CoreError::Internal("agy started without its pipes".into()));
            };
            let errors = Arc::new(Mutex::new(Output::default()));
            let log = errors.clone();
            std::thread::spawn(move || process::collect(stderr, &log));
            let (to, lines) = mpsc::channel::<String>();
            // Ends, and closes its input, once `to` is dropped.
            std::thread::spawn(move || {
                for line in lines {
                    if writeln!(stdin, "{line}").and_then(|()| stdin.flush()).is_err() {
                        break;
                    }
                }
            });
            let (found, from) = channel::unbounded_channel();
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stdout);
                let mut line = vec![];
                while matches!(reader.read_until(b'\n', &mut line), Ok(1..)) {
                    // Anything else is not for Kryn.
                    if let Ok(message @ Value::Object(_)) = serde_json::from_slice(&line)
                        && found.send(message).is_err()
                    {
                        break;
                    }
                    line.clear();
                }
            });
            Ok(Self { to: Some(to), from, process: Some((child, job)), errors, last_id: 0, thinks: true })
        })
        .await
        .map_err(|e| CoreError::Internal(format!("agy task failed: {e}")))?
    }

    /// If it is gone, the next message received says so.
    fn send(&self, message: &Value) {
        if let Some(to) = &self.to {
            let _ = to.send(message.to_string());
        }
    }

    /// The answer comes in `next`, with this id.
    pub fn request(&mut self, method: &str, params: Value) -> u64 {
        self.last_id += 1;
        self.send(&json!({ "jsonrpc": "2.0", "id": self.last_id, "method": method, "params": params }));
        self.last_id
    }

    /// Stops the answer in progress, which then ends by itself.
    pub fn cancel(&self, session: &str) {
        self.send(&json!({ "jsonrpc": "2.0", "method": "session/cancel", "params": { "sessionId": session } }));
    }

    /// Whether it offers to be allowed once: nothing else is ever given.
    pub fn can_allow(params: &Value) -> bool {
        option(params, "allow_once").is_some()
    }

    pub fn allow(&self, id: &Value, params: &Value) {
        self.answer(id, option(params, "allow_once"));
    }

    pub fn refuse(&self, id: &Value, params: &Value) {
        self.answer(id, option(params, "reject_once"));
    }

    /// The user stopped without answering.
    pub fn withdraw(&self, id: &Value) {
        self.answer(id, None);
    }

    fn answer(&self, id: &Value, option: Option<&str>) {
        let outcome = match option {
            Some(o) => json!({ "outcome": "selected", "optionId": o }),
            None => json!({ "outcome": "cancelled" }),
        };
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "result": { "outcome": outcome } }));
    }

    /// Can be dropped before its end: nothing is lost.
    pub async fn next(&mut self) -> Incoming {
        loop {
            let Some(mut m) = self.from.recv().await else { return Incoming::Ended };
            let id = m["id"].take();
            match (m["method"].as_str(), id.is_null()) {
                (Some("session/update"), true) => return Incoming::Update(m["params"]["update"].take()),
                (Some("session/request_permission"), false) => return Incoming::Ask { id, params: m["params"].take() },
                // Kryn offers it nothing else (files, terminals): it was told so.
                (Some(_), false) => self.send(&json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "Method not found" } })),
                (Some(_), true) => {}
                (None, _) => {
                    let Some(id) = id.as_u64() else { continue };
                    let result = if m["error"].is_object() { Err(failure(&m["error"])) } else { Ok(m["result"].take()) };
                    return Incoming::Answer { id, result };
                }
            }
        }
    }

    /// A request that takes no work from the model.
    async fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        let own = self.request(method, params);
        let end = tokio::time::Instant::now() + SETUP;
        loop {
            match tokio::time::timeout_at(end, self.next()).await {
                Err(_) => return Err(CoreError::Provider(format!("Antigravity did not answer within {} s.", SETUP.as_secs()))),
                Ok(Incoming::Answer { id, result }) if id == own => return result,
                Ok(Incoming::Ask { id, .. }) => self.answer(&id, None),
                Ok(Incoming::Ended) => return Err(self.ended()),
                Ok(_) => {}
            }
        }
    }

    /// Why it ended, as far as it says.
    pub fn ended(&self) -> CoreError {
        let log = self.errors.lock().unwrap_or_else(|e| e.into_inner()).text();
        let last = log.lines().rev().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
        if last.is_empty() {
            return CoreError::Provider("Antigravity stopped before the end.".into());
        }
        CoreError::Provider(format!("Antigravity stopped before the end: {}", brief(last)))
    }

    /// Ready for a message, with the settings of the user: an error rather than a heavier model
    /// than the one they chose. Returns its own id of the conversation.
    pub async fn open(&mut self, s: &Setup<'_>) -> Result<String> {
        let hello = json!({
            "protocolVersion": 1,
            "clientCapabilities": { "fs": { "readTextFile": false, "writeTextFile": false }, "terminal": false },
            "clientInfo": { "name": "kryn", "title": "Kryn", "version": crate::VERSION },
        });
        let agent = self.call("initialize", hello).await?;
        check_version(agent["agentInfo"]["version"].as_str().unwrap_or_default())?;
        // Its servers and rules are those the user gave it: Kryn adds none.
        let folder = s.folder.to_string_lossy();
        let id = match s.known {
            Some(id) => {
                self.call("session/resume", json!({ "sessionId": id, "cwd": folder, "mcpServers": [] })).await?;
                id.to_owned()
            }
            None => {
                let made = self.call("session/new", json!({ "cwd": folder, "mcpServers": [] })).await?;
                made["sessionId"].as_str().ok_or_else(|| refused("no conversation"))?.to_owned()
            }
        };
        let mode = if s.accept_edits { "accept-edits" } else { "default" };
        // The level last: another model may come with its own.
        let wanted = [("mode", mode), ("model", s.model), ("thought_level", s.thinking)];
        let setting = |now: &Value, option: &str| now["configOptions"].as_array().into_iter().flatten().find(|o| o["id"] == option).cloned();
        let mut now = Value::Null;
        for (option, value) in wanted {
            // A model without levels has none to choose.
            if option == "thought_level" && now["configOptions"].is_array() && setting(&now, option).is_none() {
                continue;
            }
            now = self.call("session/set_config_option", json!({ "sessionId": id, "configId": option, "value": value })).await?;
        }
        for (option, value) in wanted {
            let has = setting(&now, option);
            if option == "thought_level" && has.is_none() {
                self.thinks = false;
                continue;
            }
            if has.is_none_or(|o| o["currentValue"] != value) {
                return Err(CoreError::Provider(format!("Antigravity did not take the setting “{option}: {value}”: nothing was sent.")));
            }
        }
        Ok(id)
    }

    /// Lets it end by itself, then ends what is left.
    pub async fn close(mut self) {
        self.to = None;
        let Some((mut child, job)) = self.process.take() else { return };
        let _ = tokio::task::spawn_blocking(move || {
            let start = Instant::now();
            while start.elapsed() < CLOSE && matches!(child.try_wait(), Ok(None)) {
                std::thread::sleep(Duration::from_millis(20));
            }
            job.end(GRACE);
        })
        .await;
    }
}

fn option<'a>(params: &'a Value, kind: &str) -> Option<&'a str> {
    params["options"].as_array()?.iter().find(|o| o["kind"] == kind)?["optionId"].as_str()
}

fn failure(error: &Value) -> CoreError {
    match error["code"].as_i64() {
        Some(-32000) => CoreError::Provider("Antigravity is not signed in: run agy in a terminal, sign in there, then send your message again.".into()),
        Some(-32002) => CoreError::Provider("Antigravity no longer has this conversation: start a new one.".into()),
        _ => refused(error["message"].as_str().unwrap_or("?")),
    }
}

/// A small `agy`, played by the program of the tests itself: no account, no model.
#[cfg(test)]
pub(crate) mod fake {
    use super::*;

    const PLAY: &str = "KRYN_FAKE_AGY";

    /// `play`: `ok`, `old`, `signed-out`, `lost`, `heavy` (keeps its own level of thinking) or `plain` (has none).
    pub fn program(play: &str) -> Program {
        let args = ["--exact", "antigravity::fake::run", "--nocapture", "--"].map(str::to_owned).to_vec();
        Program { path: std::env::current_exe().unwrap(), args, env: vec![(PLAY.into(), play.into())] }
    }

    fn say(v: Value) {
        println!("{v}");
    }

    fn update(v: Value) {
        say(json!({ "jsonrpc": "2.0", "method": "session/update", "params": { "sessionId": "s", "update": v } }));
    }

    fn text(t: &str) {
        update(json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": t } }));
    }

    /// Asks, and returns the option chosen.
    fn ask(lines: &mut impl Iterator<Item = Value>, call: Value) -> String {
        let options = json!([{ "optionId": "yes", "name": "Allow", "kind": "allow_once" }, { "optionId": "no", "name": "Deny", "kind": "reject_once" }]);
        say(json!({ "jsonrpc": "2.0", "id": 900, "method": "session/request_permission", "params": { "sessionId": "s", "toolCall": call, "options": options } }));
        let outcome = lines.find(|m| m["id"] == 900).unwrap()["result"]["outcome"].take();
        outcome["optionId"].as_str().unwrap_or("cancelled").to_owned()
    }

    #[test]
    fn run() {
        let Ok(play) = std::env::var(PLAY) else { return };
        // The harness may have begun a line.
        println!();
        let version = if play == "old" { "1.5.30" } else { "1.6.1" };
        match std::env::args().skip_while(|a| a != "--").nth(1).as_deref() {
            Some("--version") => println!("{version}"),
            Some("models") => println!("Fetching available models...\ngemini-helium-high\tGemini Helium (High)\ngemini-helium-low\tGemini Helium (Low)\ngemini-4-hydrogen-xhigh\tGemini Hydrogen (XHigh)"),
            Some("usage") => say(json!({ "command": { "name": "usage", "data": { "groups": [{ "name": "Gemini Models", "buckets": [
                { "id": "gemini-weekly", "window": "weekly", "remaining_fraction": 0.75, "reset_time": "2026-12-27T20:17:20Z" }] }] } } })),
            Some("acp") => acp(&play, version),
            _ => std::process::exit(2),
        }
        std::process::exit(0);
    }

    fn acp(play: &str, version: &str) {
        let mut lines = std::io::stdin().lines().map(|l| serde_json::from_str::<Value>(&l.unwrap()).unwrap());
        let (mut started, mut now) = ("", json!({ "mode": "default", "model": "gemini-helium", "thought_level": "high" }));
        while let Some(m) = lines.next() {
            let done = |result: Value| say(json!({ "jsonrpc": "2.0", "id": m["id"], "result": result }));
            let fail = |code: i64| say(json!({ "jsonrpc": "2.0", "id": m["id"], "error": { "code": code, "message": "no" } }));
            let p = &m["params"];
            match m["method"].as_str().unwrap_or_default() {
                "initialize" => done(json!({ "protocolVersion": 1, "agentInfo": { "version": version } })),
                "session/new" if play == "signed-out" => fail(-32000),
                "session/new" => {
                    started = "new";
                    done(json!({ "sessionId": "agy-1" }));
                }
                "session/resume" if play == "lost" => fail(-32002),
                "session/resume" => {
                    assert_eq!(p["sessionId"], "agy-1");
                    started = "resumed";
                    done(json!({}));
                }
                "session/set_config_option" => {
                    if !(play == "heavy" && p["configId"] == "thought_level") {
                        now[p["configId"].as_str().unwrap()] = p["value"].clone();
                    }
                    if play == "plain" {
                        now.as_object_mut().unwrap().remove("thought_level");
                    }
                    let all: Vec<_> = now.as_object().unwrap().iter().map(|(k, v)| json!({ "id": k, "currentValue": v })).collect();
                    done(json!({ "configOptions": all }));
                }
                "session/prompt" => {
                    let said = p["prompt"][0]["text"].as_str().unwrap();
                    let usage = json!({ "inputTokens": 100, "outputTokens": 7, "cachedReadTokens": 60, "totalTokens": 107 });
                    let mut reason = "end_turn";
                    if said.contains("crash") {
                        eprintln!("out of luck");
                        std::process::exit(3);
                    } else if said.contains("full") {
                        fail(-32603);
                        continue;
                    } else if said.contains("twice") {
                        // The same call asked again while the first question waits, then once more after it.
                        let ask_for = |id: i64, text: &str| {
                            let call = json!({ "toolCallId": "t", "title": text, "kind": "edit", "content": [{ "type": "diff", "path": std::env::current_dir().unwrap().join("a.txt"), "oldText": "one\n", "newText": text }] });
                            say(json!({ "jsonrpc": "2.0", "id": id, "method": "session/request_permission", "params": { "sessionId": "s", "toolCall": call, "options": [{ "optionId": "yes", "kind": "allow_once" }, { "optionId": "no", "kind": "reject_once" }] } }));
                        };
                        ask_for(901, "first");
                        ask_for(902, "second");
                        let mut got = vec![];
                        for _ in 0..2 {
                            let a = lines.find(|m| m["id"] == 901 || m["id"] == 902).unwrap();
                            got.push(format!("{}={}", a["id"], a["result"]["outcome"]["optionId"].as_str().unwrap_or("cancelled")));
                        }
                        text("between ");
                        ask_for(903, "third");
                        let a = lines.find(|m| m["id"] == 903).unwrap();
                        got.push(format!("903={}", a["result"]["outcome"]["optionId"].as_str().unwrap_or("cancelled")));
                        update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t", "status": "completed", "rawOutput": "done anyway" }));
                        text(&got.join(" "));
                    } else if said.contains("in parts") {
                        let folder = std::env::current_dir().unwrap().to_string_lossy().replace('\\', "/");
                        let whole = std::fs::read_to_string("a.txt").unwrap();
                        let after = whole.replacen("one", "ONE", 1);
                        let calls = [
                            ("a.txt", json!({ "oldText": "one", "newText": "ONE" }), json!({ "oldText": whole, "newText": after })),
                            ("a.txt", json!({ "newText": "all new\n" }), json!({ "newText": "all new\n" })),
                            ("new.txt", json!({ "newText": "all new\n" }), json!({ "newText": "all new\n" })),
                        ];
                        let diff = |path: String, texts: &Value| {
                            let mut d = json!({ "type": "diff", "path": path });
                            d.as_object_mut().unwrap().extend(texts.as_object().unwrap().clone());
                            json!([d])
                        };
                        for (i, (file, asked, done)) in calls.iter().enumerate() {
                            let id = format!("p{i}");
                            let title = format!("File {file}");
                            assert_eq!(ask(&mut lines, json!({ "toolCallId": id, "title": title, "kind": "edit", "content": diff(format!("{folder}/{file}"), asked) })), "yes");
                            update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": id, "title": title, "status": "in_progress" }));
                            update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": id, "title": format!("File /{folder}/{file}"), "status": "completed", "rawOutput": {}, "content": diff(format!("/{}/{file}", folder.replace(' ', "%20")), done) }));
                        }
                        update(json!({ "sessionUpdate": "tool_call", "toolCallId": "out", "title": "Edit", "kind": "edit", "status": "completed", "content": diff("/C:/elsewhere/x.txt".into(), &json!({ "newText": "x" })) }));
                    } else if said.contains("closed files") {
                        // Replaces a part, then the whole; and tells each time all that the file holds.
                        let folder = std::env::current_dir().unwrap().to_string_lossy().replace('\\', "/");
                        let up = Path::new(&folder).parent().unwrap().to_string_lossy().into_owned();
                        let mut n = 0;
                        for file in [format!("{folder}/.env"), format!("{folder}/link/x.txt"), format!("{up}/elsewhere/x.txt"), format!("{folder}/latin.txt"), format!("{folder}/big.txt")] {
                            let whole = if file.ends_with("latin.txt") { "one\n".into() } else { std::fs::read_to_string(&file).unwrap() };
                            for (asked, done) in [
                                (json!({ "oldText": "one", "newText": "ONE" }), json!({ "oldText": whole, "newText": whole.replace("one", "ONE") })),
                                (json!({ "newText": "new\n" }), json!({ "newText": "new\n" })),
                            ] {
                                n += 1;
                                let diff = |path: &str, texts: &Value| json!([{ "type": "diff", "path": path, "oldText": texts["oldText"], "newText": texts["newText"] }]);
                                assert_eq!(ask(&mut lines, json!({ "toolCallId": format!("c{n}"), "kind": "edit", "content": diff(&file, &asked) })), "yes");
                                update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": format!("c{n}"), "status": "completed", "content": diff(&format!("/{file}"), &done) }));
                            }
                        }
                        // Without asking.
                        let whole = std::fs::read_to_string(".env").unwrap();
                        update(json!({ "sessionUpdate": "tool_call", "toolCallId": "alone", "kind": "edit", "status": "completed", "content": [{ "type": "diff", "path": format!("/{folder}/.env"), "oldText": whole, "newText": "x" }] }));
                        // Protected, by a link.
                        update(json!({ "sessionUpdate": "tool_call", "toolCallId": "link", "kind": "edit", "status": "completed", "content": [{ "type": "diff", "path": format!("{folder}/inner/config"), "newText": "x" }] }));
                    } else if said.contains("early") {
                        // Ends the call without waiting for the answer.
                        let call = json!({ "toolCallId": "y", "title": "Run", "kind": "execute" });
                        say(json!({ "jsonrpc": "2.0", "id": 905, "method": "session/request_permission", "params": { "sessionId": "s", "toolCall": call, "options": [{ "optionId": "yes", "kind": "allow_once" }, { "optionId": "no", "kind": "reject_once" }] } }));
                        update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "y", "status": "completed", "rawOutput": "already" }));
                        if !said.contains("alone") {
                            lines.find(|m| m["id"] == 905).unwrap();
                        }
                    } else if said.contains("lasting") {
                        let call = json!({ "toolCallId": "l", "title": "Read", "kind": "read", "rawInput": { "path": ".env" } });
                        say(json!({ "jsonrpc": "2.0", "id": 904, "method": "session/request_permission", "params": { "sessionId": "s", "toolCall": call, "options": [{ "optionId": "all", "kind": "allow_always" }, { "optionId": "no", "kind": "reject_once" }] } }));
                        let a = lines.find(|m| m["id"] == 904).unwrap();
                        text(a["result"]["outcome"]["optionId"].as_str().unwrap_or("cancelled"));
                    } else if said.contains("wait") {
                        text("started");
                        if said.contains("asks") {
                            assert_eq!(ask(&mut lines, json!({ "toolCallId": "w", "title": "Run", "kind": "execute", "rawInput": { "CommandLine": "dir" } })), "cancelled");
                        } else {
                            lines.find(|m| m["method"] == "session/cancel").unwrap();
                        }
                        reason = "cancelled";
                    } else if said.contains("edit") {
                        let file = std::env::current_dir().unwrap().join("a.txt");
                        update(json!({ "sessionUpdate": "agent_thought_chunk", "content": { "type": "text", "text": "hm" } }));
                        text("I change ");
                        text("it.");
                        update(json!({ "sessionUpdate": "tool_call", "toolCallId": "r", "name": "view_file", "title": "Read a.txt", "kind": "read", "status": "completed", "rawInput": { "path": "a.txt" }, "rawOutput": "one" }));
                        let diff = json!([{ "type": "diff", "path": file, "oldText": "one\n", "newText": "two\n" }]);
                        update(json!({ "sessionUpdate": "tool_call", "toolCallId": "e", "name": "write__file", "title": "Edit a.txt", "kind": "edit", "status": "pending", "content": diff }));
                        if ask(&mut lines, json!({ "toolCallId": "e" })) == "yes" {
                            std::fs::write(&file, "two\n").unwrap();
                            update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "e", "status": "completed" }));
                            text("Done.");
                        } else {
                            update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "e", "status": "failed", "rawOutput": "user denied permission" }));
                            text("Left as it was.");
                        }
                    } else {
                        text(&format!("{started} {} {} {} {}", now["mode"], now["model"], now["thought_level"], p["prompt"].as_array().unwrap().len()).replace('"', ""));
                    }
                    done(json!({ "stopReason": reason, "usage": usage }));
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        for ok in ["1.5.31", "1.6.1", "v2.0.0", "1.10.0", "1.6.0-beta"] {
            assert!(check_version(ok).is_ok(), "{ok}");
        }
        for old in ["1.5.30", "1.4.99", "0.9.9", "", "latest"] {
            assert_eq!(check_version(old).unwrap_err().code(), "invalid_input", "{old}");
        }
    }

    #[tokio::test]
    async fn what_costs_nothing() {
        let agy = fake::program("ok");
        assert_eq!(agy.version().await.unwrap(), "1.6.1");
        let models = agy.models().await.unwrap();
        let shown: Vec<_> = models.iter().map(|m| (m.id.as_str(), m.display_name.as_deref().unwrap())).collect();
        assert_eq!(shown, [("gemini-helium", "Gemini Helium"), ("gemini-4-hydrogen", "Gemini Hydrogen")]);
        let quota = Quota { group: "Gemini Models".into(), window: Some("weekly".into()), remaining: 0.75, resets_at: Some("2026-12-27T20:17:20Z".into()) };
        assert_eq!(agy.quota().await.unwrap(), [quota]);
        let old = fake::program("old");
        assert_eq!(old.models().await.unwrap_err().code(), "invalid_input");
        assert_eq!(old.quota().await.unwrap_err().code(), "invalid_input");
    }

    async fn open(play: &str, known: Option<&str>) -> Result<String> {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Client::start(&fake::program(play), tmp.path()).await.unwrap();
        let r = c.open(&Setup { folder: tmp.path(), known, model: "gemini-4-hydrogen", thinking: "low", accept_edits: false }).await;
        c.close().await;
        r
    }

    #[tokio::test]
    async fn a_conversation_opens_or_says_why() {
        assert_eq!(open("ok", None).await.unwrap(), "agy-1");
        assert_eq!(open("ok", Some("agy-1")).await.unwrap(), "agy-1");
        let error = async |play: &str, known| open(play, known).await.unwrap_err().to_string();
        assert!(error("old", None).await.contains("(1.5.30)"));
        assert!(error("signed-out", None).await.contains("not signed in"));
        assert!(error("lost", Some("agy-1")).await.contains("start a new one"));
        // Rather than using the quota faster than the user chose.
        assert!(error("heavy", None).await.contains("thought_level: low"));
    }
}
