//! OpenAI-compatible API (`{base}/models`), with LM Studio's own REST API
//! (`{root}/api/v1/models`) used when present to know model type, context length,
//! capabilities and load state. OpenRouter and DeepInfra describe their models in
//! `{base}/models` itself. Other servers (llama.cpp, vLLM…) only give ids.

use std::collections::HashMap;

use serde::Deserialize;

use super::http::{get_json, get_json_if_known};
use super::{is_deepseek, Endpoint, LoadedModel, ModelInfo, ModelKind};
use crate::error::Result;

#[derive(Deserialize)]
struct Models {
    data: Vec<OaModel>,
}

#[derive(Deserialize)]
struct OaModel {
    id: String,
    /// Additions of some servers, read one by one: none is standard.
    #[serde(flatten)]
    extra: serde_json::Value,
}

/// What OpenRouter (`supported_parameters`, `architecture`) and DeepInfra (`metadata`)
/// say of a model (shapes read on the real servers, 2026-12-15), and DeepSeek
/// (`context_window`, `input_modalities`: its documentation, 2026-12-16).
fn describe(info: &mut ModelInfo, v: &serde_json::Value) {
    let list = |p: &str| v.pointer(p).and_then(|l| l.as_array());
    let has = |l: &Vec<serde_json::Value>, name: &str| l.iter().any(|x| x.as_str() == Some(name));
    info.display_name = v.get("name").and_then(|n| n.as_str()).map(str::to_owned);
    info.context_length =
        ["/context_length", "/metadata/context_length", "/context_window"].iter().find_map(|p| v.pointer(p)?.as_u64());
    info.supports_tools = list("/supported_parameters").map(|l| has(l, "tools"));
    let modalities = |side: &str| list(&format!("/architecture/{side}")).or_else(|| list(&format!("/{side}")));
    info.supports_vision = modalities("input_modalities").map(|l| has(l, "image"));
    if let Some(l) = modalities("output_modalities") {
        info.kind = if has(l, "text") { ModelKind::Chat } else { ModelKind::Other };
    }
    if let Some(tags) = list("/metadata/tags").filter(|t| !t.is_empty()) {
        info.kind = match () {
            _ if has(tags, "chat") => ModelKind::Chat,
            _ if has(tags, "embed") => ModelKind::Embedding,
            _ if ["tts", "stt", "image-gen", "video-gen"].iter().any(|t| has(tags, t)) => ModelKind::Other,
            _ => ModelKind::Unknown,
        };
        info.supports_vision = Some(has(tags, "vision"));
    }
}

/// LM Studio `GET /api/v1/models`. Every field is optional: the format is LM Studio's,
/// not a standard, and a missing field must not break the plain list.
#[derive(Deserialize)]
struct LmsModels {
    models: Vec<LmsModel>,
}

#[derive(Deserialize)]
struct LmsModel {
    key: String,
    #[serde(rename = "type")]
    kind: Option<String>,
    display_name: Option<String>,
    max_context_length: Option<u64>,
    size_bytes: Option<u64>,
    params_string: Option<String>,
    quantization: Option<LmsQuant>,
    loaded_instances: Option<Vec<serde_json::Value>>,
    /// Real LM Studio (verified 2026-12-15): an object
    /// (`{"vision": true, "trained_for_tool_use": true, …}`). Older docs show a list
    /// (`["tool_use"]`, `/api/v0`): both are accepted.
    capabilities: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct LmsQuant {
    name: Option<String>,
}

fn models_url(ep: &Endpoint) -> String {
    format!("{}/models", ep.base_url)
}

/// `http://host:1234/v1` → `http://host:1234/api/v1/models`.
fn lmstudio_url(ep: &Endpoint) -> String {
    let root = ep.base_url.strip_suffix("/v1").unwrap_or(&ep.base_url);
    format!("{root}/api/v1/models")
}

pub async fn health(client: &reqwest::Client, ep: &Endpoint) -> Result<(Option<String>, usize)> {
    let m: Models = get_json(client, &models_url(ep), ep).await?;
    Ok((None, m.data.len()))
}

/// `None`: another server.
async fn lmstudio(client: &reqwest::Client, ep: &Endpoint) -> Result<Option<Vec<LmsModel>>> {
    Ok(get_json_if_known::<LmsModels>(client, &lmstudio_url(ep), ep).await?.map(|m| m.models))
}

fn capability(caps: &serde_json::Value, list_name: &str, object_name: &str) -> Option<bool> {
    match caps {
        serde_json::Value::Array(items) => Some(items.iter().any(|v| v.as_str() == Some(list_name))),
        serde_json::Value::Object(map) => map.get(object_name).and_then(|v| v.as_bool()),
        _ => None,
    }
}

fn enrich(info: &mut ModelInfo, m: &LmsModel) {
    info.kind = match m.kind.as_deref() {
        Some("llm" | "vlm") => ModelKind::Chat,
        Some("embedding" | "embeddings") => ModelKind::Embedding,
        Some(_) => ModelKind::Other,
        None => ModelKind::Unknown,
    };
    info.display_name = m.display_name.clone();
    info.context_length = m.max_context_length;
    info.size_bytes = m.size_bytes;
    info.loaded = m.loaded_instances.as_ref().map(|l| !l.is_empty());
    let parts: Vec<&str> = [m.params_string.as_deref(), m.quantization.as_ref().and_then(|q| q.name.as_deref())]
        .into_iter()
        .flatten()
        .collect();
    info.details = (!parts.is_empty()).then(|| parts.join(" · "));
    if let Some(caps) = &m.capabilities {
        info.supports_tools = capability(caps, "tool_use", "trained_for_tool_use");
        info.supports_vision = capability(caps, "vision", "vision");
    }
    if m.kind.as_deref() == Some("vlm") {
        info.supports_vision = Some(true);
    }
}

/// The list is the one of `/models` (the ids the chat API accepts), completed by
/// LM Studio's details when that API answers.
pub async fn list_models(client: &reqwest::Client, ep: &Endpoint) -> Result<Vec<ModelInfo>> {
    let m: Models = get_json(client, &models_url(ep), ep).await?;
    let extra: HashMap<String, LmsModel> = lmstudio(client, ep)
        .await
        .ok()
        .flatten()
        .unwrap_or_default()
        .into_iter()
        .map(|m| (m.key.clone(), m))
        .collect();

    Ok(m.data
        .into_iter()
        .map(|o| {
            let mut info = ModelInfo::named(o.id, ModelKind::Unknown);
            describe(&mut info, &o.extra);
            if is_deepseek(&ep.base_url) {
                info.supports_tools = Some(true);
            }
            if let Some(x) = extra.get(&info.id) {
                enrich(&mut info, x);
            }
            info
        })
        .collect())
}

/// `Ok(None)`: the server answers but cannot tell which models are loaded.
pub async fn loaded_models(client: &reqwest::Client, ep: &Endpoint) -> Result<Option<Vec<LoadedModel>>> {
    // Reachability is judged on the standard endpoint.
    let _: Models = get_json(client, &models_url(ep), ep).await?;
    Ok(lmstudio(client, ep).await.ok().flatten().map(|models| {
        models
            .into_iter()
            .filter(|m| m.loaded_instances.as_ref().is_some_and(|l| !l.is_empty()))
            .map(|m| {
                // LM Studio: loaded_instances[0].config.context_length (verified on a real server).
                let ctx = m.loaded_instances.as_ref().and_then(|l| l.first())
                    .and_then(|i| i.pointer("/config/context_length")).and_then(|v| v.as_u64());
                LoadedModel { id: m.key, size_bytes: m.size_bytes, vram_bytes: None, context_length: ctx }
            })
            .collect()
    }))
}

/// Said by LM Studio and OpenRouter, and by the documentation of DeepSeek for all its
/// models; other servers give `None`. An error means that the
/// server could not be asked, not that it says nothing.
pub async fn supports_tools(client: &reqwest::Client, ep: &Endpoint, model: &str) -> Result<Option<bool>> {
    if is_deepseek(&ep.base_url) {
        return Ok(Some(true));
    }
    if let Some(models) = lmstudio(client, ep).await? {
        let caps = models.into_iter().find(|m| m.key == model).and_then(|m| m.capabilities);
        return Ok(caps.and_then(|c| capability(&c, "tool_use", "trained_for_tool_use")));
    }
    let m: Models = get_json(client, &models_url(ep), ep).await?;
    Ok(m.data.into_iter().find(|m| m.id == model).and_then(|m| {
        Some(m.extra.get("supported_parameters")?.as_array()?.iter().any(|p| p.as_str() == Some("tools")))
    }))
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;
    use crate::llm::{self, http_client};
    use crate::providers::ProviderKind;

    fn ep(server: &MockServer, key: Option<&str>) -> Endpoint {
        Endpoint {
            kind: ProviderKind::Openai,
            base_url: format!("{}/v1", server.uri()),
            api_key: key.map(str::to_owned),
        }
    }

    async fn mount_models(server: &MockServer) {
        Mock::given(method("GET")).and(path("/v1/models"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"object": "list", "data": [
                {"id": "qwen2.5-7b-instruct", "object": "model"},
                {"id": "text-embedding-nomic-embed-text-v1.5", "object": "model"}
            ]})))
            .mount(server).await;
    }

    #[tokio::test]
    async fn plain_server_gives_ids_only() {
        let server = MockServer::start().await;
        mount_models(&server).await; // /api/v1/models answers 404
        let models = list_models(&http_client(), &ep(&server, None)).await.unwrap();
        assert_eq!(models.len(), 2);
        assert!(models.iter().all(|m| m.kind == ModelKind::Unknown && m.context_length.is_none() && m.loaded.is_none()));
        assert_eq!(loaded_models(&http_client(), &ep(&server, None)).await.unwrap(), None);
        let h = llm::health(&http_client(), &ep(&server, None)).await;
        assert_eq!((h.ok, h.model_count, h.version), (true, Some(2), None));
    }

    #[tokio::test]
    async fn lm_studio_details_are_merged() {
        let server = MockServer::start().await;
        mount_models(&server).await;
        // Shapes captured from a real LM Studio (llm entry trimmed: capabilities as an object).
        Mock::given(method("GET")).and(path("/api/v1/models"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"models": [
                {"type": "llm", "key": "qwen2.5-7b-instruct", "display_name": "Qwen2.5 7B Instruct",
                 "quantization": {"name": "Q4_K_M", "bits_per_weight": 4}, "size_bytes": 4683073536u64,
                 "params_string": "7B", "loaded_instances": [{"id": "qwen2.5-7b-instruct", "config": {"context_length": 8192}}],
                 "max_context_length": 32768,
                 "capabilities": {"vision": false, "trained_for_tool_use": true}},
                {"type": "embedding", "publisher": "nomic-ai", "key": "text-embedding-nomic-embed-text-v1.5",
                 "display_name": "Nomic Embed Text v1.5", "quantization": {"name": "Q4_K_M", "bits_per_weight": 4},
                 "size_bytes": 84106624, "params_string": null, "loaded_instances": [],
                 "max_context_length": 2048, "format": "gguf"},
                {"type": "llm", "key": "downloaded-but-not-listed", "loaded_instances": []}
            ]})))
            .mount(&server).await;

        let models = list_models(&http_client(), &ep(&server, None)).await.unwrap();
        assert_eq!(models.len(), 2, "only ids accepted by /v1/models are listed");
        let q = &models[0];
        assert_eq!(q.kind, ModelKind::Chat);
        assert_eq!(q.display_name.as_deref(), Some("Qwen2.5 7B Instruct"));
        assert_eq!((q.context_length, q.loaded), (Some(32768), Some(true)));
        assert_eq!((q.supports_tools, q.supports_vision), (Some(true), Some(false)));
        assert_eq!(q.details.as_deref(), Some("7B · Q4_K_M"));
        let e = &models[1];
        assert_eq!((e.kind, e.loaded, e.supports_tools), (ModelKind::Embedding, Some(false), None));
        assert_eq!(e.details.as_deref(), Some("Q4_K_M"));

        let loaded = loaded_models(&http_client(), &ep(&server, None)).await.unwrap().unwrap();
        assert_eq!(loaded.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["qwen2.5-7b-instruct"]);
        assert_eq!(loaded[0].context_length, Some(8192));
    }

    #[tokio::test]
    async fn remote_providers_describe_their_models() {
        let server = MockServer::start().await;
        // Entries of the real public lists, trimmed.
        Mock::given(method("GET")).and(path("/v1/models"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": [
                {"id": "deepseek/v4", "name": "DeepSeek: V4", "context_length": 1048576,
                 "architecture": {"input_modalities": ["text", "image"], "output_modalities": ["text"]},
                 "supported_parameters": ["max_tokens", "tools", "tool_choice"]},
                {"id": "no-tools", "name": "N", "context_length": 8192,
                 "architecture": {"input_modalities": ["text"], "output_modalities": ["text"]},
                 "supported_parameters": ["max_tokens"]},
                {"id": "BAAI/bge-m3-multi", "object": "model", "metadata": {"context_length": 512, "tags": ["embed"]}},
                {"id": "MiMo-tts", "metadata": {"context_length": null, "tags": ["tts"]}},
                {"id": "Kimi", "metadata": {"context_length": 262144, "tags": ["chat", "vlm", "vision"]}},
                {"id": "deepseek-flash", "object": "model", "name": "DeepSeek-V4.1-Flash", "context_window": 1048576,
                 "input_modalities": ["text", "image"], "output_modalities": ["text"]},
                {"id": "new-kind", "metadata": {"tags": ["reasoning"]}},
                {"id": "odd", "name": 3, "context_length": "big", "supported_parameters": "tools", "metadata": null}
            ]})))
            .mount(&server).await;
        let (c, ep) = (http_client(), ep(&server, None));
        let models = list_models(&c, &ep).await.unwrap();
        let seen: Vec<_> = models.iter().map(|m| (m.kind, m.context_length, m.supports_tools, m.supports_vision)).collect();
        assert_eq!(seen, [
            (ModelKind::Chat, Some(1048576), Some(true), Some(true)),
            (ModelKind::Chat, Some(8192), Some(false), Some(false)),
            (ModelKind::Embedding, Some(512), None, Some(false)),
            (ModelKind::Other, None, None, Some(false)),
            (ModelKind::Chat, Some(262144), None, Some(true)),
            (ModelKind::Chat, Some(1048576), None, Some(true)),
            (ModelKind::Unknown, None, None, Some(false)),
            (ModelKind::Unknown, None, None, None),
        ]);
        for (m, t) in [("deepseek/v4", Some(true)), ("no-tools", Some(false)), ("Kimi", None), ("odd", None), ("absent", None)] {
            assert_eq!(supports_tools(&c, &ep, m).await.unwrap(), t, "{m}");
        }
    }

    #[tokio::test]
    async fn a_broken_connection_does_not_hide_lm_studio() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ep = Endpoint { kind: ProviderKind::Openai, base_url: format!("http://{}/v1", listener.local_addr().unwrap()), api_key: None };
        // What the details of LM Studio get in turn (`None`: closed without a word). The plain list always answers.
        let lms = r#"{"models":[{"key":"m","capabilities":{"trained_for_tool_use":true}}]}"#;
        let mut answers = [None, Some(lms), None, None, Some("<html>"), Some(r#"{"error":"Unexpected endpoint"}"#)].into_iter();
        let server = tokio::spawn(async move {
            loop {
                let (mut s, _) = listener.accept().await.unwrap();
                let mut buf = [0; 4096];
                let n = s.read(&mut buf).await.unwrap();
                let body = if buf[..n].starts_with(b"GET /v1/models") { Some(r#"{"data":[{"id":"m"}]}"#) } else { answers.next().unwrap() };
                if let Some(body) = body {
                    let head = format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len());
                    s.write_all(format!("{head}{body}").as_bytes()).await.unwrap();
                }
            }
        });
        let c = http_client();
        assert_eq!(supports_tools(&c, &ep, "m").await.unwrap(), Some(true), "asked again");
        assert!(supports_tools(&c, &ep, "m").await.unwrap_err().to_string().contains("/api/v1/models"));
        // Another server: whatever it answers there, it says nothing of the tools.
        assert_eq!(supports_tools(&c, &ep, "m").await.unwrap(), None);
        assert_eq!(supports_tools(&c, &ep, "m").await.unwrap(), None);
        server.abort();
    }

    #[test]
    fn capabilities_as_list_or_object() {
        let list = json!(["tool_use"]);
        assert_eq!(capability(&list, "tool_use", "trained_for_tool_use"), Some(true));
        assert_eq!(capability(&list, "vision", "vision"), Some(false));
        let obj = json!({"trained_for_tool_use": false});
        assert_eq!(capability(&obj, "tool_use", "trained_for_tool_use"), Some(false));
        assert_eq!(capability(&obj, "vision", "vision"), None);
    }

    #[tokio::test]
    async fn api_key_is_sent_and_401_is_explained() {
        let server = MockServer::start().await;
        Mock::given(method("GET")).and(path("/v1/models")).and(header("authorization", "Bearer sk-good"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": []})))
            .mount(&server).await;
        Mock::given(method("GET")).and(path("/v1/models"))
            .respond_with(ResponseTemplate::new(401).set_body_json(json!({"error": {"message": "Invalid API key"}})))
            .mount(&server).await;

        assert!(llm::health(&http_client(), &ep(&server, Some("sk-good"))).await.ok);
        let h = llm::health(&http_client(), &ep(&server, Some("sk-bad"))).await;
        let err = h.error.unwrap();
        assert!(err.contains("HTTP 401") && err.contains("API key") && err.contains("Invalid API key"), "{err}");
    }

    #[tokio::test]
    async fn non_json_answer_is_reported() {
        let server = MockServer::start().await;
        Mock::given(method("GET")).and(path("/v1/models"))
            .respond_with(ResponseTemplate::new(200).set_body_string("<html>proxy page</html>"))
            .mount(&server).await;
        let err = list_models(&http_client(), &ep(&server, None)).await.unwrap_err();
        assert_eq!(err.code(), "provider");
        assert!(err.to_string().contains("Unexpected answer"), "{err}");
    }
}
