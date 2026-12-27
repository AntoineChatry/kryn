//! "Until it passes": the check of the project runs, and tests of its page are played, after each
//! answer of a session; the failure goes back to the agent (`kryn_core::loops`).

use std::time::Duration;

use kryn_core::llm::{self, Endpoint};
use kryn_core::loops::{self, Checked, Chosen, Loop, PageRun, Step, Texts};
use kryn_core::{model_params, providers};
use kryn_core::storage::Storage;
use kryn_core::{CoreError, Result};
use tauri::{AppHandle, Emitter, Manager, State};

use super::sessions::send;
use crate::state::{with_storage, AppState};

/// Longest wait for each server of a relay, all asked at the same time when it starts.
const RELAY_WAIT: Duration = Duration::from_secs(3);

/// The loop of a session changed.
const LOOP_EVENT: &str = "kryn://loop";

/// Changes the loop of this session, if it has one, and shows it.
fn change<T>(app: &AppHandle, session: i64, f: impl FnOnce(&mut Loop) -> T) -> Result<Option<T>> {
    let state = app.state::<AppState>();
    let mut all = state.loops()?;
    let Some(l) = all.get_mut(&session) else { return Ok(None) };
    let out = f(l);
    let _ = app.emit(LOOP_EVENT, &*l);
    Ok(Some(out))
}

/// The loop waits for the next answer of the session, or runs its check at once (`now`).
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn loops_start(app: AppHandle, state: State<'_, AppState>, session: i64, max_fixes: u32, now: bool, chosen: Chosen, relay: Vec<Step>, texts: Texts) -> Result<()> {
    if !relay.is_empty() {
        let (chosen, relay, texts) = (chosen.clone(), relay.clone(), texts.clone());
        let relay = with_storage(&state, move |s| {
            let relay = loops::start(s, session, max_fixes, &chosen, relay, texts)?.relay.into_iter().map(|step| {
                let provider = providers::get(&s.config, step.provider_id)?;
                let tools = model_params::get(&s.config, step.provider_id, &step.model)?.tools;
                Ok((Endpoint::new(&provider, providers::key(&provider)?), step.model, tools))
            });
            relay.collect::<Result<Vec<_>>>()
        })
        .await?;
        check_tools(&state, relay).await?;
    }
    // After the wait: the session may have changed.
    let new = with_storage(&state, move |s| loops::start(s, session, max_fixes, &chosen, relay, texts)).await?;
    if state.runs()?.contains_key(&session) {
        return Err(CoreError::InvalidInput("An answer is already in progress in this session.".into()));
    }
    if state.checks()?.contains_key(&session) {
        return Err(CoreError::InvalidInput("A check is already running in this session.".into()));
    }
    {
        check_none(&state, session)?;
        state.loops()?.insert(session, new);
    }
    if let Some(run) = change(&app, session, |l| now.then(|| l.check_now()))?.flatten() {
        check(&app, session, run);
    }
    Ok(())
}

/// Refuses a model that could not change the files.
async fn check_tools(state: &AppState, relay: Vec<(Endpoint, String, Option<bool>)>) -> Result<()> {
    // All at the same time: one that hangs does not hide the others.
    let asked = relay.into_iter().map(|(ep, model, tools)| {
        let http = state.http.clone();
        tauri::async_runtime::spawn(async move {
            let able = match tools {
                Some(t) => t,
                // Slow or without an answer: asked again when the turn of the model comes.
                None => match tokio::time::timeout(RELAY_WAIT, llm::supports_tools(&http, &ep, &model)).await {
                    Ok(Ok(t)) => t == Some(true),
                    _ => true,
                },
            };
            (model, able)
        })
    });
    for answer in asked.collect::<Vec<_>>() {
        let (model, able) = answer.await.map_err(|e| CoreError::Internal(e.to_string()))?;
        if !able {
            return Err(CoreError::InvalidInput(format!(
                "Nothing says that the model “{}” can use tools: it could not change the files. They can be turned on in Providers, by clicking on the model.",
                model
            )));
        }
    }
    Ok(())
}

/// Ends the loop of this session, with the answer or the check under way. Returns whether there was one.
pub fn stop(app: &AppHandle, session: i64) -> Result<bool> {
    let state = app.state::<AppState>();
    if !state.loops()?.get(&session).is_some_and(Loop::active) {
        return Ok(false);
    }
    change(app, session, Loop::stop)?;
    for token in [state.runs()?.get(&session).cloned(), state.checks()?.get(&session).cloned()].into_iter().flatten() {
        token.cancel();
    }
    Ok(true)
}

#[tauri::command]
pub async fn loops_stop(app: AppHandle, session: i64) -> Result<()> {
    stop(&app, session).map(|_| ())
}

/// Refuses what would change the conversation under a loop.
pub fn check_none(state: &AppState, session: i64) -> Result<()> {
    if state.loops()?.get(&session).is_some_and(Loop::active) {
        return Err(CoreError::InvalidInput("Kryn already checks the answers of this session.".into()));
    }
    Ok(())
}

/// All those of this start of Kryn, ended or not.
#[tauri::command]
pub async fn loops_list(state: State<'_, AppState>) -> Result<Vec<Loop>> {
    Ok(state.loops()?.values().cloned().collect())
}

/// Forgets a loop that has ended.
#[tauri::command]
pub async fn loops_dismiss(state: State<'_, AppState>, session: i64) -> Result<()> {
    let mut all = state.loops()?;
    if all.get(&session).is_some_and(|l| !l.active()) {
        all.remove(&session);
    }
    Ok(())
}

/// A message of the user left: the failures go to the agent that answers it.
pub fn answered_by(state: &AppState, session: i64, agent: Option<i64>) -> Result<()> {
    if let Some(l) = state.loops()?.get_mut(&session).filter(|l| l.active()) {
        l.agent_id = agent;
    }
    Ok(())
}

/// The answer of a session ended, and the session is free. `stopped`: the user asked it to stop.
pub async fn session_ended(app: &AppHandle, session: i64, failed: Option<String>, stopped: bool) -> Result<()> {
    let state = app.state::<AppState>();
    if !state.loops()?.get(&session).is_some_and(Loop::active) {
        return Ok(());
    }
    let status = match with_storage(&state, move |s| loops::status(&s.data, session)).await {
        Ok(status) => status,
        Err(e) => return change(app, session, |l| l.fail(e.to_string())).map(|_| ()),
    };
    // The user already sent another message: its end comes here too.
    if state.runs()?.contains_key(&session) {
        return Ok(());
    }
    if let Some(run) = change(app, session, |l| l.answered(status.as_deref(), failed, stopped))?.flatten() {
        check(app, session, run);
    }
    Ok(())
}

fn check(app: &AppHandle, session: i64, run: u64) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = check_and_go_on(&app, session, run).await {
            let _ = change(&app, session, |l| l.fail(e.to_string()));
        }
    });
}

/// Asked again once it can be stopped: the loop may have been, just before.
fn wanted(app: &AppHandle, session: i64, run: u64) -> Result<()> {
    if app.state::<AppState>().loops()?.get(&session).is_some_and(|l| l.wants(run)) {
        Ok(())
    } else {
        Err(CoreError::InvalidInput("The check was stopped.".into()))
    }
}

/// What the user chose, up to the first failure.
async fn run_all(app: &AppHandle, session: i64, run: u64) -> Result<Checked> {
    let state = app.state::<AppState>();
    let mut done = Checked::default();
    let Some((command, tests)) = state.loops()?.get(&session).map(|l| (l.check.clone(), l.page_tests.clone())) else { return Ok(done) };
    if let Some(command) = command {
        let own = app.clone();
        let choose = move |_: &Storage, _| wanted(&own, session, run).map(|()| command);
        let ran = super::checks::run(&state, session, |_| {}, choose).await?;
        let passed = ran.passed;
        done.command = Some(ran);
        if !passed {
            return Ok(done);
        }
    }
    for test in tests {
        let result = super::page_tests::play_in(app, session, &test, || wanted(app, session, run)).await?;
        let passed = result.passed;
        done.page = Some(PageRun { test, result });
        if !passed {
            break;
        }
    }
    Ok(done)
}

async fn check_and_go_on(app: &AppHandle, session: i64, run: u64) -> Result<()> {
    let state = app.state::<AppState>();
    let result = run_all(app, session, run).await.map_err(|e| e.to_string());
    let seen = state.loops()?.get(&session).cloned();
    let Some(seen) = seen else { return Ok(()) };
    let tests = with_storage(&state, move |s| seen.find_tests_changed(&s.data)).await?;
    let busy = state.runs()?.contains_key(&session);
    let next = change(app, session, |l| {
        l.tests_changed = tests;
        l.checked(run, result, busy).map(|text| (text, l.agent_id, l.step().cloned()))
    })?;
    let Some((text, agent, model)) = next.flatten() else { return Ok(()) };
    if let Err(e) = send(app, session, text, vec![], agent, model, true).await {
        // The user was quicker: the end of that answer is checked.
        return if state.runs()?.contains_key(&session) { Ok(()) } else { Err(e) };
    }
    // Stopped while the message was leaving: its answer must not go on.
    let active = state.loops()?.get(&session).is_some_and(Loop::active);
    if let Some(token) = state.runs()?.get(&session).filter(|_| !active) {
        token.cancel();
    }
    Ok(())
}
