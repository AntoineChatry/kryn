use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use kryn_core::git::worktree::WorktreeState;
use kryn_core::llm::Endpoint;
use kryn_core::loops::Step;
use kryn_core::mcp::offers;
use kryn_core::sessions::{
    self, AttachmentMeta, CancellationToken, LeftBehind, Message, ProjectInstructions, Session, SessionEvent,
};
use kryn_core::sessions::summary::{self, Summary};
use kryn_core::sessions::tool_updates::{self, ToolUpdate};
use kryn_core::sessions::unsent::{self, Unsent};
use kryn_core::model_params::{self, ModelParams};
use kryn_core::review;
use kryn_core::search;
use kryn_core::session_export::{self, ExportFormat};
use kryn_core::diff::FileDiff;
use kryn_core::permissions::PermissionLevel;
use kryn_core::storage::Storage;
use kryn_core::tool_calls::{self, Answer};
use kryn_core::providers::ProviderKind;
use kryn_core::tools::ToolInfo;
use kryn_core::{agents, chatgpt, projects, providers, CoreError, Result};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

use super::{duels, loops, plans};
use crate::state::{with_storage, AppState};

/// Event channel listened to by the frontend.
pub const SESSION_EVENT: &str = "kryn://session";

#[tauri::command]
pub async fn sessions_list(state: State<'_, AppState>, project_id: Option<i64>) -> Result<Vec<Session>> {
    with_storage(&state, move |s| sessions::list(&s.data, project_id)).await
}

/// `project_id`: `None` for a conversation without a project.
#[tauri::command]
pub async fn sessions_create(
    state: State<'_, AppState>,
    project_id: Option<i64>,
    provider_id: i64,
    model: String,
    agent_id: Option<i64>,
    own_copy: bool,
) -> Result<Session> {
    if own_copy && project_id.is_none() {
        return Err(sessions::no_project());
    }
    with_storage(&state, move |s| {
        let agy = providers::get(&s.config, provider_id)?.kind == ProviderKind::Antigravity;
        // Read first, as below.
        if agy && (project_id.is_none() || agent_id.is_some()) {
            return Err(sessions::agy::not_with_it());
        }
        let session = new_session(s, project_id, provider_id, &model, agent_id)?;
        // Only here, where the user creates it: anything else that would work with it is refused.
        let session = if agy { sessions::agy::hold(&s.data, &session)? } else { session };
        if own_copy { sessions::give_copy(&s.data, &session, None) } else { Ok(session) }
    })
    .await
}

/// In the project folder. Also used for the scheduled tasks.
pub fn new_session(s: &Storage, project_id: Option<i64>, provider_id: i64, model: &str, agent_id: Option<i64>) -> Result<Session> {
    project_id.map(|p| projects::get(&s.data, p)).transpose()?;
    let p = providers::get(&s.config, provider_id)?;
    projects::check_provider(&s.data, project_id, &p)?;
    let agent = agent_id.map(|id| agents::get(&s.config, id)).transpose()?;
    // Read first: a failure must not leave an empty session.
    let assistant = agents::assistant_tools(&s.config)?;
    let session = sessions::create(&s.data, project_id, provider_id, &p.name, model, agent.as_ref())?;
    sessions::give_assistant_tools(&s.data, session, &assistant)
}

/// Searches the conversations of every project. A new search ends the one before, which then
/// finds nothing.
#[tauri::command]
pub async fn sessions_search(state: State<'_, AppState>, query: String) -> Result<search::Results> {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let own = LAST.fetch_add(1, Ordering::Relaxed) + 1;
    with_storage(&state, move |s| search::search(&s.data, &query, &|| LAST.load(Ordering::Relaxed) != own)).await
}

/// Sessions generating an answer, all projects (Dashboard).
#[tauri::command]
pub async fn sessions_active(state: State<'_, AppState>) -> Result<Vec<Session>> {
    with_storage(&state, |s| sessions::active(&s.data)).await
}

#[tauri::command]
pub async fn sessions_set_snoozed(state: State<'_, AppState>, id: i64, until: Option<String>) -> Result<Session> {
    with_storage(&state, move |s| sessions::set_snoozed(&s.data, id, until.as_deref())).await
}

/// The sessions woken now, all projects.
#[tauri::command]
pub async fn sessions_wake_due(state: State<'_, AppState>) -> Result<Vec<Session>> {
    with_storage(&state, |s| sessions::wake_due(&s.data)).await
}

#[tauri::command]
pub async fn worktrees_leftover(state: State<'_, AppState>) -> Result<Vec<sessions::Leftover>> {
    with_storage(&state, |s| sessions::leftovers(&s.data)).await
}

#[tauri::command]
pub async fn worktrees_remove_leftover(state: State<'_, AppState>, project_id: i64, top: String, lose_changes: bool) -> Result<()> {
    with_storage(&state, move |s| sessions::remove_leftover(&s.data, project_id, &top, lose_changes)).await
}

#[tauri::command]
pub async fn sessions_active_asked(state: State<'_, AppState>) -> Result<Vec<Session>> {
    with_storage(&state, |s| sessions::active_asked(&s.data)).await
}

/// Exports a session to a file chosen in the native save dialog. Returns the path
/// written, or `None` if the dialog was cancelled.
#[tauri::command]
pub async fn sessions_export(
    app: AppHandle,
    state: State<'_, AppState>,
    id: i64,
    format: ExportFormat,
    title: String,
) -> Result<Option<String>> {
    let (export, project_dir) = with_storage(&state, move |s| {
        let now: String =
            s.data.conn()?.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%fZ', 'now')", [], |r| r.get(0))?;
        let e = session_export::export(s, id, format, &now)?;
        let project = sessions::get(&s.data, id)?.project_id;
        Ok((e, project.map(|p| projects::get(&s.data, p)).transpose()?.map(|p| p.path)))
    })
    .await?;
    tauri::async_runtime::spawn_blocking(move || {
        let (filter, ext) = match format {
            ExportFormat::Markdown => ("Markdown", "md"),
            ExportFormat::Json => ("JSON", "json"),
        };
        let mut dialog = app.dialog().file().set_title(title);
        if let Some(dir) = project_dir {
            dialog = dialog.set_directory(dir);
        }
        let picked = dialog
            .set_file_name(&export.file_name)
            .add_filter(filter, &[ext])
            .blocking_save_file();
        let Some(fp) = picked else { return Ok(None) };
        let path = fp.into_path().map_err(|e| CoreError::InvalidInput(format!("Unsupported path: {e}")))?;
        std::fs::write(&path, export.content.as_bytes())?;
        Ok(Some(path.display().to_string()))
    })
    .await
    .map_err(|e| CoreError::Internal(format!("export task failed: {e}")))?
}

#[tauri::command]
pub async fn model_params_get(state: State<'_, AppState>, provider_id: i64, model: String) -> Result<ModelParams> {
    with_storage(&state, move |s| model_params::get(&s.config, provider_id, &model)).await
}

#[tauri::command]
pub async fn model_params_set(
    state: State<'_, AppState>,
    provider_id: i64,
    model: String,
    params: ModelParams,
) -> Result<ModelParams> {
    with_storage(&state, move |s| model_params::set(&s.config, provider_id, &model, &params)).await
}

#[tauri::command]
pub async fn sessions_messages(state: State<'_, AppState>, id: i64) -> Result<Vec<Message>> {
    with_storage(&state, move |s| sessions::messages(&s.data, id)).await
}

#[tauri::command]
pub async fn sessions_rename(state: State<'_, AppState>, id: i64, title: String) -> Result<Session> {
    with_storage(&state, move |s| sessions::rename(&s.data, id, &title)).await
}

#[tauri::command]
pub async fn sessions_set_pinned(state: State<'_, AppState>, id: i64, pinned: bool) -> Result<Session> {
    with_storage(&state, move |s| sessions::set_pinned(&s.data, id, pinned)).await
}

#[tauri::command]
pub async fn sessions_set_archived(state: State<'_, AppState>, id: i64, archived: bool) -> Result<Session> {
    with_storage(&state, move |s| sessions::set_archived(&s.data, id, archived)).await
}

#[tauri::command]
pub async fn sessions_set_model(
    state: State<'_, AppState>,
    id: i64,
    provider_id: i64,
    model: String,
) -> Result<Session> {
    with_storage(&state, move |s| {
        let p = providers::get(&s.config, provider_id)?;
        let session = sessions::get(&s.data, id)?;
        projects::check_provider(&s.data, session.project_id, &p)?;
        if (p.kind == ProviderKind::Antigravity) != session.antigravity {
            return Err(CoreError::InvalidInput("Antigravity holds its own conversations: create a new session to go from it to another model, or the other way round.".into()));
        }
        sessions::set_model(&s.data, id, provider_id, &p.name, &model)
    })
    .await
}

/// Deletes a session and its copy of the project (stops its generation first).
#[tauri::command]
pub async fn sessions_delete(app: AppHandle, state: State<'_, AppState>, id: i64, lose_changes: bool) -> Result<()> {
    loops::stop(&app, id)?;
    if let Some(t) = state.runs()?.get(&id) {
        t.cancel();
    }
    // A command being stopped still uses the folder of the copy.
    for _ in 0..100 {
        if !state.runs()?.contains_key(&id) {
            break;
        }
        let pause = || std::thread::sleep(std::time::Duration::from_millis(100));
        let _ = tauri::async_runtime::spawn_blocking(pause).await;
    }
    super::checks::stop_and_wait(&state, id).await?;
    super::side::stop_and_wait(&state, id).await?;
    let duel = with_storage(&state, move |s| {
        let duel = kryn_core::duels::of_session(&s.data, id)?;
        sessions::delete(&s.data, id, lose_changes)?;
        Ok(duel)
    })
    .await?;
    state.loops()?.remove(&id);
    if let Some(duel) = duel {
        // Apart: the copies of the others may be long to make.
        tauri::async_runtime::spawn(async move { duels::session_deleted(&app, duel).await });
    }
    Ok(())
}

/// What stays if the conversation starts again from this message of the user.
#[tauri::command]
pub async fn sessions_restart_preview(state: State<'_, AppState>, id: i64, message_id: i64) -> Result<LeftBehind> {
    with_storage(&state, move |s| sessions::restart_preview(&s.data, id, message_id)).await
}

/// Hides this message and the following ones; returns it, to be written again. `undo`: first
/// puts back the files changed since, or hides nothing if one cannot be.
#[tauri::command]
pub async fn sessions_restart(app: AppHandle, state: State<'_, AppState>, id: i64, message_id: i64, undo: bool) -> Result<Message> {
    // Its next failure would go to a conversation that no longer holds the request.
    if loops::stop(&app, id)? {
        super::checks::stop_and_wait(&state, id).await?;
    }
    // Holds the place of a turn meanwhile: a message sent now waits for the end, rather than
    // being stored between the check and the hiding, and hidden with the others.
    {
        let mut runs = state.runs()?;
        if runs.contains_key(&id) {
            return Err(CoreError::InvalidInput("Wait for the end of the answer, or stop it, before starting again.".into()));
        }
        runs.insert(id, CancellationToken::new());
    }
    let removed = state.data_dir.join("removed");
    let res = with_storage(&state, move |s| {
        if undo {
            sessions::undo_since(&s.data, id, message_id, &removed)?;
        }
        // Before it is hidden, which forgets its images.
        let images = sessions::message_images(&s.data, message_id)?;
        let message = sessions::restart_from(&s.data, id, message_id)?;
        // Without its file, the capture is refused when the message is sent.
        let _ = super::attachments::restore(&app, images);
        Ok(message)
    })
    .await;
    state.runs()?.remove(&id);
    res
}

/// State of the copy of the project of a session, `null` if it has none.
#[tauri::command]
pub async fn sessions_worktree(state: State<'_, AppState>, id: i64) -> Result<Option<WorktreeState>> {
    with_storage(&state, move |s| sessions::worktree_state(&s.data, id)).await
}

/// Opens the folder a session works in.
#[tauri::command]
pub async fn sessions_open_folder(app: AppHandle, state: State<'_, AppState>, id: i64) -> Result<()> {
    let dir = with_storage(&state, move |s| sessions::place(&s.data, &sessions::get(&s.data, id)?)?.ok_or_else(sessions::no_project)).await?;
    app.opener()
        .open_path(dir.to_string_lossy(), None::<&str>)
        .map_err(|e| CoreError::Internal(format!("could not open {}: {e}", dir.display())))
}

/// A message written while the session works: given to the model after the current step.
/// False if the turn is ending: to be sent as a new message once it has ended.
#[tauri::command]
pub async fn sessions_tell(state: State<'_, AppState>, id: i64, text: String) -> Result<bool> {
    state.confirmations.add(id, &text)
}

/// Summarizes the conversation: the next requests start from the summary. `null`: stopped (`sessions_cancel`).
/// `instruction`: what the user wants of it, may be empty.
#[tauri::command]
pub async fn sessions_compact(app: AppHandle, state: State<'_, AppState>, id: i64, instruction: String) -> Result<Option<Summary>> {
    let (project, provider, ep, params) = with_storage(&state, move |s| {
        let (_, project, provider, ep, params) = super::side::endpoint(s, id)?;
        Ok((project, provider, ep, params))
    })
    .await?;
    let token = CancellationToken::new();
    {
        let mut runs = state.runs()?;
        if runs.contains_key(&id) {
            return Err(CoreError::InvalidInput("An answer is already in progress in this session.".into()));
        }
        loops::check_none(&state, id)?;
        runs.insert(id, token.clone());
    }
    state.slots.set_limit(provider.id, provider.parallel());
    let written = async {
        let storage = state.storage()?;
        summary::write(&storage, &state.http, &ep, &params, project.as_ref(), id, &instruction, &state.mcp, &state.slots, &token, &|ev| {
            let _ = app.emit(SESSION_EVENT, ev);
        })
        .await
    }
    .await;
    // Before the session is free: it may be deleted as soon as it is.
    let plan = with_storage(&state, move |s| kryn_core::plans::of_session(&s.data, id)).await;
    state.runs()?.remove(&id);
    // A task of its plan may have waited for it. Apart: preparing a copy may take long.
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = plans::go_on(&app, plan).await {
            let _ = app.emit(SESSION_EVENT, SessionEvent::Failed { session_id: id, error: e.to_string() });
        }
    });
    written
}

#[tauri::command]
pub async fn sessions_summaries(state: State<'_, AppState>, id: i64) -> Result<Vec<Summary>> {
    with_storage(&state, move |s| summary::list(&s.data, id)).await
}

/// The messages are sent again as they were before the summary.
#[tauri::command]
pub async fn sessions_summary_remove(state: State<'_, AppState>, id: i64) -> Result<()> {
    with_storage(&state, move |s| summary::remove(&s.data, id)).await
}

/// Stops the running generation. The partial answer is kept.
#[tauri::command]
pub async fn sessions_cancel(state: State<'_, AppState>, id: i64) -> Result<()> {
    if let Some(t) = state.runs()?.get(&id) {
        t.cancel();
    }
    Ok(())
}

/// Answers a tool call that waits for the user.
#[tauri::command]
pub async fn tool_calls_answer(
    state: State<'_, AppState>,
    id: i64,
    answer: Answer,
    note: Option<String>,
) -> Result<()> {
    state.confirmations.answer(id, answer, note)
}

/// The file change proposed by a tool call.
#[tauri::command]
pub async fn tool_calls_diff(state: State<'_, AppState>, id: i64) -> Result<FileDiff> {
    let confirmations = state.confirmations.clone();
    with_storage(&state, move |s| tool_calls::diff(&s.data, &confirmations, id)).await
}

/// The changes shown for a call of Antigravity.
#[tauri::command]
pub async fn tool_calls_changes(state: State<'_, AppState>, id: i64) -> Result<Vec<sessions::agy::Change>> {
    with_storage(&state, move |s| sessions::agy::changes(&s.data, id)).await
}

/// Undoes an accepted change. Returns the message it belongs to.
#[tauri::command]
pub async fn tool_calls_undo(state: State<'_, AppState>, id: i64) -> Result<Message> {
    let removed = state.data_dir.join("removed");
    with_storage(&state, move |s| tool_calls::undo(&s.data, id, &removed)).await
}

/// The tools of a session, if its model can use them.
#[tauri::command]
pub async fn sessions_tools(state: State<'_, AppState>, id: i64) -> Result<Vec<ToolInfo>> {
    let servers = state.mcp.clone();
    with_storage(&state, move |s| sessions::tools(s, &servers, id)).await
}

/// What the agent may do in the session.
#[tauri::command]
pub async fn sessions_set_permission_level(
    state: State<'_, AppState>,
    id: i64,
    level: PermissionLevel,
) -> Result<Session> {
    with_storage(&state, move |s| {
        if level == PermissionLevel::Auto {
            review::check_chosen(s)?;
        }
        sessions::set_permission_level(&s.data, id, level)
    })
    .await
}

/// Gives a session without agent the tools chosen for the assistant now.
#[tauri::command]
pub async fn sessions_update_tools(state: State<'_, AppState>, id: i64) -> Result<Session> {
    with_storage(&state, move |s| sessions::update_assistant_tools(&s.data, id, &agents::assistant_tools(&s.config)?)).await
}

/// When the tools of the session were updated.
#[tauri::command]
pub async fn sessions_tool_updates(state: State<'_, AppState>, id: i64) -> Result<Vec<ToolUpdate>> {
    with_storage(&state, move |s| tool_updates::list(&s.data, id)).await
}

/// Gives a project to a conversation that has none.
#[tauri::command]
pub async fn sessions_give_project(state: State<'_, AppState>, id: i64, project_id: i64) -> Result<Session> {
    with_storage(&state, move |s| sessions::give_project(&s.data, id, project_id)).await
}

/// Sends a message. Validation errors (busy session, unreadable attachment, missing
/// provider) are returned; the answer then arrives through `kryn://session` events.
#[tauri::command]
pub async fn sessions_send(
    app: AppHandle,
    id: i64,
    text: String,
    attachments: Vec<String>,
    agent_id: Option<i64>,
) -> Result<()> {
    send(&app, id, text, attachments, agent_id, None, false).await?;
    loops::answered_by(&app.state::<AppState>(), id, agent_id)
}

/// Also used for the tasks of a plan and for duels. Returns once the answer has started. `agent_id`: who
/// answers this message, when the user chose another agent than that of the session. `relay`: with this
/// model, for this answer only. `alone`: nobody wrote this message just now (see `providers::check_alone`).
#[allow(clippy::too_many_arguments)]
pub async fn send(app: &AppHandle, id: i64, text: String, attachments: Vec<String>, agent_id: Option<i64>, relay: Option<Step>, alone: bool) -> Result<()> {
    let state = app.state::<AppState>();
    let mut resources = offers::read_all(&state.mcp, &attachments).await?;
    let (project, ep, params, atts, provider, model, by) = with_storage(&state, move |s| {
        let session = sessions::get(&s.data, id)?;
        sessions::check_own(&session)?;
        let project = session.project_id.map(|p| projects::get(&s.data, p)).transpose()?;
        let by = agent_id.map(|a| sessions::answerer(s, &session, a)).transpose()?.flatten();
        let by = match relay {
            Some(step) => {
                let provider = providers::get(&s.config, step.provider_id)
                    .map_err(|_| CoreError::InvalidInput(format!("The provider of “{}”, which had to take over, no longer exists.", step.model)))?;
                Some(sessions::with_model(by, provider.id, provider.name, step.model))
            }
            None => by,
        };
        let (provider_id, model) = by.as_ref().map_or((session.provider_id, session.model.clone()), |b| (b.provider_id, b.model.clone()));
        let cfg = providers::get(&s.config, provider_id).map_err(|_| {
            CoreError::InvalidInput(format!(
                "The provider “{}” no longer exists: choose another model for this session.",
                session.provider_name
            ))
        })?;
        providers::check_enabled(&cfg)?;
        if alone {
            providers::check_alone(&cfg)?;
        }
        // Before the message leaves the input: the copy may be missing.
        sessions::place(&s.data, &session)?;
        let key = providers::key(&cfg)?;
        let atts = attachments
            .iter()
            .map(|p| resources.remove(p).map_or_else(|| sessions::read_attachment(&PathBuf::from(p)), Ok))
            .collect::<Result<Vec<_>>>()?;
        let params = model_params::get(&s.config, provider_id, &model)?;
        Ok((project, Endpoint::new(&cfg, key), params, atts, cfg, model, by))
    })
    .await?;
    // Also checked before each request: told here, the message stays in its box.
    projects::check_model(&state.storage()?.data, &state.http, project.as_ref().map(|p| p.id), &ep, &model).await?;
    let images = atts.iter().filter(|a| a.mime.is_some()).count();
    if images > sessions::MAX_IMAGES {
        return Err(CoreError::InvalidInput(format!("Too many images (maximum {} in a message).", sessions::MAX_IMAGES)));
    }
    // Said rather than left out: the user would think the model saw them.
    if images > 0 && kryn_core::llm::sees_images(&state.http, &ep, &model).await == Some(false) {
        return Err(CoreError::InvalidInput(format!(
            "The model “{}” does not read images: choose one that does (see Providers), or remove the images.",
            model
        )));
    }

    // A turn that just ended (its last step is under way) leaves the place in a moment.
    for _ in 0..30 {
        if !state.runs()?.contains_key(&id) {
            break;
        }
        let pause = || std::thread::sleep(std::time::Duration::from_millis(100));
        let _ = tauri::async_runtime::spawn_blocking(pause).await;
    }
    let token = CancellationToken::new();
    {
        let mut runs = state.runs()?;
        if runs.contains_key(&id) {
            return Err(CoreError::InvalidInput("An answer is already in progress in this session.".into()));
        }
        runs.insert(id, token.clone());
    }

    let storage = state.storage()?;
    let http = state.http.clone();
    let confirmations = state.confirmations.clone();
    let servers = state.mcp.clone();
    let slots = state.slots.clone();
    slots.set_limit(provider.id, provider.parallel());
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let emit_app = app.clone();
        let emit = move |ev: SessionEvent| {
            let _ = emit_app.emit(SESSION_EVENT, ev);
        };
        let turn = sessions::run_turn(
            &storage, &http, &ep, &params, project.as_ref(), id, &text, atts, by.as_ref(), &confirmations, &servers, &slots, &token,
            &emit,
        );
        let res = chatgpt::within(alone, turn).await;
        let failed = res.err().map(|e| e.to_string());
        if let Some(error) = failed.clone() {
            emit(SessionEvent::Failed { session_id: id, error });
        }
        // Before the session is free: it may be deleted as soon as it is.
        let plan = plans::session_ended(&app, id, failed.clone()).await;
        let duel = duels::session_ended(&app, id, failed.clone()).await;
        if let Ok(mut runs) = app.state::<AppState>().runs() {
            runs.remove(&id);
        }
        if let Err(e) = plans::go_on(&app, plan).await {
            emit(SessionEvent::Failed { session_id: id, error: e.to_string() });
        }
        if let Err(e) = duels::go_on(&app, id, duel).await {
            emit(SessionEvent::Failed { session_id: id, error: e.to_string() });
        }
        if let Err(e) = loops::session_ended(&app, id, failed, token.is_cancelled()).await {
            emit(SessionEvent::Failed { session_id: id, error: e.to_string() });
        }
    });
    Ok(())
}

/// What is written in the message boxes and not sent, all sessions.
#[tauri::command]
pub async fn unsent_list(state: State<'_, AppState>) -> Result<Vec<Unsent>> {
    with_storage(&state, |s| unsent::list(&s.data)).await
}

#[tauri::command]
pub async fn unsent_keep(state: State<'_, AppState>, session: i64, text: String, attachments: Vec<AttachmentMeta>) -> Result<()> {
    with_storage(&state, move |s| unsent::keep(&s.data, session, &text, &attachments)).await
}

#[tauri::command]
pub async fn project_instructions(state: State<'_, AppState>, project_id: i64) -> Result<ProjectInstructions> {
    with_storage(&state, move |s| sessions::instructions(&projects::get(&s.data, project_id)?)).await
}

/// Creates `.kryn/INSTRUCTIONS.md` if missing (never overwrites). Returns its path from the
/// folder of the project.
#[tauri::command]
pub async fn project_instructions_create(state: State<'_, AppState>, project_id: i64) -> Result<&'static str> {
    with_storage(&state, move |s| sessions::create_instructions(&projects::get(&s.data, project_id)?)).await
}
