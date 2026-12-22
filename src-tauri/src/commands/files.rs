//! Files of a project: those a message can name, and what the Files screen shows. As for Git,
//! `session`: in the copy of this session, if it has one.

use kryn_core::files::{self, FileText, Folder};
use kryn_core::tools::{self, ProjectFiles};
use kryn_core::{sessions, Result};
use tauri::State;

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
