use kryn_core::git::github::{self, Created, Gh, Github, Issue, IssueDetail, Listed, NewPull, Proposal, Pull, PullDetail, PullDiff};
use kryn_core::git::read::Repo;
use kryn_core::sessions;
use kryn_core::Result;
use tauri::State;

use crate::state::{with_storage, AppState};

/// `repo`: "owner/name", among the remotes of the project. Only in the folder of the project:
/// the copies of the sessions have no server.
async fn with_github<T, F>(state: &AppState, project: i64, repo: String, f: F) -> Result<T>
where
    T: Send + 'static,
    F: FnOnce(&Github) -> Result<T> + Send + 'static,
{
    with_storage(state, move |s| {
        let local = Repo::open(&sessions::folder(&s.data, project, None)?)?;
        f(&Github::new(Gh::find()?, &local, &repo)?)
    })
    .await
}

/// Asks nothing to GitHub.
#[tauri::command]
pub async fn github_repositories(state: State<'_, AppState>, project: i64) -> Result<Vec<String>> {
    with_storage(&state, move |s| {
        let list = github::repositories(&Repo::open(&sessions::folder(&s.data, project, None)?)?)?;
        Gh::find().map(|_| list)
    })
    .await
}

#[tauri::command]
pub async fn github_pulls(state: State<'_, AppState>, project: i64, repo: String) -> Result<Listed<Pull>> {
    with_github(&state, project, repo, |g| g.pulls()).await
}

#[tauri::command]
pub async fn github_pull(state: State<'_, AppState>, project: i64, repo: String, number: u64) -> Result<PullDetail> {
    with_github(&state, project, repo, move |g| g.pull(number)).await
}

#[tauri::command]
pub async fn github_pull_diff(state: State<'_, AppState>, project: i64, repo: String, number: u64) -> Result<Vec<PullDiff>> {
    with_github(&state, project, repo, move |g| g.pull_diff(number)).await
}

/// What a pull request from the current branch would hold.
#[tauri::command]
pub async fn github_proposal(state: State<'_, AppState>, project: i64, repo: String) -> Result<Proposal> {
    with_github(&state, project, repo, |g| g.proposal()).await
}

/// The only command that writes on GitHub, once the user has confirmed.
#[tauri::command]
pub async fn github_pull_create(state: State<'_, AppState>, project: i64, repo: String, pull: NewPull) -> Result<Created> {
    with_github(&state, project, repo, move |g| g.create(&pull)).await
}

#[tauri::command]
pub async fn github_issues(state: State<'_, AppState>, project: i64, repo: String) -> Result<Listed<Issue>> {
    with_github(&state, project, repo, |g| g.issues()).await
}

#[tauri::command]
pub async fn github_issue(state: State<'_, AppState>, project: i64, repo: String, number: u64) -> Result<IssueDetail> {
    with_github(&state, project, repo, move |g| g.issue(number)).await
}
