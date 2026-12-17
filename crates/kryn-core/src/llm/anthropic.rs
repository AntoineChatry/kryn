//! Messages API of Anthropic (`{base}/v1/messages`), without an SDK: there is none for Rust.
//!
//! Its rules: the system prompt is apart, all the results of an answer are in one user
//! message, and the thinking blocks, signed, must come back unchanged with the rest of
//! their answer.

use serde::Deserialize;
use serde_json::{json, Map, Value};

use super::chat::{merge_system, parse_arguments, same_calls, sse_data, stream_error, CallPart, ChatMessage, ChatRequest, Delta, Event, Reader, Usage};
use super::http::get_json;
use super::{Endpoint, ModelInfo, ModelKind};
use crate::error::{CoreError, Result};
use crate::model_params::Reasoning;

pub(super) const VERSION: &str = "2026-10-21";
/// Lets Kryn choose what happens to thinking blocks that no longer match what precedes them.
pub(super) const BETA: &str = "thinking-binding-controls-2026-08-01";
/// Required by the API. The size its documentation advises for a stream.
const MAX_TOKENS: u64 = 64_000;

fn url(ep: &Endpoint, path: &str) -> String {
    format!("{}/v1/{path}", ep.base_url.strip_suffix("/v1").unwrap_or(&ep.base_url))
}

pub(super) fn chat_url(ep: &Endpoint) -> String {
    url(ep, "messages")
}

pub(super) fn model_url(ep: &Endpoint, model: &str) -> String {
    url(ep, &format!("models/{model}"))
}

#[derive(Deserialize)]
struct Models {
    data: Vec<Model>,
}

#[derive(Deserialize)]
struct Model {
    id: String,
    display_name: Option<String>,
    max_input_tokens: Option<u64>,
    #[serde(default)]
    capabilities: Value,
}

pub async fn list_models(client: &reqwest::Client, ep: &Endpoint) -> Result<Vec<ModelInfo>> {
    let m: Models = get_json(client, &url(ep, "models?limit=1000"), ep).await?;
    Ok(m.data
        .into_iter()
        .map(|m| ModelInfo {
            display_name: m.display_name,
            context_length: m.max_input_tokens,
            // Not in the list: its documentation gives tools to all its models.
            supports_tools: Some(true),
            supports_vision: m.capabilities.pointer("/image_input/supported").and_then(Value::as_bool),
            ..ModelInfo::named(m.id, ModelKind::Chat)
        })
        .collect())
}

/// Ids of other servers may hold characters that this API refuses.
fn id(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect()
}

fn messages(list: &[ChatMessage]) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    let mut after_result = false;
    for m in list {
        let is_result = matches!(m, ChatMessage::Tool { .. });
        match m {
            ChatMessage::System(_) => {}
            ChatMessage::User(c) => {
                // Images first, as Anthropic advises.
                let images = c.images.iter().map(|i| {
                    json!({ "type": "image", "source": { "type": "base64", "media_type": i.mime, "data": i.base64() } })
                });
                let text = (!c.text.is_empty()).then(|| json!({ "type": "text", "text": c.text }));
                match out.last_mut().and_then(|m| m["content"].as_array_mut()) {
                    // A message written while tools ran: after their results, in the same turn.
                    Some(results) if after_result => results.extend(images.chain(text)),
                    _ if c.images.is_empty() => out.push(json!({ "role": "user", "content": c.text })),
                    _ => out.push(json!({ "role": "user", "content": images.chain(text).collect::<Vec<_>>() })),
                }
            }
            ChatMessage::Assistant { content, tool_calls, reasoning_details, .. } => {
                let names = reasoning_details.iter().filter(|b| b["type"] == "tool_use").map(|b| &b["name"]);
                let blocks = if !reasoning_details.is_empty() && same_calls(names, tool_calls) {
                    reasoning_details.clone()
                } else {
                    let text = (!content.trim().is_empty()).then(|| json!({ "type": "text", "text": content }));
                    let calls = tool_calls.iter().map(|c| {
                        json!({ "type": "tool_use", "id": id(c.id.as_deref().unwrap_or_default()), "name": c.name, "input": c.object() })
                    });
                    text.into_iter().chain(calls).collect()
                };
                if !blocks.is_empty() {
                    out.push(json!({ "role": "assistant", "content": blocks }));
                }
            }
            ChatMessage::Tool { id: call, content, images, .. } => {
                let content = if images.is_empty() {
                    json!(content)
                } else {
                    let images = images.iter().map(|i| {
                        json!({ "type": "image", "source": { "type": "base64", "media_type": i.mime, "data": i.base64() } })
                    });
                    std::iter::once(json!({ "type": "text", "text": content })).chain(images).collect()
                };
                let result = json!({ "type": "tool_result", "tool_use_id": id(call.as_deref().unwrap_or_default()), "content": content });
                match out.last_mut().and_then(|m| m["content"].as_array_mut()) {
                    Some(results) if after_result => results.push(result),
                    _ => out.push(json!({ "role": "user", "content": [result] })),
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
    let limit = model["max_tokens"].as_u64().filter(|n| *n > 0).unwrap_or(MAX_TOKENS);
    let mut body = json!({
        "model": req.model,
        "max_tokens": p.max_tokens.unwrap_or(MAX_TOKENS.min(limit)),
        "messages": messages(&req.messages),
        "stream": true,
        // Caches the conversation up to its last message, for 5 minutes.
        "cache_control": { "type": "ephemeral" },
    });
    if let Some(s) = merge_system(&req.messages) {
        body["system"] = s.into();
    }
    if !req.tools.is_empty() {
        body["tools"] = req
            .tools
            .iter()
            .map(|t| {
                let f = &t["function"];
                json!({ "name": f["name"], "description": f["description"], "input_schema": f["parameters"],
                        "eager_input_streaming": true })
            })
            .collect();
    }
    // Models before 4.6 only think with a budget: they are used without thinking.
    let adaptive = model.pointer("/capabilities/thinking/types/adaptive/supported").and_then(Value::as_bool).unwrap_or(true);
    match p.reasoning {
        Some(Reasoning::None) => body["thinking"] = json!({ "type": "disabled" }),
        _ if adaptive => {
            // The system prompt or the tools may change during a session: the thinking of
            // before is then left out, instead of an error.
            body["thinking"] = json!({ "type": "adaptive", "display": "summarized",
                                       "block_binding": { "prefix_mismatch_behavior": "drop_block" } });
        }
        _ => {}
    }
    // Older models have no level (Haiku 4.5) and refuse the field.
    let levels = model.pointer("/capabilities/effort/supported").and_then(Value::as_bool).unwrap_or(true);
    if let Some(r) = p.reasoning.filter(|r| levels && *r != Reasoning::None) {
        body["output_config"] = json!({ "effort": r });
    }
    body
}

#[derive(Default)]
pub(super) struct Stream {
    /// Blocks of the answer, with the JSON of the arguments of a call received so far.
    blocks: Vec<(Value, String)>,
    usage: Map<String, Value>,
    stop: Option<String>,
}

fn append(block: &mut Value, key: &str, more: &Value) {
    let text = block[key].as_str().unwrap_or_default().to_owned() + more.as_str().unwrap_or_default();
    block[key] = text.into();
}

impl Stream {
    fn read_usage(&mut self, u: &Value) {
        for (k, v) in u.as_object().into_iter().flatten().filter(|(_, v)| !v.is_null()) {
            self.usage.insert(k.clone(), v.clone());
        }
    }

    fn end(&mut self) -> Vec<Event> {
        let cut = self.stop.as_deref() == Some("length");
        let last = self.blocks.len().saturating_sub(1);
        let (mut items, mut calls) = (Vec::new(), Vec::new());
        for (i, (mut b, json)) in std::mem::take(&mut self.blocks).into_iter().enumerate() {
            match b["type"].as_str() {
                Some("text") if b["text"].as_str().is_none_or(|t| t.trim().is_empty()) => continue,
                // Cut before its signature: the server would refuse it.
                Some("thinking") if b["signature"].as_str().is_none_or(str::is_empty) => continue,
                Some("tool_use") => {
                    let args = match json.is_empty() {
                        true if cut && i == last => Value::String("(cut)".into()),
                        true => b["input"].clone(),
                        false => parse_arguments(&json),
                    };
                    calls.push(CallPart::whole(b["id"].as_str(), &b["name"], &args));
                    b["input"] = if args.is_object() { args } else { json!({}) };
                }
                _ => {}
            }
            items.push(b);
        }
        // Cut while it was thinking again: an answer cannot end with a thinking block.
        while items.last().is_some_and(|b| matches!(b["type"].as_str(), Some("thinking" | "redacted_thinking"))) {
            items.pop();
        }
        let n = |k: &str| self.usage.get(k).and_then(Value::as_u64);
        let (read, write) = (n("cache_read_input_tokens"), n("cache_creation_input_tokens"));
        let usage = Usage {
            // Only what is neither read from the cache nor written to it.
            prompt_tokens: n("input_tokens").map(|i| i + read.unwrap_or(0) + write.unwrap_or(0)),
            completion_tokens: n("output_tokens"),
            cached_tokens: read,
            cache_write_tokens: write,
            ..Default::default()
        };
        vec![Event::ToolCalls(calls), Event::ReasoningDetails(items), Event::Done { reason: self.stop.take(), usage: Some(usage) }]
    }
}

impl Reader for Stream {
    fn line(&mut self, line: &str) -> Result<Vec<Event>> {
        let Some(v) = sse_data(line)? else { return Ok(vec![]) };
        if let Some(e) = stream_error(&v) {
            return Err(CoreError::Provider(e));
        }
        let delta = |d: Delta| Ok(vec![Event::Deltas(vec![d])]);
        match v["type"].as_str().unwrap_or_default() {
            "message_start" => self.read_usage(&v["message"]["usage"]),
            "content_block_start" => {
                let b = v["content_block"].clone();
                let kind = b["type"].clone();
                let again = self.blocks.iter().any(|(b, _)| b["type"] == kind);
                let first = |k: &str| format!("{}{}", if again { "\n\n" } else { "" }, b[k].as_str().unwrap_or_default());
                let (thinking, text) = (first("thinking"), first("text"));
                self.blocks.push((b, String::new()));
                match kind.as_str() {
                    Some("thinking") if !thinking.is_empty() => return delta(Delta::Reasoning(thinking)),
                    Some("text") if !text.is_empty() => return delta(Delta::Text(text)),
                    _ => {}
                }
            }
            "content_block_delta" => {
                let Some((block, json)) = self.blocks.last_mut() else { return Ok(vec![]) };
                let d = &v["delta"];
                let text = |k: &str| d[k].as_str().filter(|s| !s.is_empty()).map(str::to_owned);
                match d["type"].as_str().unwrap_or_default() {
                    "text_delta" => {
                        append(block, "text", &d["text"]);
                        return text("text").map_or(Ok(vec![]), |t| delta(Delta::Text(t)));
                    }
                    "thinking_delta" => {
                        append(block, "thinking", &d["thinking"]);
                        return text("thinking").map_or(Ok(vec![]), |t| delta(Delta::Reasoning(t)));
                    }
                    "signature_delta" => append(block, "signature", &d["signature"]),
                    "input_json_delta" => json.push_str(d["partial_json"].as_str().unwrap_or_default()),
                    _ => {}
                }
            }
            "message_delta" => {
                self.read_usage(&v["usage"]);
                match v["delta"]["stop_reason"].as_str() {
                    Some("refusal") => {
                        let why = &v["delta"]["stop_details"];
                        let why = why["explanation"].as_str().or(why["category"].as_str()).unwrap_or("no details");
                        return Err(CoreError::Provider(format!(
                            "The safety filters of Anthropic stopped this answer ({why}). Reword the request or choose another model."
                        )));
                    }
                    Some("max_tokens" | "model_context_window_exceeded") => self.stop = Some("length".into()),
                    Some(r) => self.stop = Some(r.into()),
                    None => {}
                }
            }
            "message_stop" => return Ok(self.end()),
            _ => {}
        }
        Ok(vec![])
    }
}

#[cfg(test)]
mod tests {
    use tokio_util::sync::CancellationToken;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;
    use crate::llm::chat::{chat_stream, ChatOutcome, Finish, ToolCall};
    use crate::llm::{self, http_client};
    use crate::model_params::ModelParams;
    use crate::providers::ProviderKind;

    fn ep(server: &MockServer) -> Endpoint {
        Endpoint { kind: ProviderKind::Anthropic, base_url: server.uri(), api_key: Some("k1".into()) }
    }

    fn req(messages: Vec<ChatMessage>) -> ChatRequest {
        let tool = json!({"type": "function", "function": {"name": "read_file", "description": "Reads", "parameters": {"type": "object"}}});
        ChatRequest { model: "claude-x".into(), messages, params: ModelParams::default(), tools: vec![tool] }
    }

    /// Shapes of the documentation (2026-12-16): no real key was used.
    fn sse(events: &[Value]) -> String {
        events.iter().map(|e| format!("event: {}\ndata: {e}\n\n", e["type"].as_str().unwrap())).collect()
    }

    fn start(index: u64, block: Value) -> Value {
        json!({"type": "content_block_start", "index": index, "content_block": block})
    }

    fn delta(index: u64, d: Value) -> Value {
        json!({"type": "content_block_delta", "index": index, "delta": d})
    }

    async fn run(stream: String, seen: &mut Vec<Delta>) -> Result<ChatOutcome> {
        let server = MockServer::start().await;
        Mock::given(method("POST")).and(path("/v1/messages"))
            .and(header("x-api-key", "k1")).and(header("anthropic-version", VERSION)).and(header("anthropic-beta", BETA))
            .respond_with(ResponseTemplate::new(200).set_body_raw(stream, "text/event-stream"))
            .mount(&server).await;
        let req = req(vec![ChatMessage::User("hi".into())]);
        chat_stream(&http_client(), &ep(&server), &req, &CancellationToken::new(), &mut |d| seen.push(d)).await
    }

    #[tokio::test]
    async fn an_answer_is_read_and_kept_whole() {
        let mut seen = vec![];
        let out = run(sse(&[
            json!({"type": "message_start", "message": {"usage": {"input_tokens": 10, "cache_read_input_tokens": 100, "cache_creation_input_tokens": 5, "output_tokens": 1}}}),
            start(0, json!({"type": "thinking", "thinking": "", "signature": ""})),
            json!({"type": "ping"}),
            delta(0, json!({"type": "thinking_delta", "thinking": "Let me"})),
            delta(0, json!({"type": "thinking_delta", "thinking": " see"})),
            delta(0, json!({"type": "signature_delta", "signature": "SIG"})),
            json!({"type": "content_block_stop", "index": 0}),
            start(1, json!({"type": "text", "text": ""})),
            delta(1, json!({"type": "text_delta", "text": "I read"})),
            start(2, json!({"type": "tool_use", "id": "toolu_1", "name": "read_file", "input": {}})),
            delta(2, json!({"type": "input_json_delta", "partial_json": "{\"path\": "})),
            delta(2, json!({"type": "input_json_delta", "partial_json": "\"a.txt\"}"})),
            start(3, json!({"type": "tool_use", "id": "toolu_2", "name": "list_dir", "input": {}})),
            json!({"type": "message_delta", "delta": {"stop_reason": "tool_use"}, "usage": {"output_tokens": 42}}),
            json!({"type": "message_stop"}),
        ]), &mut seen).await.unwrap();
        let expected = [Delta::Reasoning("Let me".into()), Delta::Reasoning(" see".into()), Delta::Text("I read".into())];
        assert_eq!(seen, expected);
        assert_eq!(out.finish, Finish::Completed(Some("tool_use".into())));
        let u = &out.usage;
        assert_eq!((u.prompt_tokens, u.cached_tokens, u.cache_write_tokens, u.completion_tokens), (Some(115), Some(100), Some(5), Some(42)));
        let call = |id: &str, name: &str, arguments| ToolCall { id: Some(id.into()), name: name.into(), arguments };
        assert_eq!(out.tool_calls, [call("toolu_1", "read_file", json!({"path": "a.txt"})), call("toolu_2", "list_dir", json!({}))]);
        assert_eq!(out.reasoning_details, [
            json!({"type": "thinking", "thinking": "Let me see", "signature": "SIG"}),
            json!({"type": "text", "text": "I read"}),
            json!({"type": "tool_use", "id": "toolu_1", "name": "read_file", "input": {"path": "a.txt"}}),
            json!({"type": "tool_use", "id": "toolu_2", "name": "list_dir", "input": {}}),
        ]);
    }

    #[tokio::test]
    async fn a_cut_or_refused_answer_runs_nothing() {
        let stop = |reason: &str| json!({"type": "message_delta", "delta": {"stop_reason": reason, "stop_details": {"category": "cyber"}}, "usage": {}});
        let end = json!({"type": "message_stop"});
        // Cut before the arguments: an empty object would be a valid call.
        let out = run(sse(&[
            start(0, json!({"type": "thinking", "thinking": "x", "signature": ""})),
            start(1, json!({"type": "tool_use", "id": "t", "name": "n", "input": {}})),
            stop("max_tokens"), end.clone(),
        ]), &mut vec![]).await.unwrap();
        assert_eq!(out.finish, Finish::Completed(Some("length".into())));
        assert!(!out.tool_calls[0].arguments.is_object());
        assert_eq!(out.reasoning_details, [json!({"type": "tool_use", "id": "t", "name": "n", "input": {}})]);

        // Cut while thinking again, after the signature.
        let said = json!({"type": "text", "text": "a"});
        let thought = json!({"type": "thinking", "thinking": "x", "signature": "S"});
        let out = run(sse(&[start(0, said.clone()), start(1, thought), stop("max_tokens"), end.clone()]), &mut vec![]).await.unwrap();
        assert_eq!(out.reasoning_details, [said]);

        let e = run(sse(&[stop("refusal"), end]), &mut vec![]).await.unwrap_err().to_string();
        assert!(e.contains("stopped this answer (cyber)"), "{e}");
        let e = run(sse(&[json!({"type": "error", "error": {"type": "overloaded_error", "message": "Overloaded"}})]), &mut vec![]).await;
        assert_eq!(e.unwrap_err().to_string(), "Overloaded");
        assert!(run(sse(&[start(0, json!({"type": "text", "text": ""}))]), &mut vec![]).await.unwrap_err().to_string().contains("without an end mark"));
    }

    #[test]
    fn the_history_follows_the_rules_of_the_api() {
        let kept = vec![
            json!({"type": "thinking", "thinking": "t", "signature": "S"}),
            json!({"type": "tool_use", "id": "toolu_1", "name": "read_file", "input": {}}),
        ];
        let call = |id: &str, name: &str| ToolCall { id: Some(id.into()), name: name.into(), arguments: json!("{oops") };
        let answer = |content: &str, calls: Vec<ToolCall>, items: Vec<Value>| ChatMessage::Assistant {
            content: content.into(), tool_calls: calls, reasoning: None, reasoning_details: items,
        };
        let result = |id: &str| ChatMessage::Tool { id: Some(id.into()), name: "n".into(), content: "r".into(), images: vec![] };
        let b = body(&req(vec![
            ChatMessage::System("sys".into()),
            ChatMessage::User("q".into()),
            answer("", vec![call("toolu_1", "read_file")], kept.clone()),
            result("toolu_1"),
            // Of another server: rebuilt, with an id that is accepted.
            answer("text", vec![call("a:1", "x"), call("a:2", "y")], vec![]),
            result("a:1"),
            result("a:2"),
            ChatMessage::User("again".into()),
        ]), &Value::Null);
        assert_eq!(b["system"], "sys");
        assert_eq!(b["tools"][0], json!({"name": "read_file", "description": "Reads", "input_schema": {"type": "object"}, "eager_input_streaming": true}));
        let res = |id: &str| json!({"type": "tool_result", "tool_use_id": id, "content": "r"});
        assert_eq!(b["messages"], json!([
            {"role": "user", "content": "q"},
            {"role": "assistant", "content": kept},
            {"role": "user", "content": [res("toolu_1")]},
            {"role": "assistant", "content": [
                {"type": "text", "text": "text"},
                {"type": "tool_use", "id": "a_1", "name": "x", "input": {}},
                {"type": "tool_use", "id": "a_2", "name": "y", "input": {}}
            ]},
            // A message of the user after results: in the same turn, after them.
            {"role": "user", "content": [res("a_1"), res("a_2"), {"type": "text", "text": "again"}]},
        ]));
    }

    #[test]
    fn the_settings_depend_on_the_model() {
        let with = |params: ModelParams, model: Value| body(&ChatRequest { params, ..req(vec![]) }, &model);
        let b = with(ModelParams::default(), Value::Null);
        assert_eq!((&b["max_tokens"], &b["thinking"]["type"], b.get("output_config")), (&json!(64000), &json!("adaptive"), None));
        let old = json!({"max_tokens": 32000, "capabilities": {"thinking": {"types": {"adaptive": {"supported": false}}}}});
        let b = with(ModelParams::default(), old);
        assert_eq!((&b["max_tokens"], b.get("thinking")), (&json!(32000), None));
        let b = with(ModelParams { reasoning: Some(Reasoning::Xhigh), max_tokens: Some(9), ..Default::default() }, Value::Null);
        assert_eq!((&b["max_tokens"], &b["output_config"]["effort"]), (&json!(9), &json!("xhigh")));
        let no_level = json!({"capabilities": {"effort": {"supported": false}}});
        assert_eq!(with(ModelParams { reasoning: Some(Reasoning::High), ..Default::default() }, no_level).get("output_config"), None);
        let b = with(ModelParams { reasoning: Some(Reasoning::None), ..Default::default() }, Value::Null);
        assert_eq!((&b["thinking"], b.get("output_config")), (&json!({"type": "disabled"}), None));
    }

    #[tokio::test]
    async fn models_and_key() {
        let server = MockServer::start().await;
        Mock::given(path("/v1/models")).and(header("x-api-key", "k1")).and(header("anthropic-version", VERSION))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": [{"id": "claude-x", "type": "model", "display_name": "Claude X",
                "max_input_tokens": 1000000, "max_tokens": 128000, "capabilities": {"image_input": {"supported": true}}}], "has_more": false})))
            .mount(&server).await;
        // With or without `/v1` in the address.
        for base_url in [server.uri(), format!("{}/v1", server.uri())] {
            let ep = Endpoint { base_url, ..ep(&server) };
            let m = llm::list_models(&http_client(), &ep).await.unwrap().remove(0);
            assert_eq!((m.id.as_str(), m.display_name.as_deref(), m.context_length), ("claude-x", Some("Claude X"), Some(1000000)));
            assert_eq!((m.kind, m.supports_tools, m.supports_vision), (ModelKind::Chat, Some(true), Some(true)));
            assert!(llm::health(&http_client(), &ep).await.ok);
        }
    }

    /// The library removes `Authorization` from a redirection to another server, not this key.
    #[tokio::test]
    async fn the_key_does_not_follow_a_redirection() {
        let (one, other) = (MockServer::start().await, MockServer::start().await);
        Mock::given(path("/v1/models"))
            .respond_with(ResponseTemplate::new(307).insert_header("Location", format!("{}/v1/models", other.uri())))
            .mount(&one).await;
        assert!(!llm::health(&http_client(), &ep(&one)).await.ok);
        assert!(other.received_requests().await.unwrap().is_empty());
    }
}
