//! Responses API of OpenAI (`{base}/responses`). Its recent models refuse tools in the older
//! API (`/chat/completions`), which the OpenAI-compatible servers use.
//!
//! OpenAI is asked not to keep the conversation (`store: false`): every item of an answer, reasoning included
//! (encrypted), goes back unchanged with the next request.

use serde::Deserialize;
use serde_json::{json, Value};

use super::chat::{merge_system, parse_arguments, same_calls, sse_data, CallPart, ChatMessage, ChatRequest, Delta, Event, Reader, Usage};
use super::http::get_json;
use super::{Endpoint, ModelInfo, ModelKind};
use crate::error::{CoreError, Result};

pub(super) fn chat_url(ep: &Endpoint) -> String {
    format!("{}/responses", ep.base_url)
}

#[derive(Deserialize)]
struct Models {
    data: Vec<Model>,
}

#[derive(Deserialize)]
struct Model {
    id: String,
}

/// The server only gives names: the families of its documentation tell the rest.
fn kind(id: &str) -> ModelKind {
    let has = |words: &[&str]| words.iter().any(|w| id.contains(w));
    let text = ["gpt-", "chatgpt-", "codex-"].iter().any(|p| id.starts_with(p))
        || id.strip_prefix('o').is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()));
    match () {
        _ if has(&["embedding"]) => ModelKind::Embedding,
        _ if has(&["image", "audio", "realtime", "transcribe", "tts", "whisper", "dall-e", "sora", "moderation", "instruct"]) => ModelKind::Other,
        _ if text => ModelKind::Chat,
        _ => ModelKind::Unknown,
    }
}

pub(super) fn tools(id: &str) -> Option<bool> {
    (kind(id) == ModelKind::Chat).then_some(true)
}

pub async fn list_models(client: &reqwest::Client, ep: &Endpoint) -> Result<Vec<ModelInfo>> {
    let mut m: Models = get_json(client, &format!("{}/models", ep.base_url), ep).await?;
    m.data.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(m.data
        .into_iter()
        .map(|m| ModelInfo { supports_tools: tools(&m.id), ..ModelInfo::named(m.id.clone(), kind(&m.id)) })
        .collect())
}

fn input(list: &[ChatMessage]) -> Vec<Value> {
    let mut out = Vec::new();
    for m in list {
        match m {
            ChatMessage::System(_) => {}
            ChatMessage::User(c) if c.images.is_empty() => out.push(json!({ "role": "user", "content": c.text })),
            ChatMessage::User(c) => {
                let images = c.images.iter().map(|i| json!({ "type": "input_image", "image_url": i.data_url() }));
                let text = (!c.text.is_empty()).then(|| json!({ "type": "input_text", "text": c.text }));
                out.push(json!({ "role": "user", "content": images.chain(text).collect::<Vec<_>>() }));
            }
            ChatMessage::Assistant { content, tool_calls, reasoning_details, .. } => {
                let names = reasoning_details.iter().filter(|i| i["type"] == "function_call").map(|i| &i["name"]);
                if !reasoning_details.is_empty() && same_calls(names, tool_calls) {
                    out.extend(reasoning_details.iter().cloned());
                    continue;
                }
                if !content.trim().is_empty() {
                    out.push(json!({ "role": "assistant", "content": content }));
                }
                out.extend(tool_calls.iter().map(|c| {
                    json!({ "type": "function_call", "call_id": c.id, "name": c.name, "arguments": c.object().to_string() })
                }));
            }
            ChatMessage::Tool { id, content, images, .. } if images.is_empty() => {
                out.push(json!({ "type": "function_call_output", "call_id": id, "output": content }));
            }
            ChatMessage::Tool { id, content, images, .. } => {
                let text = json!({ "type": "input_text", "text": content });
                let images = images.iter().map(|i| json!({ "type": "input_image", "image_url": i.data_url() }));
                let output: Vec<Value> = std::iter::once(text).chain(images).collect();
                out.push(json!({ "type": "function_call_output", "call_id": id, "output": output }));
            }
        }
    }
    out
}

pub(super) fn body(req: &ChatRequest) -> Value {
    let p = &req.params;
    let mut body = json!({ "model": req.model, "input": input(&req.messages), "stream": true, "store": false });
    let mut put = |k: &str, v: Option<Value>| {
        if let Some(v) = v {
            body[k] = v;
        }
    };
    put("instructions", merge_system(&req.messages).map(Value::from));
    put("temperature", p.temperature.map(Value::from));
    put("top_p", p.top_p.map(Value::from));
    put("max_output_tokens", p.max_tokens.map(Value::from));
    // No summary of the reasoning asked: OpenAI may refuse it to an account whose
    // organization is not verified.
    put("reasoning", p.reasoning.map(|r| json!({ "effort": r })));
    if !req.tools.is_empty() {
        // Not strict, otherwise the schemas of the tools would be changed.
        let tools = req.tools.iter().map(|t| {
            let f = &t["function"];
            json!({ "type": "function", "name": f["name"], "description": f["description"], "parameters": f["parameters"], "strict": false })
        });
        body["tools"] = tools.collect();
    }
    body
}

#[derive(Default)]
pub(super) struct Stream {
    items: Vec<Value>,
    has_text: bool,
    has_reasoning: bool,
}

impl Stream {
    fn end(&mut self, response: &Value, reason: Option<&str>) -> Vec<Event> {
        let mut calls = Vec::new();
        for i in self.items.iter_mut().filter(|i| i["type"] == "function_call") {
            let raw = i["arguments"].as_str().unwrap_or_default();
            let args = match raw.trim().is_empty() {
                true if reason.is_some() => Value::String("(cut)".into()),
                _ => parse_arguments(raw),
            };
            calls.push(CallPart::whole(i["call_id"].as_str(), &i["name"], &args));
            if !args.is_object() {
                i["arguments"] = "{}".into();
            }
        }
        // Cut while it was thinking again: a reasoning goes with what follows it.
        while self.items.last().is_some_and(|i| i["type"] == "reasoning") {
            self.items.pop();
        }
        let reason = reason.unwrap_or(if calls.is_empty() { "stop" } else { "tool_calls" });
        let u = &response["usage"];
        let usage = Usage {
            prompt_tokens: u["input_tokens"].as_u64(),
            completion_tokens: u["output_tokens"].as_u64(),
            cached_tokens: u.pointer("/input_tokens_details/cached_tokens").and_then(Value::as_u64),
            cache_write_tokens: u.pointer("/input_tokens_details/cache_write_tokens").and_then(Value::as_u64),
            ..Default::default()
        };
        vec![
            Event::ToolCalls(calls),
            Event::ReasoningDetails(std::mem::take(&mut self.items)),
            Event::Done { reason: Some(reason.into()), usage: Some(usage) },
        ]
    }
}

impl Reader for Stream {
    fn line(&mut self, line: &str) -> Result<Vec<Event>> {
        let Some(v) = sse_data(line)? else { return Ok(vec![]) };
        let failed = |e: &Value| Err(crate::chatgpt::refusal(e).unwrap_or_else(|| CoreError::Provider(e["message"].as_str().map_or_else(|| e.to_string(), str::to_owned))));
        let mut deltas = Vec::new();
        match v["type"].as_str().unwrap_or_default() {
            // A refusal is an answer of the model, in its own words.
            "response.output_text.delta" | "response.refusal.delta" => {
                self.has_text = true;
                deltas.push(Delta::Text(v["delta"].as_str().unwrap_or_default().into()));
            }
            "response.reasoning_summary_text.delta" => {
                self.has_reasoning = true;
                deltas.push(Delta::Reasoning(v["delta"].as_str().unwrap_or_default().into()));
            }
            "response.reasoning_summary_part.added" if self.has_reasoning => deltas.push(Delta::Reasoning("\n\n".into())),
            "response.output_item.added" if self.has_text && v["item"]["type"] == "message" => deltas.push(Delta::Text("\n\n".into())),
            "response.output_item.done" => self.items.push(v["item"].clone()),
            "response.completed" => return Ok(self.end(&v["response"], None)),
            "response.incomplete" => {
                let reason = v.pointer("/response/incomplete_details/reason").and_then(Value::as_str).unwrap_or("incomplete");
                if reason == "content_filter" {
                    return Err(CoreError::Provider("The content filter of OpenAI stopped this answer.".into()));
                }
                return Ok(self.end(&v["response"], Some(if reason == "max_output_tokens" { "length" } else { reason })));
            }
            "response.failed" => return failed(&v["response"]["error"]),
            "error" => return failed(if v["error"].is_object() { &v["error"] } else { &v }),
            _ => {}
        }
        Ok(if deltas.is_empty() { vec![] } else { vec![Event::Deltas(deltas)] })
    }
}

#[cfg(test)]
mod tests {
    use tokio_util::sync::CancellationToken;
    use wiremock::matchers::{body_partial_json, header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;
    use crate::llm::chat::{chat_stream, ChatOutcome, Finish, ToolCall};
    use crate::llm::{self, http_client};
    use crate::model_params::{ModelParams, Reasoning};
    use crate::providers::ProviderKind;

    fn ep(server: &MockServer) -> Endpoint {
        Endpoint { kind: ProviderKind::Responses, base_url: format!("{}/v1", server.uri()), api_key: Some("k1".into()) }
    }

    /// Shapes of the documentation and of the official SDK (2026-12-16): no real key was used.
    async fn run(events: &[Value], seen: &mut Vec<Delta>) -> Result<ChatOutcome> {
        let server = MockServer::start().await;
        let stream: String = events.iter().map(|e| format!("event: {}\ndata: {e}\n\n", e["type"].as_str().unwrap())).collect();
        Mock::given(method("POST")).and(path("/v1/responses")).and(header("authorization", "Bearer k1"))
            .and(body_partial_json(json!({"model": "gpt-x", "stream": true, "store": false})))
            .respond_with(ResponseTemplate::new(200).set_body_raw(stream, "text/event-stream"))
            .mount(&server).await;
        let req = ChatRequest { model: "gpt-x".into(), messages: vec![ChatMessage::User("hi".into())], params: ModelParams::default(), tools: vec![] };
        chat_stream(&http_client(), &ep(&server), &req, &CancellationToken::new(), &mut |d| seen.push(d)).await
    }

    fn done(item: &Value) -> Value {
        json!({"type": "response.output_item.done", "output_index": 0, "item": item})
    }

    #[tokio::test]
    async fn an_answer_is_read_and_kept_whole() {
        let reasoning = json!({"type": "reasoning", "id": "rs_1", "summary": [], "encrypted_content": "ENC"});
        let said = json!({"type": "message", "id": "msg_1", "role": "assistant", "status": "completed", "phase": "commentary",
                          "content": [{"type": "output_text", "text": "I read", "annotations": []}]});
        let call = json!({"type": "function_call", "id": "fc_1", "call_id": "call_1", "name": "read_file", "arguments": "{\"path\":\"a.txt\"}", "status": "completed"});
        let mut seen = vec![];
        let out = run(&[
            json!({"type": "response.created", "response": {}}),
            json!({"type": "response.reasoning_summary_part.added", "summary_index": 0}),
            json!({"type": "response.reasoning_summary_text.delta", "delta": "Hm"}),
            done(&reasoning),
            json!({"type": "response.output_item.added", "item": {"type": "message"}}),
            json!({"type": "response.output_text.delta", "delta": "I read"}),
            done(&said),
            json!({"type": "response.function_call_arguments.delta", "delta": "{"}),
            done(&call),
            json!({"type": "response.completed", "response": {"usage": {"input_tokens": 75, "input_tokens_details": {"cached_tokens": 60}, "output_tokens": 12}}}),
        ], &mut seen).await.unwrap();
        assert_eq!(seen, [Delta::Reasoning("Hm".into()), Delta::Text("I read".into())]);
        assert_eq!(out.finish, Finish::Completed(Some("tool_calls".into())));
        assert_eq!((out.usage.prompt_tokens, out.usage.cached_tokens, out.usage.completion_tokens), (Some(75), Some(60), Some(12)));
        assert_eq!(out.tool_calls, [ToolCall { id: Some("call_1".into()), name: "read_file".into(), arguments: json!({"path": "a.txt"}) }]);
        assert_eq!(out.reasoning_details, [reasoning, said, call]);
    }

    #[tokio::test]
    async fn cut_answers_and_errors() {
        let incomplete = |r: &str| json!({"type": "response.incomplete", "response": {"incomplete_details": {"reason": r}}});
        let call = json!({"type": "function_call", "call_id": "c", "name": "n", "arguments": "{\"a\": \"b"});
        let out = run(&[done(&call), incomplete("max_output_tokens")], &mut vec![]).await.unwrap();
        assert_eq!(out.finish, Finish::Completed(Some("length".into())));
        assert!(out.tool_calls[0].arguments.is_string());
        assert_eq!(out.reasoning_details[0]["arguments"], "{}");
        // Cut while thinking again: this reasoning has nothing after it.
        let thought = |id: &str| json!({"type": "reasoning", "id": id});
        let said = json!({"type": "message", "role": "assistant", "content": []});
        let out = run(&[done(&thought("r1")), done(&said), done(&thought("r2")), incomplete("max_output_tokens")], &mut vec![]).await.unwrap();
        assert_eq!(out.reasoning_details, [thought("r1"), said]);
        // A relay may add the end mark of the older API.
        assert!(sse_data("data: [DONE]").unwrap().is_none());
        for (event, said) in [
            (incomplete("content_filter"), "content filter"),
            (json!({"type": "response.failed", "response": {"error": {"code": "server_error", "message": "It broke"}}}), "It broke"),
            (json!({"type": "error", "code": "x", "message": "Too fast"}), "Too fast"),
            (json!({"type": "response.created"}), "without an end mark"),
        ] {
            let e = run(&[event], &mut vec![]).await.unwrap_err().to_string();
            assert!(e.contains(said), "{e}");
        }
    }

    #[test]
    fn the_history_and_the_settings() {
        let kept = vec![json!({"type": "reasoning", "id": "rs_1"}), json!({"type": "function_call", "call_id": "c1", "name": "a", "arguments": "{}"})];
        let call = |id: &str, name: &str| ToolCall { id: Some(id.into()), name: name.into(), arguments: json!({"x": 1}) };
        let answer = |content: &str, calls, items| ChatMessage::Assistant { content: content.into(), tool_calls: calls, reasoning: None, reasoning_details: items };
        let result = |id: &str| ChatMessage::Tool { id: Some(id.into()), name: "n".into(), content: "r".into(), images: vec![] };
        let b = body(&ChatRequest {
            model: "gpt-x".into(),
            messages: vec![
                ChatMessage::System("sys".into()),
                ChatMessage::User("q".into()),
                answer("", vec![call("c1", "a")], kept.clone()),
                result("c1"),
                answer("text", vec![call("c2", "b")], vec![]),
                result("c2"),
            ],
            params: ModelParams { reasoning: Some(Reasoning::High), max_tokens: Some(9), ..Default::default() },
            tools: vec![json!({"type": "function", "function": {"name": "a", "description": "d", "parameters": {"type": "object"}}})],
        });
        assert_eq!(b["input"], json!([
            {"role": "user", "content": "q"},
            kept[0], kept[1],
            {"type": "function_call_output", "call_id": "c1", "output": "r"},
            {"role": "assistant", "content": "text"},
            {"type": "function_call", "call_id": "c2", "name": "b", "arguments": "{\"x\":1}"},
            {"type": "function_call_output", "call_id": "c2", "output": "r"},
        ]));
        assert_eq!((&b["instructions"], &b["reasoning"], &b["max_output_tokens"]), (&json!("sys"), &json!({"effort": "high"}), &json!(9)));
        assert_eq!(b["tools"][0], json!({"type": "function", "name": "a", "description": "d", "parameters": {"type": "object"}, "strict": false}));
        assert!(b.get("temperature").is_none());
    }

    #[tokio::test]
    async fn models_are_told_apart_by_name() {
        let server = MockServer::start().await;
        let ids = ["gpt-6.1-sol", "o4-mini", "text-embedding-3-small", "gpt-image-2", "gpt-realtime", "omni-moderation-latest", "new-thing"];
        Mock::given(path("/v1/models")).and(header("authorization", "Bearer k1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": ids.map(|id| json!({"id": id, "object": "model"}))})))
            .mount(&server).await;
        let models = llm::list_models(&http_client(), &ep(&server)).await.unwrap();
        let of = |id: &str| models.iter().find(|m| m.id == id).map(|m| (m.kind, m.supports_tools)).unwrap();
        for (id, expected) in ids.into_iter().zip([
            (ModelKind::Chat, Some(true)), (ModelKind::Chat, Some(true)), (ModelKind::Embedding, None), (ModelKind::Other, None),
            (ModelKind::Other, None), (ModelKind::Other, None), (ModelKind::Unknown, None),
        ]) {
            assert_eq!(of(id), expected, "{id}");
        }
    }
}
