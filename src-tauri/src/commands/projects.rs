use std::path::{Path, PathBuf};

use kryn_core::folders::{self, ProjectFolder};
use kryn_core::git::{self, GitStatus};
use kryn_core::permissions::{self, AllowedCommand};
use kryn_core::project_file::{self, Status};
use kryn_core::projects::{self, PreferredModel, Project};
use kryn_core::run_commands::{self, RunCommands};
use kryn_core::sessions;
use kryn_core::{CoreError, Result};
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

use crate::state::{with_storage, AppState};

#[tauri::command]
pub async fn projects_list(state: State<'_, AppState>) -> Result<Vec<Project>> {
    with_storage(&state, |s| projects::list(&s.data)).await
}

/// Native folder picker, run on a blocking thread (it must not run on the main thread).
/// Returns `None` when the user cancels.
#[tauri::command]
pub async fn projects_pick_folder(app: AppHandle, title: String) -> Result<Option<String>> {
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog().file().set_title(title).blocking_pick_folder()
    })
    .await
    .map_err(|e| CoreError::Internal(format!("dialog task failed: {e}")))?;
    match picked {
        None => Ok(None),
        Some(fp) => fp
            .into_path()
            .map(|p| Some(p.to_string_lossy().into_owned()))
            .map_err(|e| CoreError::InvalidInput(format!("Unsupported path: {e}"))),
    }
}

/// Registers a folder. The path is validated by the core (exists, is a directory).
#[tauri::command]
pub async fn projects_add(state: State<'_, AppState>, path: String) -> Result<Project> {
    with_storage(&state, move |s| projects::add(&s.data, &PathBuf::from(path))).await
}

/// Removes a project from the list. Files on disk are never touched.
#[tauri::command]
pub async fn projects_remove(app: AppHandle, state: State<'_, AppState>, id: i64) -> Result<()> {
    // Its sessions go with it: stop their answers first (one may be waiting for the user).
    let sessions = with_storage(&state, move |s| sessions::list(&s.data, id)).await?;
    // Removal will be refused: nothing to stop.
    let refused = sessions.iter().any(|s| s.worktree.is_some());
    for s in sessions.iter().filter(|_| !refused) {
        super::loops::stop(&app, s.id)?;
        state.loops()?.remove(&s.id);
        if let Some(t) = state.runs()?.get(&s.id) {
            t.cancel();
        }
        super::checks::stop_and_wait(&state, s.id).await?;
        super::side::stop_and_wait(&state, s.id).await?;
    }
    with_storage(&state, move |s| projects::remove(&s.data, id)).await
}

#[tauri::command]
pub async fn projects_set_setup(state: State<'_, AppState>, id: i64, command: Option<String>) -> Result<Project> {
    with_storage(&state, move |s| projects::set_setup(&s.data, id, command.as_deref())).await
}

#[tauri::command]
pub async fn projects_set_preferred(
    state: State<'_, AppState>,
    id: i64,
    agent: Option<i64>,
    model: Option<PreferredModel>,
) -> Result<Project> {
    with_storage(&state, move |s| projects::set_preferred(s, id, agent, model.as_ref())).await
}

#[tauri::command]
pub async fn projects_set_local_only(state: State<'_, AppState>, id: i64, on: bool) -> Result<Project> {
    let (project, active) = with_storage(&state, move |s| Ok((projects::set_local_only(&s.data, id, on)?, sessions::active(&s.data)?))).await?;
    // The others stop at their next request. An answer of Antigravity makes its own, out of reach.
    if on {
        let runs = state.runs()?;
        for s in active.iter().filter(|s| s.antigravity && s.project_id == Some(id)) {
            if let Some(token) = runs.get(&s.id) {
                token.cancel();
            }
        }
    }
    Ok(project)
}

/// `session`: those of its copy of the project, if it has one.
#[tauri::command]
pub async fn run_commands(state: State<'_, AppState>, project: i64, session: Option<i64>) -> Result<RunCommands> {
    with_storage(&state, move |s| run_commands::list(&s.data, project, session)).await
}

#[tauri::command]
pub async fn run_commands_set(state: State<'_, AppState>, project: i64, commands: Vec<String>) -> Result<Vec<String>> {
    with_storage(&state, move |s| run_commands::set(&s.data, project, &commands)).await
}

#[tauri::command]
pub async fn projects_mark_opened(state: State<'_, AppState>, id: i64) -> Result<Project> {
    with_storage(&state, move |s| projects::mark_opened(&s.data, id)).await
}

/// Opens the project folder in the system file manager.
#[tauri::command]
pub async fn projects_open_folder(
    app: AppHandle,
    state: State<'_, AppState>,
    id: i64,
) -> Result<()> {
    let project = with_storage(&state, move |s| projects::get(&s.data, id)).await?;
    app.opener()
        .open_path(&project.path, None::<&str>)
        .map_err(|e| CoreError::Internal(format!("could not open {}: {e}", project.path)))
}

/// Git state of a project folder (may take a while on large repositories).
#[tauri::command]
pub async fn projects_git_status(state: State<'_, AppState>, id: i64) -> Result<GitStatus> {
    let project = with_storage(&state, move |s| projects::get(&s.data, id)).await?;
    tauri::async_runtime::spawn_blocking(move || git::status(&PathBuf::from(project.path)))
        .await
        .map_err(|e| CoreError::Internal(format!("git task failed: {e}")))
}

/// Folders outside the project that its agents can reach.
#[tauri::command]
pub async fn folders_list(state: State<'_, AppState>, project: i64) -> Result<Vec<ProjectFolder>> {
    with_storage(&state, move |s| folders::list(&s.data, project)).await
}

#[tauri::command]
pub async fn folders_add(state: State<'_, AppState>, project: i64, path: String) -> Result<ProjectFolder> {
    with_storage(&state, move |s| folders::add(&s.data, project, Path::new(path.trim()))).await
}

#[tauri::command]
pub async fn folders_set_write(state: State<'_, AppState>, id: i64, on: bool) -> Result<()> {
    with_storage(&state, move |s| folders::set_write(&s.data, id, on)).await
}

#[tauri::command]
pub async fn folders_remove(state: State<'_, AppState>, id: i64) -> Result<()> {
    with_storage(&state, move |s| folders::remove(&s.data, id)).await
}

/// Commands the agents run without asking in this project, at the Autonomous level.
#[tauri::command]
pub async fn allowed_commands_list(state: State<'_, AppState>, project: i64) -> Result<Vec<AllowedCommand>> {
    with_storage(&state, move |s| permissions::allowed_commands(&s.data, project)).await
}

#[tauri::command]
pub async fn allowed_commands_remove(state: State<'_, AppState>, id: i64) -> Result<()> {
    with_storage(&state, move |s| permissions::forget_command(&s.data, id)).await
}

/// Message templates of the project (`/name` in the message box).
#[tauri::command]
pub async fn prompts_list(state: State<'_, AppState>, project: i64) -> Result<kryn_core::prompts::Templates> {
    with_storage(&state, move |s| kryn_core::prompts::list(std::path::Path::new(&projects::get(&s.data, project)?.path))).await
}

/// `.kryn/project.toml` of the project and whether the user approved it.
#[tauri::command]
pub async fn project_file_get(state: State<'_, AppState>, project: i64) -> Result<Status> {
    with_storage(&state, move |s| project_file::status(&s.data, project)).await
}

/// `content`: the text shown to the user.
#[tauri::command]
pub async fn project_file_approve(state: State<'_, AppState>, project: i64, content: String) -> Result<()> {
    with_storage(&state, move |s| project_file::approve(&s.data, project, &content)).await
}

#[tauri::command]
pub async fn project_file_revoke(state: State<'_, AppState>, project: i64) -> Result<()> {
    with_storage(&state, move |s| project_file::revoke(&s.data, project)).await
}
