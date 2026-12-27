//! Questions asked beside a session (`kryn_core::sessions::side`).

use kryn_core::llm::Endpoint;
use kryn_core::sessions::side::{self, Exchange, SideAnswer, SideEvent, SideUse};
use kryn_core::sessions::{self, CancellationToken};
use kryn_core::model_params::{self, ModelParams};
use kryn_core::projects::{self, Project};
use kryn_core::providers::{self, ProviderConfig};
use kryn_core::sessions::Session;
use kryn_core::storage::Storage;
use kryn_core::{CoreError, Result};
use tauri::ipc::Channel;
use tauri::State;

use crate::state::{with_storage, AppState};

/// Stops the question asked beside a session, if there is one, and waits for its end.
pub async fn stop_and_wait(state: &AppState, session: i64) -> Result<()> {
    if let Some(t) = state.sides()?.get(&session) {
        t.cancel();
    }
    for _ in 0..100 {
        if !state.sides()?.contains_key(&session) {
            break;
        }
        let pause = || std::thread::sleep(std::time::Duration::from_millis(100));
        let _ = tauri::async_runtime::spawn_blocking(pause).await;
    }
    Ok(())
}

/// `earlier`: the questions already asked, with their answers. One still being answered (the
/// interface was reloaded and no longer shows it) is stopped first.
#[tauri::command]
pub async fn side_ask(
    state: State<'_, AppState>,
    session: i64,
    question: String,
    earlier: Vec<Exchange>,
    channel: Channel<SideEvent>,
) -> Result<SideAnswer> {
    stop_and_wait(&state, session).await?;
    let stop = CancellationToken::new();
    {
        let mut asked = state.sides()?;
        if asked.contains_key(&session) {
            return Err(CoreError::InvalidInput("A side question is already being answered in this session.".into()));
        }
        asked.insert(session, stop.clone());
    }
    let answer = answer(&state, session, &question, &earlier, &channel, &stop).await;
    state.sides()?.remove(&session);
    answer
}

/// What it takes to ask the model of a session.
pub fn endpoint(s: &Storage, id: i64) -> Result<(Session, Option<Project>, ProviderConfig, Endpoint, ModelParams)> {
    let session = sessions::get(&s.data, id)?;
    sessions::check_own(&session)?;
    if session.antigravity {
        return Err(sessions::agy::not_with_it());
    }
    let project = session.project_id.map(|p| projects::get(&s.data, p)).transpose()?;
    let provider = providers::get(&s.config, session.provider_id).map_err(|_| {
        CoreError::InvalidInput(format!(
            "The provider “{}” no longer exists: choose another model for this session.",
            session.provider_name
        ))
    })?;
    providers::check_enabled(&provider)?;
    let ep = Endpoint::new(&provider, providers::key(&provider)?);
    let params = model_params::get(&s.config, session.provider_id, &session.model)?;
    Ok((session, project, provider, ep, params))
}

async fn answer(
    state: &AppState,
    id: i64,
    question: &str,
    earlier: &[Exchange],
    channel: &Channel<SideEvent>,
    stop: &CancellationToken,
) -> Result<SideAnswer> {
    let (session, project, provider, ep, params) = with_storage(state, move |s| endpoint(s, id)).await?;
    state.slots.set_limit(provider.id, provider.parallel());
    let storage = state.storage()?;
    side::ask(&storage, &state.http, &ep, &params, project.as_ref(), &session, question, earlier, &state.mcp, &state.slots, stop, &|ev| {
        let _ = channel.send(ev);
    })
    .await
}

/// What the side questions of a session used.
#[tauri::command]
pub async fn side_uses(state: State<'_, AppState>, session: i64) -> Result<Vec<SideUse>> {
    with_storage(&state, move |s| side::uses(&s.data, session)).await
}

#[tauri::command]
pub async fn side_stop(state: State<'_, AppState>, session: i64) -> Result<()> {
    if let Some(t) = state.sides()?.get(&session) {
        t.cancel();
    }
    Ok(())
}
