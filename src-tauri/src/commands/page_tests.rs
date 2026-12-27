//! Tests of the page shown in the web preview, kept from a session and played again.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use kryn_core::page_tests::{self, Draft, NewPageTest, PageTest};
use kryn_core::sessions::{self, CancellationToken};
use kryn_core::web_preview::replay::{self, Replay};
use kryn_core::{projects, CoreError, Result};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};

use super::preview;
use crate::state::{with_storage, AppState};

/// Between two tries, while another test is being played.
const TURN_EVERY: Duration = Duration::from_millis(300);

struct Played {
    stop: CancellationToken,
    /// By the user, and not by "until it passes", which is stopped in its session.
    by_user: bool,
}

/// The one being played: there is only one page.
static PLAYED: Mutex<Option<Played>> = Mutex::new(None);

fn played() -> std::sync::MutexGuard<'static, Option<Played>> {
    PLAYED.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn playing() -> bool {
    played().is_some()
}

#[tauri::command]
pub async fn page_tests_draft(state: State<'_, AppState>, session: i64) -> Result<Option<Draft>> {
    with_storage(&state, move |s| page_tests::draft(&s.data, session)).await
}

#[tauri::command]
pub async fn page_tests_list(state: State<'_, AppState>, project: i64) -> Result<Vec<PageTest>> {
    with_storage(&state, move |s| page_tests::list(&s.data, project)).await
}

#[tauri::command]
pub async fn page_tests_save(state: State<'_, AppState>, session: i64, test: NewPageTest) -> Result<PageTest> {
    with_storage(&state, move |s| page_tests::save(&s.data, session, test)).await
}

#[tauri::command]
pub async fn page_tests_remove(state: State<'_, AppState>, id: i64) -> Result<()> {
    with_storage(&state, move |s| page_tests::remove(&s.data, id)).await
}

#[tauri::command]
pub async fn page_tests_set_fresh(state: State<'_, AppState>, id: i64, fresh: bool) -> Result<PageTest> {
    with_storage(&state, move |s| page_tests::set_fresh(&s.data, id, fresh)).await
}

/// `false`: another one is being played.
fn take(stop: &CancellationToken, by_user: bool) -> bool {
    let mut now = played();
    let free = now.is_none();
    if free {
        *now = Some(Played { stop: stop.clone(), by_user });
    }
    free
}

/// The number of the step that begins arrives on `channel`.
#[tauri::command]
pub async fn page_tests_run(app: AppHandle, state: State<'_, AppState>, id: i64, channel: Channel<usize>) -> Result<Replay> {
    let stop = CancellationToken::new();
    if !take(&stop, true) {
        return Err(CoreError::InvalidInput("A test is already being played.".into()));
    }
    let found = with_storage(&state, move |s| {
        let t = page_tests::get(&s.data, id)?;
        let root = PathBuf::from(projects::get(&s.data, t.project_id)?.path);
        Ok((t, root))
    })
    .await;
    let done = match found {
        Ok((test, root)) => {
            let at = move |step| {
                let _ = channel.send(step);
            };
            play(&app, test, root, stop, at).await
        }
        Err(e) => Err(e),
    };
    *played() = None;
    done
}

/// Plays it for "until it passes", once no other one is: files come from the folder of the
/// session. `wanted`: whether it must still run, asked before it stops the one of an older check of
/// the session, then again once it can be stopped as a check.
pub async fn play_in(app: &AppHandle, session: i64, test: &PageTest, wanted: impl Fn() -> Result<()>) -> Result<Replay> {
    let state = app.state::<AppState>();
    wanted()?;
    super::checks::stop_and_wait(&state, session).await?;
    let stop = CancellationToken::new();
    {
        let mut running = state.checks()?;
        if running.contains_key(&session) {
            return Err(CoreError::InvalidInput("A check is already running in this session.".into()));
        }
        running.insert(session, stop.clone());
    }
    let done = async {
        wanted()?;
        let project = test.project_id;
        let root = with_storage(&state, move |s| sessions::folder(&s.data, project, Some(session))).await?;
        while !take(&stop, false) {
            if stop.is_cancelled() {
                return Ok(replay::stopped());
            }
            tokio::time::sleep(TURN_EVERY).await;
        }
        let done = play(app, test.clone(), root, stop, |_| {}).await;
        *played() = None;
        done
    }
    .await;
    state.checks()?.remove(&session);
    done
}

async fn play(app: &AppHandle, test: PageTest, root: PathBuf, stop: CancellationToken, at: impl Fn(usize) + Send + 'static) -> Result<Replay> {
    let page = preview::page(app, stop.clone());
    tauri::async_runtime::spawn_blocking(move || replay::play(page, test.project_id, &root, &test.test, &stop, at))
        .await
        .map_err(|e| CoreError::Internal(format!("page test failed: {e}")))?
}

#[tauri::command]
pub async fn page_tests_stop() -> Result<()> {
    if let Some(p) = played().as_ref().filter(|p| p.by_user) {
        p.stop.cancel();
    }
    Ok(())
}
