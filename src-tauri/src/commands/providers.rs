use std::time::{Duration, Instant};

use kryn_core::antigravity::{Program, Quota};
use kryn_core::llm::{self, Endpoint, Health, ModelInfo, ProviderRuntime};
use kryn_core::providers::{self, ProviderConfig, ProviderInput, ProviderKind};
use kryn_core::{model_params, secrets, CoreError, Result};
use tauri::State;

use crate::state::{with_storage, AppState};

#[tauri::command]
pub async fn providers_list(state: State<'_, AppState>) -> Result<Vec<ProviderConfig>> {
    with_storage(&state, |s| providers::list(&s.config)).await
}

#[tauri::command]
pub async fn providers_upsert(
    state: State<'_, AppState>,
    input: ProviderInput,
) -> Result<ProviderConfig> {
    let (before, saved) = with_storage(&state, move |s| {
        let before = input.id.map(|id| providers::get(&s.config, id)).transpose()?;
        let saved = providers::upsert(&s.config, &input)?;
        if let Some(r) = before.as_ref().and_then(|p| p.secret_ref.as_ref()).filter(|_| !saved.has_secret) {
            secrets::forget(r);
        }
        Ok((before, saved))
    })
    .await?;
    if before.is_some_and(|b| !saved.enabled || (b.kind, &b.base_url) != (saved.kind, &saved.base_url)) {
        state.slots.provider_changed(saved.id);
    }
    state.remote_runtime()?.forget();
    state.slots.set_limit(saved.id, saved.parallel());
    Ok(saved)
}

/// Deletes the provider and its API key.
#[tauri::command]
pub async fn providers_delete(state: State<'_, AppState>, id: i64) -> Result<()> {
    with_storage(&state, move |s| {
        if let Some(r) = providers::delete(&s.config, id)?.secret_ref {
            secrets::forget(&r);
        }
        Ok(())
    })
    .await?;
    state.slots.provider_changed(id);
    Ok(())
}

/// Stores (`Some`) or removes (`None`) the API key. The key is never sent back.
#[tauri::command]
pub async fn providers_set_secret(
    state: State<'_, AppState>,
    id: i64,
    value: Option<String>,
) -> Result<ProviderConfig> {
    let saved = with_storage(&state, move |s| {
        let to = providers::origin(&providers::get(&s.config, id)?.base_url);
        let r = secrets::provider_ref(id);
        match value {
            Some(v) => {
                secrets::set(&r, to.as_deref(), &v)?;
                providers::set_secret_ref(&s.config, id, Some(&r))
            }
            None => {
                secrets::delete(&r)?;
                providers::set_secret_ref(&s.config, id, None)
            }
        }
    })
    .await?;
    state.remote_runtime()?.forget();
    state.slots.provider_changed(id);
    Ok(saved)
}

/// Configuration and endpoint (with the API key read from the vault).
async fn endpoint(state: &AppState, id: i64) -> Result<(ProviderConfig, Endpoint)> {
    with_storage(state, move |s| {
        let cfg = providers::get(&s.config, id)?;
        let key = providers::key(&cfg)?;
        let ep = Endpoint::new(&cfg, key);
        Ok((cfg, ep))
    })
    .await
}

#[tauri::command]
pub async fn providers_test(state: State<'_, AppState>, id: i64) -> Result<Health> {
    let (_, ep) = endpoint(&state, id).await?;
    Ok(llm::health(&state.http, &ep).await)
}

#[tauri::command]
pub async fn providers_models(state: State<'_, AppState>, id: i64) -> Result<Vec<ModelInfo>> {
    let (_, ep) = endpoint(&state, id).await?;
    let mut models = llm::list_models(&state.http, &ep).await?;
    let mut settings = with_storage(&state, move |s| model_params::tools_settings(&s.config, id)).await?;
    for m in &mut models {
        m.tools_setting = settings.remove(&m.id);
    }
    Ok(models)
}

/// What is left of the quota of Antigravity. Asks nothing from a model.
#[tauri::command]
pub async fn antigravity_quota(state: State<'_, AppState>) -> Result<Vec<Quota>> {
    // Turned off or removed, its program is not started, not even for this.
    let all = with_storage(&state, |s| providers::list(&s.config)).await?;
    let own = all.iter().find(|p| p.kind == ProviderKind::Antigravity);
    providers::check_enabled(own.ok_or_else(|| CoreError::NotFound("Antigravity is not in the list of providers.".into()))?)?;
    Program::find()?.quota().await
}

/// Which of these servers answer, and how many models that can chat they have. Nothing is saved.
#[tauri::command]
pub async fn providers_find(state: State<'_, AppState>, servers: Vec<(ProviderKind, String)>) -> Result<Vec<Option<usize>>> {
    let ask = servers.into_iter().map(|(kind, base_url)| {
        let http = state.http.clone();
        tauri::async_runtime::spawn(async move { llm::find(&http, &Endpoint { kind, base_url, api_key: None }).await })
    });
    let mut found = Vec::new();
    for task in ask.collect::<Vec<_>>() {
        found.push(task.await.map_err(|e| CoreError::Internal(format!("search task failed: {e}")))?);
    }
    Ok(found)
}

/// How long the state of a remote provider is kept: it loads no model to be watched, and
/// its model list can be large (900 KB for OpenRouter).
const REMOTE_RUNTIME: Duration = Duration::from_secs(600);

/// Runtime state of every enabled provider, queried in parallel. `force`: ask the remote
/// ones again too.
#[tauri::command]
pub async fn runtime_status(state: State<'_, AppState>, force: bool) -> Result<Vec<ProviderRuntime>> {
    let generation = state.remote_runtime()?.generation;
    let configs = with_storage(&state, |s| providers::list(&s.config)).await?;
    let mut tasks = Vec::new();
    let mut out = Vec::new();
    for cfg in configs.into_iter().filter(|c| c.enabled) {
        // Its key cannot be read: only this provider is told as out of reach.
        let (cfg, ep) = match endpoint(&state, cfg.id).await {
            Ok(found) => found,
            Err(e) => {
                out.push(ProviderRuntime { id: cfg.id, name: cfg.name, reachable: false, error: Some(e.to_string()), loaded: None });
                continue;
            }
        };
        let known = state.remote_runtime()?.known.get(&cfg.id).filter(|(at, _)| !force && at.elapsed() < REMOTE_RUNTIME).cloned();
        if let Some((_, r)) = known {
            out.push(r);
            continue;
        }
        let local = llm::is_local(&ep.base_url);
        let http = state.http.clone();
        tasks.push(tauri::async_runtime::spawn(async move { (local, llm::runtime(&http, &cfg, &ep).await) }));
    }
    for t in tasks {
        let (local, r) = t.await.map_err(|e| CoreError::Internal(format!("runtime task failed: {e}")))?;
        let mut cache = state.remote_runtime()?;
        if cache.generation == generation {
            // A refused key stays refused until it is changed, which empties this cache.
            let refused = r.error.as_deref().is_some_and(|e| e.contains("(API key missing or refused)"));
            if !local && (r.reachable && r.loaded.is_none() || refused) {
                cache.known.insert(r.id, (Instant::now(), r.clone()));
            } else {
                cache.known.remove(&r.id);
            }
        }
        drop(cache);
        out.push(r);
    }
    out.sort_by_key(|r| r.id);
    Ok(out)
}
