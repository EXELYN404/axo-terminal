//! OpenAI-compatible chat completions with SSE streaming.
//!
//! Wire format kept exactly as providers expect: `role`, `content`,
//! `tool_calls`, `tool_call_id` are the protocol field names and must not be
//! renamed — the model's tool calling depends on them.

use anyhow::{anyhow, Context, Result};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Message {
    pub role: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCall>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

impl Message {
    pub fn system(text: impl Into<String>) -> Self {
        Self { role: "system".into(), content: Some(text.into()), ..Default::default() }
    }

    pub fn user(text: impl Into<String>) -> Self {
        Self { role: "user".into(), content: Some(text.into()), ..Default::default() }
    }

    pub fn assistant(text: impl Into<String>) -> Self {
        Self { role: "assistant".into(), content: Some(text.into()), ..Default::default() }
    }

    pub fn assistant_tool_calls(calls: Vec<ToolCall>, text: Option<String>) -> Self {
        Self { role: "assistant".into(), content: text, tool_calls: Some(calls), ..Default::default() }
    }

    pub fn tool_result(tool_call_id: impl Into<String>, name: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            role: "tool".into(),
            content: Some(content.into()),
            tool_call_id: Some(tool_call_id.into()),
            name: Some(name.into()),
            ..Default::default()
        }
    }

    /// Rough token estimate used by the context budget: ~4 characters per token.
    pub fn approx_tokens(&self) -> usize {
        let mut chars = self.content.as_ref().map(|c| c.chars().count()).unwrap_or(0);
        if let Some(calls) = &self.tool_calls {
            for call in calls {
                chars += call.function.name.chars().count() + call.function.arguments.chars().count() + 8;
            }
        }
        chars / 4 + 4
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolCall {
    #[serde(default)]
    pub id: String,
    #[serde(rename = "type", default = "function_type")]
    pub kind: String,
    pub function: FunctionCall,
}

fn function_type() -> String {
    "function".to_string()
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct FunctionCall {
    pub name: String,
    /// Raw JSON string exactly as the model produced it.
    pub arguments: String,
}

impl ToolCall {
    pub fn arguments_value(&self) -> Value {
        serde_json::from_str(&self.function.arguments).unwrap_or(Value::Null)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Usage {
    #[serde(default)]
    pub input_tokens: u64,
    #[serde(default)]
    pub output_tokens: u64,
}

#[derive(Clone, Debug)]
pub enum Delta {
    Text(String),
    Reasoning(String),
    /// Incremental tool call fragment; `index` groups fragments of one call.
    ToolCall { index: usize, id: Option<String>, name: Option<String>, arguments: String },
    Usage(Usage),
    Done,
}

#[derive(Clone, Debug, Default)]
pub struct Completion {
    pub content: String,
    pub tool_calls: Vec<ToolCall>,
    pub usage: Usage,
    pub finish_reason: Option<String>,
}

/// One OpenAI-compatible endpoint.
#[derive(Clone, Debug)]
pub struct Endpoint {
    pub label: String,
    pub base_url: String,
    pub api_key: Option<String>,
    pub model: String,
    /// Per-endpoint request headers. Free gateways fingerprint their callers
    /// (Cloudflare challenges a bare tool User-Agent), so the router sets a
    /// browser-shaped identity here instead of relying on the client default.
    pub headers: Vec<(String, String)>,
}

impl Endpoint {
    pub fn chat_url(&self) -> String {
        format!("{}/chat/completions", self.base_url.trim_end_matches('/'))
    }
}

pub struct ChatRequest {
    pub messages: Vec<Message>,
    pub tools: Vec<Value>,
    pub temperature: f32,
    pub max_tokens: u32,
}

impl ChatRequest {
    pub fn body(&self, model: &str) -> Value {
        let mut body = json!({
            "model": model,
            "messages": self.messages,
            "temperature": self.temperature,
            "stream": true,
            "stream_options": { "include_usage": true },
        });
        if !self.tools.is_empty() {
            body["tools"] = Value::Array(self.tools.clone());
            body["tool_choice"] = json!("auto");
        }
        if self.max_tokens > 0 {
            body["max_tokens"] = json!(self.max_tokens);
        }
        body
    }
}

pub fn http_client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        // No whole-request timeout: a long answer legitimately outlives any
        // fixed bound. Connection setup and per-read stalls are bounded instead.
        .connect_timeout(std::time::Duration::from_secs(20))
        .pool_idle_timeout(std::time::Duration::from_secs(90))
        .user_agent(concat!("axo/", env!("CARGO_PKG_VERSION")))
        .build()
        .context("build http client")
}

/// Split an SSE byte buffer into complete frames, returning the leftover.
fn take_frames(buffer: &mut Vec<u8>) -> Vec<String> {
    let mut frames = Vec::new();
    loop {
        let lf = find(&buffer[..], b"\n\n");
        let crlf = find(&buffer[..], b"\r\n\r\n");
        let (pos, len) = match (lf, crlf) {
            (Some(a), Some(b)) if a <= b => (a, 2),
            (Some(a), None) => (a, 2),
            (_, Some(b)) => (b, 4),
            (None, None) => break,
        };
        let frame = String::from_utf8_lossy(&buffer[..pos]).to_string();
        buffer.drain(..pos + len);
        frames.push(frame);
    }
    frames
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

struct PartialCall {
    id: String,
    name: String,
    arguments: String,
}

/// Message the agent loop reports when the user pressed stop.
pub const CANCELLED: &str = "cancelled by the user";

/// True when a stop was requested for this turn.
pub fn cancelled(cancel: Option<&std::sync::atomic::AtomicBool>) -> bool {
    cancel
        .map(|flag| flag.load(std::sync::atomic::Ordering::Relaxed))
        .unwrap_or(false)
}

/// Stream one chat completion. `on_delta` sees text, reasoning and tool-call
/// fragments as they arrive so the UI can animate; the returned `Completion`
/// carries the assembled result.
pub async fn stream_chat(
    client: &reqwest::Client,
    endpoint: &Endpoint,
    request: &ChatRequest,
    on_delta: &mut (dyn FnMut(Delta) + Send),
    cancel: Option<&std::sync::atomic::AtomicBool>,
) -> Result<Completion> {
    let body = request.body(&endpoint.model);
    let mut req = client.post(endpoint.chat_url()).json(&body);
    for (name, value) in &endpoint.headers {
        req = req.header(name.as_str(), value.as_str());
    }
    if let Some(key) = endpoint.api_key.as_deref().filter(|k| !k.is_empty()) {
        req = req.bearer_auth(key);
    }
    let response = req.send().await.context("send chat request")?;
    let status = response.status();
    if !status.is_success() {
        // The router benches an endpoint for exactly as long as the upstream
        // asked, so the delay has to survive into the error message.
        let retry_after = response
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|value| value.to_str().ok())
            .map(|value| value.trim().to_string());
        let text = response.text().await.unwrap_or_default();
        let hint = retry_after
            .map(|value| format!(" retry_after={value}"))
            .unwrap_or_default();
        return Err(anyhow!("HTTP {}{}: {}", status.as_u16(), hint, snippet(&text, 400)));
    }

    let mut stream = response.bytes_stream();
    let mut buffer: Vec<u8> = Vec::new();
    let mut completion = Completion::default();
    let mut partials: Vec<PartialCall> = Vec::new();
    let stall = std::time::Duration::from_secs(
        std::env::var("AXO_STREAM_STALL_SECS").ok().and_then(|v| v.parse().ok()).unwrap_or(120),
    );

    loop {
        if cancelled(cancel) {
            return Err(anyhow!(CANCELLED));
        }
        let chunk = match tokio::time::timeout(stall, stream.next()).await {
            Err(_) => return Err(anyhow!("stream stalled for {}s", stall.as_secs())),
            Ok(None) => break,
            Ok(Some(item)) => item.context("read stream chunk")?,
        };
        buffer.extend_from_slice(&chunk);
        for frame in take_frames(&mut buffer) {
            for line in frame.lines() {
                let line = line.trim();
                let Some(payload) = line.strip_prefix("data:") else { continue };
                let payload = payload.trim();
                if payload == "[DONE]" {
                    on_delta(Delta::Done);
                    continue;
                }
                let Ok(value) = serde_json::from_str::<Value>(payload) else { continue };
                apply_chunk(&value, &mut completion, &mut partials, on_delta);
            }
        }
    }

    // Some providers end the body without a blank line: flush what is left.
    for frame in take_frames(&mut { let mut v = buffer.clone(); v.push(b'\n'); v.push(b'\n'); v }) {
        for line in frame.lines() {
            let Some(payload) = line.trim().strip_prefix("data:") else { continue };
            if let Ok(value) = serde_json::from_str::<Value>(payload.trim()) {
                apply_chunk(&value, &mut completion, &mut partials, on_delta);
            }
        }
    }

    completion.tool_calls = partials
        .into_iter()
        .filter(|call| !call.name.is_empty())
        .map(|call| ToolCall {
            id: if call.id.is_empty() { format!("call_{}", call.name) } else { call.id },
            kind: "function".to_string(),
            function: FunctionCall { name: call.name, arguments: call.arguments },
        })
        .collect();
    Ok(completion)
}

fn apply_chunk(
    value: &Value,
    completion: &mut Completion,
    partials: &mut Vec<PartialCall>,
    on_delta: &mut (dyn FnMut(Delta) + Send),
) {
    if let Some(usage) = value.get("usage").filter(|u| !u.is_null()) {
        completion.usage = Usage {
            input_tokens: usage.get("prompt_tokens").and_then(|v| v.as_u64()).unwrap_or(0),
            output_tokens: usage.get("completion_tokens").and_then(|v| v.as_u64()).unwrap_or(0),
        };
        on_delta(Delta::Usage(completion.usage.clone()));
    }
    let Some(choice) = value.get("choices").and_then(|c| c.get(0)) else { return };
    if let Some(reason) = choice.get("finish_reason").and_then(|v| v.as_str()) {
        completion.finish_reason = Some(reason.to_string());
    }
    let Some(delta) = choice.get("delta") else { return };

    if let Some(text) = delta.get("content").and_then(|v| v.as_str()).filter(|t| !t.is_empty()) {
        completion.content.push_str(text);
        on_delta(Delta::Text(text.to_string()));
    }
    if let Some(reasoning) = delta
        .get("reasoning_content")
        .or_else(|| delta.get("reasoning"))
        .and_then(|v| v.as_str())
        .filter(|t| !t.is_empty())
    {
        on_delta(Delta::Reasoning(reasoning.to_string()));
    }
    let Some(calls) = delta.get("tool_calls").and_then(|v| v.as_array()) else { return };
    for (position, call) in calls.iter().enumerate() {
        let index = call.get("index").and_then(|v| v.as_u64()).map(|v| v as usize).unwrap_or(position);
        while partials.len() <= index {
            partials.push(PartialCall { id: String::new(), name: String::new(), arguments: String::new() });
        }
        let slot = &mut partials[index];
        if let Some(id) = call.get("id").and_then(|v| v.as_str()) {
            if !id.is_empty() {
                slot.id = id.to_string();
            }
        }
        if let Some(function) = call.get("function") {
            if let Some(name) = function.get("name").and_then(|v| v.as_str()) {
                if !name.is_empty() && slot.name.is_empty() {
                    slot.name = name.to_string();
                }
            }
            if let Some(arguments) = function.get("arguments").and_then(|v| v.as_str()) {
                slot.arguments.push_str(arguments);
                on_delta(Delta::ToolCall {
                    index,
                    id: Some(slot.id.clone()).filter(|s| !s.is_empty()),
                    name: Some(slot.name.clone()).filter(|s| !s.is_empty()),
                    arguments: arguments.to_string(),
                });
            }
        }
    }
}

pub fn snippet(text: &str, limit: usize) -> String {
    let cleaned = text.replace('\n', " ");
    if cleaned.chars().count() <= limit {
        return cleaned;
    }
    let mut out: String = cleaned.chars().take(limit).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_split_on_both_newline_styles() {
        let mut buffer = b"data: one\n\ndata: two\r\n\r\npartial".to_vec();
        let frames = take_frames(&mut buffer);
        assert_eq!(frames, vec!["data: one".to_string(), "data: two".to_string()]);
        assert_eq!(buffer, b"partial".to_vec());
    }

    #[test]
    fn tool_call_fragments_accumulate_by_index() {
        let mut completion = Completion::default();
        let mut partials = Vec::new();
        let mut seen = 0;
        let mut sink = |_delta: Delta| seen += 1;
        let first: Value = serde_json::from_str(
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","function":{"name":"terminal","arguments":"{\"comm"}}]}}]}"#,
        )
        .unwrap();
        let second: Value = serde_json::from_str(
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"and\":\"ls\"}"}}]},"finish_reason":"tool_calls"}]}"#,
        )
        .unwrap();
        apply_chunk(&first, &mut completion, &mut partials, &mut sink);
        apply_chunk(&second, &mut completion, &mut partials, &mut sink);
        assert_eq!(seen, 2);
        assert_eq!(partials[0].name, "terminal");
        assert_eq!(partials[0].arguments, "{\"command\":\"ls\"}");
        assert_eq!(completion.finish_reason.as_deref(), Some("tool_calls"));
    }

    #[test]
    fn usage_is_read_from_the_trailing_chunk() {
        let mut completion = Completion::default();
        let mut partials = Vec::new();
        let mut sink = |_delta: Delta| {};
        let value: Value =
            serde_json::from_str(r#"{"choices":[],"usage":{"prompt_tokens":120,"completion_tokens":7}}"#).unwrap();
        apply_chunk(&value, &mut completion, &mut partials, &mut sink);
        assert_eq!(completion.usage.input_tokens, 120);
        assert_eq!(completion.usage.output_tokens, 7);
    }
}
