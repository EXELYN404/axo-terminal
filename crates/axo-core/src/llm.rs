//! Streaming chat-completions client (reqwest + tokio).
//!
//! One long-lived `reqwest::Client` (its own connection pool), one request per
//! turn, and a stream that is dropped the moment the consumer stops reading —
//! no task is left holding a chunk buffer, which is what keeps a 24-hour
//! process flat.

use std::pin::Pin;
use std::time::Duration;

use futures::{Stream, StreamExt};
use serde_json::{json, Value};

use crate::message::{ChatMessage, StreamDelta};

#[derive(Debug, thiserror::Error)]
pub enum LlmError {
    #[error("http: {0}")]
    Http(#[from] reqwest::Error),
    #[error("upstream status {status}: {body}")]
    Status { status: u16, body: String },
    #[error("protocol: {0}")]
    Protocol(String),
    #[error("timeout: no data from the provider for {0} seconds")]
    Stalled(u64),
}

#[derive(Debug, Clone)]
pub struct LlmConfig {
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub max_tokens: Option<u32>,
    pub temperature: Option<f32>,
    /// Sent as `stream_options.include_usage`; providers that reject it must
    /// leave it off.
    pub stream_usage: bool,
    /// How long the connection may stay silent before the turn fails. This is
    /// an idle budget, not a cap on the whole request: a long prompt or a long
    /// answer is fine as long as bytes keep arriving.
    pub timeout_secs: u64,
}

impl LlmConfig {
    pub fn new(
        base_url: impl Into<String>,
        api_key: impl Into<String>,
        model: impl Into<String>,
    ) -> Self {
        Self {
            base_url: base_url.into(),
            api_key: api_key.into(),
            model: model.into(),
            max_tokens: None,
            temperature: None,
            stream_usage: false,
            timeout_secs: 600,
        }
    }

    pub fn chat_completions_url(&self) -> String {
        let base = self.base_url.trim_end_matches('/');
        if base.ends_with("/chat/completions") {
            base.to_string()
        } else {
            format!("{base}/chat/completions")
        }
    }
}

#[derive(Clone)]
pub struct LlmClient {
    http: reqwest::Client,
    /// Swapped in place when the user picks another model in the UI, so every
    /// holder of this client (agent, media tools, sub-agents) follows along.
    config: std::sync::Arc<std::sync::RwLock<LlmConfig>>,
}

pub type DeltaStream = Pin<Box<dyn Stream<Item = Result<StreamDelta, LlmError>> + Send>>;

impl LlmClient {
    pub fn new(config: LlmConfig) -> Result<Self, LlmError> {
        // Deliberately no total request timeout: reqwest's `.timeout()` also
        // covers the response body, which cut off a slow prompt or a long
        // answer mid-stream. Silence is guarded per read instead.
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(20))
            .pool_max_idle_per_host(2)
            .tcp_keepalive(Duration::from_secs(60))
            .build()?;
        Ok(Self {
            http,
            config: std::sync::Arc::new(std::sync::RwLock::new(config)),
        })
    }

    pub fn config(&self) -> LlmConfig {
        self.config.read().expect("llm config lock").clone()
    }

    /// Points this client at another model, optionally another endpoint.
    pub fn set_model(&self, model: impl Into<String>, base_url: impl Into<String>) {
        let mut config = self.config.write().expect("llm config lock");
        config.model = model.into();
        config.base_url = base_url.into();
    }

    pub fn set_api_key(&self, api_key: impl Into<String>) {
        self.config.write().expect("llm config lock").api_key = api_key.into();
    }

    pub fn request_body(&self, messages: &[ChatMessage], tools: &[Value]) -> Value {
        let config = self.config();
        let mut body = json!({
            "model": config.model,
            "messages": messages,
            "stream": true,
        });
        if !tools.is_empty() {
            body["tools"] = json!(tools);
            body["tool_choice"] = json!("auto");
        }
        if let Some(max_tokens) = config.max_tokens {
            body["max_tokens"] = json!(max_tokens);
        }
        if let Some(temperature) = config.temperature {
            body["temperature"] = json!(temperature);
        }
        if config.stream_usage {
            body["stream_options"] = json!({ "include_usage": true });
        }
        body
    }

    /// Opens the SSE stream. The returned stream owns the response body, so
    /// dropping it cancels the request and frees the connection.
    pub async fn stream_chat(
        &self,
        messages: &[ChatMessage],
        tools: &[Value],
    ) -> Result<DeltaStream, LlmError> {
        let body = self.request_body(messages, tools);
        let config = self.config();
        let idle = Duration::from_secs(config.timeout_secs.max(1));
        let response = tokio::time::timeout(
            idle,
            self.http
                .post(config.chat_completions_url())
                .bearer_auth(&config.api_key)
                .header("accept", "text/event-stream")
                .json(&body)
                .send(),
        )
        .await
        .map_err(|_| LlmError::Stalled(idle.as_secs()))??;

        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            return Err(LlmError::Status {
                status: status.as_u16(),
                body,
            });
        }

        // A 200 with a plain body used to look like an empty answer: the stream
        // ended before any frame arrived and the turn "succeeded" with nothing.
        // Surfacing the body makes a wrong URL or a proxy page visible.
        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
            .to_string();
        if !content_type.contains("text/event-stream") {
            let body = response.text().await.unwrap_or_default();
            let excerpt: String = body.chars().take(200).collect();
            return Err(LlmError::Protocol(format!(
                "expected an event stream, got {content_type:?}: {excerpt}"
            )));
        }

        let bytes = response.bytes_stream();
        let state = SseState {
            bytes: Box::pin(bytes),
            buffer: Vec::new(),
            done: false,
        };

        type Batch = Vec<Result<StreamDelta, LlmError>>;
        let batches = futures::stream::unfold(state, move |mut state| async move {
            if state.done {
                return None;
            }
            loop {
                // Drain everything already buffered before reading more bytes.
                if let Some(frame) = state.take_frame() {
                    match parse_frame(&frame) {
                        Ok(Some(deltas)) => {
                            return Some((deltas.into_iter().map(Ok).collect::<Batch>(), state))
                        }
                        Ok(None) => continue,
                        Err(err) => {
                            state.done = true;
                            return Some((vec![Err(err)], state));
                        }
                    }
                }
                let next = tokio::time::timeout(idle, state.bytes.next()).await;
                match next {
                    Err(_) => {
                        state.done = true;
                        return Some((vec![Err(LlmError::Stalled(idle.as_secs()))], state));
                    }
                    Ok(Some(Ok(chunk))) => {
                        // Bytes, not text: a provider may end a TCP chunk in the
                        // middle of a multi-byte character.
                        state.buffer.extend_from_slice(&chunk);
                    }
                    Ok(Some(Err(err))) => {
                        state.done = true;
                        return Some((vec![Err(LlmError::Http(err))], state));
                    }
                    Ok(None) => {
                        state.done = true;
                        let frame = String::from_utf8_lossy(&state.buffer).trim().to_string();
                        if frame.is_empty() {
                            return None;
                        }
                        return match parse_frame(&frame) {
                            Ok(Some(deltas)) => {
                                Some((deltas.into_iter().map(Ok).collect::<Batch>(), state))
                            }
                            Ok(None) => None,
                            Err(err) => Some((vec![Err(err)], state)),
                        };
                    }
                }
            }
        });

        Ok(Box::pin(batches.flat_map(futures::stream::iter)))
    }
}

struct SseState {
    bytes: Pin<Box<dyn Stream<Item = Result<bytes::Bytes, reqwest::Error>> + Send>>,
    buffer: Vec<u8>,
    done: bool,
}

impl SseState {
    /// Splits one complete frame off the buffer.
    ///
    /// Frames are separated by a blank line, which SSE allows as either `\n\n`
    /// or `\r\n\r\n`. Decoding happens per frame, so a multi-byte character
    /// split across network chunks is never mangled.
    fn take_frame(&mut self) -> Option<String> {
        let (idx, skip) = frame_boundary(&self.buffer)?;
        let frame = String::from_utf8_lossy(&self.buffer[..idx]).into_owned();
        self.buffer.drain(..idx + skip);
        Some(frame)
    }
}

/// Position and length of the first blank-line separator.
fn frame_boundary(buffer: &[u8]) -> Option<(usize, usize)> {
    let lf = find(buffer, b"\n\n").map(|idx| (idx, 2));
    let crlf = find(buffer, b"\r\n\r\n").map(|idx| (idx, 4));
    match (lf, crlf) {
        (Some(a), Some(b)) => Some(if a.0 <= b.0 { a } else { b }),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// Parses one SSE frame. `Ok(None)` means keep-alive/comment with no deltas.
pub fn parse_frame(frame: &str) -> Result<Option<Vec<StreamDelta>>, LlmError> {
    let mut deltas = Vec::new();
    for line in frame.lines() {
        let line = line.trim_start();
        let Some(payload) = line.strip_prefix("data:") else {
            continue; // ": keep-alive" comments and event: lines
        };
        let payload = payload.trim();
        if payload == "[DONE]" {
            return Ok(Some(deltas));
        }
        if payload.is_empty() {
            continue;
        }
        let value: Value = serde_json::from_str(payload)
            .map_err(|err| LlmError::Protocol(format!("bad sse json: {err}")))?;
        if let Some(message) = value.get("error") {
            return Err(LlmError::Protocol(format!("provider error: {message}")));
        }
        let Some(choice) = value.get("choices").and_then(|c| c.get(0)) else {
            continue; // usage-only chunk
        };
        if let Some(delta) = choice.get("delta") {
            if let Some(text) = delta.get("content").and_then(Value::as_str) {
                if !text.is_empty() {
                    deltas.push(StreamDelta::Content(text.to_string()));
                }
            }
            let reasoning = delta
                .get("reasoning_content")
                .or_else(|| delta.get("reasoning"))
                .and_then(Value::as_str);
            if let Some(text) = reasoning {
                if !text.is_empty() {
                    deltas.push(StreamDelta::Reasoning(text.to_string()));
                }
            }
            if let Some(calls) = delta.get("tool_calls").and_then(Value::as_array) {
                for call in calls {
                    let index = call.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                    let function = call.get("function");
                    deltas.push(StreamDelta::ToolCall {
                        index,
                        id: call.get("id").and_then(Value::as_str).map(str::to_string),
                        name: function
                            .and_then(|f| f.get("name"))
                            .and_then(Value::as_str)
                            .map(str::to_string),
                        arguments: function
                            .and_then(|f| f.get("arguments"))
                            .and_then(Value::as_str)
                            .map(str::to_string),
                    });
                }
            }
        }
        if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str) {
            deltas.push(StreamDelta::Finish(reason.to_string()));
        }
    }
    if deltas.is_empty() {
        Ok(None)
    } else {
        Ok(Some(deltas))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_text_and_tool_deltas() {
        let frame = concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"Hel\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"lo\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",",
            "\"function\":{\"name\":\"terminal\",\"arguments\":\"{\\\"comm\"}}]}}]}\n\n"
        );
        let deltas = parse_frame(frame).unwrap().unwrap();
        assert_eq!(deltas[0], StreamDelta::Content("Hel".into()));
        assert!(matches!(deltas[2], StreamDelta::ToolCall { index: 0, .. }));
    }

    #[test]
    fn ignore_keepalives_and_usage_chunks() {
        assert!(parse_frame(": ping").unwrap().is_none());
        assert!(
            parse_frame("data: {\"choices\":[],\"usage\":{\"total_tokens\":3}}")
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn surfaces_provider_errors() {
        let err = parse_frame("data: {\"error\":{\"message\":\"no quota\"}}").unwrap_err();
        assert!(matches!(err, LlmError::Protocol(_)));
    }

    #[test]
    fn body_carries_schemas_untouched() {
        let client =
            LlmClient::new(LlmConfig::new("https://api.example.com/v1", "k", "m")).unwrap();
        let tools = crate::contract::tools_payload(&["terminal"]);
        let body = client.request_body(&[ChatMessage::user("hi")], &tools);
        assert_eq!(body["stream"], json!(true));
        assert_eq!(body["tool_choice"], json!("auto"));
        assert_eq!(body["tools"][0]["function"]["name"], json!("terminal"));
        assert_eq!(body["messages"][0]["role"], json!("user"));
    }

    #[test]
    fn url_normalisation() {
        let cfg = LlmConfig::new("https://api.example.com/v1/", "k", "m");
        assert_eq!(
            cfg.chat_completions_url(),
            "https://api.example.com/v1/chat/completions"
        );
        let cfg = LlmConfig::new("https://api.example.com/v1/chat/completions", "k", "m");
        assert_eq!(
            cfg.chat_completions_url(),
            "https://api.example.com/v1/chat/completions"
        );
    }
}
