use std::sync::Arc;

use kryn_core::mcp::client::Status;
use kryn_core::mcp::{self, login, McpInput, McpServer};
use kryn_core::sessions::CancellationToken;
use kryn_core::storage::Storage;
use kryn_core::Result;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::state::{with_storage, AppState};

/// Told when the state or the tools of a server change.
pub const MCP_EVENT: &str = "kryn://mcp";

#[derive(Serialize)]
pub struct ServerView {
    #[serde(flatten)]
    server: McpServer,
    #[serde(flatten)]
    status: Status,
    #[serde(rename = "signedIn")]
    signed_in: bool,
}

/// Starts the servers turned on, and tells the interface about them from now on.
pub fn init(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let mut changes = state.mcp.changes();
        let starting = state.mcp_changes.lock().await;
        match with_storage(&state, |s| mcp::list(&s.config)).await {
            Ok(servers) => {
                if let Ok(st) = state.storage() {
                    for s in servers {
                        apply(&state, &st, s);
                    }
                }
            }
            // Shown by `app_status`.
            Err(e) => eprintln!("MCP servers not started: {e}"),
        }
        drop(starting);
        while changes.changed().await.is_ok() {
            let _ = app.emit(MCP_EVENT, ());
        }
    });
}

/// Starts (again) a server that is turned on, stops one that is not.
fn apply(state: &AppState, st: &Arc<Storage>, server: McpServer) {
    if server.enabled {
        state.mcp.start(st.clone(), server);
    } else {
        state.mcp.stop(server.id);
    }
}

#[tauri::command]
pub async fn mcp_list(state: State<'_, AppState>) -> Result<Vec<ServerView>> {
    let running = state.mcp.clone();
    with_storage(&state, move |s| {
        // A vault that does not open is told in the settings: the servers stay listed.
        let view = |server: McpServer| {
            Ok(ServerView { status: running.status(server.id), signed_in: login::signed_in(&server).unwrap_or(false), server })
        };
        mcp::list(&s.config)?.into_iter().map(view).collect()
    })
    .await
}

/// Opens the page of the server in the browser, then waits for the user to sign in there.
/// `page`: what the browser shows at the end.
#[tauri::command]
pub async fn mcp_sign_in(app: AppHandle, state: State<'_, AppState>, id: i64, page: String) -> Result<()> {
    let server = with_storage(&state, move |s| mcp::get(&s.config, id)).await?;
    let stop = CancellationToken::new();
    std::mem::replace(&mut *state.mcp_sign_in.lock().unwrap_or_else(|e| e.into_inner()), stop.clone()).cancel();
    login::sign_in(&server, &page, |url| super::app::open_external(app, url.into()), &stop).await?;
    let _changes = state.mcp_changes.lock().await;
    let server = with_storage(&state, move |s| {
        login::applied(&s.config, &server)?;
        mcp::get(&s.config, id)
    })
    .await?;
    apply(&state, &state.storage()?, server);
    Ok(())
}

#[tauri::command]
pub async fn mcp_sign_out(state: State<'_, AppState>, id: i64) -> Result<()> {
    let _changes = state.mcp_changes.lock().await;
    let server = with_storage(&state, move |s| {
        let server = mcp::get(&s.config, id)?;
        login::sign_out(&server)?;
        Ok(server)
    })
    .await?;
    apply(&state, &state.storage()?, server);
    Ok(())
}

/// Adds or changes a server, then starts it (again) if it is turned on.
#[tauri::command]
pub async fn mcp_save(state: State<'_, AppState>, input: McpInput) -> Result<i64> {
    let _changes = state.mcp_changes.lock().await;
    let saved = with_storage(&state, move |s| mcp::save(&s.config, &input)).await?;
    let id = saved.id;
    apply(&state, &state.storage()?, saved);
    Ok(id)
}

#[tauri::command]
pub async fn mcp_restart(state: State<'_, AppState>, id: i64) -> Result<()> {
    let _changes = state.mcp_changes.lock().await;
    let server = with_storage(&state, move |s| mcp::get(&s.config, id)).await?;
    apply(&state, &state.storage()?, server);
    Ok(())
}

#[tauri::command]
pub async fn mcp_delete(state: State<'_, AppState>, id: i64) -> Result<()> {
    let _changes = state.mcp_changes.lock().await;
    // Even if the deletion fails: it can be started again.
    state.mcp.stop(id);
    with_storage(&state, move |s| mcp::delete(s, id)).await
}
