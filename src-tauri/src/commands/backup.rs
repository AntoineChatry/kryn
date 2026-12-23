//! Backup of the data of Kryn in a file chosen by the user, and its restoration, which needs a
//! restart (`kryn_core::backup`).

use std::path::PathBuf;

use kryn_core::backup::{self, Info, EXTENSION};
use kryn_core::{CoreError, Result};
use serde::Serialize;
use tauri::{AppHandle, State};
use tauri_plugin_dialog::{DialogExt, FilePath};

use crate::state::AppState;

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
