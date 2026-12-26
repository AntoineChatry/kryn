//! "Check" button of a session: the command of the project chosen by the user.

use kryn_core::checks::{self, Check, CheckRun};
use kryn_core::project_file;
use kryn_core::sessions::{self, CancellationToken};
use kryn_core::storage::Storage;
use kryn_core::{projects, CoreError, Result};
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::State;

use crate::state::{with_storage, AppState};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectCheck {
    check: Option<Check>,
    /// A usual command for this kind of project, when none is chosen.
    suggestion: Option<String>,
    default_timeout_s: u64,
}

#[tauri::command]
pub async fn checks_get(state: State<'_, AppState>, project: i64) -> Result<ProjectCheck> {
    with_storage(&state, move |s| {
        let check = checks::get(&s.data, project)?;
        let suggestion = match check {
            Some(_) => None,
            None => checks::suggest(std::path::Path::new(&projects::get(&s.data, project)?.path)),
        };
        Ok(ProjectCheck { check, suggestion, default_timeout_s: checks::DEFAULT_TIMEOUT })
    })
    .await
}

#[tauri::command]
pub async fn checks_set(state: State<'_, AppState>, project: i64, check: Option<Check>) -> Result<Option<Check>> {
    with_storage(&state, move |s| checks::set(&s.data, project, check)).await
}

/// Stops the check of a session, if one runs, and waits for its end: its processes
/// may still use the folder (the copy of the session that is being deleted, for example).
pub async fn stop_and_wait(state: &AppState, session: i64) -> Result<()> {
    if let Some(t) = state.checks()?.get(&session) {
        t.cancel();
    }
    for _ in 0..100 {
        if !state.checks()?.contains_key(&session) {
            break;
        }
        let pause = || std::thread::sleep(std::time::Duration::from_millis(100));
        let _ = tauri::async_runtime::spawn_blocking(pause).await;
    }
    Ok(())
}

/// Runs the check of the project in the folder of the session. The output so far arrives on `channel`.
#[tauri::command]
pub async fn checks_run(state: State<'_, AppState>, session: i64, channel: Channel<String>) -> Result<CheckRun> {
    let live = move |text| {
        let _ = channel.send(text);
    };
    run(&state, session, live, |s, project| {
        checks::get(&s.data, project)?.ok_or_else(|| CoreError::InvalidInput("No check command for this project.".into()))
    })
    .await
}

/// Runs the command that `choose` gives (for this project) in the folder of the session: its copy of
/// the project if it has one. A check of this session still running (the interface was reloaded and
/// no longer shows it) is stopped first.
pub async fn run(
    state: &AppState,
    session: i64,
    live: impl Fn(String) + Send + 'static,
    choose: impl FnOnce(&Storage, i64) -> Result<Check> + Send + 'static,
) -> Result<CheckRun> {
    stop_and_wait(state, session).await?;
    let stop = CancellationToken::new();
    {
        let mut running = state.checks()?;
        if running.contains_key(&session) {
            return Err(CoreError::InvalidInput("A check is already running in this session.".into()));
        }
        running.insert(session, stop.clone());
    }
    let prepared = with_storage(state, move |s| {
        let project = sessions::get(&s.data, session)?.project_id.ok_or_else(sessions::no_project)?;
        let check = choose(s, project)?;
        let env = project_file::applied(&s.data, project)?;
        Ok((check, sessions::folder(&s.data, project, Some(session))?, env))
    })
    .await;
    let result = match prepared {
        Ok((check, dir, env)) => tauri::async_runtime::spawn_blocking(move || {
            checks::run(&check, &dir, &env, &stop, &live)
        })
        .await
        .map_err(|e| CoreError::Internal(format!("check task failed: {e}")))
        .and_then(|r| r),
        Err(e) => Err(e),
    };
    state.checks()?.remove(&session);
    let run = result?;
    // The result counts more than its line in the journal.
    let _ = with_storage(state, {
        let run = run.clone();
        move |s| {
            kryn_core::storage::events::append(
                &s.data,
                None,
                "check.ran",
                &serde_json::json!({ "session": session, "command": run.command, "passed": run.passed, "exitCode": run.exit_code, "ending": run.ending, "durationMs": run.duration_ms }),
            )
        }
    })
    .await;
    Ok(run)
}

#[tauri::command]
pub async fn checks_stop(state: State<'_, AppState>, session: i64) -> Result<()> {
    if let Some(t) = state.checks()?.get(&session) {
        t.cancel();
    }
    Ok(())
}
