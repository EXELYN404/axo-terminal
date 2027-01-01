//! An OpenAI-compatible surface in front of the in-process engine.
//!
//! Everything above this file already speaks `/v1/chat/completions` — the agent
//! loop, the SSE parser, the web UI, the cancel path. Serving that shape locally
//! keeps one code path for remote and local models instead of a second, subtly
//! different one.

use std::convert::Infallible;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use axum::extract::State;
use axum::response::sse::{Event, Sse};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};
use tokio_stream::wrappers::ReceiverStream;

use crate::engine::{ChatMessage, GenerateOptions, Model, Stats};

struct Shared {
    model: Mutex<Model>,
    model_id: String,
    sequence: AtomicU64,
}

pub struct LocalServer {
    pub base_url: String,
    pub model_id: String,
    pub addr: std::net::SocketAddr,
    shutdown: tokio::sync::oneshot::Sender<()>,
}

impl LocalServer {
    /// Stops accepting work and releases the listener.
    pub fn stop(self) {
        let _ = self.shutdown.send(());
    }
}

/// Binds the loopback listener first so the caller can report the real port,
/// then serves in the background.
pub async fn start(model: Model, model_id: String, port: u16) -> Result<LocalServer> {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port))
        .await
        .with_context(|| format!("bind 127.0.0.1:{port}"))?;
    let addr = listener.local_addr()?;

    let shared = Arc::new(Shared {
        model: Mutex::new(model),
        model_id: model_id.clone(),
        sequence: AtomicU64::new(0),
    });

    let router = Router::new()
        .route("/v1/models", get(models))
        .route("/v1/chat/completions", post(chat))
        .route("/healthz", get(|| async { "ok" }))
        .with_state(shared);

    let (shutdown, shutdown_rx) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        let _ = axum::serve(listener, router)
            .with_graceful_shutdown(async {
                let _ = shutdown_rx.await;
            })
            .await;
    });

    Ok(LocalServer {
        base_url: format!("http://{addr}/v1"),
        model_id,
        addr,
        shutdown,
    })
}

async fn models(State(shared): State<Arc<Shared>>) -> Json<Value> {
    Json(json!({
        "object": "list",
        "data": [{ "id": shared.model_id, "object": "model", "owned_by": "local" }],
    }))
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

/// Message content is a string in most clients and an array of parts in the
/// web UI; both have to reach the model as text.
fn text_of(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|part| {
                part.get("text")
                    .and_then(Value::as_str)
                    .map(|text| text.to_string())
            })
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn messages_of(body: &Value) -> Vec<ChatMessage> {
    body.get("messages")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let role = item.get("role")?.as_str()?;
                    let content = text_of(item.get("content")?);
                    // Tool results and empty system turns only add noise to a
                    // 0.5B model, so they are dropped rather than faked.
                    if content.trim().is_empty() {
                        return None;
                    }
                    Some(ChatMessage {
                        role: role.to_string(),
                        content,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn options_of(body: &Value) -> GenerateOptions {
    let mut options = GenerateOptions::default();
    if let Some(max) = body.get("max_tokens").and_then(Value::as_u64) {
        options.max_tokens = max.clamp(1, 4096) as usize;
    }
    if let Some(temperature) = body.get("temperature").and_then(Value::as_f64) {
        options.temperature = (temperature > 0.0).then_some(temperature);
    }
    if let Some(top_p) = body.get("top_p").and_then(Value::as_f64) {
        options.top_p = (top_p > 0.0 && top_p < 1.0).then_some(top_p);
    }
    options
}

fn usage(stats: &Stats) -> Value {
    json!({
        "prompt_tokens": stats.prompt_tokens,
        "completion_tokens": stats.completion_tokens,
        "total_tokens": stats.prompt_tokens + stats.completion_tokens,
    })
}

async fn chat(State(shared): State<Arc<Shared>>, Json(body): Json<Value>) -> impl IntoResponse {
    let messages = messages_of(&body);
    let options = options_of(&body);
    let stream = body.get("stream").and_then(Value::as_bool).unwrap_or(false);
    let include_usage = body
        .get("stream_options")
        .and_then(|options| options.get("include_usage"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let id = format!(
        "chatcmpl-local-{}",
        shared.sequence.fetch_add(1, Ordering::Relaxed)
    );

    if messages.is_empty() {
        let error = json!({ "error": { "message": "messages kosong", "type": "invalid_request" } });
        return axum::response::Response::builder()
            .status(400)
            .header("content-type", "application/json")
            .body(axum::body::Body::from(error.to_string()))
            .unwrap();
    }

    if !stream {
        let shared_for_task = shared.clone();
        let reply = tokio::task::spawn_blocking(move || {
            let mut model = shared_for_task.model.lock().expect("model lock");
            let mut text = String::new();
            let cancelled = AtomicBool::new(false);
            let stats =
                model.generate(&messages, &options, |delta| text.push_str(delta), &|| {
                    cancelled.load(Ordering::Relaxed)
                })?;
            Ok::<_, anyhow::Error>((text, stats))
        })
        .await;

        let payload = match reply {
            Ok(Ok((text, stats))) => json!({
                "id": id,
                "object": "chat.completion",
                "created": now(),
                "model": shared.model_id,
                "choices": [{
                    "index": 0,
                    "message": { "role": "assistant", "content": text },
                    "finish_reason": "stop",
                }],
                "usage": usage(&stats),
            }),
            Ok(Err(err)) => {
                json!({ "error": { "message": err.to_string(), "type": "engine_error" } })
            }
            Err(err) => json!({ "error": { "message": err.to_string(), "type": "engine_error" } }),
        };
        return Json(payload).into_response();
    }

    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Event, Infallible>>(64);
    let shared_for_task = shared.clone();
    let model_id = shared.model_id.clone();
    let stream_id = id.clone();

    tokio::task::spawn_blocking(move || {
        let mut model = shared_for_task.model.lock().expect("model lock");
        let created = now();
        let emit = |delta: Value, finish: Option<&str>| -> bool {
            let frame = json!({
                "id": stream_id,
                "object": "chat.completion.chunk",
                "created": created,
                "model": model_id,
                "choices": [{ "index": 0, "delta": delta, "finish_reason": finish }],
            });
            tx.blocking_send(Ok(Event::default().data(frame.to_string())))
                .is_ok()
        };

        // A dropped receiver means the client hung up: stop generating instead
        // of burning CPU on a reply nobody will read.
        if !emit(json!({ "role": "assistant", "content": "" }), None) {
            return;
        }

        let closed = AtomicBool::new(false);
        let stats = model.generate(
            &messages,
            &options,
            |text| {
                if !closed.load(Ordering::Relaxed) && !emit(json!({ "content": text }), None) {
                    closed.store(true, Ordering::Relaxed);
                }
            },
            &|| closed.load(Ordering::Relaxed),
        );

        match stats {
            Ok(stats) => {
                let _ = emit(json!({}), Some("stop"));
                if include_usage {
                    let frame = json!({ "choices": [], "usage": usage(&stats) });
                    let _ = tx.blocking_send(Ok(Event::default().data(frame.to_string())));
                }
                let _ = tx.blocking_send(Ok(Event::default().data("[DONE]")));
            }
            Err(err) => {
                let frame =
                    json!({ "error": { "message": err.to_string(), "type": "engine_error" } });
                let _ = tx.blocking_send(Ok(Event::default().data(frame.to_string())));
                let _ = tx.blocking_send(Ok(Event::default().data("[DONE]")));
            }
        }
    });

    Sse::new(ReceiverStream::new(rx)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn string_and_array_content_both_become_text() {
        assert_eq!(text_of(&json!("halo")), "halo");
        assert_eq!(
            text_of(&json!([{ "type": "text", "text": "a" }, { "type": "text", "text": "b" }])),
            "a\nb"
        );
    }

    #[test]
    fn tool_results_and_empty_turns_are_dropped() {
        let body = json!({ "messages": [
            { "role": "system", "content": "  " },
            { "role": "user", "content": "satu" },
            { "role": "tool", "content": "" },
        ]});
        let messages = messages_of(&body);
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].content, "satu");
    }

    #[test]
    fn sampling_defaults_survive_odd_parameters() {
        let options = options_of(&json!({ "temperature": 0, "top_p": 2.0, "max_tokens": 99999 }));
        assert!(options.temperature.is_none());
        assert!(options.top_p.is_none());
        assert_eq!(options.max_tokens, 4096);
    }
}
