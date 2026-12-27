//! Streaming chat (docs/DESIGN.md §4.5): Ollama `/api/chat` (NDJSON) and
//! OpenAI-compatible `/chat/completions` (SSE, `stream_options.include_usage`).
//!
//! The response is read chunk by chunk (`Response::chunk`), split into lines, and each
//! line is parsed on its own. Text and reasoning deltas go to a callback as they come;
//! the function returns once the server ends the stream, the user cancels, or an
//! error occurs. Partial text already passed to the callback is the caller's to keep.
//!
//! Tool calls are returned once the stream is complete: Ollama sends each call whole,
//! OpenAI-compatible servers send the arguments in fragments identified by `index`.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use super::{anthropic, google, responses, Endpoint};
use crate::error::{CoreError, Result};
use crate::llm::repeat::{Watch, REPEATED};
use crate::model_params::{ModelParams, Reasoning};
use crate::providers::ProviderKind;

/// A tool call written by the model.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolCall {
    /// Id given by the server (some give none).
    pub id: Option<String>,
    pub name: String,
    /// The arguments, or the raw text as a string if it was not valid JSON.
    pub arguments: Value,
}

/// An image given to the model, as its file holds it.
#[derive(Debug, Clone, PartialEq)]
pub struct Image {
    /// `image/png`, `image/jpeg`, `image/gif` or `image/webp`.
    pub mime: String,
    pub data: std::sync::Arc<[u8]>,
}

impl Image {
    pub fn base64(&self) -> String {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.encode(&self.data)
    }

    pub fn data_url(&self) -> String {
        format!("data:{};base64,{}", self.mime, self.base64())
    }
}

/// A message of the user: its text, and the images attached to it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UserContent {
    pub text: String,
    pub images: Vec<Image>,
}

impl From<&str> for UserContent {
    fn from(text: &str) -> Self {
        Self { text: text.to_owned(), images: vec![] }
    }
}

impl From<String> for UserContent {
    fn from(text: String) -> Self {
        Self { text, images: vec![] }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ChatMessage {
    System(String),
    User(UserContent),
    Assistant {
        content: String,
        tool_calls: Vec<ToolCall>,
        /// Text of the reasoning, for a server that wants it back.
        reasoning: Option<String>,
        /// `ChatOutcome::reasoning_details` of this answer, given back unchanged. For OpenAI,
        /// Anthropic and Google: the whole answer, as their API wrote it.
        reasoning_details: Vec<Value>,
    },
    /// Result of a call of the previous assistant message.
    /// `images`: returned by an MCP server with the result.
    Tool { id: Option<String>, name: String, content: String, images: Vec<Image> },
}

/// Messages for Ollama and OpenAI-compatible servers, whose results of tools are text only:
/// the images of the results of an answer follow them, in a message of the user.
fn chat_messages(messages: &[ChatMessage], kind: ProviderKind) -> Vec<Value> {
    let mut out = Vec::new();
    let mut returned: Vec<(&str, &[Image])> = Vec::new();
    for (n, m) in messages.iter().enumerate() {
        out.push(m.to_json(kind));
        if let ChatMessage::Tool { name, images, .. } = m
            && !images.is_empty()
        {
            returned.push((name, images));
        }
        let last_result = !matches!(messages.get(n + 1), Some(ChatMessage::Tool { .. }));
        if last_result && !returned.is_empty() {
            let names: Vec<&str> = returned.iter().map(|(name, _)| *name).collect();
            let images: Vec<&Image> = returned.drain(..).flat_map(|(_, i)| i).collect();
            let text = format!("[Images returned by the tools above ({}), given here by Kryn.]", names.join(", "));
            out.push(ChatMessage::User(UserContent { text, images: images.into_iter().cloned().collect() }).to_json(kind));
        }
    }
    out
}

impl ChatMessage {
    fn to_json(&self, kind: ProviderKind) -> Value {
        match self {
            Self::System(c) => json!({ "role": "system", "content": c }),
            Self::User(c) if c.images.is_empty() => json!({ "role": "user", "content": c.text }),
            Self::User(c) => match kind {
                ProviderKind::Ollama => {
                    json!({ "role": "user", "content": c.text, "images": c.images.iter().map(Image::base64).collect::<Vec<_>>() })
                }
                // Images first, as the providers advise.
                _ => {
                    let images = c.images.iter().map(|i| json!({ "type": "image_url", "image_url": { "url": i.data_url() } }));
                    let text = (!c.text.is_empty()).then(|| json!({ "type": "text", "text": c.text }));
                    json!({ "role": "user", "content": images.chain(text).collect::<Vec<_>>() })
                }
            },
            Self::Assistant { content, tool_calls, reasoning, reasoning_details } => {
                let mut m = json!({ "role": "assistant", "content": content });
                if !tool_calls.is_empty() {
                    m["tool_calls"] = tool_calls.iter().map(|c| c.to_json(kind)).collect();
                }
                if let Some(r) = reasoning {
                    m["reasoning_content"] = r.as_str().into();
                }
                if !reasoning_details.is_empty() {
                    m["reasoning_details"] = reasoning_details.clone().into();
                }
                m
            }
            Self::Tool { id, name, content, .. } => match kind {
                ProviderKind::Ollama => json!({ "role": "tool", "tool_name": name, "content": content }),
                _ => json!({ "role": "tool", "tool_call_id": id, "content": content }),
            },
        }
    }
}

impl ToolCall {
    /// Servers reject a history whose arguments are not an object. The error result that
    /// follows tells the model what was wrong.
    pub(super) fn object(&self) -> Value {
        if self.arguments.is_object() { self.arguments.clone() } else { json!({}) }
    }

    fn to_json(&self, kind: ProviderKind) -> Value {
        let args = self.object();
        match kind {
            ProviderKind::Ollama => json!({ "function": { "name": self.name, "arguments": args } }),
            _ => json!({
                "id": self.id,
                "type": "function",
                "function": { "name": self.name, "arguments": args.to_string() }
            }),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ChatRequest {
    pub model: String,
    pub messages: Vec<ChatMessage>,
    /// Generation parameters; unset fields are not sent (server default applies).
    /// `timeout_secs` is the longest wait for the server's next bytes, model loading
    /// included: generous by default because loading can take minutes on CPU/AMD.
    pub params: ModelParams,
    /// Tool declarations (`ToolSpec::declaration`), empty: no tools offered.
    pub tools: Vec<Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Delta {
    Text(String),
    Reasoning(String),
}

/// Figures reported by the server. `None` = not reported (never estimated).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub prompt_tokens: Option<u64>,
    pub completion_tokens: Option<u64>,
    /// Part of `prompt_tokens` read from the cache of the provider, billed less.
    pub cached_tokens: Option<u64>,
    /// Part of `prompt_tokens` written to this cache, sometimes billed more.
    pub cache_write_tokens: Option<u64>,
    /// Generation time measured by the server (Ollama `eval_duration`).
    pub eval_ms: Option<u64>,
    /// Model load time reported by the server (Ollama `load_duration`).
    pub load_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Finish {
    /// The server ended the stream; reason as given ("stop", "length"…), if any. Or Kryn did,
    /// as the model repeated itself: `repeat::REPEATED`.
    Completed(Option<String>),
    Cancelled,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChatOutcome {
    pub finish: Finish,
    pub usage: Usage,
    /// Wall-clock time to the first text, reasoning or tool call, measured here.
    pub first_token_ms: Option<u64>,
    /// Empty when cancelled: a call may be incomplete.
    pub tool_calls: Vec<ToolCall>,
    /// Reasoning blocks (OpenRouter) that the server wants back with the tool calls: they
    /// hold signatures or encrypted data, and some models refuse calls without them. For
    /// OpenAI, Anthropic and Google: the whole answer, as their API wrote it.
    pub reasoning_details: Vec<Value>,
}

/// Adds a fragment to the reasoning blocks, whose order and content must not change.
fn push_reasoning(items: &mut Vec<Value>, part: &Value) {
    // A text comes in pieces, then its signature: same block. Anything else is whole.
    if let (Some(last), Some(p)) = (items.last_mut().and_then(Value::as_object_mut), part.as_object())
        && continues(last, p)
    {
        for (k, v) in p.iter().filter(|(_, v)| !v.is_null()) {
            match (last.get_mut(k), v) {
                (Some(Value::String(s)), Value::String(more)) if k == "text" || k == "summary" => s.push_str(more),
                _ => {
                    last.insert(k.clone(), v.clone());
                }
            }
        }
        return;
    }
    items.push(part.clone());
}

fn continues(last: &serde_json::Map<String, Value>, part: &serde_json::Map<String, Value>) -> bool {
    let known = |m: &serde_json::Map<String, Value>, k: &str| m.get(k).filter(|v| !v.is_null()).cloned();
    let compatible = |k: &str| {
        let (l, p) = (known(last, k), known(part, k));
        l.is_none() || p.is_none() || l == p
    };
    let text = matches!(part.get("type").and_then(Value::as_str), Some("reasoning.text" | "reasoning.summary"));
    // The signature ends a block: it covers the text before it.
    let signed = known(last, "signature").is_some();
    text && last.get("type") == part.get("type") && compatible("index") && compatible("id") && !signed
}

/// A whole tool call (Ollama) or a fragment of one (OpenAI).
#[derive(Debug, PartialEq)]
pub(super) struct CallPart {
    index: Option<u64>,
    id: Option<String>,
    name: Option<String>,
    arguments: Option<Value>,
}

impl CallPart {
    pub(super) fn whole(id: Option<&str>, name: &Value, arguments: &Value) -> Self {
        let name = Some(name.as_str().unwrap_or_default().to_owned());
        Self { index: None, id: id.map(str::to_owned), name, arguments: Some(arguments.clone()) }
    }

    fn parse(v: &Value) -> Self {
        let f = v.get("function");
        Self {
            index: v.get("index").or_else(|| f.and_then(|f| f.get("index"))).and_then(Value::as_u64),
            id: non_empty(v.get("id")),
            name: non_empty(f.and_then(|f| f.get("name"))),
            arguments: f.and_then(|f| f.get("arguments")).filter(|a| !a.is_null()).cloned(),
        }
    }
}

/// Assembles tool calls from their parts.
#[derive(Default)]
struct CallBuilder {
    calls: Vec<(Option<u64>, ToolCall)>,
}

impl CallBuilder {
    fn push(&mut self, p: CallPart) {
        // A part with an index completes the last call that has it, unless its id says it
        // is another call (some servers always send index 0). Without index, a named part
        // starts a call and the others complete the last one.
        let pos = match p.index {
            Some(_) => self
                .calls
                .iter()
                .rposition(|(i, _)| *i == p.index)
                .filter(|&i| p.id.is_none() || self.calls[i].1.id.is_none() || self.calls[i].1.id == p.id),
            None if p.name.is_none() => self.calls.len().checked_sub(1),
            None => None,
        };
        let pos = pos.unwrap_or_else(|| {
            let empty = ToolCall { id: None, name: String::new(), arguments: Value::String(String::new()) };
            self.calls.push((p.index, empty));
            self.calls.len() - 1
        });
        let call = &mut self.calls[pos].1;
        if p.id.is_some() {
            call.id = p.id;
        }
        if let Some(n) = p.name {
            call.name.push_str(&n);
        }
        match (&mut call.arguments, p.arguments) {
            (Value::String(acc), Some(Value::String(s))) => acc.push_str(&s),
            (args, Some(v)) => *args = v,
            (_, None) => {}
        }
    }

    fn finish(self) -> Vec<ToolCall> {
        self.calls
            .into_iter()
            .map(|(_, mut c)| {
                if let Value::String(s) = &c.arguments {
                    if s.trim().is_empty() {
                        c.arguments = json!({}); // a tool without arguments
                    } else if let Ok(v) = serde_json::from_str(s) {
                        c.arguments = v;
                    }
                }
                c
            })
            .collect()
    }
}

/// Splits a byte stream into lines (`\n` or `\r\n`), across chunk boundaries.
#[derive(Default)]
struct LineBuffer {
    buf: Vec<u8>,
}

impl LineBuffer {
    fn push(&mut self, bytes: &[u8]) -> Vec<String> {
        self.buf.extend_from_slice(bytes);
        let mut lines = Vec::new();
        while let Some(pos) = self.buf.iter().position(|&b| b == b'\n') {
            let mut line: Vec<u8> = self.buf.drain(..=pos).collect();
            line.pop();
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            lines.push(String::from_utf8_lossy(&line).into_owned());
        }
        lines
    }

    fn rest(&mut self) -> Option<String> {
        let rest = std::mem::take(&mut self.buf);
        let s = String::from_utf8_lossy(&rest).trim().to_owned();
        (!s.is_empty()).then_some(s)
    }
}

/// What one line of the stream means.
#[derive(Debug, PartialEq)]
pub(super) enum Event {
    Deltas(Vec<Delta>),
    ToolCalls(Vec<CallPart>),
    ReasoningDetails(Vec<Value>),
    Usage(Usage),
    Finish(String),
    /// End of stream (Ollama `done`, SSE `[DONE]`).
    Done { reason: Option<String>, usage: Option<Usage> },
}

/// Reads the stream of an answer.
pub(super) trait Reader: Send {
    fn line(&mut self, line: &str) -> Result<Vec<Event>>;

    /// The server closed the stream.
    fn close(&mut self) -> Vec<Event> {
        vec![]
    }
}

impl Reader for fn(&str) -> Result<Vec<Event>> {
    fn line(&mut self, line: &str) -> Result<Vec<Event>> {
        self(line)
    }
}

/// The JSON of a `data:` line; blank separators, comments and `event:` lines have none.
pub(super) fn sse_data(line: &str) -> Result<Option<Value>> {
    match line.strip_prefix("data:").map(str::trim) {
        None | Some("" | "[DONE]") => Ok(None),
        Some(data) => {
            serde_json::from_str(data).map(Some).map_err(|e| CoreError::Provider(format!("Unreadable SSE stream: {e}")))
        }
    }
}

/// The raw text if it is not valid JSON.
pub(super) fn parse_arguments(s: &str) -> Value {
    if s.trim().is_empty() { json!({}) } else { serde_json::from_str(s).unwrap_or_else(|_| s.into()) }
}

pub(super) fn merge_system(messages: &[ChatMessage]) -> Option<String> {
    let parts: Vec<&str> = messages.iter().filter_map(|m| if let ChatMessage::System(s) = m { Some(s.as_str()) } else { None }).collect();
    (!parts.is_empty()).then(|| parts.join("\n\n"))
}

/// Whether a kept answer holds the calls whose results follow.
pub(super) fn same_calls<'a>(names: impl Iterator<Item = &'a Value>, calls: &[ToolCall]) -> bool {
    names.map(|n| n.as_str().unwrap_or_default()).eq(calls.iter().map(|c| c.name.as_str()))
}

pub(super) fn stream_error(v: &Value) -> Option<String> {
    let e = v.get("error").filter(|e| !e.is_null())?;
    let text = e
        .as_str()
        .or_else(|| e.get("message").and_then(Value::as_str))
        .map(str::to_owned)
        .unwrap_or_else(|| e.to_string());
    // OpenRouter: what the actual provider answered, often the only useful part.
    let raw = e.pointer("/metadata/raw").filter(|r| !r.is_null());
    Some(match raw.map(|r| r.as_str().map_or_else(|| r.to_string(), str::to_owned)) {
        Some(raw) => format!("{text} ({})", raw.chars().take(300).collect::<String>()),
        None => text,
    })
}

fn call_parts(message: Option<&Value>) -> Option<Event> {
    let calls = message?.get("tool_calls")?.as_array()?;
    (!calls.is_empty()).then(|| Event::ToolCalls(calls.iter().map(CallPart::parse).collect()))
}

fn non_empty(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned)
}

fn ns_to_ms(v: Option<&Value>) -> Option<u64> {
    v.and_then(Value::as_u64).map(|ns| ns / 1_000_000)
}

/// One NDJSON line of Ollama `/api/chat`.
fn parse_ollama_line(line: &str) -> Result<Vec<Event>> {
    if line.trim().is_empty() {
        return Ok(vec![]);
    }
    let v: Value = serde_json::from_str(line)
        .map_err(|e| CoreError::Provider(format!("Unreadable Ollama stream: {e}")))?;
    if let Some(e) = stream_error(&v) {
        return Err(CoreError::Provider(format!("Ollama: {e}")));
    }
    let mut out = Vec::new();
    let msg = v.get("message");
    let mut deltas = Vec::new();
    if let Some(t) = non_empty(msg.and_then(|m| m.get("thinking"))) {
        deltas.push(Delta::Reasoning(t));
    }
    if let Some(t) = non_empty(msg.and_then(|m| m.get("content"))) {
        deltas.push(Delta::Text(t));
    }
    if !deltas.is_empty() {
        out.push(Event::Deltas(deltas));
    }
    out.extend(call_parts(msg));
    if v.get("done").and_then(Value::as_bool) == Some(true) {
        out.push(Event::Done {
            reason: non_empty(v.get("done_reason")),
            usage: Some(Usage {
                prompt_tokens: v.get("prompt_eval_count").and_then(Value::as_u64),
                completion_tokens: v.get("eval_count").and_then(Value::as_u64),
                cached_tokens: None,
                cache_write_tokens: None,
                eval_ms: ns_to_ms(v.get("eval_duration")),
                load_ms: ns_to_ms(v.get("load_duration")),
            }),
        });
    }
    Ok(out)
}

/// One line of an OpenAI-compatible SSE stream. Only `data:` lines carry content.
fn parse_sse_line(line: &str) -> Result<Vec<Event>> {
    let Some(data) = line.strip_prefix("data:") else {
        return Ok(vec![]); // blank separators, comments, `event:` lines
    };
    let data = data.trim();
    if data == "[DONE]" {
        return Ok(vec![Event::Done { reason: None, usage: None }]);
    }
    if data.is_empty() {
        return Ok(vec![]);
    }
    let v: Value = serde_json::from_str(data)
        .map_err(|e| CoreError::Provider(format!("Unreadable SSE stream: {e}")))?;
    if let Some(e) = stream_error(&v) {
        return Err(CoreError::Provider(e));
    }
    let mut out = Vec::new();
    for c in v.get("choices").and_then(Value::as_array).into_iter().flatten() {
        let d = c.get("delta");
        let mut deltas = Vec::new();
        // LM Studio: `reasoning_content`; some servers: `reasoning`.
        let text = |k: &str| non_empty(d.and_then(|d| d.get(k)));
        if let Some(t) = text("reasoning_content").or_else(|| text("reasoning")) {
            deltas.push(Delta::Reasoning(t));
        }
        if let Some(t) = non_empty(d.and_then(|d| d.get("content"))) {
            deltas.push(Delta::Text(t));
        }
        if !deltas.is_empty() {
            out.push(Event::Deltas(deltas));
        }
        out.extend(call_parts(d));
        if let Some(items) = d.and_then(|d| d.get("reasoning_details")).and_then(Value::as_array).filter(|l| !l.is_empty()) {
            out.push(Event::ReasoningDetails(items.clone()));
        }
        if let Some(r) = non_empty(c.get("finish_reason")) {
            out.push(Event::Finish(r));
        }
    }
    if let Some(u) = v.get("usage").filter(|u| !u.is_null()) {
        let detail = |k: &str| u.get("prompt_tokens_details").and_then(|d| d.get(k)).and_then(Value::as_u64);
        out.push(Event::Usage(Usage {
            cached_tokens: detail("cached_tokens"),
            cache_write_tokens: detail("cache_write_tokens"),
            prompt_tokens: u.get("prompt_tokens").and_then(Value::as_u64),
            completion_tokens: u.get("completion_tokens").and_then(Value::as_u64),
            eval_ms: None,
            load_ms: None,
        }));
    }
    Ok(out)
}

/// Other providers cache by themselves, but Claude models only when asked. Only sent to
/// OpenRouter, whose documentation describes it: another server could refuse the field.
fn asks_for_cache(base_url: &str, model: &str) -> bool {
    super::has_host(base_url, "openrouter.ai") && model.trim_start_matches('~').starts_with("anthropic/")
}

/// `model`: what the server says of the model (`described`).
fn request(client: &reqwest::Client, ep: &Endpoint, req: &ChatRequest, model: &Value) -> (String, reqwest::RequestBuilder) {
    let p = &req.params;
    let ready = match ep.kind {
        ProviderKind::Anthropic => Some((anthropic::chat_url(ep), anthropic::body(req, model))),
        ProviderKind::Responses => Some((responses::chat_url(ep), responses::body(req))),
        ProviderKind::Google => Some((google::chat_url(ep, &req.model), google::body(req, model))),
        ProviderKind::Chatgpt => Some((responses::chat_url(ep), crate::chatgpt::adapt(responses::body(req)))),
        ProviderKind::Ollama | ProviderKind::Openai | ProviderKind::Antigravity => None,
    };
    if let Some((url, body)) = ready {
        let mut rb = client.post(&url).json(&body);
        if body.pointer("/thinking/block_binding").is_some() {
            rb = rb.header("anthropic-beta", anthropic::BETA);
        }
        return (url, ep.authorize(rb));
    }
    let messages = chat_messages(&req.messages, ep.kind);
    let (url, mut body) = match ep.kind {
        ProviderKind::Ollama => {
            let mut body = json!({ "model": req.model, "messages": messages, "stream": true });
            let mut options = serde_json::Map::new();
            let mut put = |k: &str, v: Option<Value>| {
                if let Some(v) = v {
                    options.insert(k.into(), v);
                }
            };
            put("temperature", p.temperature.map(Value::from));
            put("top_p", p.top_p.map(Value::from));
            put("num_predict", p.max_tokens.map(Value::from));
            put("num_ctx", p.num_ctx.map(Value::from));
            if !options.is_empty() {
                body["options"] = Value::Object(options);
            }
            if let Some(r) = p.reasoning {
                // `xhigh` is refused (HTTP 400): the settings do not offer it.
                body["think"] = if r == Reasoning::None { false.into() } else { json!(r) };
            }
            (format!("{}/api/chat", ep.base_url), body)
        }
        _ => {
            let mut body = json!({
                "model": req.model,
                "messages": messages,
                "stream": true,
                "stream_options": { "include_usage": true }
            });
            if asks_for_cache(&ep.base_url, &req.model) {
                // Caches the conversation up to its last message, for 5 minutes.
                body["cache_control"] = json!({ "type": "ephemeral" });
            }
            // num_ctx has no OpenAI equivalent (refused by ModelParams::validate).
            if let Some(t) = p.temperature {
                body["temperature"] = t.into();
            }
            if let Some(t) = p.top_p {
                body["top_p"] = t.into();
            }
            if let Some(m) = p.max_tokens {
                body["max_tokens"] = m.into();
            }
            if let Some(r) = p.reasoning {
                body["reasoning_effort"] = json!(r);
            }
            (format!("{}/chat/completions", ep.base_url), body)
        }
    };
    if !req.tools.is_empty() {
        body["tools"] = req.tools.clone().into();
    }
    let rb = ep.authorize(client.post(&url).json(&body));
    (url, rb)
}

/// How long the server asks to wait. The other form of `Retry-After`, a date, is not read.
fn asked_wait(headers: &reqwest::header::HeaderMap) -> Option<Duration> {
    let number = |name| headers.get(name)?.to_str().ok()?.trim().parse::<f64>().ok();
    // OpenRouter, free models: a time, in milliseconds since 1970. Others give a duration there.
    let reset = || {
        let at = number("x-ratelimit-reset").filter(|at| *at > 1e12)?;
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?;
        Some((at / 1000.0 - now.as_secs_f64()).max(0.0))
    };
    let seconds = number("retry-after-ms").map(|ms| ms / 1000.0).or_else(|| number("retry-after")).or_else(reset)?;
    Duration::try_from_secs_f64(seconds).ok()
}

/// What waiting a moment does not change: a quota of the day or more, no money left, or a
/// request larger than what is allowed in a minute.
fn used_up(body: &str) -> bool {
    let body = body.to_lowercase();
    [
        "insufficient_quota", "insufficient balance", "exceeded_current_quota", "request too large",
        "per day", "per-day", "perday", "weekly", "monthly",
    ]
    .iter().any(|w| body.contains(w))
}

/// Streams a chat completion. Deltas are passed to `on_delta` as they arrive.
pub async fn chat_stream(
    client: &reqwest::Client,
    ep: &Endpoint,
    req: &ChatRequest,
    cancel: &CancellationToken,
    on_delta: &mut (dyn FnMut(Delta) + Send),
) -> Result<ChatOutcome> {
    // Everything that is not a message of the user in its own conversation ends here.
    if ep.kind == ProviderKind::Antigravity {
        return Err(crate::sessions::agy::not_with_it());
    }
    let start = Instant::now();
    let idle = Duration::from_secs(req.params.timeout_secs());
    let cancelled = |usage| ChatOutcome { finish: Finish::Cancelled, usage, first_token_ms: None, tool_calls: vec![], reasoning_details: vec![] };

    let ep = &*tokio::select! {
        _ = cancel.cancelled() => return Ok(cancelled(Usage::default())),
        ready = ep.ready(client) => ready?,
    };
    let about = match ep.kind {
        ProviderKind::Anthropic => Some(anthropic::model_url(ep, &req.model)),
        ProviderKind::Google => Some(google::model_url(ep, &req.model)),
        _ => None,
    };
    let model = match about {
        None => Value::Null,
        Some(url) => tokio::select! {
            _ = cancel.cancelled() => return Ok(cancelled(Usage::default())),
            v = super::described(client, ep, url) => v,
        },
    };
    let (url, rb) = request(client, ep, req, &model);
    let mut resp = tokio::select! {
        _ = cancel.cancelled() => return Ok(cancelled(Usage::default())),
        r = tokio::time::timeout(idle, rb.send()) => match r {
            Err(_) => return Err(CoreError::Provider(format!("No answer from {url} after {} s (the idle timeout can be changed in the model parameters).", idle.as_secs()))),
            Ok(Err(e)) if e.is_connect() => return Err(CoreError::Provider(format!("Could not connect to {url}: is the server running?"))),
            Ok(Err(e)) => return Err(CoreError::Provider(format!("Network error with {url}: {e}"))),
            Ok(Ok(r)) => r,
        },
    };
    let status = resp.status();
    if !status.is_success() {
        let asked = asked_wait(resp.headers());
        let useless = resp.headers().get("x-should-retry").is_some_and(|v| v == "false");
        // The refusal is known: its reason must not be waited for without end.
        let body = tokio::select! {
            _ = cancel.cancelled() => return Ok(cancelled(Usage::default())),
            b = tokio::time::timeout(Duration::from_secs(10).min(idle), resp.text()) => b.ok().and_then(|b| b.ok()).unwrap_or_default(),
        };
        let json = serde_json::from_str::<Value>(&body).unwrap_or_default();
        if let Some(e) = crate::chatgpt::refusal(&json["error"]) {
            return Err(e);
        }
        let detail = stream_error(&json).unwrap_or_else(|| body.chars().take(300).collect());
        let message = format!("{url} answered HTTP {}: {}", status.as_u16(), detail.trim());
        // 529: Anthropic, overloaded. A quota of the day or of the account is not back in a moment.
        if matches!(status.as_u16(), 429 | 503 | 529) && !useless && !used_up(&body) {
            return Err(CoreError::Busy { message, after: asked.or_else(|| google::retry_delay(&json)) });
        }
        return Err(CoreError::Provider(message));
    }

    let mut reader: Box<dyn Reader> = match ep.kind {
        ProviderKind::Ollama => Box::new(parse_ollama_line as fn(&str) -> Result<Vec<Event>>),
        ProviderKind::Anthropic => Box::<anthropic::Stream>::default(),
        ProviderKind::Responses | ProviderKind::Chatgpt => Box::<responses::Stream>::default(),
        ProviderKind::Google => Box::<google::Stream>::default(),
        ProviderKind::Openai | ProviderKind::Antigravity => Box::new(parse_sse_line as fn(&str) -> Result<Vec<Event>>),
    };
    let mut lines = LineBuffer::default();
    let mut usage = Usage::default();
    let mut reason: Option<String> = None;
    let mut first_token_ms = None;
    let mut done = false;
    let mut calls = CallBuilder::default();
    let mut reasoning_details = Vec::new();
    let (mut text, mut thought, mut repeated) = (Watch::text(), Watch::reasoning(), false);

    let mut handle = |events: Vec<Event>, usage: &mut Usage, reason: &mut Option<String>, done: &mut bool, repeated: &mut bool| {
        for ev in events {
            match ev {
                Event::Deltas(ds) => {
                    first_token_ms.get_or_insert_with(|| start.elapsed().as_millis() as u64);
                    for d in ds {
                        *repeated |= match &d {
                            Delta::Text(t) => text.push(t),
                            Delta::Reasoning(t) => thought.push(t),
                        };
                        on_delta(d);
                    }
                }
                Event::ToolCalls(parts) if parts.is_empty() => {}
                Event::ToolCalls(parts) => {
                    first_token_ms.get_or_insert_with(|| start.elapsed().as_millis() as u64);
                    parts.into_iter().for_each(|p| calls.push(p));
                }
                Event::ReasoningDetails(parts) => parts.iter().for_each(|p| push_reasoning(&mut reasoning_details, p)),
                Event::Usage(u) => *usage = u,
                Event::Finish(r) => *reason = Some(r),
                Event::Done { reason: r, usage: u } => {
                    if r.is_some() {
                        *reason = r;
                    }
                    if let Some(u) = u {
                        *usage = u;
                    }
                    // SSE: the usage chunk comes before [DONE], keep reading until then.
                    *done = true;
                }
            }
        }
    };

    while !done {
        let chunk = tokio::select! {
            _ = cancel.cancelled() => {
                // Dropping the response closes the connection: the server stops generating.
                return Ok(ChatOutcome { finish: Finish::Cancelled, usage, first_token_ms, tool_calls: vec![], reasoning_details: vec![] });
            }
            c = tokio::time::timeout(idle, resp.chunk()) => match c {
                Err(_) => return Err(CoreError::Provider(format!("The server sent nothing for {} s (the idle timeout can be changed in the model parameters).", idle.as_secs()))),
                Ok(Err(e)) => return Err(CoreError::Provider(format!("Stream interrupted: {e}"))),
                Ok(Ok(c)) => c,
            },
        };
        let Some(bytes) = chunk else { break };
        for line in lines.push(&bytes) {
            handle(reader.line(&line)?, &mut usage, &mut reason, &mut done, &mut repeated);
        }
        if repeated && !done {
            // As for a cancelled answer: the server stops, and a call may be incomplete.
            return Ok(ChatOutcome { finish: Finish::Completed(Some(REPEATED.into())), usage, first_token_ms, tool_calls: vec![], reasoning_details: vec![] });
        }
    }
    if let Some(rest) = lines.rest() {
        handle(reader.line(&rest)?, &mut usage, &mut reason, &mut done, &mut repeated);
    }
    if !done {
        handle(reader.close(), &mut usage, &mut reason, &mut done, &mut repeated);
    }
    if !done {
        return Err(CoreError::Provider("The stream ended without an end mark: the answer may be incomplete.".into()));
    }
    Ok(ChatOutcome { finish: Finish::Completed(reason), usage, first_token_ms, tool_calls: calls.finish(), reasoning_details })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use wiremock::matchers::{body_partial_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;
    use crate::llm::http_client;

    const OLLAMA: &str = include_str!("fixtures/ollama_chat.ndjson");
    const LMSTUDIO: &str = include_str!("fixtures/lmstudio_chat.sse");

    fn ep(kind: ProviderKind, server: &MockServer) -> Endpoint {
        let base = match kind {
            ProviderKind::Ollama => server.uri(),
            _ => format!("{}/v1", server.uri()),
        };
        Endpoint { kind, base_url: base, api_key: None }
    }

    fn req() -> ChatRequest {
        ChatRequest { model: "m".into(), messages: vec![ChatMessage::User("hi".into())], params: ModelParams::default(), tools: vec![] }
    }

    /// Feeds the fixture one byte at a time: line splitting must not depend on chunking.
    fn parse_all(text: &str, parse: fn(&str) -> Result<Vec<Event>>) -> Vec<Event> {
        let mut lb = LineBuffer::default();
        let mut out = Vec::new();
        for b in text.as_bytes() {
            for l in lb.push(std::slice::from_ref(b)) {
                out.extend(parse(&l).unwrap());
            }
        }
        if let Some(r) = lb.rest() {
            out.extend(parse(&r).unwrap());
        }
        out
    }

    fn text_of(events: &[Event]) -> String {
        events
            .iter()
            .filter_map(|e| match e {
                Event::Deltas(d) => Some(d.iter().filter_map(|d| match d {
                    Delta::Text(t) => Some(t.as_str()),
                    _ => None,
                }).collect::<String>()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn real_ollama_stream_parses_byte_by_byte() {
        let ev = parse_all(OLLAMA, parse_ollama_line);
        assert_eq!(text_of(&ev), "Hello!");
        let Some(Event::Done { reason, usage: Some(u) }) = ev.last() else { panic!("{ev:?}") };
        assert_eq!(reason.as_deref(), Some("stop"));
        assert_eq!((u.prompt_tokens, u.completion_tokens, u.eval_ms, u.load_ms), (Some(36), Some(3), Some(17), Some(5671)));
    }

    #[test]
    fn real_lmstudio_stream_parses_byte_by_byte() {
        let ev = parse_all(LMSTUDIO, parse_sse_line);
        assert!(text_of(&ev).starts_with("{\"name\""), "{}", text_of(&ev));
        assert!(ev.contains(&Event::Finish("stop".into())));
        assert!(ev.contains(&Event::Usage(Usage { prompt_tokens: Some(98), completion_tokens: Some(19), ..Default::default() })));
        assert_eq!(ev.last(), Some(&Event::Done { reason: None, usage: None }));
    }

    #[test]
    fn crlf_reasoning_and_errors() {
        let mut lb = LineBuffer::default();
        assert_eq!(lb.push(b"data: a\r\ndata: b"), vec!["data: a"]);
        assert_eq!(lb.rest().as_deref(), Some("data: b"));

        let ev = parse_sse_line(r#"data: {"choices":[{"delta":{"reasoning_content":"hmm","content":""}}]}"#).unwrap();
        assert_eq!(ev, vec![Event::Deltas(vec![Delta::Reasoning("hmm".into())])]);
        let ev = parse_ollama_line(r#"{"message":{"role":"assistant","content":"","thinking":"so"},"done":false}"#).unwrap();
        assert_eq!(ev, vec![Event::Deltas(vec![Delta::Reasoning("so".into())])]);

        let e = parse_ollama_line(r#"{"error":"model 'x' not found"}"#).unwrap_err();
        assert!(e.to_string().contains("model 'x' not found"));
        let e = parse_sse_line(r#"data: {"error":{"message":"Context length exceeded"}}"#).unwrap_err();
        assert_eq!(e.to_string(), "Context length exceeded");
        assert_eq!(parse_sse_line(": keep-alive").unwrap(), vec![]);
        assert_eq!(parse_sse_line("event: message").unwrap(), vec![]);
    }

    /// Calls rebuilt from a stream.
    fn calls_of(events: Vec<Event>) -> Vec<ToolCall> {
        let mut b = CallBuilder::default();
        for e in events {
            if let Event::ToolCalls(parts) = e {
                parts.into_iter().for_each(|p| b.push(p));
            }
        }
        b.finish()
    }

    #[test]
    fn real_tool_calls_are_assembled() {
        let call = |id: &str, path: &str| ToolCall {
            id: Some(id.into()),
            name: "list_dir".into(),
            arguments: json!({ "path": path }),
        };
        // Ollama: two whole calls in two lines.
        let ev = parse_all(include_str!("fixtures/ollama_tools.ndjson"), parse_ollama_line);
        assert_eq!(calls_of(ev), [call("call_jbne2pbx", "src"), call("call_lvaxea85", "docs")]);
        // LM Studio: each call in eight fragments.
        let ev = parse_all(include_str!("fixtures/lmstudio_tools.sse"), parse_sse_line);
        assert!(ev.contains(&Event::Finish("tool_calls".into())));
        assert_eq!(
            calls_of(ev),
            [call("CkzEG2leS0HSOwSYy6pLgUbtYeD7Jkb3", "src"), call("yIVefWEdAJQkSWle4CvpOYy1uvGWDDsw", "docs")]
        );
    }

    #[test]
    fn odd_tool_calls() {
        let part = |s: &str| parse_sse_line(&format!(r#"data: {{"choices":[{{"delta":{{"tool_calls":[{s}]}}}}]}}"#)).unwrap();
        // Truncated arguments are kept as they are, not repaired.
        let c = calls_of(part(r#"{"index":0,"id":"a","function":{"name":"t","arguments":"{\"path\": \"sr"}}"#));
        assert_eq!(c[0].arguments, json!("{\"path\": \"sr"));
        // No arguments at all: empty object.
        assert_eq!(calls_of(part(r#"{"index":0,"function":{"name":"t","arguments":""}}"#))[0].arguments, json!({}));
        // Whole calls that all have index 0 stay separate.
        let mut ev = part(r#"{"index":0,"id":"a","function":{"name":"t","arguments":"{}"}}"#);
        ev.extend(part(r#"{"index":0,"id":"b","function":{"name":"t","arguments":"{\"x\":"}}"#));
        ev.extend(part(r#"{"index":0,"function":{"arguments":"1}"}}"#));
        let c = calls_of(ev);
        assert_eq!((c.len(), &c[0].arguments, &c[1].arguments), (2, &json!({}), &json!({"x": 1})));
        // No index: a name starts a new call, the rest completes the last one.
        let mut ev = part(r#"{"function":{"name":"t","arguments":"{\"a\""}}"#);
        ev.extend(part(r#"{"function":{"arguments":":1}"}}"#));
        ev.extend(part(r#"{"function":{"name":"u","arguments":"{}"}}"#));
        let c = calls_of(ev);
        assert_eq!((c.len(), &c[0].arguments, c[1].name.as_str()), (2, &json!({"a": 1}), "u"));
    }

    #[test]
    fn reasoning_blocks_are_rebuilt_in_order() {
        let mut items = vec![];
        for p in [
            json!({"type": "reasoning.text", "text": "Let ", "index": 0, "id": "r1", "signature": null}),
            json!({"type": "reasoning.text", "text": "me", "index": 0, "id": null}),
            json!({"type": "reasoning.text", "signature": "SIG"}),
            json!({"type": "reasoning.text", "text": "again", "index": 0, "signature": null}),
            json!({"type": "reasoning.text", "signature": "SIG2", "index": 0}),
            json!({"type": "reasoning.encrypted", "data": "AAA", "index": 1, "id": "c1"}),
            json!({"type": "reasoning.encrypted", "data": "BBB", "index": 1, "id": "c1"}),
            json!({"type": "reasoning.text", "text": "x", "index": 2}),
        ] {
            push_reasoning(&mut items, &p);
        }
        assert_eq!(items, [
            json!({"type": "reasoning.text", "text": "Let me", "index": 0, "id": "r1", "signature": "SIG"}),
            json!({"type": "reasoning.text", "text": "again", "index": 0, "signature": "SIG2"}),
            json!({"type": "reasoning.encrypted", "data": "AAA", "index": 1, "id": "c1"}),
            json!({"type": "reasoning.encrypted", "data": "BBB", "index": 1, "id": "c1"}),
            json!({"type": "reasoning.text", "text": "x", "index": 2}),
        ]);
    }

    #[test]
    fn openrouter_stream_lines() {
        assert_eq!(parse_sse_line(": OPENROUTER PROCESSING").unwrap(), []);
        let both = r#"data: {"error":null,"choices":[{"delta":{"content":"","reasoning":"hm","reasoning_content":null},"finish_reason":null}]}"#;
        assert_eq!(parse_sse_line(both).unwrap(), [Event::Deltas(vec![Delta::Reasoning("hm".into())])]);
        let err = r#"data: {"error":{"code":400,"message":"Provider returned error","metadata":{"raw":"no tools here"}},"choices":[{"index":0,"delta":{"content":""},"finish_reason":"error"}]}"#;
        assert!(parse_sse_line(err).unwrap_err().to_string().contains("Provider returned error (no tools here)"));
    }

    /// Images of MCP results: in the result where the API takes them, otherwise in a message of
    /// the user right after the results of the answer.
    #[test]
    fn images_of_results_as_each_api_wants() {
        let image = Image { mime: "image/png".into(), data: vec![1, 2, 3].into() };
        let call = |id: &str| ToolCall { id: Some(id.into()), name: "shot".into(), arguments: json!({}) };
        let result = |id: &str, images: Vec<Image>| ChatMessage::Tool { id: Some(id.into()), name: "shot".into(), content: "ok".into(), images };
        let req = ChatRequest {
            messages: vec![
                ChatMessage::User("look".into()),
                ChatMessage::Assistant { content: String::new(), tool_calls: vec![call("1"), call("2")], reasoning: None, reasoning_details: vec![] },
                result("1", vec![image.clone()]),
                result("2", vec![]),
            ],
            tools: vec![json!({"type": "function"})],
            ..req()
        };
        let o = sent(ProviderKind::Ollama, &req)["messages"].clone();
        assert_eq!(o.as_array().unwrap().len(), 5);
        assert_eq!(o[2], json!({"role": "tool", "tool_name": "shot", "content": "ok"}));
        assert_eq!(
            o[4],
            json!({"role": "user", "content": "[Images returned by the tools above (shot), given here by Kryn.]", "images": ["AQID"]})
        );
        let a = sent(ProviderKind::Openai, &req)["messages"].clone();
        assert_eq!(a[4]["content"][0], json!({"type": "image_url", "image_url": {"url": "data:image/png;base64,AQID"}}));
        assert_eq!(a[3]["role"], "tool");
        let c = sent(ProviderKind::Anthropic, &req)["messages"].clone();
        assert_eq!(
            c[2]["content"][0]["content"],
            json!([{"type": "text", "text": "ok"}, {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "AQID"}}])
        );
        assert_eq!(c[2]["content"][1]["content"], "ok");
        let r = sent(ProviderKind::Responses, &req)["input"].clone();
        let outputs: Vec<&Value> = r.as_array().unwrap().iter().filter(|i| i["type"] == "function_call_output").collect();
        assert_eq!(outputs[0]["output"], json!([{"type": "input_text", "text": "ok"}, {"type": "input_image", "image_url": "data:image/png;base64,AQID"}]));
        assert_eq!(outputs[1]["output"], "ok");
        // Gemini 3: in the result; older models: after all the results.
        let inline = json!({"inlineData": {"mimeType": "image/png", "data": "AQID"}});
        let g = sent(ProviderKind::Google, &ChatRequest { model: "gemini-3-pro".into(), ..req.clone() })["contents"].clone();
        assert_eq!(g[2]["parts"][0]["functionResponse"]["parts"], json!([inline]));
        assert!(g[2]["parts"][1]["functionResponse"].get("parts").is_none());
        let g = sent(ProviderKind::Google, &ChatRequest { model: "gemini-2.5-flash".into(), ..req })["contents"].clone();
        let parts = g[2]["parts"].as_array().unwrap();
        assert_eq!(parts.len(), 3);
        assert!(parts[0]["functionResponse"].get("parts").is_none() && parts[1].get("functionResponse").is_some());
        assert_eq!(parts[2], inline);
    }

    #[test]
    fn tool_history_uses_each_api_format() {
        let bad = ToolCall { id: Some("2".into()), name: "t".into(), arguments: json!("{oops") };
        let ok = ToolCall { id: Some("1".into()), name: "t".into(), arguments: json!({"a": 1}) };
        let req = ChatRequest {
            messages: vec![
                ChatMessage::Assistant { content: String::new(), tool_calls: vec![ok, bad], reasoning: None, reasoning_details: vec![] },
                ChatMessage::Tool { id: Some("1".into()), name: "t".into(), content: "r".into(), images: vec![] },
            ],
            tools: vec![json!({"type": "function"})],
            ..req()
        };
        let o = sent(ProviderKind::Ollama, &req);
        assert_eq!(o["messages"][0]["tool_calls"][0]["function"], json!({"name": "t", "arguments": {"a": 1}}));
        assert_eq!(o["messages"][0]["tool_calls"][1]["function"]["arguments"], json!({}));
        assert_eq!(o["messages"][1], json!({"role": "tool", "tool_name": "t", "content": "r"}));
        assert_eq!(o["tools"], json!([{"type": "function"}]));
        let a = sent(ProviderKind::Openai, &req);
        assert_eq!(
            a["messages"][0]["tool_calls"][0],
            json!({"id": "1", "type": "function", "function": {"name": "t", "arguments": "{\"a\":1}"}})
        );
        assert_eq!(a["messages"][1], json!({"role": "tool", "tool_call_id": "1", "content": "r"}));
        // Without tools, the field is not sent at all.
        assert!(body_of(ProviderKind::Ollama, ModelParams::default()).get("tools").is_none());
    }

    /// As each documentation shows it: base64, images before the text.
    #[test]
    fn images_are_sent_as_each_api_wants() {
        let image = Image { mime: "image/png".into(), data: vec![1, 2, 3].into() };
        let plain = ChatRequest { messages: vec![ChatMessage::User("hi".into())], ..req() };
        let req = ChatRequest {
            messages: vec![ChatMessage::User(UserContent { text: "what?".into(), images: vec![image] })],
            ..req()
        };
        let text = |t: &str, kind: &str| json!({"type": kind, "text": t});
        assert_eq!(sent(ProviderKind::Ollama, &req)["messages"][0], json!({"role": "user", "content": "what?", "images": ["AQID"]}));
        assert_eq!(
            sent(ProviderKind::Openai, &req)["messages"][0],
            json!({"role": "user", "content": [{"type": "image_url", "image_url": {"url": "data:image/png;base64,AQID"}}, text("what?", "text")]})
        );
        assert_eq!(
            sent(ProviderKind::Anthropic, &req)["messages"][0],
            json!({"role": "user", "content": [
                {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "AQID"}}, text("what?", "text")
            ]})
        );
        assert_eq!(
            sent(ProviderKind::Responses, &req)["input"][0],
            json!({"role": "user", "content": [{"type": "input_image", "image_url": "data:image/png;base64,AQID"}, text("what?", "input_text")]})
        );
        assert_eq!(
            sent(ProviderKind::Google, &req)["contents"][0],
            json!({"role": "user", "parts": [{"inlineData": {"mimeType": "image/png", "data": "AQID"}}, {"text": "what?"}]})
        );
        // Without images, as before: the text alone.
        assert_eq!(sent(ProviderKind::Openai, &plain)["messages"][0], json!({"role": "user", "content": "hi"}));
    }

    fn body_of(kind: ProviderKind, params: ModelParams) -> Value {
        sent(kind, &ChatRequest { params, ..req() })
    }

    fn sent(kind: ProviderKind, req: &ChatRequest) -> Value {
        let ep = Endpoint { kind, base_url: "http://127.0.0.1:1".into(), api_key: None };
        let (_, rb) = request(&http_client(), &ep, req, &Value::Null);
        let built = rb.build().unwrap();
        serde_json::from_slice(built.body().unwrap().as_bytes().unwrap()).unwrap()
    }

    #[test]
    fn reasoning_is_sent_with_each_api_names() {
        let fields = |kind, reasoning| {
            let b = body_of(kind, ModelParams { reasoning, ..Default::default() });
            ["think", "reasoning_effort"].map(|k| b.get(k).cloned())
        };
        let (ollama, openai) = (ProviderKind::Ollama, ProviderKind::Openai);
        assert_eq!(fields(ollama, None), [None, None]);
        assert_eq!(fields(openai, None), [None, None]);
        assert_eq!(fields(ollama, Some(Reasoning::None)), [Some(json!(false)), None]);
        assert_eq!(fields(ollama, Some(Reasoning::High)), [Some(json!("high")), None]);
        assert_eq!(fields(openai, Some(Reasoning::None)), [None, Some(json!("none"))]);
        assert_eq!(fields(openai, Some(Reasoning::Xhigh)), [None, Some(json!("xhigh"))]);
    }

    #[test]
    fn parameters_are_sent_with_each_api_names() {
        // Nothing set: nothing sent, the server's defaults apply.
        let b = body_of(ProviderKind::Ollama, ModelParams::default());
        assert!(b.get("options").is_none());
        let b = body_of(ProviderKind::Openai, ModelParams::default());
        assert!(b.get("temperature").is_none() && b.get("max_tokens").is_none());

        let p = ModelParams {
            temperature: Some(0.2),
            top_p: Some(0.9),
            max_tokens: Some(512),
            num_ctx: Some(8192),
            timeout_secs: Some(60), ..Default::default()
        };
        let b = body_of(ProviderKind::Ollama, p.clone());
        assert_eq!(b["options"], json!({"temperature": 0.2, "top_p": 0.9, "num_predict": 512, "num_ctx": 8192}));
        let b = body_of(ProviderKind::Openai, ModelParams { num_ctx: None, ..p });
        assert_eq!((b["temperature"].clone(), b["top_p"].clone(), b["max_tokens"].clone()), (json!(0.2), json!(0.9), json!(512)));
        // The timeout is client-side only.
        assert!(b.get("timeout_secs").is_none() && b.get("timeoutSecs").is_none());
    }

    #[tokio::test]
    async fn a_busy_server_says_how_long_to_wait() {
        let google = json!({"error": {"message": "slow", "details": [{"@type": "type.googleapis.com/google.rpc.RetryInfo", "retryDelay": "34.5s"}]}});
        let slow = json!({"error": {"message": "slow"}});
        for (code, header, body, expected) in [
            (429, Some(("retry-after", "7")), slow.clone(), Some(Some(7_000))),
            (429, Some(("retry-after-ms", "250")), slow.clone(), Some(Some(250))),
            (529, None, slow.clone(), Some(None)),
            (503, Some(("retry-after", "Wed, 21 Oct 2026 07:28:00 GMT")), slow.clone(), Some(None)),
            (503, Some(("retry-after", "-1")), slow.clone(), Some(None)),
            (429, Some(("x-ratelimit-reset", "1700000000000")), slow.clone(), Some(Some(0))),
            (429, Some(("x-ratelimit-reset", "30")), slow.clone(), Some(None)),
            (429, Some(("x-should-retry", "false")), slow.clone(), None),
            (429, None, google, Some(Some(34_500))),
            (429, Some(("retry-after", "1")), json!({"error": {"message": "x", "code": "insufficient_quota"}}), None),
            (429, None, json!({"error": {"message": "Rate limit exceeded: free-models-per-day"}}), None),
            (429, None, json!({"error": {"message": "Request too large for x on tokens per min (TPM): Limit 30000, Requested 40000."}}), None),
            (500, Some(("retry-after", "7")), slow, None),
        ] {
            let server = MockServer::start().await;
            let mut answer = ResponseTemplate::new(code).set_body_json(&body);
            if let Some((name, value)) = header {
                answer = answer.insert_header(name, value);
            }
            Mock::given(method("POST")).respond_with(answer).mount(&server).await;
            let e = chat_stream(&http_client(), &ep(ProviderKind::Openai, &server), &req(), &CancellationToken::new(), &mut |_| {}).await.unwrap_err();
            assert!(e.to_string().contains(&format!("answered HTTP {code}: ")), "{e}");
            let got = if let CoreError::Busy { after, .. } = e { Some(after.map(|d| d.as_millis())) } else { None };
            assert_eq!(got, expected, "{code} {body}");
        }
    }

    #[tokio::test]
    async fn the_reason_of_a_refusal_is_not_waited_for_without_end() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ep = Endpoint { base_url: format!("http://{}", listener.local_addr().unwrap()), ..ep(ProviderKind::Openai, &MockServer::start().await) };
        // Says that a text follows, and never sends it.
        let server = tokio::spawn(async move {
            let mut open = vec![];
            loop {
                let (mut s, _) = listener.accept().await.unwrap();
                let _ = s.read(&mut [0; 8192]).await;
                let _ = s.write_all(b"HTTP/1.1 429 Slow\r\ncontent-length: 50\r\n\r\n").await;
                open.push(s);
            }
        });
        let request = ChatRequest { params: ModelParams { timeout_secs: Some(1), ..Default::default() }, ..req() };
        let e = tokio::time::timeout(Duration::from_secs(8), chat_stream(&http_client(), &ep, &request, &CancellationToken::new(), &mut |_| {})).await.expect("blocked").unwrap_err();
        assert!(matches!(e, CoreError::Busy { after: None, .. }), "{e}");
        let cancel = CancellationToken::new();
        let stop = async {
            tokio::time::sleep(Duration::from_millis(500)).await;
            cancel.cancel();
        };
        let (client, request) = (http_client(), req());
        let mut nothing = |_: Delta| {};
        let answer = chat_stream(&client, &ep, &request, &cancel, &mut nothing);
        let (out, ()) = tokio::time::timeout(Duration::from_secs(8), async { tokio::join!(answer, stop) }).await.expect("blocked");
        assert!(matches!(out.unwrap().finish, Finish::Cancelled));
        server.abort();
    }

    #[tokio::test]
    async fn idle_timeout_comes_from_the_parameters() {
        let server = MockServer::start().await;
        Mock::given(method("POST")).and(path("/api/chat"))
            .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_secs(30)))
            .mount(&server).await;
        let req = ChatRequest { params: ModelParams { timeout_secs: Some(1), ..Default::default() }, ..req() };
        let t0 = std::time::Instant::now();
        let e = chat_stream(&http_client(), &ep(ProviderKind::Ollama, &server), &req, &CancellationToken::new(), &mut |_| {})
            .await
            .unwrap_err();
        assert!(t0.elapsed() < Duration::from_secs(5), "took {:?}", t0.elapsed());
        assert!(e.to_string().contains("after 1 s"), "{e}");
    }

    async fn run(ep: &Endpoint, cancel: &CancellationToken) -> (Result<ChatOutcome>, String) {
        let mut text = String::new();
        let mut cb = |d: Delta| {
            if let Delta::Text(t) = d {
                text.push_str(&t);
            }
        };
        let r = chat_stream(&http_client(), ep, &req(), cancel, &mut cb).await;
        (r, text)
    }

    #[tokio::test]
    async fn ollama_end_to_end_with_request_body() {
        let server = MockServer::start().await;
        Mock::given(method("POST")).and(path("/api/chat"))
            .and(body_partial_json(json!({"model": "m", "stream": true, "messages": [{"role": "user", "content": "hi"}]})))
            .respond_with(ResponseTemplate::new(200).set_body_raw(OLLAMA, "application/x-ndjson"))
            .mount(&server).await;
        let (r, text) = run(&ep(ProviderKind::Ollama, &server), &CancellationToken::new()).await;
        let out = r.unwrap();
        assert_eq!(text, "Hello!");
        assert_eq!(out.finish, Finish::Completed(Some("stop".into())));
        assert_eq!(out.usage.completion_tokens, Some(3));
        assert!(out.first_token_ms.is_some());
    }

    #[test]
    fn the_cache_is_asked_for_claude_on_openrouter() {
        let body = |base_url: &str, model: &str| -> Value {
            let ep = Endpoint { kind: ProviderKind::Openai, base_url: base_url.into(), api_key: None };
            let req = ChatRequest { model: model.into(), messages: vec![], params: ModelParams::default(), tools: vec![] };
            let built = request(&reqwest::Client::new(), &ep, &req, &Value::Null).1.build().unwrap();
            serde_json::from_slice(built.body().unwrap().as_bytes().unwrap()).unwrap()
        };
        let or = "https://openrouter.ai/api/v1";
        for model in ["anthropic/claude-sonnet-5.5", "~anthropic/claude-sonnet-latest"] {
            assert_eq!(body(or, model)["cache_control"], json!({"type": "ephemeral"}), "{model}");
        }
        for (url, model) in [
            (or, "openai/gpt-5.6"),
            (or, "someone/anthropic/x"),
            ("http://127.0.0.1:1234/v1", "anthropic/claude-sonnet-5.5"),
            ("https://openrouter.ai.example.com/v1", "anthropic/claude-sonnet-5.5"),
        ] {
            assert!(body(url, model).get("cache_control").is_none(), "{url} {model}");
        }
    }

    /// Usage of the OpenRouter documentation.
    #[test]
    fn cached_tokens_are_read() {
        let line = r#"data: {"choices":[],"usage":{"prompt_tokens":10339,"completion_tokens":60,"prompt_tokens_details":{"cached_tokens":10318,"cache_write_tokens":0}}}"#;
        let expected = Usage {
            prompt_tokens: Some(10339),
            completion_tokens: Some(60),
            cached_tokens: Some(10318),
            cache_write_tokens: Some(0),
            ..Default::default()
        };
        assert_eq!(parse_sse_line(line).unwrap(), [Event::Usage(expected)]);
    }

    #[tokio::test]
    async fn openai_end_to_end_asks_for_usage() {
        let server = MockServer::start().await;
        Mock::given(method("POST")).and(path("/v1/chat/completions"))
            .and(body_partial_json(json!({"stream": true, "stream_options": {"include_usage": true}})))
            .respond_with(ResponseTemplate::new(200).set_body_raw(LMSTUDIO, "text/event-stream"))
            .mount(&server).await;
        let (r, text) = run(&ep(ProviderKind::Openai, &server), &CancellationToken::new()).await;
        let out = r.unwrap();
        assert!(text.starts_with("{\"name\""));
        assert_eq!(out.finish, Finish::Completed(Some("stop".into())));
        assert_eq!(out.usage.prompt_tokens, Some(98));
    }

    /// The stream has no end mark, as the server would go on: Kryn ends it.
    #[tokio::test]
    async fn a_model_that_repeats_itself_is_cut() {
        let server = MockServer::start().await;
        let line = json!({"message": {"role": "assistant", "content": "", "thinking": "Wait, the code looks right. "}, "done": false}).to_string() + "\n";
        Mock::given(method("POST")).and(path("/api/chat"))
            .respond_with(ResponseTemplate::new(200).set_body_raw(line.repeat(2000), "application/x-ndjson"))
            .mount(&server).await;
        let out = run(&ep(ProviderKind::Ollama, &server), &CancellationToken::new()).await.0.unwrap();
        assert_eq!((out.finish, out.tool_calls.len()), (Finish::Completed(Some(REPEATED.into())), 0));
    }

    #[tokio::test]
    async fn truncated_stream_is_an_error() {
        let server = MockServer::start().await;
        let partial = OLLAMA.lines().next().unwrap().to_owned() + "\n";
        Mock::given(method("POST")).and(path("/api/chat"))
            .respond_with(ResponseTemplate::new(200).set_body_raw(partial, "application/x-ndjson"))
            .mount(&server).await;
        let (r, text) = run(&ep(ProviderKind::Ollama, &server), &CancellationToken::new()).await;
        assert_eq!(text, "Hello", "partial text is still delivered");
        assert!(r.unwrap_err().to_string().contains("without an end mark"));
    }

    #[tokio::test]
    async fn http_error_is_reported_with_server_message() {
        let server = MockServer::start().await;
        Mock::given(method("POST")).and(path("/api/chat"))
            .respond_with(ResponseTemplate::new(404).set_body_json(json!({"error": "model \"m\" not found, try pulling it first"})))
            .mount(&server).await;
        let (r, _) = run(&ep(ProviderKind::Ollama, &server), &CancellationToken::new()).await;
        let e = r.unwrap_err().to_string();
        assert!(e.contains("HTTP 404") && e.contains("try pulling it first"), "{e}");
    }

    #[tokio::test]
    async fn cancel_returns_quickly() {
        let server = MockServer::start().await;
        Mock::given(method("POST")).and(path("/api/chat"))
            .respond_with(ResponseTemplate::new(200).set_body_raw(OLLAMA, "application/x-ndjson").set_delay(Duration::from_secs(20)))
            .mount(&server).await;
        let cancel = CancellationToken::new();
        let c2 = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(150)).await;
            c2.cancel();
        });
        let start = Instant::now();
        let (r, _) = run(&ep(ProviderKind::Ollama, &server), &cancel).await;
        assert_eq!(r.unwrap().finish, Finish::Cancelled);
        assert!(start.elapsed() < Duration::from_secs(3), "{:?}", start.elapsed());
    }
}
