//! New versions of Kryn: published on GitHub, signed with the key of the author, installed only
//! when the user asks.

use std::sync::Mutex;
use std::time::Duration;

use kryn_core::{CoreError, Result};
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_updater::{Error, Update, UpdaterExt};
use tauri_plugin_window_state::{AppHandleExt, StateFlags};

use crate::state::AppState;

/// The one found by the last check.
#[derive(Default)]
pub struct Found(Mutex<Option<Update>>);

#[derive(Serialize)]
pub struct NewVersion {
    version: String,
    notes: String,
}

#[derive(Clone, Serialize)]
pub struct Progress {
    received: u64,
    total: Option<u64>,
}

/// Without the public key of the author, a build cannot recognise its updates.
fn can_update(app: &AppHandle) -> bool {
    app.config().plugins.0.get("updater").and_then(|u| u["pubkey"].as_str()).is_some_and(|k| !k.is_empty())
}

#[tauri::command]
pub fn update_supported(app: AppHandle) -> bool {
    can_update(&app)
}

fn failed(e: Error) -> CoreError {
    match e {
        Error::ReleaseNotFound => CoreError::NotFound("No published version was found.".into()),
        Error::Reqwest(e) => {
            let e = e.without_url();
            CoreError::Provider(format!("Could not reach the server of the updates: {e}"))
        }
        Error::Network(e) => CoreError::Provider(format!("Could not reach the server of the updates: {e}")),
        e => CoreError::InvalidInput(format!("Update refused: {e}")),
    }
}

/// `None`: this version is the last one.
#[tauri::command]
pub async fn update_check(app: AppHandle, found: State<'_, Found>) -> Result<Option<NewVersion>> {
    if !can_update(&app) {
        return Err(CoreError::InvalidInput("This build does not look for updates.".into()));
    }
    let update = app
        .updater_builder()
        .configure_client(|c| {
            // No limit on the whole download: the line may be slow.
            c.connect_timeout(Duration::from_secs(15)).read_timeout(Duration::from_secs(30)).https_only(!cfg!(debug_assertions))
        })
        .build()
        .map_err(failed)?
        .check()
        .await
        .map_err(failed)?;
    let shown = update.as_ref().map(|u| NewVersion { version: u.version.clone(), notes: u.body.clone().unwrap_or_default() });
    *found.0.lock().map_err(|_| CoreError::Internal("update lock poisoned".into()))? = update;
    Ok(shown)
}

/// Kryn closes to be replaced: nothing must be at work.
fn check_idle(state: &AppState) -> Result<()> {
    if state.runs()?.is_empty() && state.checks()?.is_empty() {
        return Ok(());
    }
    Err(CoreError::InvalidInput("Sessions are working: wait for them or stop them before updating.".into()))
}

/// Downloads the version found, checks its signature, then starts its installer: Kryn closes
/// and opens again. Only returns on an error.
#[tauri::command]
pub async fn update_install(app: AppHandle, state: State<'_, AppState>, found: State<'_, Found>, channel: Channel<Progress>) -> Result<()> {
    let update = found.0.lock().map_err(|_| CoreError::Internal("update lock poisoned".into()))?.clone();
    let update = update.ok_or_else(|| CoreError::InvalidInput("Look for updates first.".into()))?;
    check_idle(&state)?;
    let mut received = 0;
    let bytes = update
        .download(
            |n, total| {
                received += n as u64;
                let _ = channel.send(Progress { received, total });
            },
            || {},
        )
        .await
        .map_err(failed)?;
    // One may have started meanwhile (a scheduled task).
    check_idle(&state)?;
    // Not done by the plugin when the process ends this way.
    let _ = app.save_window_state(StateFlags::SIZE | StateFlags::POSITION | StateFlags::MAXIMIZED);
    update.install(bytes).map_err(failed)
}

pub fn init(app: &AppHandle) {
    app.manage(Found::default());
}
