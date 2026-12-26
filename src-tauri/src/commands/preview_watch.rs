//! What the preview gives of its page besides the page: a capture, and the errors of its
//! console. Both come from the developer tools protocol of WebView2: nothing is added to the
//! page, and what it wrote is only data.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use kryn_core::web_preview::{Dialog, Frame};
use serde::Serialize;
use serde_json::Value;

/// Errors kept: the first ones, as the others often follow from them.
const MAX_ERRORS: usize = 20;
const MAX_TEXT: usize = 1500;
const MAX_PLACE: usize = 300;
/// Longest event read, in bytes.
const MAX_EVENT: usize = 1024 * 1024;
/// A module just replaced may already have failed again when the server says it is replaced.
const FRESH: Duration = Duration::from_secs(2);
/// What the development servers write once a change of the code is in the page.
const REPLACED: [&str; 4] = ["[vite] hot updated", "[HMR] Updated modules", "[HMR] App is up to date", "[Fast Refresh] done"];
const SOURCES: &str = include_str!("preview_sources.js");

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PageError {
    text: String,
    /// Address, line and column; empty when unknown or already in the text.
    place: String,
    times: usize,
    /// Of the protocol: empty for the page, else that of a frame of another site.
    #[serde(skip)]
    session: String,
    #[serde(skip)]
    last: Instant,
}

/// Errors since the page was loaded, or its code replaced.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct PageErrors {
    errors: Vec<PageError>,
    /// Those not kept.
    more: usize,
}

pub type Watched = Arc<Mutex<PageErrors>>;

/// Documents of the page and of its frames, and what it asks the user.
#[derive(Debug, Default)]
pub struct Live {
    pub frames: Vec<Frame>,
    pub dialog: Option<Dialog>,
    /// When the page was last kept, though it was about to be left.
    pub stayed: Option<Instant>,
}

/// Number of the last dialog, whatever the page: an answer is for one of them only.
static DIALOGS: AtomicU64 = AtomicU64::new(0);

pub type LiveNow = Arc<Mutex<Live>>;

/// Documents kept: a page may make frames without end.
const MAX_FRAMES: usize = 200;

impl Live {
    fn event(&mut self, name: &str, session: &str, v: &Value) {
        let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
        match name {
            CREATED if v["context"]["auxData"]["isDefault"] == true && self.frames.len() < MAX_FRAMES => {
                let (context, origin) = (text(&v["context"]["uniqueId"]), text(&v["context"]["origin"]));
                self.frames.push(Frame { session: session.into(), context, origin });
            }
            DESTROYED => self.frames.retain(|f| f.context != v["executionContextUniqueId"].as_str().unwrap_or_default()),
            CLEARED => {
                self.frames.retain(|f| f.session != session);
                if session.is_empty() {
                    self.dialog = None;
                }
            }
            DETACHED => {
                let gone = v["sessionId"].as_str().unwrap_or_default();
                self.frames.retain(|f| f.session != gone);
                self.dialog.take_if(|d| !d.session.is_empty() && d.session == gone);
            }
            // The page and its frames may both say it.
            OPENING if self.dialog.is_none() => {
                let cut = |v: &Value| cut(v.as_str().unwrap_or_default(), MAX_TEXT);
                self.dialog = Some(Dialog {
                    id: DIALOGS.fetch_add(1, Ordering::Relaxed) + 1,
                    session: session.into(),
                    kind: text(&v["type"]),
                    message: cut(&v["message"]),
                    default: cut(&v["defaultPrompt"]),
                    address: text(&v["url"]),
                });
            }
            CLOSED => {
                let kept = self.dialog.take().is_some_and(|d| d.kind == "beforeunload") && v["result"] == false;
                self.stayed = kept.then(Instant::now).or(self.stayed);
            }
            _ => {}
        }
    }
}

impl PageErrors {
    pub fn count(&self) -> usize {
        self.errors.len() + self.more
    }

    /// For an agent, as `errorsMessage` of the interface.
    pub fn text(&self) -> String {
        let line = |e: &PageError| {
            let times = if e.times > 1 { format!("({} times) ", e.times) } else { String::new() };
            let place = if e.place.is_empty() { String::new() } else { format!("\n    at {}", e.place) };
            format!("- {times}{}{place}", e.text)
        };
        let more = (self.more > 0).then(|| format!("- {} more", self.more));
        self.errors.iter().map(line).chain(more).collect::<Vec<_>>().join("\n")
    }

    fn add(&mut self, session: &str, text: String, place: String) {
        let last = Instant::now();
        if let Some(same) = self.errors.iter_mut().find(|e| e.text == text && e.place == place && e.session == session) {
            same.times += 1;
            same.last = last;
        } else if self.errors.len() < MAX_ERRORS {
            self.errors.push(PageError { text, place, times: 1, session: session.into(), last });
        } else {
            self.more += 1;
        }
    }

    /// Where errors come from: the page, frames.
    pub fn sessions(&self) -> Vec<String> {
        let mut all: Vec<_> = self.errors.iter().map(|e| e.session.clone()).collect();
        all.sort();
        all.dedup();
        all
    }

    fn texts(&mut self, session: &str) -> impl Iterator<Item = &mut String> {
        self.errors.iter_mut().filter(move |e| e.session == session).flat_map(|e| [&mut e.text, &mut e.place])
    }

    /// Parameters of `Runtime.evaluate` that find the source files; see `located`.
    pub fn locate(&mut self, session: &str) -> String {
        let texts: Vec<_> = self.texts(session).map(|t| t.clone()).collect();
        let expression = format!("({SOURCES})({})", serde_json::json!(texts));
        serde_json::json!({ "expression": expression, "awaitPromise": true, "returnByValue": true }).to_string()
    }

    /// The answer comes from the page: nothing changes if it is not as many texts.
    pub fn located(&mut self, session: &str, answer: &str) {
        let v: Value = serde_json::from_str(answer).unwrap_or_default();
        let new: Option<Vec<&str>> = v["result"]["value"].as_array().and_then(|a| a.iter().map(Value::as_str).collect());
        if let Some(new) = new.filter(|n| n.len() == self.texts(session).count()) {
            self.texts(session).zip(new).for_each(|(t, n)| *t = cut(n, MAX_TEXT));
        }
    }

    fn event(&mut self, name: &str, session: &str, json: &str) {
        if name == CONSOLE && json.len() <= MAX_EVENT && REPLACED.iter().any(|r| json.contains(r.split(' ').next().unwrap_or(r))) {
            let said = serde_json::from_str::<Value>(json).ok().and_then(|v| v["args"].as_array().map(|a| joined(a))).unwrap_or_default();
            if REPLACED.iter().any(|r| said.starts_with(r)) {
                self.errors.retain(|e| e.last.elapsed() < FRESH);
                self.more = 0;
                return;
            }
        }
        // Most messages of a console are not errors: they are not even parsed.
        let wanted = name != CONSOLE || json.contains("\"error\"") || json.contains("\"assert\"");
        if name == CLEARED {
            // A frame that changes says it too.
            if session.is_empty() {
                *self = Self::default();
            }
        } else if wanted
            && json.len() <= MAX_EVENT
            && let Some((text, place)) = serde_json::from_str(json).ok().and_then(|v| read(name, &v))
        {
            self.add(session, text, place);
        }
    }
}

const CONSOLE: &str = "Runtime.consoleAPICalled";
const THROWN: &str = "Runtime.exceptionThrown";
/// Another page: said before anything of it.
const CLEARED: &str = "Runtime.executionContextsCleared";
/// What the browser says itself: a file not found, a request refused…
const LOGGED: &str = "Log.entryAdded";
/// A frame of another site: it has its own process, and its own events.
const ATTACHED: &str = "Target.attachedToTarget";
const DETACHED: &str = "Target.detachedFromTarget";
/// A document can run scripts, or no longer.
const CREATED: &str = "Runtime.executionContextCreated";
const DESTROYED: &str = "Runtime.executionContextDestroyed";
/// `alert`, `confirm`, `prompt`: the browser shows them all the same.
const OPENING: &str = "Page.javascriptDialogOpening";
const CLOSED: &str = "Page.javascriptDialogClosed";

fn cut(s: &str, max: usize) -> String {
    let mut out: String = s.chars().take(max).collect();
    if out.len() < s.len() {
        out.push('…');
    }
    out
}

/// Lines and columns start at 0 in the protocol.
fn place(at: &Value) -> String {
    let url = at["url"].as_str().unwrap_or_default();
    if url.is_empty() {
        return String::new();
    }
    let n = |k: &str| at[k].as_u64().map(|n| format!(":{}", n + 1)).unwrap_or_default();
    let line = n("lineNumber");
    let column = if line.is_empty() { String::new() } else { n("columnNumber") };
    format!("{}{line}{column}", cut(url, MAX_PLACE))
}

/// The first properties of an object or of a list, as WebView2 sums them up.
fn summary(arg: &Value) -> Option<String> {
    let preview = &arg["preview"];
    let list = arg["subtype"] == "array";
    if !list && arg["className"] != "Object" {
        return None;
    }
    let mut parts: Vec<String> = preview["properties"]
        .as_array()?
        .iter()
        .map(|p| {
            let value = p["value"].as_str().or(p["type"].as_str()).unwrap_or_default();
            if list { value.into() } else { format!("{}: {value}", p["name"].as_str().unwrap_or_default()) }
        })
        .collect();
    if preview["overflow"] == true {
        parts.push("…".into());
    }
    let parts = parts.join(", ");
    Some(if list { format!("[{parts}]") } else { format!("{{{parts}}}") })
}

fn shown(arg: &Value) -> String {
    if let Some(summary) = summary(arg) {
        return summary;
    }
    match &arg["value"] {
        Value::String(s) => s.clone(),
        Value::Null => ["description", "unserializableValue", "type"].iter().find_map(|k| arg[k].as_str()).unwrap_or_default().into(),
        v => v.to_string(),
    }
}

/// As a console writes them: `%s` and the like in the first text take the next values.
fn joined(args: &[Value]) -> String {
    let mut rest = args.iter();
    let mut out = String::new();
    if let Some(format) = args.first().and_then(|a| a["value"].as_str()) {
        rest.next();
        let mut chars = format.chars().peekable();
        while let Some(c) = chars.next() {
            match chars.peek() {
                Some('%') if c == '%' => {
                    chars.next();
                    out.push('%');
                }
                Some(&k) if c == '%' && "sdifoOc".contains(k) && rest.len() > 0 => {
                    chars.next();
                    let value = rest.next().map(shown).unwrap_or_default();
                    // `%c` is only a style.
                    if k != 'c' {
                        out.push_str(&value);
                    }
                }
                _ => out.push(c),
            }
        }
    }
    for a in rest {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&shown(a));
    }
    out
}

/// The text and the place of an error; `None` if it is not one.
fn read(name: &str, v: &Value) -> Option<(String, String)> {
    let (text, at) = match name {
        CONSOLE => {
            let text = joined(v["args"].as_array()?);
            let text = match v["type"].as_str()? {
                "error" => text,
                "assert" => format!("Assertion failed: {text}"),
                _ => return None,
            };
            (text, place(&v["stackTrace"]["callFrames"][0]))
        }
        THROWN => {
            let d = &v["exceptionDetails"];
            let what = &d["exception"];
            let start = d["text"].as_str().unwrap_or("Uncaught");
            let text = if what.is_object() { format!("{start} {}", shown(what)) } else { start.into() };
            (text, place(d))
        }
        LOGGED => {
            let e = &v["entry"];
            if e["level"] != "error" {
                return None;
            }
            // Asked by `preview_sources.js` or by the browser itself, not by the page.
            if e["url"].as_str().is_some_and(|u| u.ends_with(".map") || u.ends_with("/favicon.ico")) {
                return None;
            }
            (e["text"].as_str()?.into(), place(e))
        }
        _ => return None,
    };
    let text = text.trim();
    // The stack of an error says it already.
    let place = if text.contains("\n    at ") { String::new() } else { at };
    (!text.is_empty()).then(|| (cut(text, MAX_TEXT), place))
}

#[cfg(windows)]
mod protocol {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2, ICoreWebView2DevToolsProtocolEventReceivedEventArgs2, ICoreWebView2_11,
    };
    use webview2_com::{
        take_pwstr, CallDevToolsProtocolMethodCompletedHandler, CoTaskMemPWSTR, DevToolsProtocolEventReceivedEventHandler,
    };
    use serde_json::Value;
    use windows_core::{Interface, PWSTR};
    use wry::{WebView, WebViewExtWindows};

    use super::{LiveNow, Watched, ATTACHED, CLEARED, CLOSED, CONSOLE, CREATED, DESTROYED, DETACHED, LOGGED, MAX_EVENT, OPENING, THROWN};

    type Outcome = Result<(), String>;

    /// `session`: empty for the page itself.
    fn call(page: &ICoreWebView2, session: &str, method: &str, params: &str, done: impl FnOnce(Result<String, String>) + 'static) -> Outcome {
        let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |code, json| {
            done(code.map(|()| json).map_err(|e| e.to_string()));
            Ok(())
        }));
        let texts = [method, params, session].map(CoTaskMemPWSTR::from);
        let [method, params, id] = texts.each_ref().map(|t| *t.as_ref().as_pcwstr());
        // SAFETY: on the main thread, as all that uses the view; the texts live until the end
        // of the call, which copies them.
        unsafe {
            if session.is_empty() {
                page.CallDevToolsProtocolMethod(method, params, &handler)
            } else {
                page.cast::<ICoreWebView2_11>().and_then(|p| p.CallDevToolsProtocolMethodForSession(id, method, params, &handler))
            }
        }
        .map_err(|e| e.to_string())
    }

    /// Asks for the events of the page, or of a frame, and for its frames of other sites.
    fn listen(page: &ICoreWebView2, session: &str) -> Outcome {
        call(page, session, "Runtime.enable", "{}", |_| ())?;
        call(page, session, "Log.enable", "{}", |_| ())?;
        call(page, session, "Page.enable", "{}", |_| ())?;
        let frames = r#"{"autoAttach":true,"waitForDebuggerOnStart":false,"flatten":true}"#;
        call(page, session, "Target.setAutoAttach", frames, |_| ())
    }

    /// To call before the first page.
    pub fn watch(view: &WebView, errors: &Watched, live: &LiveNow) -> Outcome {
        let page = view.webview();
        for name in [CONSOLE, THROWN, CLEARED, LOGGED, ATTACHED, DETACHED, CREATED, DESTROYED, OPENING, CLOSED] {
            let (errors, live) = (errors.clone(), live.clone());
            let handler = DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |page, args| {
                let (Some(page), Some(args)) = (page, args) else { return Ok(()) };
                let (mut json, mut session) = (PWSTR::null(), PWSTR::null());
                // SAFETY: writes the address of a text that is ours to free: `take_pwstr` does.
                unsafe { args.ParameterObjectAsJson(&mut json)? };
                let json = take_pwstr(json);
                if name == ATTACHED {
                    let v: Value = serde_json::from_str(&json).unwrap_or_default();
                    if let (Some("iframe"), Some(frame)) = (v["targetInfo"]["type"].as_str(), v["sessionId"].as_str()) {
                        let _ = listen(&page, frame);
                    }
                    return Ok(());
                }
                // SAFETY: the same. Not known by an old WebView2, which has no frame either.
                if let Ok(args) = args.cast::<ICoreWebView2DevToolsProtocolEventReceivedEventArgs2>() {
                    unsafe { args.SessionId(&mut session)? };
                }
                let session = take_pwstr(session);
                if ![CONSOLE, THROWN, LOGGED].contains(&name)
                    && json.len() <= MAX_EVENT
                    && let Ok(mut live) = live.lock()
                {
                    live.event(name, &session, &serde_json::from_str(&json).unwrap_or_default());
                }
                if [CONSOLE, THROWN, LOGGED, CLEARED].contains(&name)
                    && let Ok(mut errors) = errors.lock()
                {
                    errors.event(name, &session, &json);
                }
                Ok(())
            }));
            let event = CoTaskMemPWSTR::from(name);
            let mut token = 0;
            // SAFETY: as in `call`. The handler lives as long as the view, which counts it.
            unsafe {
                page.GetDevToolsProtocolEventReceiver(*event.as_ref().as_pcwstr())
                    .and_then(|r| r.add_DevToolsProtocolEventReceived(&handler, &mut token))
            }
            .map_err(|e| e.to_string())?;
        }
        listen(&page, "")
    }

    /// What is seen of the page: `{ "data": base64 }`.
    pub fn capture(view: &WebView, params: &str, done: impl FnOnce(Result<String, String>) + 'static) -> Outcome {
        call(&view.webview(), "", "Page.captureScreenshot", params, done)
    }

    pub fn evaluate(view: &WebView, session: &str, params: &str, done: impl FnOnce(Result<String, String>) + 'static) -> Outcome {
        call(&view.webview(), session, "Runtime.evaluate", params, done)
    }

    /// Any other method, such as those for a file field or a dialog.
    pub fn ask(view: &WebView, session: &str, method: &str, params: &str, done: impl FnOnce(Result<String, String>) + 'static) -> Outcome {
        call(&view.webview(), session, method, params, done)
    }
}

#[cfg(not(windows))]
mod protocol {
    use wry::WebView;

    use super::{LiveNow, Watched};

    pub fn watch(_: &WebView, _: &Watched, _: &LiveNow) -> Result<(), String> {
        Ok(())
    }

    pub fn capture(_: &WebView, _: &str, _: impl FnOnce(Result<String, String>) + 'static) -> Result<(), String> {
        Err("only on Windows".into())
    }

    pub fn evaluate(_: &WebView, _: &str, _: &str, _: impl FnOnce(Result<String, String>) + 'static) -> Result<(), String> {
        Err("only on Windows".into())
    }

    pub fn ask(_: &WebView, _: &str, _: &str, _: &str, _: impl FnOnce(Result<String, String>) + 'static) -> Result<(), String> {
        Err("only on Windows".into())
    }
}

pub use protocol::{ask, capture, evaluate, watch};

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn after(events: &[(&str, Value)]) -> PageErrors {
        let mut e = PageErrors::default();
        for (name, v) in events {
            e.event(name, "", &v.to_string());
        }
        e
    }

    fn console(kind: &str, args: Value) -> (&'static str, Value) {
        let frame = json!({ "url": "http://localhost:5173/a.js", "lineNumber": 4, "columnNumber": 9 });
        (CONSOLE, json!({ "type": kind, "args": args, "stackTrace": { "callFrames": [frame] } }))
    }

    #[test]
    fn errors_only_with_their_place() {
        let text = |s: &str| json!([{ "type": "string", "value": s }]);
        let e = after(&[
            console("log", text("\"error\"")),
            console("warning", text("old")),
            console("error", text("broken")),
            console("error", text("broken")),
            console("assert", text("one")),
            (THROWN, json!({ "exceptionDetails": { "text": "Uncaught", "url": "http://a/b.js", "lineNumber": 0, "columnNumber": 1,
                "exception": { "type": "object", "subtype": "error", "description": "TypeError: x\n    at f (http://a/b.js:1:2)" } } })),
            (THROWN, json!({ "exceptionDetails": { "text": "Uncaught (in promise)", "exception": { "type": "string", "value": "no" } } })),
            (LOGGED, json!({ "entry": { "level": "error", "text": "404 (Not Found)", "url": "http://a/x.png" } })),
            (LOGGED, json!({ "entry": { "level": "warning", "text": "cookie" } })),
            (LOGGED, json!({ "entry": { "level": "error", "text": "404", "url": "http://a/a.js.map" } })),
            (LOGGED, json!({ "entry": { "level": "error", "text": "404", "url": "http://a/favicon.ico" } })),
        ]);
        let got: Vec<_> = e.errors.iter().map(|e| (e.text.as_str(), e.place.as_str(), e.times)).collect();
        assert_eq!(
            got,
            [
                ("broken", "http://localhost:5173/a.js:5:10", 2),
                ("Assertion failed: one", "http://localhost:5173/a.js:5:10", 1),
                ("Uncaught TypeError: x\n    at f (http://a/b.js:1:2)", "", 1),
                ("Uncaught (in promise) no", "", 1),
                ("404 (Not Found)", "http://a/x.png", 1),
            ]
        );
    }

    #[test]
    fn frames_and_the_dialog_that_waits() {
        let mut live = Live::default();
        let made = |id: &str, main: bool| json!({ "context": { "uniqueId": id, "origin": "http://a", "auxData": { "isDefault": main } } });
        for (session, id, main) in [("", "1", true), ("", "2", true), ("", "3", false), ("S", "4", true)] {
            live.event(CREATED, session, &made(id, main));
        }
        let ids = |l: &Live| l.frames.iter().map(|f| f.context.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&live), ["1", "2", "4"]);
        live.event(DESTROYED, "", &json!({ "executionContextUniqueId": "2" }));
        let ask = json!({ "type": "confirm", "message": "Sure?", "url": "http://a/", "defaultPrompt": "" });
        live.event(OPENING, "S", &ask);
        let first = live.dialog.as_ref().unwrap().id;
        live.event(OPENING, "", &ask);
        assert_eq!(live.dialog.as_ref().map(|d| (d.id, d.session.as_str())), Some((first, "S")));
        live.event(DETACHED, "", &json!({ "sessionId": "S" }));
        assert!(live.dialog.is_none() && ids(&live) == ["1"]);
        live.event(OPENING, "", &ask);
        assert!(live.dialog.as_ref().unwrap().id > first);
        live.event(CLOSED, "", &json!({ "result": false }));
        assert!(live.dialog.is_none() && live.stayed.is_none());
        for (result, stayed) in [(true, false), (false, true)] {
            live.event(OPENING, "", &json!({ "type": "beforeunload", "message": "", "url": "http://a/" }));
            live.event(CLOSED, "", &json!({ "result": result }));
            assert_eq!((live.dialog.is_none(), live.stayed.is_some()), (true, stayed));
        }
        live.event(CLEARED, "", &json!({}));
        assert!(live.frames.is_empty());
    }

    #[test]
    fn values_take_their_place_in_the_text() {
        let s = |v: &str| json!({ "type": "string", "value": v });
        let list = [s("%cWarning: %s has 100%% of %d%s"), s("color: red"), s("App"), json!({ "type": "number", "value": 3 })];
        assert_eq!(joined(&list), "Warning: App has 100% of 3%s");
        let mixed = [json!({ "type": "object", "description": "Error: a" }), json!({ "type": "undefined" }), s("%s"), json!({ "type": "boolean", "value": true })];
        assert_eq!(joined(&mixed), "Error: a undefined %s true");
        assert_eq!(joined(&[]), "");
        let object = json!({ "type": "object", "className": "Object", "description": "Object", "preview": { "overflow": true,
            "properties": [{ "name": "status", "type": "number", "value": "500" }, { "name": "f", "type": "function" }] } });
        let array = json!({ "type": "object", "subtype": "array", "className": "Array", "description": "Array(1)", "preview": { "overflow": false,
            "properties": [{ "name": "0", "type": "string", "value": "a" }] } });
        assert_eq!(joined(&[s("failed"), object, array]), "failed {status: 500, f: function, …} [a]");
    }

    #[test]
    fn another_page_starts_from_nothing_and_a_loop_does_not_fill_the_memory() {
        let one = |n: usize| console("error", json!([{ "type": "string", "value": format!("{n}{}", "é".repeat(5000)) }]));
        let mut e = after(&(0..100).map(one).collect::<Vec<_>>());
        assert_eq!((e.errors.len(), e.more, e.count()), (MAX_ERRORS, 80, 100));
        assert_eq!(e.errors[0].text.chars().count(), MAX_TEXT + 1);
        e.event(CLEARED, "FRAME", "{}");
        assert_eq!(e.count(), 100);
        e.event(CLEARED, "", "{}");
        assert_eq!(e, PageErrors::default());
        for bad in ["", "null", "{}", "{\"type\":\"error\"}", "{\"type\":\"error\",\"args\":[]}"] {
            for name in [CONSOLE, THROWN, LOGGED] {
                e.event(name, "", bad);
            }
        }
        assert!(e.errors.iter().all(|e| e.text == "Uncaught"), "{e:?}");
    }

    #[test]
    fn code_replaced_forgets_the_old_errors() {
        let text = |s: &str| json!([{ "type": "string", "value": s }]);
        let vite = |s: &str| console("debug", json!([{ "type": "string", "value": "[vite]" }, { "type": "string", "value": s }]));
        let updates = [vite("hot updated: /src/App.tsx"), console("log", text("[Fast Refresh] done in 90ms")), console("log", text("[HMR] Updated modules:"))];
        for (name, v) in updates {
            let mut e = after(&[console("error", text("old")), console("error", text("new"))]);
            e.errors[0].last = Instant::now().checked_sub(FRESH * 2).unwrap();
            for (other, v) in [vite("css hot updated: /a.css"), console("log", text("say [HMR] Updated modules:"))] {
                e.event(other, "", &v.to_string());
            }
            assert_eq!(e.count(), 2);
            e.event(name, "", &v.to_string());
            assert_eq!(e.errors.iter().map(|e| e.text.as_str()).collect::<Vec<_>>(), ["new"]);
        }
    }

    #[test]
    fn sources_replace_the_places_of_their_frame_only() {
        let mut e = PageErrors::default();
        e.add("", "a".into(), "http://a/a.js:1:2".into());
        e.add("F", "a".into(), "http://a/a.js:1:2".into());
        assert_eq!((e.count(), e.sessions()), (2, vec![String::new(), "F".into()]));
        assert!(e.locate("F").contains("http://a/a.js:1:2"));
        for bad in ["", "{}", r#"{"result":{"value":["one"]}}"#, r#"{"result":{"value":["one",2]}}"#] {
            let before = e.clone();
            e.located("F", bad);
            assert_eq!(e, before);
        }
        e.located("F", &json!({ "result": { "value": ["a", "src/a.ts:3:4"] } }).to_string());
        assert_eq!((e.errors[0].place.as_str(), e.errors[1].place.as_str()), ("http://a/a.js:1:2", "src/a.ts:3:4"));
    }
}
