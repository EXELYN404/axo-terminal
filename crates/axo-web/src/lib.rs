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
use axo_core::memory::Target;
use axo_core::Config;

#[derive(RustEmbed)]
#[folder = "../../assets/web/"]
struct Assets;

#[derive(Clone)]
pub struct AppState {
    agent: Arc<Mutex<Agent>>,
    token: String,
    /// Held outside the agent lock: a turn holds that lock for its whole
    /// duration, so a stop that needed it could never arrive in time.
    cancel: Arc<std::sync::atomic::AtomicBool>,
}

pub fn router(agent: Agent, token: String) -> Router {
    let cancel = agent.cancel_handle();
    let state = AppState { agent: Arc::new(Mutex::new(agent)), token, cancel };
    Router::new()
        .route("/", get(index))
        .route("/assets/{*path}", get(asset))
        .route("/favicon.svg", get(favicon))
        .route("/favicon.ico", get(favicon))
        .route("/brand/axo-plush.png", get(plush))
        .route("/healthz", get(healthz))
        .route("/api/state", get(state_view))
        .route("/api/messages", get(messages))
        .route("/api/chat", post(chat))
        .route("/api/sessions", get(list_sessions).post(new_session))
        .route("/api/sessions/{id}", delete(remove_session).patch(rename_session))
        .route("/api/sessions/{id}/export", get(export_session))
        .route("/api/sessions/{id}/activate", post(activate_session))
        .route("/api/stop", post(stop))
        .route("/api/memory", get(read_memory).put(write_memory))
        .route("/api/skills", get(list_skills))
        .route("/api/skills/{name}", get(read_skill))
        .route("/api/todos", get(read_todos))
        .route("/api/tools", get(list_tools))
        .route("/api/models", get(list_models).post(select_model))
        .route("/api/search", get(search_sessions))
        .route("/api/settings", get(read_settings).put(write_settings))
        .route("/api/soul", get(read_soul).put(write_soul))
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

/// `companion-avatar.css` draws the plush body from `/brand/axo-plush.png`,
/// the same path Axo serves it on.
async fn plush() -> Response {
    match Assets::get("brand/axo-plush.png") {
        Some(asset) => (
            [(header::CONTENT_TYPE, "image/png"), (header::CACHE_CONTROL, "max-age=86400")],
            asset.data.to_vec(),
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn favicon() -> Response {
    match Assets::get("axo-favicon.png") {
        Some(asset) => (
            [(header::CONTENT_TYPE, "image/png"), (header::CACHE_CONTROL, "max-age=86400")],
            asset.data.to_vec(),
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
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
    let (input_tokens, output_tokens) = agent.usage();
    let context_used: usize = agent
        .window()
        .iter()
        .map(|message| message.content.as_deref().unwrap_or_default().chars().count() / 4)
        .sum();
    Json(json!({
        "model": agent.model,
        "provider": agent.provider,
        "session": agent.session_id(),
        "tools": agent.registry.names(),
        "platform": agent.platform.key(),
        "history": agent.history_len(),
        "sessions": sessions,
        "usage": {"input": input_tokens, "output": output_tokens},
        "context": {"used": context_used, "limit": agent.config.context_window},
        "workspace": agent.config.workspace_display(),
        "home": agent.config.home_display(),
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
        .filter(|message| {
            message.role == "user" || message.role == "assistant" || message.role == "tool"
        })
        .filter_map(|message| {
            let content = message.content.clone().unwrap_or_default();
            if content.trim().is_empty() {
                return None;
            }
            if message.role == "tool" {
                return Some(json!({
                    "role": "tool",
                    "name": message.name.clone().unwrap_or_default(),
                    "content": axo_core::llm::snippet(&content, 400),
                }));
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
        guard.reset_cancel();
        if let Err(error) = guard.run_turn(&body.message, &mut forward).await {
            let detail = error.to_string();
            let event = if detail.contains(axo_core::llm::CANCELLED) {
                AgentEvent::new(Phase::Done).detail(axo_core::llm::CANCELLED)
            } else {
                AgentEvent::new(Phase::Error).detail(detail)
            };
            let _ = tx.send(event).await;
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

async fn stop(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !authorized(&state, &headers, None) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    state
        .cancel
        .store(true, std::sync::atomic::Ordering::Relaxed);
    Json(json!({"ok": true})).into_response()
}

#[derive(Deserialize)]
struct MemoryBody {
    target: String,
    body: String,
}

async fn read_memory(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !authorized(&state, &headers, None) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let agent = state.agent.lock().await;
    Json(json!({
        "memory": agent.memory.read(Target::Memory),
        "user": agent.memory.read(Target::User),
        "limit": agent.memory.limit(),
        "path": agent.config.memory_path().display().to_string(),
    }))
    .into_response()
}

async fn write_memory(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<MemoryBody>,
) -> Response {
    if !authorized(&state, &headers, None) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Some(target) = Target::parse(&body.target) else {
        return (StatusCode::BAD_REQUEST, "unknown memory target").into_response();
    };
    let agent = state.agent.lock().await;
    match agent.memory.write(target, &body.body) {
        Ok(()) => Json(json!({"ok": true})).into_response(),
        Err(error) => (StatusCode::BAD_REQUEST, error.to_string()).into_response(),
    }
}

async fn list_skills(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !authorized(&state, &headers, None) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let agent = state.agent.lock().await;
    let skills = axo_core::agent::load_skills(&agent.config.skills_dir());
    Json(json!({
        "dir": agent.config.skills_dir().display().to_string(),
        "skills": skills,
    }))
    .into_response()
}

async fn read_skill(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(name): Path<String>,
) -> Response {
    if !authorized(&state, &headers, None) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let agent = state.agent.lock().await;
    let dir = agent.config.skills_dir();
    let candidates = [
        dir.join(&name).join("SKILL.md"),
        dir.join(&name),
    ];
    for path in candidates {
        if path.is_file() {
            if let Ok(text) = std::fs::read_to_string(&path) {
                return Json(json!({"name": name, "body": text})).into_response();
            }
        }
    }
    for entry in walkdir(&dir) {
        if entry.file_name().and_then(|value| value.to_str()) != Some("SKILL.md") {
            continue;
        }
        if entry
            .parent()
            .and_then(|parent| parent.file_name())
            .and_then(|value| value.to_str())
            .map(|value| value == name)
            .unwrap_or(false)
        {
            if let Ok(text) = std::fs::read_to_string(&entry) {
                return Json(json!({"name": name, "body": text})).into_response();
            }
        }
    }
    (StatusCode::NOT_FOUND, "skill not found").into_response()
}

fn walkdir(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else {
                out.push(path);
            }
        }
    }
    out
}

async fn read_todos(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !authorized(&state, &headers, None) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let agent = state.agent.lock().await;
    let key = format!("todos:{}", agent.session_id());
    let raw = agent
        .store
        .lock()
        .ok()
        .and_then(|store| store.kv_get(&key).ok().flatten())
        .unwrap_or_else(|| "[]".to_string());
    let todos: serde_json::Value = serde_json::from_str(&raw).unwrap_or_else(|_| json!([]));
    Json(json!({"session": agent.session_id(), "todos": todos})).into_response()
}

async fn list_tools(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !authorized(&state, &headers, None) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let agent = state.agent.lock().await;
    let tools: Vec<serde_json::Value> = agent
        .registry
        .schemas()
        .iter()
        .map(|schema| {
            // The registry stores the OpenAI envelope; the API reports the
            // function object inside it.
            let function = schema.get("function").unwrap_or(schema);
            let name = function.get("name").and_then(|value| value.as_str()).unwrap_or("");
            let description = function
                .get("description")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_string();
            let parameters = function.get("parameters").cloned().unwrap_or(json!({}));
            json!({"name": name, "description": description, "parameters": parameters})
        })
        .collect();
    Json(json!({"tools": tools, "platform": agent.platform.key()})).into_response()
}

async fn list_models(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !authorized(&state, &headers, None) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let agent = state.agent.lock().await;
    Json(json!({
        "current": agent.model,
        "provider": agent.provider,
        "models": agent.llm.catalogue(),
        "byok": agent.config.api_key.is_some(),
    }))
    .into_response()
}

#[derive(Deserialize)]
struct ModelBody {
    model: String,
}

async fn select_model(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ModelBody>,
) -> Response {
    if !authorized(&state, &headers, None) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let mut agent = state.agent.lock().await;
    if body.model == "auto" {
        agent.llm.pin(None);
        agent.model = "auto".to_string();
        return Json(json!({"ok": true, "model": agent.model})).into_response();
    }
    let catalogue = agent.llm.catalogue();
    if !catalogue.iter().any(|entry| entry.split('|').next() == Some(body.model.as_str())) {
        return (StatusCode::BAD_REQUEST, "unknown model").into_response();
    }
    agent.llm.pin(Some(&body.model));
    agent.model = body.model.clone();
    Json(json!({"ok": true, "model": agent.model})).into_response()
}

async fn search_sessions(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<std::collections::HashMap<String, String>>,
) -> Response {
    if !authorized(&state, &headers, None) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let needle = query.get("q").cloned().unwrap_or_default();
    if needle.trim().is_empty() {
        return Json(json!({"hits": []})).into_response();
    }
    let agent = state.agent.lock().await;
    let hits = agent
        .store
        .lock()
        .ok()
        .and_then(|store| store.search(&needle, 30).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|(session, role, content)| {
            json!({
                "session": session,
                "role": role,
                "content": axo_core::llm::snippet(&content, 240),
            })
        })
        .collect::<Vec<_>>();
    Json(json!({"hits": hits})).into_response()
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

#[derive(Deserialize)]
struct RenameBody {
    title: String,
}

async fn rename_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<RenameBody>,
) -> Response {
    if !authorized(&state, &headers, None) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let title = body.title.trim();
    if title.is_empty() {
        return (StatusCode::BAD_REQUEST, "empty title").into_response();
    }
    let agent = state.agent.lock().await;
    let renamed = match agent.store.lock() {
        Ok(store) => store.set_title(&id, &title.chars().take(120).collect::<String>()),
        Err(_) => Err(anyhow::anyhow!("store busy")),
    };
    match renamed {
        Ok(()) => Json(json!({"ok": true, "title": title})).into_response(),
        Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    }
}

#[derive(Deserialize)]
struct ExportQuery {
    format: Option<String>,
}

/// The transcript of one session, as Markdown or as the stored JSON rows.
async fn export_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(query): Query<ExportQuery>,
) -> Response {
    if !authorized(&state, &headers, None) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let agent = state.agent.lock().await;
    let messages = match agent.store.lock() {
        Ok(store) => {
            let count = store.count(&id).unwrap_or(0);
            store.window(&id, count.max(1) as usize).unwrap_or_default()
        }
        Err(_) => Vec::new(),
    };
    drop(agent);

    let markdown = query.format.as_deref().unwrap_or("md") != "json";
    if !markdown {
        let rows: Vec<serde_json::Value> = messages
            .iter()
            .map(|message| {
                json!({
                    "role": message.role,
                    "content": message.content,
                    "tool_calls": message.tool_calls,
                    "tool_call_id": message.tool_call_id,
                    "name": message.name,
                })
            })
            .collect();
        return Json(json!({"session": id, "messages": rows})).into_response();
    }

    let mut out = format!("# Percakapan {id}\n\n");
    for message in &messages {
        let body = message.content.clone().unwrap_or_default();
        match message.role.as_str() {
            "user" => out.push_str(&format!("## Kamu\n\n{body}\n\n")),
            "assistant" => {
                if let Some(calls) = &message.tool_calls {
                    for call in calls {
                        let name = call.function.name.as_str();
                        let args = call.function.arguments.as_str();
                        out.push_str(&format!("> `{name}` {args}\n\n"));
                    }
                }
                if !body.trim().is_empty() {
                    out.push_str(&format!("## AXO\n\n{body}\n\n"));
                }
            }
            "tool" => {
                let name = message.name.clone().unwrap_or_else(|| "tool".to_string());
                out.push_str(&format!("<details><summary>{name}</summary>\n\n```\n{body}\n```\n\n</details>\n\n"));
            }
            _ => {}
        }
    }
    let filename = format!("axo-{id}.md");
    (
        [(header::CONTENT_TYPE, "text/markdown; charset=utf-8".to_string()),
         (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{filename}\""))],
        out,
    )
        .into_response()
}

#[derive(Deserialize)]
struct SettingsBody {
    temperature: Option<f32>,
    max_iterations: Option<usize>,
    context_window: Option<usize>,
    memory_limit: Option<usize>,
}

fn settings_json(settings: &axo_core::agent::RuntimeSettings) -> serde_json::Value {
    json!({
        "temperature": settings.temperature,
        "max_iterations": settings.max_iterations,
        "context_window": settings.context_window,
        "memory_limit": settings.memory_limit,
    })
}

async fn read_settings(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !authorized(&state, &headers, None) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let agent = state.agent.lock().await;
    let settings = agent.runtime();
    Json(json!({
        "settings": settings_json(&settings),
        "workspace": agent.config.workspace_display(),
        "home": agent.config.home_display(),
        "bind": agent.config.bind,
        "model": agent.model,
        "provider": agent.provider,
        "byok": agent.config.api_key.is_some(),
        "tool_timeout_secs": agent.config.tool_timeout_secs,
        "tools_filter": agent.config.tools,
        "soul_path": agent.config.home.join("SOUL.md").display().to_string(),
    }))
    .into_response()
}

async fn write_settings(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<SettingsBody>,
) -> Response {
    if !authorized(&state, &headers, None) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let mut agent = state.agent.lock().await;
    let mut next = agent.runtime();
    if let Some(value) = body.temperature {
        next.temperature = value.clamp(0.0, 2.0);
    }
    if let Some(value) = body.max_iterations {
        next.max_iterations = value.clamp(1, 200);
    }
    if let Some(value) = body.context_window {
        next.context_window = value.clamp(2_000, 2_000_000);
    }
    if let Some(value) = body.memory_limit {
        next.memory_limit = value.clamp(200, 40_000);
    }
    let applied = agent.set_runtime(next);
    let path = agent.config.home.join("config.json");
    let payload = serde_json::to_string_pretty(&settings_json(&applied)).unwrap_or_default();
    let saved = std::fs::create_dir_all(&agent.config.home)
        .and_then(|_| std::fs::write(&path, payload))
        .map_err(|error| error.to_string());
    match saved {
        Ok(()) => Json(json!({"ok": true, "settings": settings_json(&applied)})).into_response(),
        Err(error) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("applied in memory, but writing {} failed: {error}", path.display()),
        )
            .into_response(),
    }
}

async fn read_soul(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !authorized(&state, &headers, None) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let agent = state.agent.lock().await;
    let path = agent.config.home.join("SOUL.md");
    let body = std::fs::read_to_string(&path).unwrap_or_default();
    Json(json!({"body": body, "path": path.display().to_string()})).into_response()
}

#[derive(Deserialize)]
struct SoulBody {
    body: String,
}

/// SOUL.md replaces the identity line of the system prompt, so it is written
/// as-is and only bounded in size.
async fn write_soul(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<SoulBody>,
) -> Response {
    if !authorized(&state, &headers, None) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if body.body.chars().count() > 8_000 {
        return (StatusCode::BAD_REQUEST, "SOUL.md is limited to 8000 characters").into_response();
    }
    let agent = state.agent.lock().await;
    let path = agent.config.home.join("SOUL.md");
    let result = std::fs::create_dir_all(&agent.config.home)
        .and_then(|_| std::fs::write(&path, &body.body));
    match result {
        Ok(()) => Json(json!({"ok": true})).into_response(),
        Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    }
}
