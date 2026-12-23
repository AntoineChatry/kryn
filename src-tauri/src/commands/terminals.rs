use kryn_core::terminal::{self, Event, Opened, Shell, Size, Terminals};
use kryn_core::{project_file, projects, run_commands, sessions, CoreError, Result};
use serde_json::json;
use std::sync::Arc;
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, Manager, State};

use crate::state::{with_storage, AppState};

/// Opening, typing and closing may wait for Windows or for the programs.
async fn off_thread<T: Send + 'static>(
    state: &AppState,
    f: impl FnOnce(&Terminals) -> Result<T> + Send + 'static,
) -> Result<T> {
    let terminals: Arc<Terminals> = state.terminals.clone();
    tauri::async_runtime::spawn_blocking(move || f(&terminals))
        .await
        .map_err(|e| CoreError::Internal(format!("terminal task failed: {e}")))?
}

/// Opens a terminal in the folder of a project, in the copy of a session, or in the folder of
/// the user. The output arrives on `channel` as bytes, then `{ exitCode }` once it has ended.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn terminal_open(
    app: AppHandle,
    state: State<'_, AppState>,
    project_id: Option<i64>,
    // Opens it in the copy of this session instead of the folder of the project.
    session_id: Option<i64>,
    shell: Option<Shell>,
    // Started instead of the shell, with the environment of the project.
    command: Option<String>,
    size: Size,
    channel: Channel<InvokeResponseBody>,
) -> Result<Opened> {
    let cwd: std::path::PathBuf = match (project_id, session_id) {
        (_, Some(id)) => with_storage(&state, move |s| sessions::get(&s.data, id))
            .await?
            .worktree
            .ok_or_else(|| CoreError::InvalidInput("This session has no copy of the project.".into()))?
            .path
            .into(),
        (Some(id), None) => with_storage(&state, move |s| projects::get(&s.data, id)).await?.path.into(),
        (None, None) => app.path().home_dir().map_err(|e| CoreError::Internal(format!("no home folder: {e}")))?,
    };
    let env = match (project_id, &command) {
        (Some(id), Some(_)) => with_storage(&state, move |s| project_file::applied(&s.data, id)).await?,
        _ => Default::default(),
    };
    off_thread(&state, move |t| {
        let on_event = move |e| {
            let _ = channel.send(match e {
                Event::Output(bytes) => InvokeResponseBody::Raw(bytes),
                Event::Exit(code) => InvokeResponseBody::Json(json!({ "exitCode": code }).to_string()),
            });
        };
        match command {
            Some(c) => t.start(&cwd, &run_commands::launch(&c, &cwd, &env)?, size, on_event),
            None => t.open(&cwd, shell, size, on_event),
        }
    })
    .await
}

/// The installed shells, for `terminal_open`.
#[tauri::command]
pub async fn terminal_shells(state: State<'_, AppState>) -> Result<Vec<Shell>> {
    off_thread(&state, |_| Ok(terminal::shells())).await
}

#[tauri::command]
pub async fn terminal_write(state: State<'_, AppState>, id: u32, text: String) -> Result<()> {
    off_thread(&state, move |t| t.write(id, &text)).await
}

#[tauri::command]
pub async fn terminal_resize(state: State<'_, AppState>, id: u32, size: Size) -> Result<()> {
    off_thread(&state, move |t| t.resize(id, size)).await
}

/// The interface displayed `bytes` of output: more may be sent.
#[tauri::command]
pub async fn terminal_seen(state: State<'_, AppState>, id: u32, bytes: usize) -> Result<()> {
    state.terminals.seen(id, bytes)
}

#[tauri::command]
pub async fn terminal_close(state: State<'_, AppState>, id: u32) -> Result<()> {
    off_thread(&state, move |t| {
        t.close(id);
        Ok(())
    })
    .await
}

/// Called when the interface starts: after a reload it no longer knows the open ones.
#[tauri::command]
pub async fn terminal_close_all(state: State<'_, AppState>) -> Result<()> {
    off_thread(&state, |t| {
        t.close_all();
        Ok(())
    })
    .await
}
