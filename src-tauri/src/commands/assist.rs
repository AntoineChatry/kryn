//! Side work of the small model chosen in Settings (`kryn_core::assist`).
use kryn_core::assist;
use kryn_core::git::read::Repo;
use kryn_core::git::write;
use kryn_core::sessions::{self, Session};
use kryn_core::Result;
use tauri::State;

use crate::state::{with_storage, AppState};

/// After the first answer of a session: a title written by the small model, if it is on for
/// the titles and the user did not rename the session. `None`: unchanged.
#[tauri::command]
pub async fn assist_title(state: State<'_, AppState>, id: i64) -> Result<Option<Session>> {
    let Some((ask, old)) = with_storage(&state, move |s| assist::title_request(s, id)).await? else {
        return Ok(None);
    };
    let Some(title) = assist::clean_title(&assist::answer(&state.storage()?.data, ask).await?) else { return Ok(None) };
    with_storage(&state, move |s| sessions::retitle(&s.data, id, &old, &title)).await
}

/// The message of a commit of these changes (as `git_commit` takes them), written by the small
/// model, for the user to read.
#[tauri::command]
pub async fn assist_commit_message(
    state: State<'_, AppState>,
    project: i64,
    session: Option<i64>,
    paths: Vec<String>,
    partial: Vec<write::Partial>,
) -> Result<String> {
    let ask = with_storage(&state, move |s| {
        let repo = Repo::open(&sessions::folder(&s.data, project, session)?)?;
        assist::commit_request(s, project, &write::commit_patch(&repo, &paths, &partial)?)
    })
    .await?;
    Ok(assist::clean_commit(&assist::answer(&state.storage()?.data, ask).await?))
}
