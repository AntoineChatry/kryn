use std::time::{Duration, Instant};

use kryn_core::antigravity::{Program, Quota};
use kryn_core::llm::{self, Endpoint, Health, ModelInfo, ProviderRuntime};
use kryn_core::providers::{self, ProviderConfig, ProviderInput, ProviderKind};
use kryn_core::chatgpt::{self, Account};
use kryn_core::sessions::CancellationToken;
use kryn_core::{model_params, projects, secrets, CoreError, Result};
use tauri::{AppHandle, State};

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
        // Forgotten here only, the token would still be valid for OpenAI.
        let p = providers::get(&s.config, id)?;
        if p.kind == ProviderKind::Chatgpt && chatgpt::account(&p.base_url).is_ok_and(|a| a.signed_in) {
            return Err(CoreError::InvalidInput("Sign out of ChatGPT first: the access given to Kryn is then withdrawn at OpenAI too.".into()));
        }
        // First, as they are in the other database: if the rest fails, it can be tried again.
        projects::forget_provider(&s.data, id)?;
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
        let p = providers::get(&s.config, id)?;
        if p.kind == ProviderKind::Chatgpt {
            return Err(CoreError::InvalidInput("ChatGPT takes no API key: sign in, or add OpenAI for a key.".into()));
        }
        let to = providers::origin(&p.base_url);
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

/// The provider of ChatGPT, once checked that it is one.
async fn chatgpt_provider(state: &AppState, id: i64) -> Result<ProviderConfig> {
    let p = with_storage(state, move |s| providers::get(&s.config, id)).await?;
    if p.kind == ProviderKind::Chatgpt { Ok(p) } else { Err(CoreError::InvalidInput("This provider is not ChatGPT.".into())) }
}

#[tauri::command]
pub async fn chatgpt_account(state: State<'_, AppState>, id: i64) -> Result<Account> {
    let p = chatgpt_provider(&state, id).await?;
    with_storage(&state, move |_| chatgpt::account(&p.base_url)).await
}

/// Opens the page of OpenAI in the browser, then waits for the user to sign in there. Signed in, it
/// is turned on. `page`: what the browser shows at the end.
#[tauri::command]
pub async fn chatgpt_sign_in(app: AppHandle, state: State<'_, AppState>, id: i64, page: String) -> Result<Account> {
    let p = chatgpt_provider(&state, id).await?;
    let stop = CancellationToken::new();
    std::mem::replace(&mut *state.chatgpt_sign_in.lock().unwrap_or_else(|e| e.into_inner()), stop.clone()).cancel();
    let account = chatgpt::sign_in(&state.http, &p.base_url, &page, |url| super::app::open_external(app, url.into()), &stop).await?;
    let kept = with_storage(&state, move |s| {
        let p = providers::get(&s.config, id)?;
        providers::upsert(&s.config, &ProviderInput { id: Some(id), kind: p.kind, name: p.name, base_url: p.base_url, enabled: true, max_parallel: p.max_parallel })
    })
    .await;
    // Deleted meanwhile.
    if let Err(CoreError::NotFound(e)) = kept {
        chatgpt::sign_out(&state.http, &p.base_url).await?;
        secrets::forget(&chatgpt::reference(&p.base_url));
        return Err(CoreError::NotFound(e));
    }
    kept?;
    state.remote_runtime()?.forget();
    state.slots.provider_changed(id);
    Ok(account)
}

/// The user no longer waits for their browser.
#[tauri::command]
pub async fn chatgpt_sign_in_stop(state: State<'_, AppState>) -> Result<()> {
    state.chatgpt_sign_in.lock().unwrap_or_else(|e| e.into_inner()).cancel();
    Ok(())
}

/// Returns whether OpenAI confirmed that the access is withdrawn. It is forgotten here in any case.
#[tauri::command]
pub async fn chatgpt_sign_out(state: State<'_, AppState>, id: i64) -> Result<bool> {
    let p = chatgpt_provider(&state, id).await?;
    state.chatgpt_sign_in.lock().unwrap_or_else(|e| e.into_inner()).cancel();
    // First: the answers under way stop asking for a token.
    state.slots.provider_changed(id);
    let confirmed = chatgpt::sign_out(&state.http, &p.base_url).await?;
    state.remote_runtime()?.forget();
    Ok(confirmed)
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
        tasks.push(tauri::async_runtime::spawn(async move { (local, cfg.kind, llm::runtime(&http, &cfg, &ep).await) }));
    }
    for t in tasks {
        let (local, kind, r) = t.await.map_err(|e| CoreError::Internal(format!("runtime task failed: {e}")))?;
        let mut cache = state.remote_runtime()?;
        if cache.generation == generation {
            // A refused key stays refused until it is changed, which empties this cache.
            let refused = r.error.as_deref().is_some_and(|e| e.contains("(API key missing or refused)"));
            // Nor is OpenAI asked again and again with the account of the user.
            if !local && (r.reachable && r.loaded.is_none() || refused || kind == ProviderKind::Chatgpt) {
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
