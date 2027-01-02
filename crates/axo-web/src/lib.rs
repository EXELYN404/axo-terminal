//! axo-web: the embedded web chat.
//!
//! Assets are compiled into the binary with rust-embed, so `axo serve` is one
//! static file with no runtime asset directory and no Node build step.

use std::sync::Arc;

use anyhow::Result;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::sse::{Event, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use futures_util::stream::Stream;
use rust_embed::RustEmbed;
use serde::Deserialize;
use serde_json::json;
use tokio::sync::{mpsc, Mutex};

use axo_core::agent::{Agent, AgentEvent, Phase};
use axo_core::prompt::Platform;
use axo_core::Config;

#[derive(RustEmbed)]
#[folder = "../../assets/web/"]
struct Assets;

#[derive(Clone)]
pub struct AppState {
    agent: Arc<Mutex<Agent>>,
    token: String,
}

pub fn router(agent: Agent, token: String) -> Router {
    let state = AppState { agent: Arc::new(Mutex::new(agent)), token };
    Router::new()
        .route("/", get(index))
        .route("/assets/{*path}", get(asset))
        .route("/favicon.svg", get(asset))
        .route("/favicon.ico", get(asset))
        .route("/healthz", get(healthz))
        .route("/api/state", get(state_view))
        .route("/api/messages", get(messages))
        .route("/api/chat", post(chat))
        .route("/api/sessions", get(list_sessions).post(new_session))
        .route("/api/sessions/{id}", delete(remove_session))
        .route("/api/sessions/{id}/activate", post(activate_session))
        .with_state(state)
}

pub async fn serve(config: Config, bind: String) -> Result<()> {
    let agent = Agent::new(Arc::new(config.clone()), "main", Platform::Web)?;
    let app = router(agent, config.token.clone());
    let listener = tokio::net::TcpListener::bind(&bind).await?;
    println!("AXO AGENT web ready on http://{bind}");
    axum::serve(listener, app).await?;
    Ok(())
}

fn authorized(state: &AppState, headers: &HeaderMap, query_token: Option<&str>) -> bool {
    if state.token.is_empty() {
        return true;
    }
    if query_token == Some(state.token.as_str()) {
        return true;
    }
    if headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.trim_start_matches("Bearer ") == state.token)
        .unwrap_or(false)
    {
        return true;
    }
    headers
        .get(header::COOKIE)
        .and_then(|value| value.to_str().ok())
        .map(|cookies| cookies.split(';').any(|cookie| cookie.trim() == format!("axo_token={}", state.token)))
        .unwrap_or(false)
}

async fn index(State(state): State<AppState>, Query(query): Query<std::collections::HashMap<String, String>>) -> Response {
    let provided = query.get("token").map(|value| value.as_str());
    if !authorized(&state, &HeaderMap::new(), provided) {
        return (StatusCode::UNAUTHORIZED, "AXO AGENT: token required (?token=…)").into_response();
    }
    let Some(asset) = Assets::get("index.html") else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "index.html missing from the binary").into_response();
    };
    let mut response = ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], asset.data.to_vec()).into_response();
    if let Some(token) = provided.filter(|token| !token.is_empty()) {
        if let Ok(value) = HeaderValue::from_str(&format!(
            "axo_token={token}; Path=/; Max-Age=2592000; SameSite=Lax"
        )) {
            response.headers_mut().append(header::SET_COOKIE, value);
        }
    }
    response
}

async fn asset(State(state): State<AppState>, Path(path): Path<String>, headers: HeaderMap) -> Response {
    if !authorized(&state, &headers, None) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let path = path.trim_start_matches("assets/");
    let path = if path.is_empty() { "index.html" } else { path };
    match Assets::get(path) {
        Some(asset) => {
            let mime = mime_for(path);
            ([(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, "no-cache")], asset.data.to_vec()).into_response()
        }
        None => (StatusCode::NOT_FOUND, format!("asset {path} not found")).into_response(),
    }
}

fn mime_for(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or_default() {
        "css" => "text/css; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "webp" => "image/webp",
        "json" => "application/json",
        _ => "application/octet-stream",
    }
}

async fn healthz() -> impl IntoResponse {
    Json(json!({"ok": true, "version": env!("CARGO_PKG_VERSION")}))
}

async fn state_view(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !authorized(&state, &headers, None) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let agent = state.agent.lock().await;
    let sessions = match agent.store.lock() {
        Ok(store) => store.sessions().unwrap_or_default(),
        Err(_) => Vec::new(),
    };
    Json(json!({
        "model": agent.model,
        "provider": agent.provider,
        "session": agent.session_id(),
        "tools": agent.registry.names(),
        "platform": agent.platform.key(),
        "history": agent.history_len(),
        "sessions": sessions,
    }))
    .into_response()
}

async fn messages(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !authorized(&state, &headers, None) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let agent = state.agent.lock().await;
    let items: Vec<serde_json::Value> = agent
        .window()
        .iter()
        .filter(|message| message.role == "user" || message.role == "assistant")
        .filter_map(|message| {
            let content = message.content.clone().unwrap_or_default();
            if content.trim().is_empty() {
                return None;
            }
            Some(json!({"role": message.role, "content": content}))
        })
        .collect();
    Json(json!({"session": agent.session_id(), "messages": items})).into_response()
}

#[derive(Deserialize)]
struct ChatBody {
    message: String,
}

async fn chat(State(state): State<AppState>, headers: HeaderMap, Json(body): Json<ChatBody>) -> Response {
    if !authorized(&state, &headers, None) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let (tx, rx) = mpsc::channel::<AgentEvent>(256);
    let agent = Arc::clone(&state.agent);
    tokio::spawn(async move {
        let sender = tx.clone();
        let mut forward = |event: AgentEvent| {
            let _ = sender.try_send(event);
        };
        let mut guard = agent.lock().await;
        if let Err(error) = guard.run_turn(&body.message, &mut forward).await {
            let _ = tx.send(AgentEvent::new(Phase::Error).detail(error.to_string())).await;
        }
    });
    Sse::new(event_stream(rx)).keep_alive(axum::response::sse::KeepAlive::default()).into_response()
}

fn event_stream(rx: mpsc::Receiver<AgentEvent>) -> impl Stream<Item = Result<Event, std::convert::Infallible>> {
    futures_util::stream::unfold(rx, |mut rx| async move {
        let event = rx.recv().await?;
        let phase = match event.phase {
            Phase::Thinking => "thinking",
            Phase::Streaming => "streaming",
            Phase::Tool => "tool",
            Phase::Done => "done",
            Phase::Error => "error",
        };
        let payload = json!({
            "phase": phase,
            "text": event.text,
            "tool": event.tool,
            "detail": event.detail,
        });
        Some((Ok(Event::default().data(payload.to_string())), rx))
    })
}

#[derive(Deserialize)]
struct NewSessionBody {
    title: Option<String>,
}

async fn list_sessions(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !authorized(&state, &headers, None) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let agent = state.agent.lock().await;
    let sessions = match agent.store.lock() {
        Ok(store) => store.sessions().unwrap_or_default(),
        Err(_) => Vec::new(),
    };
    let active = agent.session_id().to_string();
    Json(json!({"active": active, "sessions": sessions})).into_response()
}

async fn new_session(State(state): State<AppState>, headers: HeaderMap, body: Option<Json<NewSessionBody>>) -> Response {
    if !authorized(&state, &headers, None) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let id = format!("s{}", chrono::Local::now().format("%Y%m%d%H%M%S"));
    let mut agent = state.agent.lock().await;
    if let Err(error) = agent.set_session(&id) {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }
    if let Some(title) = body.and_then(|Json(body)| body.title).filter(|title| !title.trim().is_empty()) {
        if let Ok(store) = agent.store.lock() {
            let _ = store.set_title(&id, title.trim());
        }
    }
    Json(json!({"session": id})).into_response()
}

async fn activate_session(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    if !authorized(&state, &headers, None) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let mut agent = state.agent.lock().await;
    match agent.set_session(&id) {
        Ok(()) => Json(json!({"session": id})).into_response(),
        Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    }
}

async fn remove_session(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    if !authorized(&state, &headers, None) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let agent = state.agent.lock().await;
    if agent.session_id() == id {
        return (StatusCode::CONFLICT, "cannot delete the active session").into_response();
    }
    let deleted = {
        let store = agent.store.lock();
        match store {
            Ok(store) => store.delete_session(&id).map(|_| ()),
            Err(_) => Err(anyhow::anyhow!("store busy")),
        }
    };
    drop(agent);
    match deleted {
        Ok(()) => Json(json!({"deleted": id})).into_response(),
        Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    }
}
