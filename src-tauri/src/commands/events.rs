use localpilot_core::storage::events::{self, EventRecord};
use localpilot_core::Result;
use tauri::State;

use crate::state::{with_storage, AppState};

#[tauri::command]
pub async fn events_recent(state: State<'_, AppState>, limit: u32) -> Result<Vec<EventRecord>> {
    let limit = limit.min(500);
    with_storage(&state, move |s| events::recent(&s.data, limit)).await
}
