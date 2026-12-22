use kryn_core::skills::{self, SkillText, Skills};
use kryn_core::{CoreError, Result};
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

use crate::state::{with_storage, AppState};

/// Skills of the user, and those of a project.
#[tauri::command]
pub async fn skills_list(state: State<'_, AppState>, project: Option<i64>) -> Result<Skills> {
    with_storage(&state, move |s| skills::list(s, project)).await
}

/// `project`: `None` for a skill of the user.
#[tauri::command]
pub async fn skills_show(state: State<'_, AppState>, project: Option<i64>, folder: String) -> Result<SkillText> {
    with_storage(&state, move |s| skills::show(s, project, &folder)).await
}

#[tauri::command]
pub async fn skills_enable(state: State<'_, AppState>, folder: String, on: bool) -> Result<()> {
    with_storage(&state, move |s| skills::enable(s, &folder, on)).await
}

/// `fingerprint`: that of the files shown to the user.
#[tauri::command]
pub async fn skills_approve(state: State<'_, AppState>, project: i64, folder: String, fingerprint: String) -> Result<()> {
    with_storage(&state, move |s| skills::approve(s, project, &folder, &fingerprint)).await
}

#[tauri::command]
pub async fn skills_revoke(state: State<'_, AppState>, project: i64, folder: String) -> Result<()> {
    with_storage(&state, move |s| skills::revoke(&s.data, project, &folder)).await
}

#[tauri::command]
pub async fn skills_open_folder(app: AppHandle, state: State<'_, AppState>, project: Option<i64>, folder: String) -> Result<()> {
    let path = with_storage(&state, move |s| skills::show(s, project, &folder)).await?.path;
    app.opener().open_path(&path, None::<&str>).map_err(|e| CoreError::Internal(format!("could not open {path}: {e}")))
}
