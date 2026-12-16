use kryn_core::secrets::{self, ItemInfo, KeyPlace};
use kryn_core::storage::Storage;
use kryn_core::{mcp, providers, CoreError, Result};
use serde::Serialize;
use tauri::State;

use crate::state::{with_storage, AppState};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultItem {
    #[serde(flatten)]
    item: ItemInfo,
    /// `None`: nothing uses it any more.
    used_by: Option<Use>,
}

#[derive(Clone, Serialize)]
struct Use {
    kind: &'static str,
    /// Of the provider or of the MCP server.
    name: String,
    /// Variable or header.
    value: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultView {
    key_place: Option<KeyPlace>,
    unfinished: bool,
    keychain: bool,
    error: Option<String>,
    lost: bool,
    items: Vec<VaultItem>,
}

/// Every reference of the configuration, with what uses it.
fn uses(s: &Storage) -> Result<Vec<(String, Use)>> {
    let provider = |p: providers::ProviderConfig| {
        p.has_secret.then(|| (secrets::provider_ref(p.id), Use { kind: "provider", name: p.name, value: None }))
    };
    let mut all: Vec<_> = providers::list(&s.config)?.into_iter().filter_map(provider).collect();
    for server in mcp::list(&s.config)? {
        all.extend(server.secrets().into_iter().map(|(reference, value)| {
            let kind = if value.is_some() { "value" } else { "signIn" };
            (reference, Use { kind, name: server.name.clone(), value })
        }));
    }
    Ok(all)
}

#[tauri::command]
pub async fn vault_status(state: State<'_, AppState>) -> Result<VaultView> {
    with_storage(&state, |s| {
        // Takes in the keys saved before the vault. A failure is told by the provider itself.
        for p in providers::list(&s.config)? {
            let _ = providers::key(&p);
        }
        let status = secrets::status()?;
        let uses = uses(s)?;
        let view = |item: ItemInfo| {
            let used_by = uses.iter().find(|(r, _)| *r == item.reference).map(|(_, u)| u.clone());
            VaultItem { used_by, item }
        };
        Ok(VaultView {
            key_place: status.key_place,
            unfinished: status.unfinished,
            keychain: status.keychain,
            error: status.error,
            lost: status.lost,
            items: status.items.into_iter().map(view).collect(),
        })
    })
    .await
}

#[tauri::command]
pub async fn vault_move_key(state: State<'_, AppState>, to: KeyPlace) -> Result<()> {
    with_storage(&state, move |_| secrets::move_key(to)).await
}

/// Deletes a secret that nothing uses any more.
#[tauri::command]
pub async fn vault_remove(state: State<'_, AppState>, reference: String) -> Result<()> {
    with_storage(&state, move |s| {
        if uses(s)?.iter().any(|(r, _)| *r == reference) {
            return Err(CoreError::InvalidInput("This secret is in use: delete it where it is used.".into()));
        }
        secrets::delete(&reference)
    })
    .await
}

/// For a vault whose key is lost. The providers no longer say that they have a key.
#[tauri::command]
pub async fn vault_start_over(state: State<'_, AppState>) -> Result<()> {
    with_storage(&state, |s| {
        secrets::start_over()?;
        for p in providers::list(&s.config)?.iter().filter(|p| p.has_secret) {
            if matches!(providers::key(p), Err(CoreError::NotFound(_))) {
                providers::set_secret_ref(&s.config, p.id, None)?;
            }
        }
        Ok(())
    })
    .await?;
    state.remote_runtime()?.forget();
    Ok(())
}
