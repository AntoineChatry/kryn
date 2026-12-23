//! Backup of the data of Kryn in a file chosen by the user, and its restoration, which needs a
//! restart (`kryn_core::backup`). Also the one made each day while Kryn is open.

use std::path::PathBuf;
use std::time::Duration;

use kryn_core::backup::{self, Auto, Info, LastAuto, EXTENSION};
use kryn_core::{CoreError, Result};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::{DialogExt, FilePath};

use crate::state::AppState;

/// The automatic backup was made, or could not be.
const AUTO_EVENT: &str = "kryn://backup";
/// Not while Kryn starts.
const FIRST_CHECK: Duration = Duration::from_secs(30);
/// Also the time before another try after a failure.
const CHECK_EVERY: Duration = Duration::from_secs(15 * 60);

#[derive(Clone, Serialize)]
pub struct AutoState {
    on: bool,
    folder: PathBuf,
    /// Not the usual folder.
    chosen: bool,
    last: Option<LastAuto>,
    error: Option<String>,
}

#[derive(Serialize)]
pub struct Saved {
    path: String,
    size: u64,
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| CoreError::Internal(format!("backup task failed: {e}")))?
}

fn path_of(picked: FilePath) -> Result<PathBuf> {
    picked.into_path().map_err(|e| CoreError::InvalidInput(format!("Unsupported path: {e}")))
}

/// Saves everything in a file chosen in the native dialog. `None`: cancelled.
#[tauri::command]
pub async fn backup_save(app: AppHandle, state: State<'_, AppState>, title: String) -> Result<Option<Saved>> {
    let st = state.storage()?;
    blocking(move || {
        let name = format!("Kryn {}.{EXTENSION}", backup::now("%Y-%m-%d")?);
        let picked = app.dialog().file().set_title(title).set_file_name(name).add_filter("Kryn", &[EXTENSION]).blocking_save_file();
        let Some(picked) = picked else { return Ok(None) };
        let path = path_of(picked)?;
        backup::save(&st, &path)?;
        Ok(Some(Saved { size: std::fs::metadata(&path)?.len(), path: path.display().to_string() }))
    })
    .await
}

/// Checks a backup chosen in the native dialog and makes it ready: nothing is replaced before
/// `backup_restore`. `None`: cancelled. Also when the databases do not open.
#[tauri::command]
pub async fn backup_open(app: AppHandle, state: State<'_, AppState>, title: String) -> Result<Option<Info>> {
    let (st, dir) = (state.storage().ok(), state.data_dir.clone());
    blocking(move || {
        let picked = app.dialog().file().set_title(title).add_filter("Kryn", &[EXTENSION]).blocking_pick_file();
        let Some(picked) = picked else { return Ok(None) };
        backup::prepare(&dir, st.as_deref(), &path_of(picked)?).map(Some)
    })
    .await
}

/// Restarts Kryn on the backup opened last.
#[tauri::command]
pub async fn backup_restore(app: AppHandle, state: State<'_, AppState>) -> Result<()> {
    if !state.idle()? {
        return Err(CoreError::InvalidInput("Sessions are working: wait for them or stop them before restoring a backup.".into()));
    }
    state.check_files_saved()?;
    let (st, dir) = (state.storage().ok(), state.data_dir.clone());
    blocking(move || backup::commit(&dir, st.as_deref())).await?;
    app.request_restart();
    Ok(())
}

pub fn init(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK).await;
        loop {
            // Without storage, the top bar says it.
            if let Ok(Some(state)) = make_if_due(&app.state::<AppState>()).await {
                let _ = app.emit(AUTO_EVENT, state);
            }
            tokio::time::sleep(CHECK_EVERY).await;
        }
    });
}

async fn make_if_due(state: &AppState) -> Result<Option<AutoState>> {
    let _turn = state.auto_backup.lock().await;
    let (st, dir) = (state.storage()?, state.data_dir.clone());
    let failed = error(state)?.is_some();
    if !blocking(move || Ok(backup::auto_due(&st, &dir)? || (failed && backup::auto(&st)?.on))).await? {
        return Ok(None);
    }
    make(state).await?;
    auto_state(state).await.map(Some)
}

/// What prevents it is kept to be shown.
async fn make(state: &AppState) -> Result<()> {
    let (st, dir) = (state.storage()?, state.data_dir.clone());
    let failed = blocking(move || backup::save_auto(&st, &dir)).await.err().map(|e| e.to_string());
    set_error(state, failed)
}

fn set_error(state: &AppState, error: Option<String>) -> Result<()> {
    *state.auto_backup_error.lock().map_err(|_| CoreError::Internal("backup lock poisoned".into()))? = error;
    Ok(())
}

fn error(state: &AppState) -> Result<Option<String>> {
    Ok(state.auto_backup_error.lock().map_err(|_| CoreError::Internal("backup lock poisoned".into()))?.clone())
}

async fn auto_state(state: &AppState) -> Result<AutoState> {
    let st = state.storage()?;
    let auto = blocking(move || backup::auto(&st)).await?;
    let error = error(state)?;
    Ok(AutoState { on: auto.on, folder: backup::auto_folder(&state.data_dir, &auto), chosen: auto.folder.is_some(), last: auto.last, error })
}

/// Changes the automatic backup. Turned on, one is made at once: a folder that does not suit is
/// known now, not tomorrow.
async fn change(state: &AppState, f: impl FnOnce(&mut Auto) + Send + 'static) -> Result<AutoState> {
    let _turn = state.auto_backup.lock().await;
    let st = state.storage()?;
    let on = blocking(move || {
        // One that cannot be read is replaced.
        let mut auto = backup::auto(&st).unwrap_or_default();
        f(&mut auto);
        backup::set_auto(&st, &auto)?;
        Ok(auto.on)
    })
    .await?;
    if on { make(state).await? } else { set_error(state, None)? }
    auto_state(state).await
}

#[tauri::command]
pub async fn backup_auto(state: State<'_, AppState>) -> Result<AutoState> {
    auto_state(&state).await
}

#[tauri::command]
pub async fn backup_auto_turn(state: State<'_, AppState>, on: bool) -> Result<AutoState> {
    change(&state, move |auto| auto.on = on).await
}

/// Folder chosen in the native dialog, or the usual one without `title`. `None`: cancelled.
#[tauri::command]
pub async fn backup_auto_folder(app: AppHandle, state: State<'_, AppState>, title: Option<String>) -> Result<Option<AutoState>> {
    let folder = match title {
        None => None,
        Some(title) => {
            let picked = blocking(move || app.dialog().file().set_title(title).blocking_pick_folder().map(path_of).transpose()).await?;
            if picked.is_none() {
                return Ok(None);
            }
            picked
        }
    };
    change(&state, move |auto| auto.folder = folder).await.map(Some)
}
