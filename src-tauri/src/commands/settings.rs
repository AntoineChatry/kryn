use std::collections::BTreeMap;

use localpilot_core::storage::settings;
use localpilot_core::Result;
use serde_json::Value;
use tauri::State;

use crate::state::{with_storage, AppState};

#[tauri::command]
pub async fn settings_get(state: State<'_, AppState>, key: String) -> Result<Option<Value>> {
    with_storage(&state, move |s| settings::get(&s.config, &key)).await
}

#[tauri::command]
pub async fn settings_set(state: State<'_, AppState>, key: String, value: Value) -> Result<()> {
    with_storage(&state, move |s| settings::set(&s.config, &key, &value)).await
}

#[tauri::command]
pub async fn settings_delete(state: State<'_, AppState>, key: String) -> Result<bool> {
    with_storage(&state, move |s| settings::delete(&s.config, &key)).await
}

#[tauri::command]
pub async fn settings_list(
    state: State<'_, AppState>,
    prefix: String,
) -> Result<BTreeMap<String, Value>> {
    with_storage(&state, move |s| settings::list_prefix(&s.config, &prefix)).await
}
