//! Scheduled tasks: starts those whose time has come, while Kryn is open.

use std::time::Duration;

use kryn_core::schedules::{self, Schedule, ScheduleInput};
use kryn_core::storage::Storage;
use kryn_core::{agents, projects, providers, sessions, Result};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use super::sessions::{new_session, send};
use crate::state::{with_storage, AppState};

/// A scheduled task started, could not, or was missed.
const SCHEDULE_EVENT: &str = "kryn://schedule";
const CHECK_EVERY: Duration = Duration::from_secs(15);

#[derive(Clone, Serialize)]
struct ScheduleChanged {
    name: String,
    missed: bool,
    error: Option<String>,
}

pub fn init(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(CHECK_EVERY).await;
            // Without storage, the top bar says it.
            let due = with(&app, |s| schedules::take_due(&s.data)).await.unwrap_or_default();
            for d in due {
                let error = if d.missed { None } else { launch(&app, d.id).await.err().map(|e| e.to_string()) };
                let _ = app.emit(SCHEDULE_EVENT, ScheduleChanged { name: d.name, missed: d.missed, error });
            }
        }
    });
}

async fn with<T: Send + 'static>(app: &AppHandle, f: impl FnOnce(&Storage) -> Result<T> + Send + 'static) -> Result<T> {
    with_storage(&app.state::<AppState>(), f).await
}

/// Sends its message in a new session. What prevents it is kept with the task.
async fn launch(app: &AppHandle, id: i64) -> Result<i64> {
    let result = start(app, id).await;
    if let Err(e) = &result {
        let error = e.to_string();
        with(app, move |s| schedules::set_error(&s.data, id, &error)).await?;
    }
    result
}

async fn start(app: &AppHandle, id: i64) -> Result<i64> {
    let (session, prompt) = with(app, move |s| {
        let schedule = schedules::get(&s.data, id)?;
        schedules::check_free(&s.data, id)?;
        providers::check_alone(&providers::get(&s.config, schedule.provider_id)?)?;
        let session = new_session(s, Some(schedule.project_id), schedule.provider_id, &schedule.model, schedule.agent_id)?.id;
        schedules::attach(&s.data, &schedule, session)?;
        Ok((session, schedule.prompt))
    })
    .await?;
    if let Err(e) = send(app, session, prompt, vec![], None, None, true).await {
        // Nothing was said in it.
        with(app, move |s| sessions::delete(&s.data, session, false)).await?;
        return Err(e);
    }
    with(app, move |s| schedules::started(&s.data, id)).await?;
    Ok(session)
}

/// Of every project.
#[tauri::command]
pub async fn schedules_list(state: State<'_, AppState>) -> Result<Vec<Schedule>> {
    with_storage(&state, |s| schedules::list(&s.data)).await
}

#[tauri::command]
pub async fn schedules_save(state: State<'_, AppState>, input: ScheduleInput) -> Result<Schedule> {
    with_storage(&state, move |s| {
        projects::get(&s.data, input.project_id)?;
        let provider = providers::get(&s.config, input.provider_id)?;
        providers::check_alone(&provider)?;
        projects::check_provider(&s.data, input.project_id, &provider)?;
        if let Some(agent) = input.agent_id {
            agents::get(&s.config, agent)?;
        }
        schedules::save(&s.data, &input)
    })
    .await
}

#[tauri::command]
pub async fn schedules_set_paused(state: State<'_, AppState>, id: i64, paused: bool) -> Result<()> {
    with_storage(&state, move |s| schedules::set_paused(&s.data, id, paused)).await
}

/// Now, besides its times. Returns the session.
#[tauri::command]
pub async fn schedules_run(app: AppHandle, id: i64) -> Result<i64> {
    launch(&app, id).await
}

#[tauri::command]
pub async fn schedules_dismiss(state: State<'_, AppState>, id: i64) -> Result<()> {
    with_storage(&state, move |s| schedules::dismiss(&s.data, id)).await
}

#[tauri::command]
pub async fn schedules_delete(state: State<'_, AppState>, id: i64) -> Result<()> {
    with_storage(&state, move |s| schedules::delete(&s.data, id)).await
}
