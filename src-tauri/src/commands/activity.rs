use kryn_core::activity::{self, Entry, Filter, ModelUse};
use kryn_core::system::Load;
use kryn_core::{CoreError, Result};
use tauri::State;

use crate::state::{with_storage, AppState};

/// Usages are measured since the previous call.
#[tauri::command]
pub async fn system_load(state: State<'_, AppState>) -> Result<Load> {
    let monitor = state.monitor.clone();
    tauri::async_runtime::spawn_blocking(move || monitor.lock().unwrap_or_else(|e| e.into_inner()).measure())
        .await
        .map_err(|e| CoreError::Internal(format!("measure failed: {e}")))
}

/// `hours`: only the last ones.
#[tauri::command]
pub async fn model_usage(state: State<'_, AppState>, hours: Option<u32>) -> Result<Vec<ModelUse>> {
    with_storage(&state, move |s| activity::usage(&s.data, hours)).await
}

#[tauri::command]
pub async fn activity_log(state: State<'_, AppState>, filter: Filter, limit: u32) -> Result<Vec<Entry>> {
    let limit = limit.min(500);
    with_storage(&state, move |s| activity::log(&s.data, &filter, limit)).await
}
