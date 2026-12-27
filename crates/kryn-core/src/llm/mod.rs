//! Talking to model servers (docs/DESIGN.md §4.5).
//!
//! Step 1.4 covers what the Providers screen needs: connection test, model list and
//! loaded models. Chat streaming comes with sessions (step 1.5).
//!
//! An `enum` dispatch over the two API families is used instead of a trait object:
//! the set is finite and `async fn` in traits is not dyn-compatible.

pub mod anthropic;
pub mod chat;
pub mod google;
mod http;
pub mod ollama;
pub mod openai;
pub mod repeat;
pub mod responses;

use std::borrow::Cow;
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::Value;

use crate::antigravity::Program;
use crate::chatgpt;
use crate::error::Result;

/// HTTP client type, re-exported so the shell does not depend on reqwest directly.
pub use reqwest::Client as HttpClient;
use crate::providers::{ProviderConfig, ProviderKind};

/// What a request to a provider needs: kind, address and the API key (read from the
/// vault by the caller, never stored in the database).
#[derive(Debug, Clone)]
pub struct Endpoint {
    pub kind: ProviderKind,
    pub base_url: String,
    pub api_key: Option<String>,
}

impl Endpoint {
    pub fn new(cfg: &ProviderConfig, api_key: Option<String>) -> Self {
        Self { kind: cfg.kind, base_url: cfg.base_url.clone(), api_key }
    }

    /// With the token of the moment, for a provider that has no key.
    async fn ready(&self, client: &reqwest::Client) -> Result<Cow<'_, Self>> {
        if self.kind != ProviderKind::Chatgpt {
            return Ok(Cow::Borrowed(self));
        }
        let token = chatgpt::token(client, &self.base_url).await?;
        Ok(Cow::Owned(Self { api_key: Some(token), base_url: chatgpt::api(&self.base_url).to_owned(), kind: self.kind }))
    }

    /// Adds the API key, the way each API expects it.
    pub(crate) fn authorize(&self, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        let req = if self.kind == ProviderKind::Anthropic { req.header("anthropic-version", anthropic::VERSION) } else { req };
        let Some(key) = &self.api_key else { return req };
        let name = match self.kind {
            ProviderKind::Anthropic => "x-api-key",
            ProviderKind::Google => "x-goog-api-key",
            _ => return req.bearer_auth(key),
        };
        // A key that cannot be sent is not sent: the server then says that it is missing.
        match reqwest::header::HeaderValue::from_str(key) {
            Ok(mut v) => {
                v.set_sensitive(true);
                req.header(name, v)
            }
            Err(_) => req,
        }
    }
}

/// Result of a connection test. Failure is a normal outcome, reported in `error`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Health {
    pub ok: bool,
    /// Server version when the API exposes it (Ollama).
    pub version: Option<String>,
    pub model_count: Option<usize>,
    pub latency_ms: u64,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ModelKind {
    /// Text generation (usable in a chat session).
    Chat,
    Embedding,
    /// Known capabilities, but neither chat nor embedding (image generation, OCR…).
    Other,
    /// The server does not say (plain OpenAI-compatible `/v1/models`).
    Unknown,
}

/// A model reported by the server. `None` means "not reported", never a guess.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub id: String,
    pub display_name: Option<String>,
    pub kind: ModelKind,
    pub context_length: Option<u64>,
    pub supports_tools: Option<bool>,
    /// Choice of the user, which prevails (filled by the caller, see `model_params`).
    pub tools_setting: Option<bool>,
    pub supports_vision: Option<bool>,
    /// Offered by a server that has it run by another one (cloud models of Ollama).
    pub remote: bool,
    pub loaded: Option<bool>,
    pub size_bytes: Option<u64>,
    /// Short technical summary, e.g. "7.6B · Q4_K_M".
    pub details: Option<String>,
    /// Why some information is missing (e.g. the server refused to describe the model).
    pub note: Option<String>,
}

impl ModelInfo {
    pub(crate) fn named(id: String, kind: ModelKind) -> Self {
        Self {
            id,
            display_name: None,
            kind,
            context_length: None,
            supports_tools: None,
            tools_setting: None,
            supports_vision: None,
            remote: false,
            loaded: None,
            size_bytes: None,
            details: None,
            note: None,
        }
    }
}

/// A model currently loaded in memory.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadedModel {
    pub id: String,
    pub size_bytes: Option<u64>,
    /// Part held in GPU memory (Ollama `/api/ps`).
    pub vram_bytes: Option<u64>,
    /// Context size the model was loaded with (smaller than its maximum, usually).
    pub context_length: Option<u64>,
}

/// Runtime state of one provider (bottom of the sidebar).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderRuntime {
    pub id: i64,
    pub name: String,
    pub reachable: bool,
    pub error: Option<String>,
    /// `None` when the server cannot tell which models are loaded.
    pub loaded: Option<Vec<LoadedModel>>,
}

/// Shared HTTP client. No overall timeout on the client (chat streams are long):
/// every request sets its own.
///
/// Redirections stay on the same server: only `Authorization` is removed by the library
/// when they go elsewhere, not the headers where Anthropic and Google expect the key.
pub fn http_client() -> reqwest::Client {
    let redirects = reqwest::redirect::Policy::custom(|a| {
        let same = a.previous().first().is_some_and(|first| first.origin() == a.url().origin());
        if same && a.previous().len() <= 10 { a.follow() } else { a.stop() }
    });
    reqwest::Client::builder()
        .redirect(redirects)
        .connect_timeout(Duration::from_secs(3))
        .user_agent(concat!("Kryn/", env!("CARGO_PKG_VERSION")))
        .build()
        .expect("static reqwest configuration")
}

/// Connection test: never fails, the outcome is in `Health`.
pub async fn health(client: &reqwest::Client, ep: &Endpoint) -> Health {
    let start = Instant::now();
    let res = match ep.kind {
        ProviderKind::Ollama => ollama::health(client, ep).await,
        ProviderKind::Openai => openai::health(client, ep).await,
        ProviderKind::Antigravity => async {
            let agy = Program::find()?;
            Ok((Some(agy.version().await?), agy.models().await?.len()))
        }
        .await,
        _ => list_models(client, ep).await.map(|m| (None, m.len())),
    };
    let latency_ms = start.elapsed().as_millis() as u64;
    match res {
        Ok((version, count)) => Health {
            ok: true,
            version,
            model_count: Some(count),
            latency_ms,
            error: None,
        },
        Err(e) => Health { ok: false, version: None, model_count: None, latency_ms, error: Some(e.to_string()) },
    }
}

pub async fn list_models(client: &reqwest::Client, ep: &Endpoint) -> Result<Vec<ModelInfo>> {
    match ep.kind {
        ProviderKind::Ollama => ollama::list_models(client, ep).await,
        ProviderKind::Openai => openai::list_models(client, ep).await,
        ProviderKind::Anthropic => anthropic::list_models(client, ep).await,
        ProviderKind::Responses => responses::list_models(client, ep).await,
        ProviderKind::Google => google::list_models(client, ep).await,
        ProviderKind::Antigravity => Program::find()?.models().await,
        ProviderKind::Chatgpt => chatgpt::models(client, &*ep.ready(client).await?).await,
    }
}

/// Models that can hold a conversation, on a server that may not be there: `None` if none answers.
pub async fn find(client: &reqwest::Client, ep: &Endpoint) -> Option<usize> {
    let models = list_models(client, ep).await.ok()?;
    Some(models.iter().filter(|m| matches!(m.kind, ModelKind::Chat | ModelKind::Unknown)).count())
}

/// Whether the server declares that the model reads images. `None`: it does not say.
pub async fn sees_images(client: &reqwest::Client, ep: &Endpoint, model: &str) -> Option<bool> {
    match ep.kind {
        ProviderKind::Ollama => ollama::sees_images(client, ep, model).await,
        ProviderKind::Antigravity => Some(true),
        _ => list_models(client, ep).await.ok()?.into_iter().find(|m| m.id == model)?.supports_vision,
    }
}

/// Whether the server declares that the model can call tools. `None`: it does not say.
pub async fn supports_tools(client: &reqwest::Client, ep: &Endpoint, model: &str) -> Result<Option<bool>> {
    match ep.kind {
        ProviderKind::Ollama => ollama::supports_tools(client, ep, model).await,
        ProviderKind::Openai => openai::supports_tools(client, ep, model).await,
        ProviderKind::Anthropic => Ok(Some(true)),
        ProviderKind::Responses => Ok(responses::tools(model)),
        ProviderKind::Google => Ok(google::tools(model)),
        ProviderKind::Antigravity | ProviderKind::Chatgpt => Ok(Some(true)),
    }
}

/// Context the model has for the next request. `None`: nobody says.
///
/// A model that is not loaded now (the servers unload them after a while) will be as it was the
/// last time Kryn saw it, otherwise with `num_ctx`, asked from Ollama.
pub async fn context_size(client: &reqwest::Client, ep: &Endpoint, model: &str, num_ctx: Option<u64>) -> Option<u64> {
    static KNOWN: LazyLock<Mutex<HashMap<String, Option<u64>>>> = LazyLock::new(Mutex::default);
    // Nothing to load on a remote server, and its list may be long: asked once.
    let known = || KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    let key = format!("{} {model}", ep.base_url);
    static LOADED: LazyLock<Mutex<HashMap<String, u64>>> = LazyLock::new(Mutex::default);
    if let Some(size) = known().get(&key) {
        return *size;
    }
    let loaded = match ep.kind {
        ProviderKind::Ollama => Some(ollama::loaded_models(client, ep).await.ok()?),
        ProviderKind::Openai => openai::loaded_models(client, ep).await.ok()?,
        _ => None,
    };
    if let Some(loaded) = loaded {
        let mut seen = LOADED.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(size) = loaded.into_iter().find(|m| m.id == model).and_then(|m| m.context_length) {
            seen.insert(key, size);
            return Some(size);
        }
        return seen.get(&key).copied().or(num_ctx);
    }
    let size = list_models(client, ep).await.ok()?.into_iter().find(|m| m.id == model).and_then(|m| m.context_length);
    if !is_local(&ep.base_url) {
        known().insert(key, size);
    }
    size
}

/// What the server says of one model (`url`), asked once. Null if it does not answer: the
/// request to the model will tell why.
async fn described(client: &reqwest::Client, ep: &Endpoint, url: String) -> Value {
    static KNOWN: LazyLock<Mutex<HashMap<String, Value>>> = LazyLock::new(Mutex::default);
    let known = || KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(v) = known().get(&url) {
        return v.clone();
    }
    let Ok(v) = http::get_json::<Value>(client, &url, ep).await else { return Value::Null };
    known().insert(url, v.clone());
    v
}

pub(crate) fn has_host(base_url: &str, host: &str) -> bool {
    reqwest::Url::parse(base_url).is_ok_and(|u| u.host_str() == Some(host))
}

/// DeepSeek itself, not a server that offers its models: it has its own rules.
pub(crate) fn is_deepseek(base_url: &str) -> bool {
    has_host(base_url, "api.deepseek.com")
}

/// Whether the server is on this computer or the local network, judging by its address.
pub fn is_local(base_url: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(base_url) else { return false };
    let host = url.host_str().unwrap_or_default().trim_matches(['[', ']']);
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(a)) => a.is_loopback() || a.is_private() || a.is_link_local() || a.is_unspecified(),
        Ok(IpAddr::V6(a)) => {
            a.is_loopback() || a.is_unique_local() || a.is_unicast_link_local() || a.is_unspecified()
        }
        Err(_) => !host.contains('.') || host.ends_with(".local"),
    }
}

/// Whether the provider itself is on this computer or the local network. Antigravity has an address
/// that means nothing, and works with the servers of Google.
pub(crate) fn is_here(kind: ProviderKind, base_url: &str) -> bool {
    !matches!(kind, ProviderKind::Antigravity | ProviderKind::Chatgpt) && is_local(base_url)
}

/// Whether what is sent to this model leaves the local network, as far as Kryn can know. A local
/// server that hands over to a remote one is only known for Ollama, whatever API it is used with.
pub async fn runs_elsewhere(client: &reqwest::Client, ep: &Endpoint, model: &str) -> Result<bool> {
    if !is_here(ep.kind, &ep.base_url) || ollama::is_cloud(model) {
        return Ok(true);
    }
    if ep.kind == ProviderKind::Ollama {
        return ollama::is_remote(client, ep, &ep.base_url, model).await;
    }
    // Ollama also offers the other APIs, maybe behind a path. Most servers here are not Ollama, and
    // answer anything to this: only one that does not answer at all is refused.
    let Some(origin) = crate::providers::origin(&ep.base_url) else { return Ok(true) };
    let base = ep.base_url.trim_end_matches('/');
    let base = base.strip_suffix("/v1").unwrap_or(base);
    for base in std::iter::once(base).chain((base != origin).then_some(origin.as_str())) {
        match ollama::is_remote(client, ep, base, model).await {
            Ok(true) => return Ok(true),
            Ok(false) => {}
            Err(e) if ollama::may_be(client, ep, base).await => return Err(e),
            Err(_) => {}
        }
    }
    Ok(false)
}

pub async fn runtime(client: &reqwest::Client, cfg: &ProviderConfig, ep: &Endpoint) -> ProviderRuntime {
    let res = match ep.kind {
        ProviderKind::Ollama => ollama::loaded_models(client, ep).await.map(Some),
        ProviderKind::Openai => openai::loaded_models(client, ep).await,
        // Asked every few seconds: the program is not started for this.
        ProviderKind::Antigravity => Program::find().map(|_| None),
        // Nothing to load there.
        _ => list_models(client, ep).await.map(|_| None),
    };
    let (reachable, error, loaded) = match res {
        Ok(loaded) => (true, None, loaded),
        Err(e) => (false, Some(e.to_string()), None),
    };
    ProviderRuntime { id: cfg.id, name: cfg.name.clone(), reachable, error, loaded }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;

    #[tokio::test]
    async fn a_server_is_found_with_the_models_that_can_answer() {
        let server = MockServer::start().await;
        let ep = |kind, base: &str| Endpoint { kind, base_url: format!("{}{base}", server.uri()), api_key: None };
        // Something else answers at this address.
        assert_eq!(find(&http_client(), &ep(ProviderKind::Openai, "/v1")).await, None);
        Mock::given(method("GET")).and(path("/v1/models"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": [{"id": "chat"}, {"id": "embed"}]})))
            .mount(&server).await;
        assert_eq!(find(&http_client(), &ep(ProviderKind::Openai, "/v1")).await, Some(2));
        // LM Studio comes with an embedding model: it answers no message.
        Mock::given(method("GET")).and(path("/api/v1/models"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"models": [{"type": "llm", "key": "chat"}, {"type": "embedding", "key": "embed"}]})))
            .mount(&server).await;
        assert_eq!(find(&http_client(), &ep(ProviderKind::Openai, "/v1")).await, Some(1));
        // Ollama just installed.
        for at in ["/api/tags", "/api/ps"] {
            Mock::given(method("GET")).and(path(at)).respond_with(ResponseTemplate::new(200).set_body_json(json!({"models": []}))).mount(&server).await;
        }
        assert_eq!(find(&http_client(), &ep(ProviderKind::Ollama, "")).await, Some(0));
        let gone = Endpoint { kind: ProviderKind::Ollama, base_url: "http://127.0.0.1:9".into(), api_key: None };
        assert_eq!(find(&http_client(), &gone).await, None);
    }

    /// Whatever the server, and the model.
    #[tokio::test]
    async fn the_context_comes_from_the_server() {
        let get = async |at: &str, body: Value| {
            let server = MockServer::start().await;
            Mock::given(method("GET")).and(path(at)).respond_with(ResponseTemplate::new(200).set_body_json(body)).mount(&server).await;
            server
        };
        let ask = async |kind, server: &MockServer, base: &str, model: &str, num_ctx| {
            let ep = Endpoint { kind, base_url: format!("{}{base}", server.uri()), api_key: None };
            context_size(&http_client(), &ep, model, num_ctx).await
        };
        let ollama = get("/api/ps", json!({"models": [{"name": "a", "context_length": 8192}]})).await;
        assert_eq!(ask(ProviderKind::Ollama, &ollama, "", "a", Some(4096)).await, Some(8192));
        assert_eq!(ask(ProviderKind::Ollama, &ollama, "", "unloaded", Some(4096)).await, Some(4096));
        assert_eq!(ask(ProviderKind::Ollama, &ollama, "", "unloaded", None).await, None);

        // Unloaded since: as it was, even if more had been asked than the model can have.
        ollama.reset().await;
        Mock::given(method("GET")).and(path("/api/ps")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"models": []}))).mount(&ollama).await;
        assert_eq!(ask(ProviderKind::Ollama, &ollama, "", "a", Some(131072)).await, Some(8192));

        // LM Studio: what is loaded, never the maximum.
        let lm = json!({"models": [
            {"key": "a", "max_context_length": 262144, "loaded_instances": [{"id": "a", "config": {"context_length": 16384}}]},
            {"key": "b", "max_context_length": 262144, "loaded_instances": []}
        ]});
        let lm = get("/api/v1/models", lm).await;
        Mock::given(method("GET")).and(path("/v1/models")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": [{"id": "a"}, {"id": "b"}]}))).mount(&lm).await;
        assert_eq!(ask(ProviderKind::Openai, &lm, "/v1", "a", None).await, Some(16384));
        assert_eq!(ask(ProviderKind::Openai, &lm, "/v1", "b", None).await, None);

        // Servers that do not say what they have loaded, remote APIs: the maximum.
        let list = json!({"data": [{"id": "a", "context_length": 131072}, {"id": "b"}]});
        let remote = get("/v1/models", list).await;
        for (model, size) in [("a", Some(131072)), ("b", None)] {
            assert_eq!(ask(ProviderKind::Openai, &remote, "/v1", model, None).await, size);
        }
        let claude = get("/v1/models", json!({"data": [{"id": "a", "display_name": "A", "max_input_tokens": 1000000}], "has_more": false})).await;
        assert_eq!(ask(ProviderKind::Anthropic, &claude, "", "a", None).await, Some(1000000));
        let google = json!({"models": [{"name": "models/a", "inputTokenLimit": 1048576, "supportedGenerationMethods": ["generateContent"]}]});
        let google = get("/v1beta/models", google).await;
        assert_eq!(ask(ProviderKind::Google, &google, "/v1beta", "a", None).await, Some(1048576));
    }

    #[test]
    fn local_addresses() {
        for u in ["http://127.0.0.1:1234/v1", "http://localhost:1", "http://192.168.1.4:8080", "http://[::1]:1/v1", "http://nas:1", "http://pc.local"] {
            assert!(is_local(u), "{u}");
        }
        for u in ["https://openrouter.ai/api/v1", "http://8.8.8.8", "https://[2606:4700::1]/v1", "x"] {
            assert!(!is_local(u), "{u}");
        }
    }
}
