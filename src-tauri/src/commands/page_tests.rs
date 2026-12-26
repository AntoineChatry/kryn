//! Tests of the page shown in the web preview, kept from a session and played again.

use std::path::PathBuf;
use std::sync::Mutex;

use kryn_core::page_tests::{self, Draft, NewPageTest, PageTest};
use kryn_core::sessions::CancellationToken;
use kryn_core::web_preview::replay::{self, Replay};
use kryn_core::{projects, CoreError, Result};
use tauri::ipc::Channel;
use tauri::{AppHandle, State};

use super::preview;
use crate::state::{with_storage, AppState};

/// The one being played: there is only one page.
static PLAYED: Mutex<Option<CancellationToken>> = Mutex::new(None);

fn played() -> std::sync::MutexGuard<'static, Option<CancellationToken>> {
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

/// The number of the step that begins arrives on `channel`.
#[tauri::command]
pub async fn page_tests_run(app: AppHandle, state: State<'_, AppState>, id: i64, channel: Channel<usize>) -> Result<Replay> {
    let stop = CancellationToken::new();
    {
        let mut now = played();
        if now.is_some() {
            return Err(CoreError::InvalidInput("A test is already being played.".into()));
        }
        *now = Some(stop.clone());
    }
    let done = run(&app, &state, id, stop, channel).await;
    *played() = None;
    done
}

async fn run(app: &AppHandle, state: &AppState, id: i64, stop: CancellationToken, channel: Channel<usize>) -> Result<Replay> {
    let (test, root) = with_storage(state, move |s| {
        let t = page_tests::get(&s.data, id)?;
        let root = PathBuf::from(projects::get(&s.data, t.project_id)?.path);
        Ok((t, root))
    })
    .await?;
    let page = preview::page(app, stop.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let at = |step| {
            let _ = channel.send(step);
        };
        replay::play(page, test.project_id, &root, &test.test, &stop, at)
    })
    .await
    .map_err(|e| CoreError::Internal(format!("page test failed: {e}")))?
}

#[tauri::command]
pub async fn page_tests_stop() -> Result<()> {
    if let Some(stop) = &*played() {
        stop.cancel();
    }
    Ok(())
}
