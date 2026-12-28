use std::future::Future;
use std::pin::Pin;

use kryn_core::duels::{self, Duel, DuelInput, DuelResult, Ended};
use kryn_core::plans::Launch;
use kryn_core::storage::Storage;
use kryn_core::{CoreError, Result};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use super::plans::{cancel, prepare_copy};
use super::sessions::send;
use crate::state::{with_storage, AppState};

/// A duel or one of its contestants changed.
const DUEL_EVENT: &str = "kryn://duel";

#[derive(Clone, Serialize)]
struct DuelChanged {
    id: i64,
}

fn changed(app: &AppHandle, id: i64) {
    let _ = app.emit(DUEL_EVENT, DuelChanged { id });
}

async fn with<T: Send + 'static>(app: &AppHandle, f: impl FnOnce(&Storage) -> Result<T> + Send + 'static) -> Result<T> {
    with_storage(&app.state::<AppState>(), f).await
}

/// The answer of a session ended: its contestant too, if it is one. For `go_on`.
pub async fn session_ended(app: &AppHandle, session: i64, failed: Option<String>) -> Result<Option<Ended>> {
    with(app, move |s| duels::session_ended(&s.data, session, failed.as_deref())).await
}

/// Runs the command in the copy of this session if it has to, and starts those that waited for it.
pub async fn go_on(app: &AppHandle, session: i64, ended: Result<Option<Ended>>) -> Result<()> {
    let Some(ended) = ended? else { return Ok(()) };
    changed(app, ended.duel);
    if let Some(run) = ended.to_check {
        check(app, ended.duel, session, run);
    }
    start_ready(app, ended.duel).await
}

/// The session of a contestant was deleted: those that waited for it start.
pub async fn session_deleted(app: &AppHandle, duel: i64) -> Result<()> {
    changed(app, duel);
    start_ready(app, duel).await
}

/// Starts the contestants that can.
///
/// Boxed: an answer that ends starts others, whose end comes back here.
fn start_ready(app: &AppHandle, duel: i64) -> Pin<Box<dyn Future<Output = Result<()>> + Send + '_>> {
    Box::pin(async move {
        let state = app.state::<AppState>();
        // Held so that a duel being stopped waits for the sessions it has to stop.
        let _turn = state.duels.lock().await;
        while let Some(started) = with(app, move |s| duels::start_next(s, duel)).await? {
            if let Some(launch) = started.launch {
                let (app, run) = (app.clone(), started.run);
                // Apart: the others start meanwhile.
                tauri::async_runtime::spawn(async move {
                    let session = launch.session_id;
                    if let Err(e) = launch_one(&app, launch, run).await {
                        with(&app, move |s| duels::start_failed(&s.data, session, run, &e.to_string())).await.ok();
                        changed(&app, duel);
                        start_ready(&app, duel).await.ok();
                    }
                });
            }
            changed(app, duel);
        }
        Ok(())
    })
}

async fn launch_one(app: &AppHandle, launch: Launch, run: i64) -> Result<()> {
    let session = launch.session_id;
    if let Some(command) = launch.setup {
        prepare_copy(app, session, command, move |s| {
            if duels::preparing(&s.data, session, run)? { Ok(()) } else { Err(stopped()) }
        })
        .await?;
    }
    let state = app.state::<AppState>();
    let _turn = state.duels.lock().await;
    if !with(app, move |s| duels::sending(&s.data, session, run)).await? {
        return Err(stopped());
    }
    send(app, session, launch.text, vec![], None, None, true).await
}

fn stopped() -> CoreError {
    CoreError::InvalidInput("The preparation of the copy was stopped.".into())
}

/// One at a time, whatever the duel: they would slow each other down.
fn check(app: &AppHandle, duel: i64, session: i64, number: i64) {
    let _ = super::loops::stop(app, session);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let one = state.duel_checks.lock().await;
        let run = super::checks::run(&state, session, |_| {}, move |s, _| {
            duels::check_of(&s.data, session, number)?.ok_or_else(|| CoreError::InvalidInput("The check was stopped.".into()))
        })
        .await
        .map_err(|e| e.to_string());
        drop(one);
        // Changes nothing if the duel was stopped, or the session deleted.
        let _ = with(&app, move |s| duels::checked(&s.data, session, number, &run)).await;
        changed(&app, duel);
        let _ = start_ready(&app, duel).await;
    });
}

/// Of a project, the last one first.
#[tauri::command]
pub async fn duels_list(state: State<'_, AppState>, project_id: i64) -> Result<Vec<Duel>> {
    with_storage(&state, move |s| duels::list(&s.data, project_id)).await
}

/// Creates a duel and starts it.
#[tauri::command]
pub async fn duels_create(app: AppHandle, input: DuelInput) -> Result<i64> {
    let id = with(&app, move |s| duels::create(s, &input)).await?.id;
    // The copies may be long to make: the interface shows the duel meanwhile.
    tauri::async_runtime::spawn(async move { start_ready(&app, id).await });
    Ok(id)
}

/// Stops the contestants at work. What they did is kept.
#[tauri::command]
pub async fn duels_stop(app: AppHandle, state: State<'_, AppState>, id: i64) -> Result<()> {
    // At once, then the one that was starting.
    cancel(&state, &with(&app, move |s| duels::stop(&s.data, id)).await?)?;
    changed(&app, id);
    let _turn = state.duels.lock().await;
    cancel(&state, &with(&app, move |s| duels::stop(&s.data, id)).await?)?;
    changed(&app, id);
    Ok(())
}

/// A contestant that ended without being done goes on, or starts again.
#[tauri::command]
pub async fn duels_retry(app: AppHandle, id: i64, number: u32) -> Result<()> {
    {
        // Its session may be being made.
        let state = app.state::<AppState>();
        let _turn = state.duels.lock().await;
        if let Some(session) = with(&app, move |s| duels::retry(&s.data, id, number)).await? {
            super::loops::stop(&app, session)?;
            super::checks::stop_and_wait(&state, session).await?;
        }
    }
    changed(&app, id);
    start_ready(&app, id).await
}

/// Runs the command again in the copy of a contestant.
#[tauri::command]
pub async fn duels_check(app: AppHandle, id: i64, number: u32) -> Result<()> {
    let (session, run) = with(&app, move |s| duels::check_again(&s.data, id, number)).await?;
    changed(&app, id);
    check(&app, id, session, run);
    Ok(())
}

/// The work of this session was merged into the project: its duel says so, if it is in one.
pub async fn session_merged(app: &AppHandle, session: i64) -> Result<()> {
    if let Some(duel) = with(app, move |s| duels::merged(&s.data, session)).await? {
        changed(app, duel);
    }
    Ok(())
}

/// The user says they already took the work of this session: nothing is merged.
#[tauri::command]
pub async fn duels_keep(app: AppHandle, session: i64) -> Result<()> {
    session_merged(&app, session).await
}

/// Looks for a contestant whose work was merged without Kryn.
#[tauri::command]
pub async fn duels_find_merged(app: AppHandle, id: i64) -> Result<()> {
    if with(&app, move |s| duels::find_merged(&s.data, id)).await? {
        changed(&app, id);
    }
    Ok(())
}

/// What the ranking of the models of a project is made of.
#[tauri::command]
pub async fn duels_results(state: State<'_, AppState>, project_id: i64) -> Result<Vec<DuelResult>> {
    with_storage(&state, move |s| duels::results(&s.data, project_id)).await
}

/// Its sessions stay, with their copies, and its result too unless `forget`.
#[tauri::command]
pub async fn duels_delete(state: State<'_, AppState>, id: i64, forget: bool) -> Result<()> {
    with_storage(&state, move |s| duels::delete(&s.data, id, forget)).await
}
