use localpilot_core::agents::{self, Agent, AgentSpec};
use localpilot_core::tools::{self, ToolInfo};
use localpilot_core::Result;
use tauri::State;

use crate::state::{with_storage, AppState};

#[tauri::command]
pub async fn agents_list(state: State<'_, AppState>) -> Result<Vec<Agent>> {
    with_storage(&state, |s| agents::list(&s.config)).await
}

/// Original settings of the presets, to go back to them.
#[tauri::command]
pub fn agents_presets() -> Vec<AgentSpec> {
    agents::presets()
}

/// Tools an agent can have.
#[tauri::command]
pub fn agents_tools() -> Vec<ToolInfo> {
    tools::all()
}

/// Creates (`id` = `None`) or changes an agent.
#[tauri::command]
pub async fn agents_save(state: State<'_, AppState>, id: Option<i64>, spec: AgentSpec) -> Result<Agent> {
    with_storage(&state, move |s| agents::save(&s.config, id, &spec)).await
}

#[tauri::command]
pub async fn agents_delete(state: State<'_, AppState>, id: i64) -> Result<()> {
    with_storage(&state, move |s| agents::delete(&s.config, id)).await
}
