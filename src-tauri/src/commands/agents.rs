use kryn_core::agents::{self, Agent, AgentSpec, Role};
use kryn_core::routing::{self, Route};
use kryn_core::tools::{self, ToolInfo};
use kryn_core::{projects, Result};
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
    with_storage(&state, move |s| {
        // First, as they are in the other database: if the rest fails, it can be tried again.
        // Not for a preset, which cannot be deleted.
        if agents::get(&s.config, id)?.preset.is_none() {
            projects::forget_agent(&s.data, id)?;
        }
        agents::delete(&s.config, id)
    })
    .await
}

/// Tools of MCP servers given to the sessions without agent.
#[tauri::command]
pub async fn agents_assistant_tools(state: State<'_, AppState>) -> Result<Vec<String>> {
    with_storage(&state, |s| agents::assistant_tools(&s.config)).await
}

#[tauri::command]
pub async fn agents_set_assistant_tools(state: State<'_, AppState>, tools: Vec<String>) -> Result<Vec<String>> {
    with_storage(&state, move |s| agents::set_assistant_tools(&s.config, &tools)).await
}

/// Model of each type of task (role of an agent).
#[tauri::command]
pub async fn routing_list(state: State<'_, AppState>) -> Result<Vec<Route>> {
    with_storage(&state, |s| routing::list(&s.config)).await
}

/// Without a provider or a model: back to the default one.
#[tauri::command]
pub async fn routing_set(
    state: State<'_, AppState>,
    role: Role,
    provider_id: Option<i64>,
    model: Option<String>,
) -> Result<Vec<Route>> {
    with_storage(&state, move |s| {
        routing::set(&s.config, role, provider_id.zip(model.as_deref()))?;
        routing::list(&s.config)
    })
    .await
}
