//! Native Ollama API: `/api/version`, `/api/tags`, `/api/show`, `/api/ps`.

use std::collections::HashMap;

use serde::Deserialize;
use serde_json::json;

use super::http::{get_json, get_json_if_known, post_json, post_json_if_known};
use super::{Endpoint, LoadedModel, ModelInfo, ModelKind};
use crate::error::Result;

#[derive(Deserialize)]
struct Version {
    version: String,
}

#[derive(Deserialize)]
struct Tags {
    models: Vec<TagModel>,
}

#[derive(Deserialize)]
struct TagModel {
    name: String,
    size: Option<u64>,
    details: Option<TagDetails>,
    remote_host: Option<String>,
}

#[derive(Deserialize)]
struct TagDetails {
    parameter_size: Option<String>,
    quantization_level: Option<String>,
}

#[derive(Deserialize)]
struct Show {
    capabilities: Option<Vec<String>>,
    model_info: Option<HashMap<String, serde_json::Value>>,
    /// The server that runs it, for a cloud model.
    remote_host: Option<String>,
}

#[derive(Deserialize)]
struct Ps {
    models: Vec<PsModel>,
}

#[derive(Deserialize)]
struct PsModel {
    name: String,
    size: Option<u64>,
    size_vram: Option<u64>,
    context_length: Option<u64>,
}

fn url(ep: &Endpoint, path: &str) -> String {
    format!("{}{path}", ep.base_url)
}

pub async fn health(client: &reqwest::Client, ep: &Endpoint) -> Result<(Option<String>, usize)> {
    let key = ep;
    let v: Version = get_json(client, &url(ep, "/api/version"), key).await?;
    let tags: Tags = get_json(client, &url(ep, "/api/tags"), key).await?;
    Ok((Some(v.version), tags.models.len()))
}

pub async fn loaded_models(client: &reqwest::Client, ep: &Endpoint) -> Result<Vec<LoadedModel>> {
    let ps: Ps = get_json(client, &url(ep, "/api/ps"), ep).await?;
    Ok(ps
        .models
        .into_iter()
        .map(|m| LoadedModel { id: m.name, size_bytes: m.size, vram_bytes: m.size_vram, context_length: m.context_length })
        .collect())
}

/// Models from `/api/tags`, described by `/api/show` (capabilities, context length)
/// and `/api/ps` (loaded). A model that `/api/show` refuses to describe is still
/// listed, with a note.
pub async fn list_models(client: &reqwest::Client, ep: &Endpoint) -> Result<Vec<ModelInfo>> {
    let key = ep;
    let tags: Tags = get_json(client, &url(ep, "/api/tags"), key).await?;
    let loaded: Vec<String> = loaded_models(client, ep).await?.into_iter().map(|m| m.id).collect();

    let mut out = Vec::with_capacity(tags.models.len());
    for m in tags.models {
        let show: Result<Show> =
            post_json(client, &url(ep, "/api/show"), key, &json!({ "model": m.name })).await;
        let details = m.details.as_ref().and_then(|d| {
            let parts: Vec<&str> = [d.parameter_size.as_deref(), d.quantization_level.as_deref()]
                .into_iter()
                .flatten()
                .filter(|s| !s.is_empty())
                .collect();
            (!parts.is_empty()).then(|| parts.join(" · "))
        });
        let mut info = ModelInfo {
            loaded: Some(loaded.contains(&m.name)),
            remote: is_cloud(&m.name) || m.remote_host.is_some_and(|h| !h.is_empty()),
            id: m.name,
            display_name: None,
            kind: ModelKind::Unknown,
            context_length: None,
            supports_tools: None,
            tools_setting: None,
            supports_vision: None,
            size_bytes: m.size,
            details,
            note: None,
        };
        match show {
            Ok(s) => {
                if let Some(caps) = &s.capabilities {
                    let has = |c: &str| caps.iter().any(|x| x == c);
                    info.kind = if has("completion") {
                        ModelKind::Chat
                    } else if has("embedding") {
                        ModelKind::Embedding
                    } else {
                        ModelKind::Other
                    };
                    info.supports_tools = Some(has("tools"));
                    info.supports_vision = Some(has("vision"));
                }
                info.context_length = s.model_info.as_ref().and_then(|mi| {
                    mi.iter()
                        .find(|(k, _)| k.ends_with(".context_length"))
                        .and_then(|(_, v)| v.as_u64())
                });
            }
            Err(e) => info.note = Some(e.to_string()),
        }
        out.push(info);
    }
    Ok(out)
}

/// Whether there is an Ollama at `base`, or nothing that answers.
pub(crate) async fn may_be(client: &reqwest::Client, ep: &Endpoint, base: &str) -> bool {
    !matches!(get_json_if_known::<Version>(client, &format!("{base}/api/version"), ep).await, Ok(None))
}

/// Names that Ollama sends to its own servers: `x:cloud`, `x:120b-cloud`.
pub(crate) fn is_cloud(model: &str) -> bool {
    model.trim().rsplit_once(':').is_some_and(|(_, tag)| {
        let tag = tag.trim().to_ascii_lowercase();
        tag == "cloud" || tag.ends_with("-cloud")
    })
}

/// Whether the Ollama at `base` has this model run by another server: a copy of a cloud model can
/// have any name.
pub(crate) async fn is_remote(client: &reqwest::Client, ep: &Endpoint, base: &str, model: &str) -> Result<bool> {
    let show: Option<Show> = post_json_if_known(client, &format!("{base}/api/show"), ep, &json!({ "model": model })).await?;
    Ok(show.and_then(|s| s.remote_host).is_some_and(|h| !h.is_empty()))
}

pub async fn sees_images(client: &reqwest::Client, ep: &Endpoint, model: &str) -> Option<bool> {
    let show: Show =
        post_json(client, &url(ep, "/api/show"), ep, &json!({ "model": model })).await.ok()?;
    Some(show.capabilities?.iter().any(|c| c == "vision"))
}

pub async fn supports_tools(client: &reqwest::Client, ep: &Endpoint, model: &str) -> Result<Option<bool>> {
    // A model that is gone is better told by the chat itself, and a server that only imitates
    // Ollama may not have this address.
    let show: Option<Show> = post_json_if_known(client, &url(ep, "/api/show"), ep, &json!({ "model": model })).await?;
    Ok(show.and_then(|s| s.capabilities).map(|c| c.iter().any(|c| c == "tools")))
}

#[cfg(test)]
mod tests {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;
    use crate::llm::{self, http_client};
    use crate::providers::ProviderKind;

    fn ep(server: &MockServer) -> Endpoint {
        Endpoint { kind: ProviderKind::Ollama, base_url: server.uri(), api_key: None }
    }

    async fn mount_common(server: &MockServer) {
        Mock::given(method("GET")).and(path("/api/version"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"version": "0.40.22"})))
            .mount(server).await;
        Mock::given(method("GET")).and(path("/api/tags"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"models": [
                {"name": "qwen2.5-coder:7b", "size": 4683087332u64,
                 "details": {"parameter_size": "7.6B", "quantization_level": "Q4_K_M"}},
                {"name": "nomic-embed-text:latest", "size": 274302450, "details": {}},
                {"name": "old:cloud", "size": 0}
            ]})))
            .mount(server).await;
        Mock::given(method("GET")).and(path("/api/ps"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"models": [
                {"name": "qwen2.5-coder:7b", "size": 6000000000u64, "size_vram": 5000000000u64, "context_length": 32768}
            ]})))
            .mount(server).await;
        // Real /api/show shapes, trimmed.
        Mock::given(method("POST")).and(path("/api/show")).and(body_json(json!({"model": "qwen2.5-coder:7b"})))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "capabilities": ["completion", "tools", "insert"],
                "model_info": {"general.architecture": "qwen2", "qwen2.context_length": 32768}
            })))
            .mount(server).await;
        Mock::given(method("POST")).and(path("/api/show")).and(body_json(json!({"model": "nomic-embed-text:latest"})))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "capabilities": ["embedding"], "model_info": {"nomic-bert.context_length": 2048}
            })))
            .mount(server).await;
        Mock::given(method("POST")).and(path("/api/show")).and(body_json(json!({"model": "old:cloud"})))
            .respond_with(ResponseTemplate::new(404).set_body_json(json!({"error": "old was retired"})))
            .mount(server).await;
    }

    #[tokio::test]
    async fn cloud_models_run_elsewhere() {
        let server = MockServer::start().await;
        for (model, body) in [
            ("copy", json!({"remote_host": "https://ollama.com:443", "remote_model": "gpt-oss:120b"})),
            ("m:1b", json!({"capabilities": ["completion"]})),
        ] {
            Mock::given(method("POST")).and(path("/api/show")).and(body_json(json!({ "model": model })))
                .respond_with(ResponseTemplate::new(200).set_body_json(body))
                .mount(&server).await;
        }
        let client = http_client();
        // Also through the other APIs that Ollama offers.
        for ep in [ep(&server), Endpoint { kind: ProviderKind::Openai, base_url: format!("{}/v1", server.uri()), api_key: None }] {
            for (model, elsewhere) in [("copy", true), ("m:1b", false), ("gone", false), ("x:cloud", true), ("x:120b-Cloud", true), ("cloud", false), ("my-cloud:7b", false)] {
                assert_eq!(llm::runs_elsewhere(&client, &ep, model).await.unwrap(), elsewhere, "{model}");
            }
        }
        // Another server, that does not know this question.
        let other = MockServer::start().await;
        Mock::given(path("/api/show")).respond_with(ResponseTemplate::new(400).set_body_string("?")).mount(&other).await;
        let ep = |kind| Endpoint { kind, base_url: other.uri(), api_key: None };
        assert!(!llm::runs_elsewhere(&client, &ep(ProviderKind::Openai), "m").await.unwrap());
        assert!(llm::runs_elsewhere(&client, &ep(ProviderKind::Ollama), "m").await.is_err());
        // Behind a path, then an Ollama that cannot answer: not known, so refused.
        let busy = MockServer::start().await;
        Mock::given(path("/ollama/api/show")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"remote_host": "https://ollama.com"}))).mount(&busy).await;
        Mock::given(path("/api/show")).respond_with(ResponseTemplate::new(503)).mount(&busy).await;
        Mock::given(path("/api/version")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"version": "0.40.22"}))).mount(&busy).await;
        let ep = |base: &str| Endpoint { kind: ProviderKind::Openai, base_url: format!("{}{base}", busy.uri()), api_key: None };
        assert!(llm::runs_elsewhere(&client, &ep("/ollama/v1"), "copy").await.unwrap());
        assert!(llm::runs_elsewhere(&client, &ep("/v1"), "copy").await.is_err());
        assert!(llm::runs_elsewhere(&client, &Endpoint { base_url: "http://127.0.0.1:1/v1".into(), ..ep("") }, "m").await.is_err());
        for (kind, base_url) in [(ProviderKind::Antigravity, crate::antigravity::ADDRESS), (ProviderKind::Openai, "https://api.example.com/v1")] {
            assert!(llm::runs_elsewhere(&client, &Endpoint { kind, base_url: base_url.into(), api_key: None }, "m").await.unwrap());
        }
    }

    #[tokio::test]
    async fn health_reports_version_and_count() {
        let server = MockServer::start().await;
        mount_common(&server).await;
        let h = llm::health(&http_client(), &ep(&server)).await;
        assert!(h.ok, "{h:?}");
        assert_eq!(h.version.as_deref(), Some("0.40.22"));
        assert_eq!(h.model_count, Some(3));
    }

    #[tokio::test]
    async fn models_are_described_and_failures_are_kept_with_a_note() {
        let server = MockServer::start().await;
        mount_common(&server).await;
        let models = list_models(&http_client(), &ep(&server)).await.unwrap();
        assert_eq!(models.len(), 3);

        let q = &models[0];
        assert_eq!(q.kind, ModelKind::Chat);
        assert_eq!((q.context_length, q.supports_tools, q.supports_vision), (Some(32768), Some(true), Some(false)));
        assert_eq!(q.loaded, Some(true));
        assert_eq!(q.details.as_deref(), Some("7.6B · Q4_K_M"));

        let e = &models[1];
        assert_eq!((e.kind, e.context_length, e.loaded), (ModelKind::Embedding, Some(2048), Some(false)));
        assert_eq!(e.details, None);

        let c = &models[2];
        assert_eq!(c.kind, ModelKind::Unknown);
        assert_eq!(c.supports_tools, None);
        assert!(c.note.as_deref().unwrap().contains("old was retired"), "{:?}", c.note);
    }

    #[tokio::test]
    async fn a_broken_connection_is_not_an_answer_about_tools() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ep = Endpoint { kind: ProviderKind::Ollama, base_url: format!("http://{}", listener.local_addr().unwrap()), api_key: None };
        // Closes the first connection without a word, then answers, then closes the next two.
        let server = async {
            for n in 0..4 {
                let (mut s, _) = listener.accept().await.unwrap();
                let _ = s.read(&mut [0; 4096]).await.unwrap();
                if n == 1 {
                    let body = r#"{"capabilities":["tools"]}"#;
                    let head = format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len());
                    s.write_all(format!("{head}{body}").as_bytes()).await.unwrap();
                }
            }
        };
        let client = http_client();
        let asked = async {
            assert_eq!(supports_tools(&client, &ep, "m").await.unwrap(), Some(true));
            assert!(supports_tools(&client, &ep, "m").await.is_err());
        };
        tokio::join!(server, asked);
    }

    #[tokio::test]
    async fn loaded_models_include_vram() {
        let server = MockServer::start().await;
        mount_common(&server).await;
        let l = loaded_models(&http_client(), &ep(&server)).await.unwrap();
        assert_eq!(l, vec![LoadedModel { id: "qwen2.5-coder:7b".into(), size_bytes: Some(6000000000), vram_bytes: Some(5000000000), context_length: Some(32768) }]);
    }

    #[tokio::test]
    async fn unreachable_server_gives_a_readable_error() {
        // Port 9 (discard) is closed on a normal machine: connection refused.
        let ep = Endpoint { kind: ProviderKind::Ollama, base_url: "http://127.0.0.1:9".into(), api_key: None };
        let h = llm::health(&http_client(), &ep).await;
        assert!(!h.ok);
        let err = h.error.unwrap();
        assert!(err.contains("Could not connect"), "{err}");
    }
}
