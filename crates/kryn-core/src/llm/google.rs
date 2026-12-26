//! Gemini API of Google (`{base}/models/{model}:streamGenerateContent`).
//!
//! Google now puts another API first (Interactions), which keeps the conversation on its
//! servers by default; this one is still supported and needs nothing kept there.
//!
//! The parts of an answer may carry a signature: without it, the server refuses the results
//! of the calls. They go back unchanged, in the same order.

use serde::Deserialize;
use serde_json::{json, Value};

use super::chat::{merge_system, same_calls, sse_data, stream_error, CallPart, ChatMessage, ChatRequest, Delta, Event, Reader, Usage};
use super::http::get_json;
use super::{Endpoint, ModelInfo, ModelKind};
use crate::error::{CoreError, Result};
use crate::model_params::Reasoning;

pub(super) fn chat_url(ep: &Endpoint, model: &str) -> String {
    format!("{}:streamGenerateContent?alt=sse", model_url(ep, model))
}

pub(super) fn model_url(ep: &Endpoint, model: &str) -> String {
    format!("{}/models/{model}", ep.base_url)
}

#[derive(Deserialize)]
struct Models {
    #[serde(default)]
    models: Vec<Model>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Model {
    name: String,
    display_name: Option<String>,
    input_token_limit: Option<u64>,
    #[serde(default)]
    supported_generation_methods: Vec<String>,
}

/// The server does not tell the models that write text from those that draw or speak.
fn kind(id: &str, methods: &[String]) -> ModelKind {
    let can = |m: &str| methods.iter().any(|x| x == m);
    match () {
        _ if ["image", "tts", "audio", "robotics", "computer-use"].iter().any(|w| id.contains(w)) => ModelKind::Other,
        _ if can("generateContent") => ModelKind::Chat,
        _ if can("embedContent") => ModelKind::Embedding,
        _ => ModelKind::Other,
    }
}

/// Not in the list: its documentation gives tools to the Gemini models.
pub(super) fn tools(id: &str) -> Option<bool> {
    id.starts_with("gemini-").then_some(true)
}

pub async fn list_models(client: &reqwest::Client, ep: &Endpoint) -> Result<Vec<ModelInfo>> {
    let m: Models = get_json(client, &format!("{}/models?pageSize=1000", ep.base_url), ep).await?;
    Ok(m.models
        .into_iter()
        .map(|m| {
            let id = m.name.strip_prefix("models/").unwrap_or(&m.name).to_owned();
            let kind = kind(&id, &m.supported_generation_methods);
            ModelInfo {
                display_name: m.display_name,
                context_length: m.input_token_limit,
                supports_tools: tools(&id).filter(|_| kind == ModelKind::Chat),
                ..ModelInfo::named(id, kind)
            }
        })
        .collect())
}

/// `model`: images in the results of tools only for Gemini 3, the others get them next to it.
fn contents(list: &[ChatMessage], model: &str) -> Vec<Value> {
    let in_results = model.trim_start_matches("models/").starts_with("gemini-3");
    let mut out: Vec<Value> = Vec::new();
    let mut after_result = false;
    // Calls of older models have no id: their result must not have one either.
    let mut no_id = false;
    for m in list {
        let is_result = matches!(m, ChatMessage::Tool { .. });
        match m {
            ChatMessage::System(_) => {}
            // Turns must alternate: a message after results (written while tools ran), or
            // after another (whose answer failed), goes in the same turn, after them.
            ChatMessage::User(c) => {
                let images = c.images.iter().map(|i| json!({ "inlineData": { "mimeType": i.mime, "data": i.base64() } }));
                let parts: Vec<Value> = images.chain((!c.text.is_empty()).then(|| json!({ "text": c.text }))).collect();
                match out.last_mut().filter(|m| m["role"] == "user").and_then(|m| m["parts"].as_array_mut()) {
                    Some(before) => before.extend(parts),
                    None => out.push(json!({ "role": "user", "parts": parts })),
                }
            }
            ChatMessage::Assistant { content, tool_calls, reasoning_details, .. } => {
                let calls = || reasoning_details.iter().filter_map(|p| p.get("functionCall"));
                let parts = if !reasoning_details.is_empty() && same_calls(calls().map(|c| &c["name"]), tool_calls) {
                    no_id = calls().any(|c| c.get("id").is_none());
                    reasoning_details.clone()
                } else {
                    no_id = false;
                    let text = (!content.trim().is_empty()).then(|| json!({ "text": content }));
                    let calls = tool_calls.iter().map(|c| json!({ "functionCall": { "id": c.id, "name": c.name, "args": c.object() } }));
                    text.into_iter().chain(calls).collect()
                };
                if !parts.is_empty() {
                    out.push(json!({ "role": "model", "parts": parts }));
                }
            }
            ChatMessage::Tool { id, name, content, images } => {
                let mut r = json!({ "name": name, "response": { "output": content } });
                let inline: Vec<Value> = images.iter().map(|i| json!({ "inlineData": { "mimeType": i.mime, "data": i.base64() } })).collect();
                // Multimodal function responses (Gemini 3).
                let next_to = if in_results {
                    if !inline.is_empty() {
                        r["parts"] = inline.into();
                    }
                    vec![]
                } else {
                    inline
                };
                if !no_id {
                    r["id"] = json!(id);
                }
                let part = json!({ "functionResponse": r });
                // All the results of an answer together, after all its calls; the images of
                // older models after all the results.
                match out.last_mut().and_then(|m| m["parts"].as_array_mut()) {
                    Some(parts) if after_result => {
                        let at = parts.iter().position(|p| p.get("inlineData").is_some()).unwrap_or(parts.len());
                        parts.insert(at, part);
                        parts.extend(next_to);
                    }
                    _ => out.push(json!({ "role": "user", "parts": std::iter::once(part).chain(next_to).collect::<Vec<_>>() })),
                }
            }
        }
        after_result = is_result;
    }
    out
}

/// `model`: what the server says of the model, null if it did not answer.
pub(super) fn body(req: &ChatRequest, model: &Value) -> Value {
    let p = &req.params;
    let mut body = json!({ "contents": contents(&req.messages, &req.model) });
    if let Some(s) = merge_system(&req.messages) {
        body["systemInstruction"] = json!({ "parts": [{ "text": s }] });
    }
    if !req.tools.is_empty() {
        let tools: Vec<Value> = req
            .tools
            .iter()
            .map(|t| {
                let f = &t["function"];
                json!({ "name": f["name"], "description": f["description"], "parametersJsonSchema": f["parameters"] })
            })
            .collect();
        body["tools"] = json!([{ "functionDeclarations": tools }]);
    }
    let mut config = serde_json::Map::new();
    let mut put = |k: &str, v: Option<Value>| {
        if let Some(v) = v {
            config.insert(k.into(), v);
        }
    };
    put("temperature", p.temperature.map(Value::from));
    put("topP", p.top_p.map(Value::from));
    put("maxOutputTokens", p.max_tokens.map(Value::from));
    let mut thinking = serde_json::Map::new();
    if model["thinking"] == true {
        thinking.insert("includeThoughts".into(), true.into());
    }
    // The only levels it knows. Another one may remain from a provider whose type was changed.
    if let Some(r) = p.reasoning.filter(|r| matches!(r, Reasoning::Low | Reasoning::Medium | Reasoning::High)) {
        thinking.insert("thinkingLevel".into(), json!(r).as_str().unwrap_or_default().to_uppercase().into());
    }
    put("thinkingConfig", (!thinking.is_empty()).then_some(Value::Object(thinking)));
    if !config.is_empty() {
        body["generationConfig"] = Value::Object(config);
    }
    body
}

#[derive(Default)]
pub(super) struct Stream {
    parts: Vec<Value>,
    usage: Usage,
    stop: Option<String>,
}

impl Stream {
    fn part(&mut self, p: &Value, deltas: &mut Vec<Delta>) {
        let signed = |p: &Value| p.get("thoughtSignature").is_some();
        let thought = p["thought"] == true;
        if let Some(t) = p["text"].as_str().filter(|t| !t.is_empty()) {
            deltas.push(if thought { Delta::Reasoning(t.into()) } else { Delta::Text(t.into()) });
        }
        // The summary of the thoughts is for the user: only a signature must go back.
        if thought && !signed(p) {
            return;
        }
        let plain = |p: &Value| p["text"].is_string() && !signed(p);
        match self.parts.last_mut() {
            // A part with a signature is never put together with another one.
            Some(last) if plain(last) && plain(p) => {
                last["text"] = (last["text"].as_str().unwrap_or_default().to_owned() + p["text"].as_str().unwrap_or_default()).into();
            }
            _ if plain(p) && p["text"] == "" => {}
            _ => self.parts.push(p.clone()),
        }
    }
}

impl Reader for Stream {
    fn line(&mut self, line: &str) -> Result<Vec<Event>> {
        let Some(v) = sse_data(line)? else { return Ok(vec![]) };
        if let Some(e) = stream_error(&v) {
            return Err(CoreError::Provider(e));
        }
        let stopped = |why: &str| Err(CoreError::Provider(format!("Google stopped this answer ({why}).")));
        if let Some(why) = v.pointer("/promptFeedback/blockReason").and_then(Value::as_str) {
            return stopped(why);
        }
        if let Some(u) = v.get("usageMetadata") {
            let n = |k: &str| u[k].as_u64();
            self.usage = Usage {
                prompt_tokens: n("promptTokenCount"),
                // Thoughts are counted apart.
                completion_tokens: match (n("candidatesTokenCount"), n("thoughtsTokenCount")) {
                    (None, None) => None,
                    (a, b) => Some(a.unwrap_or(0) + b.unwrap_or(0)),
                },
                cached_tokens: n("cachedContentTokenCount"),
                ..Default::default()
            };
        }
        let Some(c) = v.pointer("/candidates/0") else { return Ok(vec![]) };
        let mut deltas = Vec::new();
        for p in c.pointer("/content/parts").and_then(Value::as_array).into_iter().flatten() {
            self.part(p, &mut deltas);
        }
        match c["finishReason"].as_str() {
            None => {}
            Some("STOP") => self.stop = Some("stop".into()),
            Some("MAX_TOKENS") => self.stop = Some("length".into()),
            Some(why) => return stopped(why),
        }
        Ok(if deltas.is_empty() { vec![] } else { vec![Event::Deltas(deltas)] })
    }

    /// This stream has no end mark: it is whole once it gave its reason to stop.
    fn close(&mut self) -> Vec<Event> {
        let Some(reason) = self.stop.take() else { return vec![] };
        let parts = std::mem::take(&mut self.parts);
        let calls = parts
            .iter()
            .filter_map(|p| p.get("functionCall"))
            .map(|c| CallPart::whole(c["id"].as_str(), &c["name"], if c["args"].is_null() { &NO_ARGUMENTS } else { &c["args"] }))
            .collect();
        vec![Event::ToolCalls(calls), Event::ReasoningDetails(parts), Event::Done { reason: Some(reason), usage: Some(self.usage.clone()) }]
    }
}

/// Read as an empty object.
static NO_ARGUMENTS: Value = Value::String(String::new());

/// How long Google asks to wait: in the body, with no header ("34.07s").
pub(super) fn retry_delay(body: &Value) -> Option<std::time::Duration> {
    let details = body.pointer("/error/details").or_else(|| body.pointer("/0/error/details"))?.as_array()?;
    let delay = details.iter().find_map(|d| d.get("retryDelay")?.as_str())?;
    std::time::Duration::try_from_secs_f64(delay.strip_suffix('s')?.parse().ok()?).ok()
}

#[cfg(test)]
mod tests {
    use tokio_util::sync::CancellationToken;
    use wiremock::matchers::{header, method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;
    use crate::llm::chat::{chat_stream, ChatOutcome, Finish, ToolCall};
    use crate::llm::{self, http_client};
    use crate::model_params::{ModelParams, Reasoning};
    use crate::providers::ProviderKind;

    fn ep(server: &MockServer) -> Endpoint {
        Endpoint { kind: ProviderKind::Google, base_url: format!("{}/v1beta", server.uri()), api_key: Some("k1".into()) }
    }

    fn req(messages: Vec<ChatMessage>, params: ModelParams) -> ChatRequest {
        let tool = json!({"type": "function", "function": {"name": "a", "description": "d", "parameters": {"type": "object"}}});
        ChatRequest { model: "gemini-x".into(), messages, params, tools: vec![tool] }
    }

    /// Shapes of the documentation (2026-12-16): no real key was used.
    async fn run(chunks: &[Value], seen: &mut Vec<Delta>) -> Result<ChatOutcome> {
        let server = MockServer::start().await;
        let stream: String = chunks.iter().map(|e| format!("data: {e}\r\n\r\n")).collect();
        Mock::given(method("POST")).and(path("/v1beta/models/gemini-x:streamGenerateContent"))
            .and(query_param("alt", "sse")).and(header("x-goog-api-key", "k1"))
            .respond_with(ResponseTemplate::new(200).set_body_raw(stream, "text/event-stream"))
            .mount(&server).await;
        let req = req(vec![ChatMessage::User("hi".into())], ModelParams::default());
        chat_stream(&http_client(), &ep(&server), &req, &CancellationToken::new(), &mut |d| seen.push(d)).await
    }

    fn parts(p: Value) -> Value {
        json!({"candidates": [{"content": {"role": "model", "parts": p}}]})
    }

    #[tokio::test]
    async fn an_answer_is_read_and_kept_whole() {
        let mut seen = vec![];
        let out = run(&[
            parts(json!([{"text": "Hm", "thought": true}])),
            parts(json!([{"text": "I "}])),
            parts(json!([{"text": "read"}])),
            parts(json!([{"functionCall": {"id": "f1", "name": "a", "args": {"p": 1}}, "thoughtSignature": "SIG"}, {"functionCall": {"id": "f2", "name": "b"}}])),
            json!({"candidates": [{"content": {"parts": [{"text": "", "thoughtSignature": "END"}]}, "finishReason": "STOP"}],
                   "usageMetadata": {"promptTokenCount": 50, "cachedContentTokenCount": 30, "candidatesTokenCount": 7, "thoughtsTokenCount": 5}}),
        ], &mut seen).await.unwrap();
        assert_eq!(seen, [Delta::Reasoning("Hm".into()), Delta::Text("I ".into()), Delta::Text("read".into())]);
        assert_eq!(out.finish, Finish::Completed(Some("stop".into())));
        assert_eq!((out.usage.prompt_tokens, out.usage.cached_tokens, out.usage.completion_tokens), (Some(50), Some(30), Some(12)));
        let call = |id: &str, name: &str, arguments| ToolCall { id: Some(id.into()), name: name.into(), arguments };
        assert_eq!(out.tool_calls, [call("f1", "a", json!({"p": 1})), call("f2", "b", json!({}))]);
        assert_eq!(out.reasoning_details, [
            json!({"text": "I read"}),
            json!({"functionCall": {"id": "f1", "name": "a", "args": {"p": 1}}, "thoughtSignature": "SIG"}),
            json!({"functionCall": {"id": "f2", "name": "b"}}),
            json!({"text": "", "thoughtSignature": "END"}),
        ]);
    }

    #[tokio::test]
    async fn stops_and_errors() {
        let end = |r: &str| json!({"candidates": [{"finishReason": r}]});
        assert_eq!(run(&[end("MAX_TOKENS")], &mut vec![]).await.unwrap().finish, Finish::Completed(Some("length".into())));
        for (chunk, said) in [
            (end("SAFETY"), "(SAFETY)"),
            (json!({"promptFeedback": {"blockReason": "PROHIBITED_CONTENT"}}), "(PROHIBITED_CONTENT)"),
            (json!({"error": {"code": 503, "message": "Overloaded"}}), "Overloaded"),
            (parts(json!([{"text": "half"}])), "without an end mark"),
        ] {
            let e = run(&[chunk], &mut vec![]).await.unwrap_err().to_string();
            assert!(e.contains(said), "{e}");
        }
    }

    #[test]
    fn the_history_and_the_settings() {
        let kept = vec![json!({"functionCall": {"name": "a", "args": {}}, "thoughtSignature": "S"}), json!({"functionCall": {"name": "b", "args": {}}})];
        let call = |id: &str, name: &str| ToolCall { id: Some(id.into()), name: name.into(), arguments: json!({"x": 1}) };
        let answer = |content: &str, calls, items| ChatMessage::Assistant { content: content.into(), tool_calls: calls, reasoning: None, reasoning_details: items };
        let result = |id: &str, name: &str| ChatMessage::Tool { id: Some(id.into()), name: name.into(), content: "r".into(), images: vec![] };
        let messages = vec![
            ChatMessage::System("sys".into()),
            ChatMessage::User("q".into()),
            answer("", vec![call("k1", "a"), call("k2", "b")], kept.clone()),
            result("k1", "a"),
            result("k2", "b"),
            answer("text", vec![call("c", "a")], vec![]),
            result("c", "a"),
            ChatMessage::User("also".into()),
            // Whose answer failed: never two turns of the user in a row.
            ChatMessage::User("more".into()),
        ];
        let params = ModelParams { reasoning: Some(Reasoning::High), max_tokens: Some(9), ..Default::default() };
        let b = body(&req(messages, params), &json!({"thinking": true}));
        let back = |name: &str| json!({"functionResponse": {"name": name, "response": {"output": "r"}}});
        assert_eq!(b["contents"], json!([
            {"role": "user", "parts": [{"text": "q"}]},
            {"role": "model", "parts": kept},
            {"role": "user", "parts": [back("a"), back("b")]},
            {"role": "model", "parts": [{"text": "text"}, {"functionCall": {"id": "c", "name": "a", "args": {"x": 1}}}]},
            // A message of the user after results: in the same turn, after them.
            {"role": "user", "parts": [{"functionResponse": {"id": "c", "name": "a", "response": {"output": "r"}}}, {"text": "also"}, {"text": "more"}]},
        ]));
        assert_eq!(b["systemInstruction"], json!({"parts": [{"text": "sys"}]}));
        assert_eq!(b["tools"], json!([{"functionDeclarations": [{"name": "a", "description": "d", "parametersJsonSchema": {"type": "object"}}]}]));
        assert_eq!(b["generationConfig"], json!({"maxOutputTokens": 9, "thinkingConfig": {"includeThoughts": true, "thinkingLevel": "HIGH"}}));
        for unknown in [Reasoning::None, Reasoning::Xhigh, Reasoning::Max] {
            let params = ModelParams { reasoning: Some(unknown), ..Default::default() };
            let b = body(&ChatRequest { model: "gemini-x".into(), messages: vec![], params, tools: vec![] }, &Value::Null);
            assert_eq!(b.get("generationConfig"), None);
        }
        assert!(body(&req(vec![], ModelParams::default()), &Value::Null).get("generationConfig").is_none());
    }

    #[tokio::test]
    async fn models_are_listed() {
        let server = MockServer::start().await;
        let model = |id: &str, method: &str| json!({"name": format!("models/{id}"), "displayName": "D", "inputTokenLimit": 1048576, "supportedGenerationMethods": [method]});
        Mock::given(path("/v1beta/models")).and(header("x-goog-api-key", "k1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"models": [
                model("gemini-x", "generateContent"), model("gemini-x-image", "generateContent"), model("gemma-x", "generateContent"), model("embed", "embedContent")
            ]})))
            .mount(&server).await;
        let models = llm::list_models(&http_client(), &ep(&server)).await.unwrap();
        let seen: Vec<_> = models.iter().map(|m| (m.id.as_str(), m.kind, m.supports_tools)).collect();
        assert_eq!(seen, [
            ("gemini-x", ModelKind::Chat, Some(true)),
            ("gemini-x-image", ModelKind::Other, None),
            ("gemma-x", ModelKind::Chat, None),
            ("embed", ModelKind::Embedding, None),
        ]);
        assert_eq!(models[0].context_length, Some(1048576));
    }
}
