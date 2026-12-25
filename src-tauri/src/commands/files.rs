//! Files of a project: those a message can name, and what the Files screen shows and changes. As
//! for Git, `session`: in the copy of this session, if it has one.

use std::sync::atomic::Ordering;

use kryn_core::files::{self, FileText, Folder};
use kryn_core::recycle::Recycled;
use kryn_core::tools::{self, ProjectFiles};
use kryn_core::{sessions, CoreError, Result};
use tauri::{Emitter, Manager, State, Window, WindowEvent};
use tauri_plugin_opener::reveal_item_in_dir;

use crate::state::{with_storage, AppState};

#[tauri::command]
pub async fn files_list(state: State<'_, AppState>, project: i64, session: Option<i64>) -> Result<ProjectFiles> {
    with_storage(&state, move |s| Ok(tools::list_files(&sessions::folder(&s.data, project, session)?))).await
}

#[tauri::command]
pub async fn files_folder(state: State<'_, AppState>, project: i64, session: Option<i64>, path: String) -> Result<Folder> {
    with_storage(&state, move |s| files::folder(&sessions::folder(&s.data, project, session)?, &path)).await
}

#[tauri::command]
pub async fn files_read(state: State<'_, AppState>, project: i64, session: Option<i64>, path: String, reveal: bool) -> Result<FileText> {
    with_storage(&state, move |s| files::read(&sessions::folder(&s.data, project, session)?, &path, reveal)).await
}

/// Returns the version of what was written.
#[tauri::command]
pub async fn files_write(
    state: State<'_, AppState>,
    project: i64,
    session: Option<i64>,
    path: String,
    text: String,
    version: Option<String>,
) -> Result<String> {
    with_storage(&state, move |s| files::write(&sessions::folder(&s.data, project, session)?, &path, &text, version.as_deref())).await
}

/// Returns the path of what was created.
#[tauri::command]
pub async fn files_create(state: State<'_, AppState>, project: i64, session: Option<i64>, path: String, folder: bool) -> Result<String> {
    with_storage(&state, move |s| files::create(&sessions::folder(&s.data, project, session)?, &path, folder)).await
}

/// Returns the new path.
#[tauri::command]
pub async fn files_rename(state: State<'_, AppState>, project: i64, session: Option<i64>, from: String, to: String) -> Result<String> {
    with_storage(&state, move |s| files::rename(&sessions::folder(&s.data, project, session)?, &from, &to)).await
}

/// False if nothing was deleted: what is too large for the Recycle Bin would be lost, and the
/// user said no when Windows asked.
#[tauri::command]
pub async fn files_delete(window: Window, state: State<'_, AppState>, project: i64, session: Option<i64>, path: String) -> Result<bool> {
    #[cfg(windows)]
    let owner = window.hwnd().map_or(0, |h| h.0 as isize);
    #[cfg(not(windows))]
    let owner = { let _ = window; 0 };
    with_storage(&state, move |s| Ok(files::delete(&sessions::folder(&s.data, project, session)?, &path, owner)? != Recycled::Kept)).await
}

/// Shows a file or a folder in the Explorer, selected in the folder that holds it: nothing is run.
#[tauri::command]
pub async fn files_reveal(state: State<'_, AppState>, project: i64, session: Option<i64>, path: String) -> Result<()> {
    let at = with_storage(&state, {
        let path = path.clone();
        move |s| files::for_shell(&sessions::folder(&s.data, project, session)?, &path)
    })
    .await?;
    // A thread of its own: the Shell sets it up for itself.
    let shown = move || std::thread::spawn(move || reveal_item_in_dir(at).map_err(|e| e.to_string())).join();
    tauri::async_runtime::spawn_blocking(shown)
        .await
        .map_err(|e| CoreError::Internal(e.to_string()))?
        .unwrap_or_else(|_| Err("the task failed".into()))
        .map_err(|e| CoreError::InvalidInput(format!("“{path}” cannot be shown in the Explorer: {e}")))
}

/// Whether the interface has texts that are not saved: the window then asks before it closes.
#[tauri::command]
pub fn files_unsaved(state: State<'_, AppState>, unsaved: bool) {
    state.unsaved_files.store(unsaved, Ordering::Relaxed);
}

/// The user agreed to lose them.
#[tauri::command]
pub fn files_quit(window: Window, state: State<'_, AppState>) -> Result<()> {
    state.unsaved_files.store(false, Ordering::Relaxed);
    window.close().map_err(|e| CoreError::Internal(format!("could not close the window: {e}")))
}

pub fn on_window_event(window: &Window, event: &WindowEvent) {
    let WindowEvent::CloseRequested { api, .. } = event else { return };
    if window.label() == "main" && window.state::<AppState>().unsaved_files.load(Ordering::Relaxed) {
        api.prevent_close();
        let _ = window.emit("kryn://unsaved", ());
    }
}
