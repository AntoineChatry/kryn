use std::future::Future;
use std::pin::Pin;

use kryn_core::plans::{self, Launch, Plan, TaskInput};
use kryn_core::storage::Storage;
use kryn_core::sessions::{self, CancellationToken};
use kryn_core::{checks, project_file, CoreError, Result};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use super::sessions::send;
use crate::state::{with_storage, AppState};

/// A plan or one of its tasks changed.
const PLAN_EVENT: &str = "kryn://plan";

#[derive(Clone, Serialize)]
struct PlanChanged {
    id: i64,
}

fn changed(app: &AppHandle, id: i64) {
    let _ = app.emit(PLAN_EVENT, PlanChanged { id });
}

async fn with<T: Send + 'static>(app: &AppHandle, f: impl FnOnce(&Storage) -> Result<T> + Send + 'static) -> Result<T> {
    with_storage(&app.state::<AppState>(), f).await
}

/// The answer of a session ended: its task too. Returns its plan, for `go_on`.
pub async fn session_ended(app: &AppHandle, session: i64, failed: Option<String>) -> Result<Option<i64>> {
    with(app, move |s| plans::session_ended(&s.data, session, failed.as_deref())).await
}

/// The tasks that waited for this one may start.
pub async fn go_on(app: &AppHandle, plan: Result<Option<i64>>) -> Result<()> {
    let Some(plan) = plan? else { return Ok(()) };
    changed(app, plan);
    let state = app.state::<AppState>();
    let _turn = state.plans.lock().await;
    start_ready(app, plan).await
}

/// Starts the tasks that can. To call with `AppState::plans` held, so that a plan being
/// stopped waits for the sessions it has to stop.
///
/// Boxed: an answer that ends starts others, whose end comes back here.
fn start_ready(app: &AppHandle, plan: i64) -> Pin<Box<dyn Future<Output = Result<()>> + Send + '_>> {
    Box::pin(async move {
        while let Some(started) = with(app, move |s| plans::start_next(s, plan)).await? {
            if let Some(launch) = started.launch {
                launch_task(app, launch).await?;
            }
            changed(app, plan);
        }
        Ok(())
    })
}

/// A message that cannot be sent is the error of its task, not of the plan. A new copy is
/// prepared first, apart: the other tasks start meanwhile.
async fn launch_task(app: &AppHandle, launch: Launch) -> Result<()> {
    let Some(command) = launch.setup.clone() else { return send_task(app, launch).await };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let session = launch.session_id;
        let sent = match prepare_copy(&app, session, command, |_| Ok(())).await {
            Ok(()) => {
                let state = app.state::<AppState>();
                let _turn = state.plans.lock().await;
                // Stopped meanwhile: it starts again when the plan is resumed.
                if with(&app, move |s| plans::may_send(&s.data, session)).await.unwrap_or(false) {
                    send_task(&app, launch).await
                } else {
                    Err(CoreError::InvalidInput("The preparation of the copy was stopped.".into()))
                }
            }
            Err(e) => Err(e),
        };
        if let Err(e) = sent {
            let error = e.to_string();
            go_on(&app, with(&app, move |s| plans::session_ended(&s.data, session, Some(&error))).await).await.ok();
        }
    });
    Ok(())
}

/// Runs the command of preparation in the copy of `session`, as a check: stopping the plan
/// or deleting the session stops it.
/// `wanted` is asked once it can be stopped: an error if it no longer has to run.
pub(super) async fn prepare_copy(
    app: &AppHandle,
    session: i64,
    command: String,
    wanted: impl FnOnce(&Storage) -> Result<()> + Send + 'static,
) -> Result<()> {
    let state = app.state::<AppState>();
    let stop = CancellationToken::new();
    state.checks()?.insert(session, stop.clone());
    let place = with(app, move |s| {
        wanted(s)?;
        let project = sessions::get(&s.data, session)?.project_id.ok_or_else(sessions::no_project)?;
        Ok((sessions::folder(&s.data, project, Some(session))?, project_file::applied(&s.data, project)?))
    })
    .await;
    let result = match place {
        Ok((dir, env)) => tauri::async_runtime::spawn_blocking(move || checks::prepare_copy(&command, &dir, &env, &stop))
            .await
            .map_err(|e| CoreError::Internal(format!("preparation task failed: {e}")))
            .and_then(|r| r),
        Err(e) => Err(e),
    };
    state.checks()?.remove(&session);
    result
}

async fn send_task(app: &AppHandle, launch: Launch) -> Result<()> {
    let session = launch.session_id;
    // A task goes on in a session where the user had asked for a loop.
    super::loops::stop(app, session)?;
    if let Err(e) = send(app, session, launch.text, vec![], None, None, true).await {
        let error = e.to_string();
        with(app, move |s| plans::session_ended(&s.data, session, Some(&error))).await?;
    }
    Ok(())
}

#[tauri::command]
pub async fn plans_list(state: State<'_, AppState>, project_id: i64) -> Result<Vec<Plan>> {
    with_storage(&state, move |s| plans::list(&s.data, project_id)).await
}

/// Approved plans not finished, all projects (Dashboard).
#[tauri::command]
pub async fn plans_under_way(state: State<'_, AppState>) -> Result<Vec<Plan>> {
    with_storage(&state, |s| plans::under_way(&s.data)).await
}

/// Asks an agent for a plan. Its tasks arrive when it answers.
#[tauri::command]
pub async fn plans_create(
    app: AppHandle,
    project_id: i64,
    agent_id: i64,
    provider_id: i64,
    model: String,
    request: String,
) -> Result<Plan> {
    let (plan, launch) =
        with(&app, move |s| plans::create(s, project_id, agent_id, provider_id, &model, &request)).await?;
    if let Err(e) = send(&app, launch.session_id, launch.text, vec![], None, None, true).await {
        let (id, session) = (plan.id, launch.session_id);
        with(&app, move |s| {
            plans::delete(&s.data, id)?;
            kryn_core::sessions::delete(&s.data, session, false)
        })
        .await?;
        return Err(e);
    }
    Ok(plan)
}

#[tauri::command]
pub async fn plans_save(state: State<'_, AppState>, id: i64, title: String, tasks: Vec<TaskInput>) -> Result<Plan> {
    with_storage(&state, move |s| plans::save(s, id, &title, &tasks)).await
}

#[tauri::command]
pub async fn plans_approve(app: AppHandle, state: State<'_, AppState>, id: i64, autonomous: bool) -> Result<()> {
    let _turn = state.plans.lock().await;
    with(&app, move |s| plans::approve(s, id, autonomous)).await?;
    changed(&app, id);
    start_ready(&app, id).await
}

#[tauri::command]
pub async fn plans_refuse(state: State<'_, AppState>, id: i64) -> Result<()> {
    with_storage(&state, move |s| plans::refuse(&s.data, id)).await
}

/// Stops the tasks in progress. What they did is kept.
#[tauri::command]
pub async fn plans_stop(app: AppHandle, state: State<'_, AppState>, id: i64) -> Result<()> {
    // At once, even if tasks are being started: no other one will.
    cancel(&state, &with(&app, move |s| plans::stop(&s.data, id)).await?)?;
    changed(&app, id);
    // Then the one that was starting.
    let _turn = state.plans.lock().await;
    cancel(&state, &with(&app, move |s| plans::running_sessions(&s.data, id)).await?)
}

/// Their answers, and the preparation of their copies.
pub(super) fn cancel(state: &AppState, sessions: &[i64]) -> Result<()> {
    let runs = state.runs()?;
    sessions.iter().filter_map(|s| runs.get(s)).for_each(|t| t.cancel());
    let checks = state.checks()?;
    sessions.iter().filter_map(|s| checks.get(s)).for_each(|t| t.cancel());
    Ok(())
}

#[tauri::command]
pub async fn plans_resume(app: AppHandle, state: State<'_, AppState>, id: i64) -> Result<()> {
    let _turn = state.plans.lock().await;
    for launch in with(&app, move |s| plans::resume(s, id)).await? {
        launch_task(&app, launch).await?;
    }
    changed(&app, id);
    start_ready(&app, id).await
}

/// Starts again one task that ended without being done.
#[tauri::command]
pub async fn plans_retry(app: AppHandle, state: State<'_, AppState>, id: i64, number: u32) -> Result<()> {
    let _turn = state.plans.lock().await;
    if let Some(launch) = with(&app, move |s| plans::retry(&s.data, id, number)).await? {
        launch_task(&app, launch).await?;
    }
    changed(&app, id);
    start_ready(&app, id).await
}

/// The user judges that a task is done.
#[tauri::command]
pub async fn plans_mark_done(app: AppHandle, id: i64, number: u32) -> Result<()> {
    with(&app, move |s| plans::mark_done(&s.data, id, number)).await?;
    go_on(&app, Ok(Some(id))).await
}

#[tauri::command]
pub async fn plans_delete(state: State<'_, AppState>, id: i64) -> Result<()> {
    with_storage(&state, move |s| plans::delete(&s.data, id)).await
}
