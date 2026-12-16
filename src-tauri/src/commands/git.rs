use std::path::PathBuf;

use localpilot_core::git::read::{Branch, Changes, Commit, CommitDetail, DiffQuery, GitDiff, Repo};
use localpilot_core::git::write::{self, Committed};
use localpilot_core::projects;
use localpilot_core::Result;
use tauri::State;

use crate::state::{with_storage, AppState};

/// Commits sent at a time.
const PAGE: u32 = 50;

async fn with_repo<T, F>(state: &AppState, project: i64, f: F) -> Result<T>
where
    T: Send + 'static,
    F: FnOnce(&Repo) -> Result<T> + Send + 'static,
{
    with_storage(state, move |s| f(&Repo::open(&PathBuf::from(projects::get(&s.data, project)?.path))?)).await
}

#[tauri::command]
pub async fn git_changes(state: State<'_, AppState>, project: i64) -> Result<Changes> {
    with_repo(&state, project, |r| r.changes()).await
}

#[tauri::command]
pub async fn git_diff(state: State<'_, AppState>, project: i64, query: DiffQuery) -> Result<GitDiff> {
    with_repo(&state, project, move |r| r.diff(&query)).await
}

#[tauri::command]
pub async fn git_log(state: State<'_, AppState>, project: i64, skip: u32) -> Result<Vec<Commit>> {
    with_repo(&state, project, move |r| r.log(skip, PAGE)).await
}

#[tauri::command]
pub async fn git_commit_detail(state: State<'_, AppState>, project: i64, hash: String) -> Result<CommitDetail> {
    with_repo(&state, project, move |r| r.commit_detail(&hash)).await
}

#[tauri::command]
pub async fn git_branches(state: State<'_, AppState>, project: i64) -> Result<Vec<Branch>> {
    with_repo(&state, project, |r| r.branches()).await
}

#[tauri::command]
pub async fn git_commit(state: State<'_, AppState>, project: i64, paths: Vec<String>, message: String) -> Result<Committed> {
    with_storage(&state, move |s| write::commit_project(&s.data, project, &paths, &message)).await
}

#[tauri::command]
pub async fn git_create_branch(state: State<'_, AppState>, project: i64, name: String) -> Result<()> {
    with_repo(&state, project, move |r| write::create_branch(r, &name)).await
}

#[tauri::command]
pub async fn git_switch_branch(state: State<'_, AppState>, project: i64, name: String) -> Result<()> {
    with_repo(&state, project, move |r| write::switch_branch(r, &name)).await
}
