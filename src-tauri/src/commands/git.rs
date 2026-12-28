use kryn_core::git::conflicts::{self, Side};
use kryn_core::git::merge::{self, Agreed, Preview, Work};
use kryn_core::git::read::{Branch, Changes, Commit, CommitDetail, DiffQuery, GitDiff, Repo};
use kryn_core::git::write::{self, Committed, Exchanged};
use kryn_core::sessions;
use kryn_core::Result;
use tauri::{AppHandle, State};

use crate::state::{with_storage, AppState};

/// Commits sent at a time.
const PAGE: u32 = 50;

/// `session`: the repository is the copy of this session, if it has one.
async fn with_repo<T, F>(state: &AppState, project: i64, session: Option<i64>, f: F) -> Result<T>
where
    T: Send + 'static,
    F: FnOnce(&Repo) -> Result<T> + Send + 'static,
{
    with_storage(state, move |s| f(&Repo::open(&sessions::folder(&s.data, project, session)?)?)).await
}

#[tauri::command]
pub async fn git_changes(state: State<'_, AppState>, project: i64, session: Option<i64>) -> Result<Changes> {
    with_repo(&state, project, session, |r| r.changes()).await
}

#[tauri::command]
pub async fn git_diff(state: State<'_, AppState>, project: i64, session: Option<i64>, query: DiffQuery) -> Result<GitDiff> {
    with_repo(&state, project, session, move |r| r.diff(&query)).await
}

#[tauri::command]
pub async fn git_log(state: State<'_, AppState>, project: i64, session: Option<i64>, skip: u32) -> Result<Vec<Commit>> {
    with_repo(&state, project, session, move |r| r.log(skip, PAGE)).await
}

#[tauri::command]
pub async fn git_commit_detail(state: State<'_, AppState>, project: i64, session: Option<i64>, hash: String) -> Result<CommitDetail> {
    with_repo(&state, project, session, move |r| r.commit_detail(&hash)).await
}

#[tauri::command]
pub async fn git_branches(state: State<'_, AppState>, project: i64, session: Option<i64>) -> Result<Vec<Branch>> {
    with_repo(&state, project, session, |r| r.branches()).await
}

#[tauri::command]
pub async fn git_commit(
    state: State<'_, AppState>,
    project: i64,
    session: Option<i64>,
    paths: Vec<String>,
    partial: Vec<write::Partial>,
    message: String,
) -> Result<Committed> {
    with_storage(&state, move |s| write::commit_project(&s.data, project, session, &paths, &partial, &message)).await
}

/// Only in the folder of the project: the copies of the sessions have no server.
#[tauri::command]
pub async fn git_push(state: State<'_, AppState>, project: i64) -> Result<Exchanged> {
    with_storage(&state, move |s| write::push_project(&s.data, project)).await
}

#[tauri::command]
pub async fn git_pull(state: State<'_, AppState>, project: i64, merge: bool) -> Result<Exchanged> {
    with_storage(&state, move |s| write::pull_project(&s.data, project, merge)).await
}

#[tauri::command]
pub async fn git_fetch(state: State<'_, AppState>, project: i64) -> Result<()> {
    with_storage(&state, move |s| write::fetch_project(&s.data, project)).await
}

#[tauri::command]
pub async fn git_create_branch(state: State<'_, AppState>, project: i64, session: Option<i64>, name: String) -> Result<()> {
    with_repo(&state, project, session, move |r| write::create_branch(r, &name)).await
}

#[tauri::command]
pub async fn git_switch_branch(state: State<'_, AppState>, project: i64, session: Option<i64>, name: String) -> Result<()> {
    with_repo(&state, project, session, move |r| write::switch_branch(r, &name)).await
}

/// What was done in the copy of a session.
#[tauri::command]
pub async fn git_work(state: State<'_, AppState>, project: i64, session: i64) -> Result<Work> {
    with_storage(&state, move |s| merge::session_work(&s.data, project, session)).await
}

#[tauri::command]
pub async fn git_merge_preview(state: State<'_, AppState>, project: i64, sessions: Vec<i64>) -> Result<Preview> {
    with_storage(&state, move |s| merge::preview_sessions(&s.data, project, &sessions)).await
}

#[tauri::command]
pub async fn git_merge(app: AppHandle, state: State<'_, AppState>, project: i64, sessions: Vec<i64>, agreed: Agreed, message: String) -> Result<Committed> {
    // Several together: none was preferred to another.
    let alone = if let [session] = sessions[..] { Some(session) } else { None };
    let done = with_storage(&state, move |s| merge::merge_sessions(&s.data, project, &sessions, &agreed, &message)).await?;
    if let Some(session) = alone {
        // The merge is made, whatever happens to this.
        if let Err(e) = super::duels::session_merged(&app, session).await {
            eprintln!("merge of session {session} not noted in its duel: {e}");
        }
    }
    Ok(done)
}

/// A file of a merge in conflict: the whole version of one side.
#[tauri::command]
pub async fn git_conflict_take(state: State<'_, AppState>, project: i64, session: Option<i64>, path: String, side: Side) -> Result<()> {
    with_storage(&state, move |s| conflicts::take_in(&s.data, project, session, &path, side)).await
}

/// A file of a merge in conflict, as the user corrected it.
#[tauri::command]
pub async fn git_conflict_resolved(state: State<'_, AppState>, project: i64, session: Option<i64>, path: String) -> Result<()> {
    with_storage(&state, move |s| conflicts::resolved_in(&s.data, project, session, &path)).await
}

#[tauri::command]
pub async fn git_conflict_finish(state: State<'_, AppState>, project: i64, session: Option<i64>) -> Result<Committed> {
    with_storage(&state, move |s| conflicts::finish_in(&s.data, project, session)).await
}

#[tauri::command]
pub async fn git_conflict_abort(state: State<'_, AppState>, project: i64, session: Option<i64>) -> Result<()> {
    with_storage(&state, move |s| conflicts::abort_in(&s.data, project, session)).await
}
