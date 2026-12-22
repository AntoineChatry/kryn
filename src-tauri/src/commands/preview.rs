//! Web preview: a page shown over a part of the window, next to the session.
//!
//! The page is made with `wry` itself and not as a view of Tauri, which would put its bridge
//! in it: here it has no way to call Kryn. It shares the WebView2 of the window, with a
//! private profile that is lost when it closes. What it answers is only data.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use base64::Engine;
use kryn_core::sessions::{self, AttachmentMeta};
use kryn_core::{CoreError, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Manager, Url};
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::{NewWindowResponse, PageLoadEvent, Rect, WebView, WebViewBuilder};

use super::preview_watch::{self, PageErrors, Watched};

const PICK: &str = include_str!("preview_pick.js");
/// Longest answer of the page about the element chosen; the script cuts well before.
const MAX_ANSWER: usize = 64 * 1024;
const ANSWER_WAIT: Duration = Duration::from_secs(2);
const CAPTURE_WAIT: Duration = Duration::from_secs(10);
/// The page asks its server for the source maps.
const SOURCES_WAIT: Duration = Duration::from_secs(5);
/// A capture is read again when its message is sent, and `data.db` has it from then on.
const CAPTURE_KEPT: Duration = Duration::from_secs(24 * 3600);

struct Page {
    view: WebView,
    loading: Arc<AtomicBool>,
    title: Arc<Mutex<String>>,
    errors: Watched,
    /// Address asked last: the view has none until its first page.
    asked: String,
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
    let (on_load, on_title, opener) = (loading.clone(), title.clone(), app.clone());
    let builder = WebViewBuilder::new()
        .with_bounds(place.into())
        .with_visible(false)
        .with_focused(false)
        .with_incognito(true)
        .with_devtools(true)
        .with_general_autofill_enabled(false)
        // "about:blank" is what a view shows first.
        .with_navigation_handler(|url| url == "about:blank" || web_address(&url).is_ok())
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
        .with_on_page_load_handler(move |event, _| on_load.store(matches!(event, PageLoadEvent::Started), Ordering::Relaxed));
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
    let errors = Watched::default();
    preview_watch::watch(&view, &errors).map_err(failed)?;
    Ok(Page { view, loading, title, errors, asked: String::new() })
}

/// Shows this address, in the page already open if there is one.
#[tauri::command]
pub async fn preview_open(app: AppHandle, url: String, place: Place) -> Result<()> {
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
            p.view.set_visible(place.is_some()).map_err(failed)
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

fn captures(app: &AppHandle) -> Result<PathBuf> {
    Ok(app.path().app_local_data_dir().map_err(failed)?.join("captures"))
}

/// Removes the captures of the days before.
fn tidy(dir: &Path) {
    let now = SystemTime::now();
    for file in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let age = file.metadata().and_then(|m| m.modified()).ok().and_then(|t| now.duration_since(t).ok());
        if age.is_some_and(|a| a > CAPTURE_KEPT) {
            let _ = std::fs::remove_file(file.path());
        }
    }
}

/// At startup.
pub fn init(app: &AppHandle) {
    if let Ok(dir) = captures(app) {
        tauri::async_runtime::spawn_blocking(move || tidy(&dir));
    }
}

/// Writes again the captures of a message that is started again, whose files are gone.
pub fn restore(app: &AppHandle, images: Vec<(PathBuf, Vec<u8>)>) -> Result<()> {
    let dir = captures(app)?;
    // Nowhere else: the other files are those of the user.
    for (path, data) in images.into_iter().filter(|(p, _)| p.parent() == Some(&dir) && !p.exists()) {
        std::fs::create_dir_all(&dir)?;
        std::fs::write(path, data)?;
    }
    Ok(())
}

/// Writes the capture in this folder.
fn keep(dir: &Path, image: &[u8], extension: &str) -> Result<AttachmentMeta> {
    std::fs::create_dir_all(dir)?;
    tidy(dir);
    let id = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let path = dir.join(format!("page-{id}.{extension}"));
    std::fs::write(&path, image)?;
    let a = sessions::read_attachment(&path)?;
    Ok(AttachmentMeta { name: a.name, path: a.path, size: a.size, mime: a.mime })
}

/// What is seen of the page, as an image to attach to a message.
#[tauri::command]
pub async fn preview_capture(app: AppHandle) -> Result<AttachmentMeta> {
    let dir = captures(&app)?;
    let mut image = (captured(&app, "{\"format\":\"png\"}").await?, "png");
    // Photos on a large screen: too heavy for a message.
    if image.0.len() as u64 > sessions::MAX_IMAGE_BYTES {
        image = (captured(&app, "{\"format\":\"jpeg\",\"quality\":80}").await?, "jpg");
    }
    tauri::async_runtime::spawn_blocking(move || keep(&dir, &image.0, image.1)).await.map_err(failed)?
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

    #[test]
    fn captures_are_kept_for_a_day() {
        let dir = std::env::temp_dir().join(format!("kryn-captures-{}", std::process::id()));
        let png = [0x89, b'P', b'N', b'G', 1, 2];
        let first = keep(&dir, &png, "png").unwrap();
        assert_eq!((first.mime.as_deref(), first.size), (Some("image/png"), 6));
        let age = |hours: u64| {
            let file = std::fs::File::options().write(true).open(&first.path).unwrap();
            file.set_modified(SystemTime::now() - Duration::from_secs(hours * 3600)).unwrap();
        };
        age(23);
        std::thread::sleep(Duration::from_millis(5));
        let second = keep(&dir, &png, "png").unwrap();
        assert!(Path::new(&first.path).exists() && first.path != second.path);
        age(25);
        std::thread::sleep(Duration::from_millis(5));
        keep(&dir, &png, "png").unwrap();
        assert!(!Path::new(&first.path).exists() && Path::new(&second.path).exists());
        assert!(keep(&dir, b"", "png").is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
