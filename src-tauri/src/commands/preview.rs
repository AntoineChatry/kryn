//! Web preview: a page shown over a part of the window, next to the session.
//!
//! The page is made with `wry` itself and not as a view of Tauri, which would put its bridge
//! in it: here it has no way to call Kryn. It shares the WebView2 of the window, with a
//! private profile that is lost when it closes. What it answers is only data.

use std::cell::RefCell;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine;
use kryn_core::sessions::{self, AttachmentMeta, CancellationToken};
use kryn_core::web_preview::{Dialog, Frame, Seen, WebPage};
use kryn_core::{CoreError, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Manager, Url};
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::{NewWindowResponse, PageLoadEvent, Rect, WebView, WebViewBuilder};

use super::{attachments, page_tests};
use super::preview_watch::{self, LiveNow, PageErrors, Watched};
use crate::state::AppState;

const PICK: &str = include_str!("preview_pick.js");
/// Longest answer of the page about the element chosen; the script cuts well before.
const MAX_ANSWER: usize = 64 * 1024;
const ANSWER_WAIT: Duration = Duration::from_secs(2);
const CAPTURE_WAIT: Duration = Duration::from_secs(10);
/// The page asks its server for the source maps.
const SOURCES_WAIT: Duration = Duration::from_secs(5);
/// For an agent, a page loaded again: at most, then the time to be drawn by its scripts.
const LOAD_WAIT: Duration = Duration::from_secs(10);
/// After that, it is taken as given up: longer than what a step of a test waits.
const LEAVE_WAIT: Duration = Duration::from_secs(30);
const DRAW_WAIT: Duration = Duration::from_millis(700);
/// For a click that leads to another page to begin to load it.
const START_WAIT: Duration = Duration::from_millis(300);

/// Project of the page open.
static OPEN: Mutex<Option<i64>> = Mutex::new(None);

fn set_open(project: Option<i64>) {
    *OPEN.lock().unwrap_or_else(|e| e.into_inner()) = project;
}

struct Page {
    view: WebView,
    loading: Arc<AtomicBool>,
    /// Since when it goes to another page, whose server has not answered yet: this one is still shown.
    leaving: Arc<Mutex<Option<Instant>>>,
    title: Arc<Mutex<String>>,
    errors: Watched,
    live: LiveNow,
    /// Address asked last: the view has none until its first page.
    asked: String,
    /// False under a dialog of the interface, see `preview_place`.
    shown: bool,
}

impl Page {
    fn leave(&self, go: impl FnOnce(&WebView) -> wry::Result<()>) -> Result<()> {
        let set = |since| *self.leaving.lock().unwrap_or_else(|e| e.into_inner()) = since;
        set(Some(Instant::now()));
        go(&self.view).map_err(|e| {
            set(None);
            failed(e)
        })
    }
}

thread_local! {
    // A view belongs to the main thread.
    static PAGE: RefCell<Option<Page>> = const { RefCell::new(None) };
}

/// In the coordinates of the interface.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Place {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl From<Place> for Rect {
    fn from(p: Place) -> Self {
        Self {
            position: LogicalPosition::new(p.x, p.y).into(),
            size: LogicalSize::new(p.width.max(1.0), p.height.max(1.0)).into(),
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageState {
    url: String,
    title: String,
    loading: bool,
    can_go_back: bool,
    can_go_forward: bool,
    /// How many, see `preview_errors`.
    errors: usize,
}

fn failed(e: impl std::fmt::Display) -> CoreError {
    CoreError::Internal(format!("The preview failed: {e}"))
}

/// Pages of a server only: not a file of the computer, nor the address of another program.
fn web_address(url: &str) -> Result<Url> {
    Url::parse(url.trim())
        .ok()
        .filter(|u| matches!(u.scheme(), "http" | "https") && u.has_host())
        .ok_or_else(|| CoreError::InvalidInput("This is not a web address (http or https).".into()))
}

async fn on_main<T: Send + 'static>(app: &AppHandle, f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    let (tx, mut rx) = tauri::async_runtime::channel(1);
    app.run_on_main_thread(move || {
        let _ = tx.try_send(f());
    })
    .map_err(failed)?;
    rx.recv().await.unwrap_or_else(|| Err(failed("no answer")))
}

/// Not open (any more): the interface asks a last time as it closes it.
fn with_page<T>(f: impl FnOnce(&mut Page) -> Result<T>) -> Result<Option<T>> {
    PAGE.with(|p| match p.try_borrow_mut() {
        Ok(mut page) => page.as_mut().map(f).transpose(),
        Err(_) => Ok(None),
    })
}

fn create(app: &AppHandle, place: Place) -> Result<Page> {
    let window = app.get_webview_window("main").ok_or_else(|| failed("no window"))?;
    let loading = Arc::new(AtomicBool::new(false));
    let title = Arc::new(Mutex::new(String::new()));
    let leaving = Arc::new(Mutex::new(None));
    let (on_start, on_arrival) = (leaving.clone(), leaving.clone());
    let (on_load, on_title, opener) = (loading.clone(), title.clone(), app.clone());
    let builder = WebViewBuilder::new()
        .with_bounds(place.into())
        .with_visible(false)
        .with_focused(false)
        .with_incognito(true)
        .with_devtools(true)
        .with_general_autofill_enabled(false)
        // "about:blank" is what a view shows first.
        .with_navigation_handler(move |url| {
            let ok = url == "about:blank" || web_address(&url).is_ok();
            if ok {
                *on_start.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
            }
            ok
        })
        // In the same place: a second window would be out of the interface.
        .with_new_window_req_handler(move |url, _| {
            if web_address(&url).is_ok() {
                let _ = opener.run_on_main_thread(move || {
                    let _ = with_page(|p| p.view.load_url(&url).map_err(failed));
                });
            }
            NewWindowResponse::Deny
        })
        .with_download_started_handler(|_, _| false)
        .with_document_title_changed_handler(move |t| {
            if let Ok(mut title) = on_title.lock() {
                *title = t.chars().take(200).collect();
            }
        })
        // Also when nothing came, or when only what follows # changed.
        .with_on_page_load_handler(move |event, _| {
            *on_arrival.lock().unwrap_or_else(|e| e.into_inner()) = None;
            on_load.store(matches!(event, PageLoadEvent::Started), Ordering::Relaxed);
        });
    #[cfg(windows)]
    let builder = {
        use wry::WebViewBuilderExtWindows;
        type Share = Box<dyn FnOnce(WebViewBuilder<'static>) -> WebViewBuilder<'static>>;
        thread_local!(static SHARE: RefCell<Option<Share>> = const { RefCell::new(None) });
        // Called at once: this is the main thread.
        window
            .with_webview(|w| {
                let env = w.environment();
                SHARE.set(Some(Box::new(move |b| b.with_environment(env))));
            })
            .map_err(failed)?;
        let share = SHARE.take().ok_or_else(|| failed("no WebView2"))?;
        share(builder)
    };
    let view = builder.build_as_child(&window).map_err(failed)?;
    let (errors, live) = (Watched::default(), LiveNow::default());
    preview_watch::watch(&view, &errors, &live).map_err(failed)?;
    Ok(Page { view, loading, leaving, title, errors, live, asked: String::new(), shown: false })
}

/// Shows this address, in the page already open if there is one. `project`: whose agents may look at it.
#[tauri::command]
pub async fn preview_open(app: AppHandle, project: i64, url: String, place: Place) -> Result<()> {
    let url = web_address(&url)?.to_string();
    let handle = app.clone();
    on_main(&app, move || {
        // A page can close itself (`window.close()`): its view is then of no use.
        let alive = with_page(|p| Ok(p.view.set_bounds(place.into()).is_ok()))?.unwrap_or(false);
        if !alive {
            PAGE.take();
            // Not while the cell is borrowed: messages are handled during the creation.
            let page = create(&handle, place)?;
            PAGE.set(Some(page));
        }
        with_page(|p| {
            p.asked.clone_from(&url);
            p.loading.store(true, Ordering::Relaxed);
            p.view.load_url(&url).map_err(failed)
        })?;
        set_open(Some(project));
        Ok(())
    })
    .await
}

/// `None`: hidden, as something of the interface must be seen there. The page is always above.
#[tauri::command]
pub async fn preview_place(app: AppHandle, place: Option<Place>) -> Result<()> {
    on_main(&app, move || {
        with_page(|p| {
            if let Some(place) = place {
                p.view.set_bounds(place.into()).map_err(failed)?;
            }
            p.shown = place.is_some();
            p.view.set_visible(p.shown).map_err(failed)
        })?;
        Ok(())
    })
    .await
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Move {
    Back,
    Forward,
    Reload,
}

#[tauri::command]
pub async fn preview_move(app: AppHandle, to: Move) -> Result<()> {
    on_main(&app, move || {
        with_page(|p| {
            match to {
                Move::Back => p.view.go_back(),
                Move::Forward => p.view.go_forward(),
                Move::Reload => p.view.reload(),
            }
            .map_err(failed)
        })?;
        Ok(())
    })
    .await
}

/// `None`: closed, by the page itself for example.
#[tauri::command]
pub async fn preview_state(app: AppHandle) -> Result<Option<PageState>> {
    on_main(&app, || {
        let state = with_page(|p| {
            if p.view.bounds().is_err() {
                return Ok(None);
            }
            let url = p.view.url().unwrap_or_default();
            Ok(Some(PageState {
                url: if url.is_empty() || url == "about:blank" { p.asked.clone() } else { url },
                title: p.title.lock().map(|t| t.clone()).unwrap_or_default(),
                loading: p.loading.load(Ordering::Relaxed),
                can_go_back: p.view.can_go_back().unwrap_or(false),
                can_go_forward: p.view.can_go_forward().unwrap_or(false),
                errors: p.errors.lock().map(|e| e.count()).unwrap_or(0),
            }))
        })?;
        Ok(state.flatten())
    })
    .await
}

#[tauri::command]
pub async fn preview_close(app: AppHandle) -> Result<()> {
    on_main(&app, || {
        set_open(None);
        // Dropped once out of the cell.
        let page = PAGE.with(|p| p.try_borrow_mut().ok().and_then(|mut p| p.take()));
        drop(page);
        Ok(())
    })
    .await
}

/// The user chooses an element with the mouse; see `preview_picked`.
#[tauri::command]
pub async fn preview_pick(app: AppHandle, on: bool) -> Result<()> {
    on_main(&app, move || {
        with_page(|p| {
            p.view.evaluate_script(&format!("({PICK})({on})")).map_err(failed)?;
            // For the Escape key.
            if on {
                p.view.focus().map_err(failed)?;
            }
            Ok(())
        })?;
        Ok(())
    })
    .await
}

/// `{ state: "waiting" | "cancelled" }`, or `{ state: "picked", element }`: written by the
/// page, which can say anything there. `null` when it has no answer (another page was opened).
#[tauri::command]
pub async fn preview_picked(app: AppHandle) -> Result<Value> {
    let (tx, mut rx) = tauri::async_runtime::channel(1);
    on_main(&app, move || {
        with_page(|p| {
            let answer = move |json: String| {
                let _ = tx.try_send(json);
            };
            p.view.evaluate_script_with_callback("window.__krynPick?.answer() ?? null", answer).map_err(failed)
        })?;
        Ok(())
    })
    .await?;
    // A page that is stuck does not answer.
    let json = tokio::time::timeout(ANSWER_WAIT, rx.recv()).await.ok().flatten().filter(|j| j.len() <= MAX_ANSWER);
    Ok(json.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or(Value::Null))
}

/// Errors of the console since the page was loaded, or its code replaced, with the places in
/// the source files when they are known: written by the page.
#[tauri::command]
pub async fn preview_errors(app: AppHandle) -> Result<PageErrors> {
    let mut errors =
        on_main(&app, || Ok(with_page(|p| Ok(p.errors.lock().map(|e| e.clone()).unwrap_or_default()))?.unwrap_or_default())).await?;
    for session in errors.sessions() {
        let (tx, mut rx) = tauri::async_runtime::channel(1);
        let (id, params) = (session.clone(), errors.locate(&session));
        on_main(&app, move || {
            let done = move |answer| {
                let _ = tx.try_send(answer);
            };
            // A frame may be gone: its errors stay as they are.
            with_page(|p| Ok(preview_watch::evaluate(&p.view, &id, &params, done).is_ok()))
        })
        .await?;
        if let Ok(Some(Ok(answer))) = tokio::time::timeout(SOURCES_WAIT, rx.recv()).await {
            errors.located(&session, &answer);
        }
    }
    Ok(errors)
}

async fn captured(app: &AppHandle, params: &'static str) -> Result<Vec<u8>> {
    let (tx, mut rx) = tauri::async_runtime::channel(1);
    on_main(app, move || {
        let done = move |answer| {
            let _ = tx.try_send(answer);
        };
        with_page(|p| preview_watch::capture(&p.view, params, done).map_err(failed))?;
        Ok(())
    })
    .await?;
    let answer = tokio::time::timeout(CAPTURE_WAIT, rx.recv()).await.ok().flatten();
    let json: Value = serde_json::from_str(&answer.ok_or_else(|| failed("no answer"))?.map_err(failed)?).map_err(failed)?;
    base64::engine::general_purpose::STANDARD.decode(json["data"].as_str().unwrap_or_default()).map_err(failed)
}

/// What is seen of the page, in PNG or JPEG.
async fn image(app: &AppHandle) -> Result<Vec<u8>> {
    let mut image = captured(app, "{\"format\":\"png\"}").await?;
    // Photos on a large screen: too heavy for a message.
    if image.len() as u64 > sessions::MAX_IMAGE_BYTES {
        image = captured(app, "{\"format\":\"jpeg\",\"quality\":80}").await?;
    }
    Ok(image)
}

/// Same, to attach to a message.
#[tauri::command]
pub async fn preview_capture(app: AppHandle) -> Result<AttachmentMeta> {
    let image = image(&app).await?;
    attachments::keep(&app, "page", image).await
}

/// What the browser answers; `None`: nothing, or that it is not possible.
async fn protocol(app: &AppHandle, session: String, method: &'static str, params: Value) -> Result<Option<Value>> {
    protocol_if(app, session, method, params, |_| true).await
}

/// Same, if the page is still as wanted just before.
async fn protocol_if(app: &AppHandle, session: String, method: &'static str, params: Value, wanted: impl FnOnce(&preview_watch::Live) -> bool + Send + 'static) -> Result<Option<Value>> {
    let (tx, mut rx) = tauri::async_runtime::channel(1);
    on_main(app, move || {
        let done = move |answer| {
            let _ = tx.try_send(answer);
        };
        with_page(|p| Ok(p.live.lock().is_ok_and(|l| wanted(&l)) && preview_watch::ask(&p.view, &session, method, &params.to_string(), done).is_ok()))
    })
    .await?;
    let answer: Option<std::result::Result<String, String>> = tokio::time::timeout(ANSWER_WAIT, rx.recv()).await.ok().flatten();
    Ok(answer.and_then(|a| a.ok()).filter(|a| a.len() <= MAX_ANSWER).and_then(|a| serde_json::from_str(&a).ok()))
}

/// In the page, or in one of its frames.
async fn evaluated(app: &AppHandle, frame: Option<&Frame>, expression: &str, by_value: bool) -> Result<Option<Value>> {
    let mut params = serde_json::json!({ "expression": expression, "returnByValue": by_value, "awaitPromise": true });
    if let Some(f) = frame {
        params["uniqueContextId"] = f.context.clone().into();
    }
    protocol(app, frame.map(|f| f.session.clone()).unwrap_or_default(), "Runtime.evaluate", params).await
}

/// The value of an expression, or `{ error }`; `None`: no answer.
async fn value_of(app: &AppHandle, frame: Option<&Frame>, expression: &str) -> Result<Option<Value>> {
    Ok(evaluated(app, frame, expression, true)
        .await?
        .map(|mut a| match a["exceptionDetails"]["exception"]["description"].as_str() {
            Some(e) => serde_json::json!({ "error": e }),
            None => a["result"]["value"].take(),
        })
        .filter(|v| !v.is_null()))
}

/// Whether the browser shows its own page instead: the server does not answer.
async fn not_loaded(app: &AppHandle) -> Result<bool> {
    Ok(value_of(app, None, "location.protocol").await?.is_some_and(|p| p == "chrome-error:"))
}

/// The page for the agents, or for a test that is played. Its methods are called from blocking threads.
struct ForAgents(AppHandle, Option<CancellationToken>);

impl ForAgents {
    fn state(&self, project: i64) -> Result<Option<PageState>> {
        if !self.is_open(project) {
            return Ok(None);
        }
        tauri::async_runtime::block_on(preview_state(self.0.clone()))
    }

    /// In the page, if it is still that of the project.
    fn go(&self, project: i64, f: impl FnOnce(&mut Page) -> Result<()> + Send + 'static) -> Result<()> {
        tauri::async_runtime::block_on(on_main(&self.0, move || {
            if *OPEN.lock().unwrap_or_else(|e| e.into_inner()) == Some(project) {
                with_page(f)?;
            }
            Ok(())
        }))
    }

    fn live<T: Send + 'static>(&self, read: impl FnOnce(&preview_watch::Live) -> T + Send + 'static) -> Result<Option<T>> {
        tauri::async_runtime::block_on(on_main(&self.0, || with_page(|p| p.live.lock().map(|l| read(&l)).map_err(failed))))
    }

    fn loaded(&self, project: i64) -> Result<()> {
        let start = Instant::now();
        while start.elapsed() < LOAD_WAIT && self.dialog(project)?.is_none() && !self.1.as_ref().is_some_and(CancellationToken::is_cancelled) && (self.leaving(project)? || self.state(project)?.is_some_and(|s| s.loading)) {
            std::thread::sleep(Duration::from_millis(100));
        }
        std::thread::sleep(DRAW_WAIT);
        Ok(())
    }
}

impl WebPage for ForAgents {
    fn is_open(&self, project: i64) -> bool {
        *OPEN.lock().unwrap_or_else(|e| e.into_inner()) == Some(project)
    }

    fn address(&self, project: i64) -> Result<Option<String>> {
        // Each would change what the other expects.
        if self.1.is_none() && page_tests::playing() {
            return Err(CoreError::InvalidInput("A test is being played in the page: try again in a moment.".into()));
        }
        Ok(self.state(project)?.map(|s| s.url))
    }

    fn reload(&self, project: i64) -> Result<()> {
        self.go(project, |p| {
            p.leave(|v| v.reload())
        })?;
        self.loaded(project)
    }

    fn open(&self, project: i64, address: &str) -> Result<()> {
        let to = web_address(address)?;
        let Some(now) = self.address(project)? else { return Ok(()) };
        let mut now = Url::parse(&now).ok();
        let whole = now.as_ref() == Some(&to);
        if let Some(n) = &mut now {
            n.set_fragment(to.fragment());
        }
        // When only what follows # changes, the browser keeps the page as it is.
        let same = now.as_ref() == Some(&to);
        if !whole {
            self.go(project, move |p| {
                p.asked = to.to_string();
                p.leave(|v| v.load_url(to.as_str()))
            })?;
            if !same {
                return self.loaded(project);
            }
            std::thread::sleep(START_WAIT);
        }
        self.reload(project)
    }

    fn forget(&self, project: i64, sites: &[String]) -> Result<()> {
        if !self.is_open(project) {
            return Ok(());
        }
        tauri::async_runtime::block_on(async {
            // Not part of the rest.
            evaluated(&self.0, None, "sessionStorage.clear()", true).await?;
            for site in sites {
                let params = serde_json::json!({ "origin": site, "storageTypes": "all" });
                if protocol(&self.0, String::new(), "Storage.clearDataForOrigin", params).await?.is_none() {
                    return Err(CoreError::InvalidInput("What the page keeps could not be erased.".into()));
                }
            }
            Ok(())
        })
    }

    fn frames(&self, project: i64) -> Result<Vec<Frame>> {
        Ok(if self.is_open(project) { self.live(|l| l.frames.clone())?.unwrap_or_default() } else { vec![] })
    }

    fn run(&self, project: i64, frame: Option<&Frame>, expression: &str) -> Result<Option<Value>> {
        if !self.is_open(project) {
            return Ok(None);
        }
        tauri::async_runtime::block_on(value_of(&self.0, frame, expression))
    }

    fn give(&self, project: i64, frame: Option<&Frame>, expression: &str, file: &Path) -> Result<bool> {
        if !self.is_open(project) {
            return Ok(false);
        }
        tauri::async_runtime::block_on(async {
            let field = evaluated(&self.0, frame, expression, false).await?.unwrap_or_default();
            if field["result"]["subtype"] != "node" {
                return Ok(false);
            }
            let params = serde_json::json!({ "files": [file.to_string_lossy()], "objectId": field["result"]["objectId"] });
            Ok(protocol(&self.0, frame.map(|f| f.session.clone()).unwrap_or_default(), "DOM.setFileInputFiles", params).await?.is_some())
        })
    }

    fn dialog(&self, project: i64) -> Result<Option<Dialog>> {
        Ok(if self.is_open(project) { self.live(|l| l.dialog.clone())?.flatten() } else { None })
    }

    fn answer(&self, project: i64, dialog: &Dialog, accept: bool, text: &str) -> Result<bool> {
        if !self.is_open(project) {
            return Ok(false);
        }
        let params = serde_json::json!({ "accept": accept, "promptText": text });
        // The user may have answered it, and the page asked something else.
        let same = {
            let dialog = dialog.clone();
            move |l: &preview_watch::Live| l.dialog.as_ref() == Some(&dialog)
        };
        Ok(tauri::async_runtime::block_on(protocol_if(&self.0, dialog.session.clone(), "Page.handleJavaScriptDialog", params, same))?.is_some())
    }

    fn leaving(&self, project: i64) -> Result<bool> {
        if !self.is_open(project) {
            return Ok(false);
        }
        let leaving = on_main(&self.0, || {
            with_page(|p| {
                let stayed = p.live.lock().map_err(failed)?.stayed;
                let since = *p.leaving.lock().unwrap_or_else(|e| e.into_inner());
                Ok(since.is_some_and(|t| t.elapsed() < LEAVE_WAIT && stayed.is_none_or(|s| s < t)))
            })
        });
        Ok(tauri::async_runtime::block_on(leaving)?.unwrap_or(false))
    }

    fn settle(&self, project: i64) -> Result<()> {
        std::thread::sleep(START_WAIT);
        self.loaded(project)
    }

    fn look(&self, project: i64, with_image: bool) -> Result<Option<Seen>> {
        let app = &self.0;
        // A page that is not drawn gives no image: no need to wait for it.
        let hidden = tauri::async_runtime::block_on(on_main(app, {
            let app = app.clone();
            move || {
                let minimized = app.get_webview_window("main").is_some_and(|w| w.is_minimized().unwrap_or(false));
                Ok(minimized || with_page(|p| Ok(!p.shown))?.unwrap_or(false))
            }
        }))?;
        // Its scripts do not answer meanwhile.
        let stuck = self.dialog(project)?.is_some();
        let shown = with_image.then(|| {
            if stuck {
                return Err("the page waits for the answer to a dialog".into());
            }
            if hidden {
                return Err("the page is hidden, the window of Kryn is minimized or a dialog is above it".into());
            }
            tauri::async_runtime::block_on(image(app)).map_err(|e| e.to_string())
        });
        let mut errors = if stuck {
            tauri::async_runtime::block_on(on_main(app, || with_page(|p| Ok(p.errors.lock().map(|e| e.text()).unwrap_or_default()))))?.unwrap_or_default()
        } else {
            tauri::async_runtime::block_on(preview_errors(app.clone()))?.text()
        };
        if !stuck && tauri::async_runtime::block_on(not_loaded(app))? {
            errors = format!("- The page could not be loaded: its server does not answer.\n{errors}").trim_end().to_owned();
        }
        // Last: what was read before is of this site, or is not given.
        Ok(self.state(project)?.map(|s| Seen { address: s.url, title: s.title, errors, image: shown }))
    }
}

/// For a test of the page, until `stop`.
pub fn page(app: &AppHandle, stop: CancellationToken) -> Arc<dyn WebPage> {
    Arc::new(ForAgents(app.clone(), Some(stop)))
}

/// At startup.
pub fn init(app: &AppHandle) {
    app.state::<AppState>().mcp.set_page(Arc::new(ForAgents(app.clone(), None)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_pages_of_a_server() {
        for ok in ["http://localhost:5173", " https://example.com/a?b#c ", "http://127.0.0.1:8000/", "http://[::1]:3000"] {
            assert!(web_address(ok).is_ok(), "{ok}");
        }
        for no in ["", "localhost:5173", "file:///C:/a.txt", "javascript:alert(1)", "data:text/html,a", "vscode://file/a", "about:blank", "http://"] {
            assert!(web_address(no).is_err(), "{no}");
        }
    }
}
