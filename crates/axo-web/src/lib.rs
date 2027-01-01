//! The AXO AGENT web server: axum + rust-embed, one static binary.
//!
//! The page is an iOS-style chat client (animated mascot,
//! favicon, wordmark). Assets are embedded at compile time, so the phone carries
//! no separate web root and no Node runtime.
//!
//! Endpoints the page needs (all of them, not a subset):
//!
//! * `GET  /`                     — the chat page
//! * `GET  /api/status`           — name, model, session, tool coverage, phase
//! * `POST /api/chat`             — a turn, streamed as SSE (`phase`/`text`/`tool`)
//! * `GET  /api/sessions`         — conversation list
//! * `GET  /api/models`           — the model catalogue, grouped, with health
//! * `POST /api/models/select`    — switch the model for every surface
//! * `GET  /api/sessions/:id`     — one conversation's messages
//! * `GET  /api/tools`            — the 60 contract tools and what they need
//! * `GET/PUT /api/memory`        — MEMORY.md and USER.md
//! * `GET  /api/skills`           — the skills index
//! * `GET  /api/todos`            — the plan
//! * `GET  /healthz`              — liveness for a 24-hour run

use std::collections::HashMap;
use std::convert::Infallible;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, Request, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures::stream::Stream;
use rust_embed::RustEmbed;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::{mpsc, Mutex};
use tokio_stream::wrappers::UnboundedReceiverStream;

use axo_core::agent::{Agent, AgentError, TurnObserver};
use axo_core::cancel::CancelToken;
use axo_core::llm::LlmClient;
use axo_core::memory::{MemoryFiles, Store};
use axo_core::models::{Catalog, ModelEntry, ToolScope};
use axo_core::presence::Phase;
use axo_core::tools::ToolResult;

pub const WEB_NAME: &str = "AXO AGENT";
/// SQLite key holding the conversation to reopen after a restart.
const ACTIVE_SESSION_KEY: &str = "active_session";
/// SQLite key holding the model the user picked last.
const ACTIVE_MODEL_KEY: &str = "active_model";
/// How long a "is this model reachable" answer is trusted.
const PROBE_TTL: std::time::Duration = std::time::Duration::from_secs(15);
/// Conversation the web server starts in when nothing has been chosen yet.
#[cfg(test)]
const DEFAULT_SESSION_ID: &str = "web";

#[derive(RustEmbed)]
#[folder = "../../assets/web/"]
struct Assets;

#[derive(Clone)]
pub struct AppState {
    pub agent: Arc<Mutex<Agent<LlmClient>>>,
    /// The same client the agent holds. Switching models through this handle
    /// touches only the shared config, so it never waits for a running turn.
    pub client: LlmClient,
    /// The model the next turn goes to; swapped by `/api/models/select`.
    pub model: Arc<Mutex<String>>,
    /// Groups and entries offered by the picker.
    pub catalog: Arc<Mutex<Catalog>>,
    /// Cached reachability per base URL.
    pub probe: Arc<Mutex<HashMap<String, (std::time::Instant, Probe)>>>,
    pub session_id: String,
    pub home: PathBuf,
    pub workspace: PathBuf,
    pub started: std::time::Instant,
    /// Shared secret protecting `/api/*`; `None` only on loopback binds.
    pub token: Option<String>,
    /// The token of the turn currently running, so it can be stopped.
    pub cancel: Arc<Mutex<Option<CancelToken>>>,
}

pub fn router(state: AppState) -> Router {
    // `/` and the assets are a static shell with no secrets in it; every API
    // call is gated, because an authenticated `/api/chat` can run shell
    // commands on this device.
    let api = Router::new()
        .route("/status", get(status))
        .route("/tools", get(tools))
        .route("/memory", get(memory).put(write_memory))
        .route("/skills", get(skills))
        .route("/todos", get(todos))
        .route("/models", get(models))
        .route("/models/select", post(select_model))
        .route("/sessions", get(sessions).post(create_session))
        .route(
            "/sessions/{id}",
            get(session_messages).delete(delete_session),
        )
        .route("/sessions/{id}/activate", post(activate_session))
        .route("/chat", post(chat))
        .route("/cancel", post(cancel_turn))
        .route_layer(middleware::from_fn_with_state(state.clone(), require_token))
        .with_state(state.clone());

    Router::new()
        .route("/", get(index))
        .route("/index.html", get(index))
        .route("/healthz", get(healthz))
        .nest("/api", api)
        .route("/assets/{*path}", get(asset))
        .route("/brand/axo-plush.png", get(plush))
        .with_state(state)
}

/// Bearer header, `axo_token` cookie, or `?token=` — whichever the caller used.
async fn require_token(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let Some(expected) = state.token.as_deref() else {
        return next.run(request).await;
    };
    let presented = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(str::to_string)
        .or_else(|| cookie_value(request.headers(), "axo_token"))
        .or_else(|| {
            request
                .uri()
                .query()
                .and_then(|query| {
                    query
                        .split('&')
                        .find_map(|pair| pair.strip_prefix("token="))
                })
                .map(str::to_string)
        });

    match presented {
        Some(value) if constant_time_eq(value.as_bytes(), expected.as_bytes()) => {
            next.run(request).await
        }
        _ => (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "error": "token required" })),
        )
            .into_response(),
    }
}

fn cookie_value(headers: &axum::http::HeaderMap, name: &str) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    raw.split(';').find_map(|pair| {
        let (key, value) = pair.trim().split_once('=')?;
        (key == name).then(|| value.to_string())
    })
}

/// Length-independent comparison: a wrong token should not leak its prefix.
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Refuses to expose the agent on a public interface without a token: the API
/// runs shell commands, so an open port is a remote shell.
pub fn check_bind(bind: &str, token: Option<&str>) -> Result<(), String> {
    let loopback = bind.starts_with("127.")
        || bind.starts_with("localhost")
        || bind.starts_with("[::1]")
        || bind.starts_with("::1");
    if loopback {
        return Ok(());
    }
    match token.map(str::trim).filter(|token| !token.is_empty()) {
        Some(_) => Ok(()),
        None => Err(format!(
            "menolak bind {bind} tanpa token: API ini menjalankan perintah shell. \
             Set AXO_WEB_TOKEN (atau --token) atau bind ke 127.0.0.1"
        )),
    }
}

async fn index(headers: HeaderMap) -> Response {
    serve_embedded("index.html", &headers)
}

async fn asset(Path(path): Path<String>, headers: HeaderMap) -> Response {
    serve_embedded(&path, &headers)
}

async fn plush(headers: HeaderMap) -> Response {
    serve_embedded("axo-mascot.png", &headers)
}

async fn healthz() -> &'static str {
    "ok"
}

/// Reopens whatever conversation was last in use.
///
/// The process outlives binary upgrades on a phone, so a restart should land in
/// the same conversation instead of a fresh one. A missing row (wiped database)
/// is ignored rather than recreated.
fn resume_last_session(agent: &mut Agent<LlmClient>) -> anyhow::Result<()> {
    let Some(last) = agent.store().kv_get(ACTIVE_SESSION_KEY).ok().flatten() else {
        return Ok(());
    };
    let known = agent
        .store()
        .list_sessions(200)
        .map(|list| list.iter().any(|(id, ..)| id == &last))
        .unwrap_or(false);
    if known {
        agent.set_session(&last)?;
    }
    Ok(())
}

/// Serves an embedded file, revalidating with an ETag.
///
/// Assets are compiled into the binary, so their URL never changes between
/// upgrades. A long `max-age` would leave a phone running an old client after
/// `axo` is replaced, so the browser is told to revalidate with `If-None-Match`
/// and pays only for a 304.
fn serve_embedded(path: &str, headers: &HeaderMap) -> Response {
    let path = path.trim_start_matches('/');
    let Some(file) = Assets::get(path) else {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    };
    let mime = mime_guess::from_path(path).first_or_octet_stream();
    let etag = format!("\"{:016x}\"", hash_bytes(&file.data));
    let fresh = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.split(',').any(|candidate| candidate.trim() == etag))
        .unwrap_or(false);
    if fresh {
        return (
            StatusCode::NOT_MODIFIED,
            [(header::ETAG, etag)],
            Body::empty(),
        )
            .into_response();
    }
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, mime.to_string()),
            (header::CACHE_CONTROL, "no-cache".to_string()),
            (header::ETAG, etag),
        ],
        file.data,
    )
        .into_response()
}

fn hash_bytes(bytes: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

#[derive(Serialize)]
struct StatusBody {
    name: &'static str,
    version: &'static str,
    model: String,
    model_label: Option<String>,
    session: String,
    tools: usize,
    functional_tools: usize,
    gated_tools: Vec<&'static str>,
    toolsets: usize,
    phase: &'static str,
    uptime_secs: u64,
}

async fn status(State(state): State<AppState>) -> Json<StatusBody> {
    let (functional, gated) = axo_core::coverage();
    let model = state.model.lock().await.clone();
    let label = state
        .catalog
        .lock()
        .await
        .label_of(&model)
        .map(str::to_string);
    Json(StatusBody {
        name: WEB_NAME,
        version: env!("CARGO_PKG_VERSION"),
        model,
        model_label: label,
        session: state.session_id.clone(),
        tools: axo_core::tools().len(),
        functional_tools: functional,
        gated_tools: gated,
        toolsets: axo_core::contract().toolsets.len(),
        phase: Phase::Idle.css_state(),
        uptime_secs: state.started.elapsed().as_secs(),
    })
}

#[derive(Serialize)]
struct ToolBody {
    name: &'static str,
    toolset: String,
    max_result_size_chars: Option<u64>,
    available: bool,
}

async fn tools() -> Json<Vec<ToolBody>> {
    Json(
        axo_core::tools()
            .iter()
            .map(|tool| ToolBody {
                name: tool.name.as_str(),
                toolset: tool.toolset.clone(),
                max_result_size_chars: tool.max_result_size_chars,
                available: !axo_core::tools::desktop::is_desktop_only(&tool.name),
            })
            .collect(),
    )
}

/// How a model's endpoint answers right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Probe {
    /// The endpoint answered; the model can be selected.
    Ready,
    /// Nothing is listening, so the model needs to be started first.
    Offline,
    /// The endpoint needs an API key this process does not have.
    NeedsKey,
}

#[derive(Serialize)]
struct ModelView {
    id: String,
    label: String,
    base_url: String,
    context_window: usize,
    note: String,
    hf_repo: Option<String>,
    quant: Option<String>,
    /// Runs inside `axo` instead of behind a server the user has to start.
    local: bool,
    tools: ToolScope,
    compact_prompt: bool,
    active: bool,
    status: Probe,
}

#[derive(Serialize)]
struct GroupView {
    id: String,
    label: String,
    models: Vec<ModelView>,
}

async fn models(State(state): State<AppState>) -> Json<Vec<GroupView>> {
    let catalog = state.catalog.lock().await.clone();
    let active = state.model.lock().await.clone();
    let mut groups = Vec::with_capacity(catalog.groups.len());
    for group in &catalog.groups {
        let mut entries = Vec::with_capacity(group.models.len());
        for entry in &group.models {
            entries.push(ModelView {
                id: entry.id.clone(),
                label: entry.label.clone(),
                base_url: entry.base_url.clone(),
                context_window: entry.context_window,
                note: entry.note.clone(),
                hf_repo: entry.hf_repo.clone(),
                quant: entry.quant.clone(),
                local: entry.local,
                tools: entry.tools.clone(),
                compact_prompt: entry.compact_prompt,
                active: entry.id == active,
                status: probe_model(&state, entry).await,
            });
        }
        groups.push(GroupView {
            id: group.id.clone(),
            label: group.label.clone(),
            models: entries,
        });
    }
    Json(groups)
}

/// Cached `GET {base_url}/models`: a picker that blocks for seconds because a
/// model is off would feel broken, and the answer changes slowly.
async fn probe_model(state: &AppState, entry: &ModelEntry) -> Probe {
    if let Some(env) = entry.api_key_env.as_deref() {
        if std::env::var(env)
            .map(|key| key.trim().is_empty())
            .unwrap_or(true)
        {
            return Probe::NeedsKey;
        }
    }
    if let Some((at, probe)) = state.probe.lock().await.get(&entry.base_url) {
        if at.elapsed() < PROBE_TTL {
            return *probe;
        }
    }
    let probe = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_millis(900))
        .build()
    {
        Ok(client) => {
            let url = format!("{}/models", entry.base_url.trim_end_matches('/'));
            match client.get(url).send().await {
                Ok(response) if response.status().is_success() => Probe::Ready,
                _ => Probe::Offline,
            }
        }
        Err(_) => Probe::Offline,
    };
    state
        .probe
        .lock()
        .await
        .insert(entry.base_url.clone(), (std::time::Instant::now(), probe));
    probe
}

#[derive(Deserialize)]
struct SelectModel {
    id: String,
}

/// Points every surface at another model. The turn loop, the media tools and
/// the sub-agents share one `LlmClient`, so swapping it here is enough.
async fn select_model(State(state): State<AppState>, Json(body): Json<SelectModel>) -> Response {
    let entry = state.catalog.lock().await.find(&body.id).cloned();
    let Some(entry) = entry else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "model tidak dikenal" })),
        )
            .into_response();
    };
    if probe_model(&state, &entry).await == Probe::NeedsKey {
        let env = entry.api_key_env.clone().unwrap_or_default();
        return (
            StatusCode::CONFLICT,
            Json(json!({ "error": format!("set {env} dulu untuk memakai {}", entry.label) })),
        )
            .into_response();
    }
    if state.cancel.lock().await.is_some() {
        return (
            StatusCode::CONFLICT,
            Json(json!({
                "error": "masih ada giliran berjalan — tekan stop dulu, lalu ganti model"
            })),
        )
            .into_response();
    }

    state
        .client
        .set_model(entry.id.clone(), entry.base_url.clone());
    if let Some(env) = entry.api_key_env.as_deref() {
        if let Ok(key) = std::env::var(env) {
            state.client.set_api_key(key);
        }
    }
    let mut agent = state.agent.lock().await;
    agent.set_context_window(entry.context_window);
    agent.set_tool_names(entry.tools.names());
    agent.set_compact_prompt(entry.compact_prompt);
    let _ = agent.store().kv_set(ACTIVE_MODEL_KEY, &entry.id);
    drop(agent);
    *state.model.lock().await = entry.id.clone();
    tracing::info!("model switched to {} ({})", entry.label, entry.base_url);
    Json(json!({
        "model": entry.id,
        "label": entry.label,
        "context_window": entry.context_window,
    }))
    .into_response()
}

#[derive(Serialize, Deserialize)]
struct MemoryBody {
    memory: Option<String>,
    user: Option<String>,
    memory_budget: usize,
    user_budget: usize,
}

#[derive(Deserialize)]
struct MemoryWrite {
    target: String,
    content: String,
}

async fn memory(State(state): State<AppState>) -> Json<MemoryBody> {
    let files = MemoryFiles::new(&state.home);
    Json(MemoryBody {
        memory: files.memory().ok().flatten(),
        user: files.user().ok().flatten(),
        memory_budget: axo_core::memory::MEMORY_BUDGET_CHARS,
        user_budget: axo_core::memory::USER_PROFILE_BUDGET_CHARS,
    })
}

async fn write_memory(State(state): State<AppState>, Json(body): Json<MemoryWrite>) -> Response {
    let files = MemoryFiles::new(&state.home);
    let budget = if body.target == "user" {
        axo_core::memory::USER_PROFILE_BUDGET_CHARS
    } else {
        axo_core::memory::MEMORY_BUDGET_CHARS
    };
    if body.content.chars().count() > budget {
        return (
            StatusCode::BAD_REQUEST,
            format!("{} is over its {budget} char budget", body.target),
        )
            .into_response();
    }
    let result = if body.target == "user" {
        files.write_user(&body.content)
    } else {
        files.write_memory(&body.content)
    };
    match result {
        Ok(()) => (StatusCode::OK, "saved").into_response(),
        Err(err) => (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response(),
    }
}

#[derive(Serialize)]
struct SkillBody {
    name: String,
    description: String,
    category: Option<String>,
    directory: String,
}

async fn skills(State(state): State<AppState>) -> Json<Vec<SkillBody>> {
    let executor = axo_core::tools::ToolExecutor::with_home(&state.workspace, &state.home);
    Json(
        executor
            .scan_skills()
            .into_iter()
            .map(|skill| SkillBody {
                name: skill.name,
                description: skill.description,
                category: skill.category,
                directory: skill.dir.display().to_string(),
            })
            .collect(),
    )
}

async fn todos(State(state): State<AppState>) -> Json<serde_json::Value> {
    let executor = axo_core::tools::ToolExecutor::with_home(&state.workspace, &state.home);
    let todos = executor.read_todos();
    let done = todos
        .iter()
        .filter(|todo| todo.status == "completed")
        .count();
    Json(serde_json::json!({
        "total": todos.len(),
        "completed": done,
        "items": todos,
    }))
}

#[derive(Serialize)]
struct SessionBody {
    id: String,
    title: String,
    updated_at: i64,
    messages: usize,
    active: bool,
}

async fn sessions(State(state): State<AppState>) -> Response {
    let store = match Store::open(state.home.join("sessions.db")) {
        Ok(store) => store,
        Err(err) => return (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response(),
    };
    let active = state.agent.lock().await.session_id().to_string();
    match store.list_sessions(50) {
        Ok(list) => Json(
            list.into_iter()
                .map(|(id, title, updated_at, messages)| SessionBody {
                    active: id == active,
                    id,
                    title,
                    updated_at,
                    messages,
                })
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(err) => (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response(),
    }
}

/// Starts a fresh conversation and switches the live agent to it.
async fn create_session(State(state): State<AppState>) -> Response {
    let id = format!(
        "sess-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    );
    let store = match Store::open(state.home.join("sessions.db")) {
        Ok(store) => store,
        Err(err) => return (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response(),
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    if let Err(err) = store.create_session(&id, axo_core::agent::DEFAULT_SESSION_TITLE, now) {
        return (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response();
    }
    let mut agent = state.agent.lock().await;
    let _ = agent.store().kv_set(ACTIVE_SESSION_KEY, &id);
    match agent.set_session(&id) {
        Ok(()) => Json(serde_json::json!({ "id": id, "active": id })).into_response(),
        Err(err) => (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response(),
    }
}

async fn activate_session(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let store = match Store::open(state.home.join("sessions.db")) {
        Ok(store) => store,
        Err(err) => return (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response(),
    };
    let known = store
        .list_sessions(200)
        .map(|list| list.iter().any(|(candidate, ..)| candidate == &id))
        .unwrap_or(false);
    if !known {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "session not found" })),
        )
            .into_response();
    }
    let mut agent = state.agent.lock().await;
    let _ = agent.store().kv_set(ACTIVE_SESSION_KEY, &id);
    match agent.set_session(&id) {
        Ok(()) => Json(serde_json::json!({ "active": id })).into_response(),
        Err(err) => (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response(),
    }
}

async fn delete_session(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    if state.agent.lock().await.session_id() == id {
        return (
            StatusCode::CONFLICT,
            Json(serde_json::json!({ "error": "cannot delete the active session" })),
        )
            .into_response();
    }
    let store = match Store::open(state.home.join("sessions.db")) {
        Ok(store) => store,
        Err(err) => return (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response(),
    };
    match store.delete_session(&id) {
        Ok(()) => Json(serde_json::json!({ "deleted": id })).into_response(),
        Err(err) => (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response(),
    }
}

async fn session_messages(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let store = match Store::open(state.home.join("sessions.db")) {
        Ok(store) => store,
        Err(err) => return (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response(),
    };
    match store.recent(&id, 200) {
        Ok(messages) => Json(messages).into_response(),
        Err(err) => (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response(),
    }
}

#[derive(Deserialize)]
struct ChatRequest {
    message: String,
}

async fn cancel_turn(State(state): State<AppState>) -> Response {
    let slot = state.cancel.lock().await;
    match slot.as_ref() {
        Some(token) => {
            token.cancel();
            Json(serde_json::json!({ "cancelled": true })).into_response()
        }
        None => (
            StatusCode::CONFLICT,
            Json(serde_json::json!({ "cancelled": false, "reason": "no turn running" })),
        )
            .into_response(),
    }
}

struct SseObserver {
    tx: mpsc::UnboundedSender<Result<Event, Infallible>>,
    /// The agent reports a phase per stream delta, which is right for a local
    /// redraw and wrong for the wire: without this, every token cost a
    /// `phase` event in the browser's event stream.
    last_phase: Option<&'static str>,
}

impl SseObserver {
    fn emit(&self, event: &str, data: impl Into<String>) {
        let _ = self
            .tx
            .send(Ok(Event::default().event(event).data(data.into())));
    }
}

impl TurnObserver for SseObserver {
    fn phase(&mut self, phase: Phase) {
        let state = phase.css_state();
        if self.last_phase == Some(state) {
            return;
        }
        self.last_phase = Some(state);
        self.emit("phase", state);
    }

    fn text(&mut self, chunk: &str) {
        // JSON keeps newlines intact through SSE's line-oriented framing.
        self.emit("text", serde_json::to_string(chunk).unwrap_or_default());
    }

    fn reasoning(&mut self, chunk: &str) {
        self.emit(
            "reasoning",
            serde_json::to_string(chunk).unwrap_or_default(),
        );
    }

    fn tool_started(&mut self, name: &str, arguments: &str) {
        let preview: String = arguments.chars().take(160).collect();
        self.emit("tool", format!("▸ {name} {preview}"));
    }

    fn tool_finished(&mut self, result: &ToolResult) {
        if result.ok {
            self.emit("tool", format!("✓ {}", result.name));
            return;
        }
        let reason = result
            .content
            .lines()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("gagal tanpa pesan")
            .trim()
            .chars()
            .take(160)
            .collect::<String>();
        self.emit("tool", format!("✗ {}: {reason}", result.name));
    }

    fn finished(&mut self, _text: &str) {
        // Through `phase` so the dedupe applies: the agent has usually already
        // announced the idle state, and a second one is pure wire noise.
        self.phase(Phase::Idle);
    }
}

async fn chat(
    State(state): State<AppState>,
    Json(request): Json<ChatRequest>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let (tx, rx) = mpsc::unbounded_channel();
    let agent = state.agent.clone();
    let cancel_slot = state.cancel.clone();
    let cancel = CancelToken::new();
    *state.cancel.lock().await = Some(cancel.clone());
    tokio::spawn(async move {
        let mut guard = agent.lock().await;
        let mut observer = SseObserver {
            tx: tx.clone(),
            last_phase: Some(Phase::Thinking.css_state()),
        };
        observer.emit("phase", Phase::Thinking.css_state());
        match guard
            .run_turn_with(&cancel, &request.message, &mut observer)
            .await
        {
            Ok(outcome) => {
                if let Some(summary) = outcome.compaction_summary {
                    observer.emit(
                        "compacted",
                        serde_json::to_string(&summary).unwrap_or_default(),
                    );
                }
                observer.emit(
                    "usage",
                    serde_json::json!({
                        "input_tokens": outcome.input_tokens,
                        "iterations": outcome.iterations,
                        "tool_calls": outcome.tool_calls,
                        "compacted": outcome.compacted,
                    })
                    .to_string(),
                );
            }
            Err(AgentError::Cancelled) => {
                observer.emit("cancelled", "turn dihentikan atas permintaan");
                observer.emit("phase", Phase::Idle.css_state());
            }
            Err(err) => {
                observer.emit("error", err.to_string());
                observer.emit("phase", Phase::Error.css_state());
            }
        }
        *cancel_slot.lock().await = None;
    });

    Sse::new(UnboundedReceiverStream::new(rx)).keep_alive(KeepAlive::default())
}

#[derive(Debug, Clone)]
pub struct ServeOptions {
    pub bind: String,
    pub model: String,
    pub session_id: String,
    pub home: PathBuf,
    pub workspace: PathBuf,
    pub enabled_tools: Vec<String>,
    pub context_window: usize,
    /// Shared secret for `/api/*`; required when binding a public interface.
    pub token: Option<String>,
}

impl Default for ServeOptions {
    fn default() -> Self {
        Self {
            bind: "127.0.0.1:8787".to_string(),
            model: String::new(),
            session_id: "web".to_string(),
            home: PathBuf::from(".axo"),
            workspace: PathBuf::from("."),
            enabled_tools: Vec::new(),
            context_window: axo_core::DEFAULT_CONTEXT_WINDOW,
            token: std::env::var("AXO_WEB_TOKEN")
                .ok()
                .filter(|token| !token.trim().is_empty()),
        }
    }
}

/// Builds the agent from options and serves until the process is killed.
///
/// Also runs the cron scheduler: every 30 seconds it asks the tool executor
/// which jobs are due and turns each prompt into a normal turn, so a 24-hour
/// session keeps its appointments without a second process.
pub async fn serve(options: ServeOptions, client: LlmClient) -> anyhow::Result<()> {
    check_bind(&options.bind, options.token.as_deref())
        .map_err(|reason| anyhow::anyhow!(reason))?;
    let home = options.home.clone();
    std::fs::create_dir_all(&home)?;
    let store = Store::open(home.join("sessions.db"))?;
    let memory = MemoryFiles::new(&home);
    let shared_client = Arc::new(client.clone());
    let executor = axo_core::tools::ToolExecutor::with_home(&options.workspace, &home)
        .with_media(Arc::clone(&shared_client))
        .with_runner(Arc::new(axo_core::LlmSubAgent::new(
            Arc::clone(&shared_client),
            options.workspace.clone(),
            home.clone(),
        )));
    let config = axo_core::agent::AgentConfig {
        enabled_tools: options.enabled_tools.clone(),
        context_window: options.context_window,
        ..axo_core::agent::AgentConfig::default()
    };
    let mut agent = Agent::new(
        client,
        executor,
        store,
        memory,
        options.session_id.clone(),
        config,
    );
    agent.hydrate()?;
    resume_last_session(&mut agent)?;

    let catalog = catalog_for(
        &home,
        &options.model,
        client_model(&agent),
        &agent.backend().config().base_url,
    );
    let active = restore_model(&mut agent, &catalog);

    let state = AppState {
        client: agent.backend().clone(),
        agent: Arc::new(Mutex::new(agent)),
        model: Arc::new(Mutex::new(active)),
        catalog: Arc::new(Mutex::new(catalog)),
        probe: Arc::new(Mutex::new(HashMap::new())),
        session_id: options.session_id.clone(),
        home: home.clone(),
        workspace: options.workspace.clone(),
        started: std::time::Instant::now(),
        token: options.token.clone(),
        cancel: Arc::new(Mutex::new(None)),
    };

    spawn_scheduler(state.clone());

    let addr: SocketAddr = options.bind.parse()?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!("{WEB_NAME} web UI on http://{addr}");
    axum::serve(listener, router(state)).await?;
    Ok(())
}

/// The model the client is configured with right now.
fn client_model(agent: &Agent<LlmClient>) -> String {
    agent.backend().config().model
}

/// Bundled catalogue, plus the operator's `~/.axo/models.json`, plus whatever
/// model this process was started with. A model the catalogue does not know
/// still gets a slot, so the picker never lies about what is running.
fn catalog_for(
    home: &std::path::Path,
    started_with: &str,
    current: String,
    base_url: &str,
) -> Catalog {
    let mut catalog = Catalog::bundled();
    let path = home.join("models.json");
    if let Ok(text) = std::fs::read_to_string(&path) {
        match Catalog::parse(&text) {
            Ok(user) => catalog.absorb(user),
            Err(err) => tracing::warn!("ignoring {}: {err}", path.display()),
        }
    }
    if catalog.find(&current).is_none() {
        let id = if started_with.trim().is_empty() {
            current.clone()
        } else {
            started_with.to_string()
        };
        catalog.insert(
            "aktif",
            "Dari AXO_MODEL",
            ModelEntry {
                id: current.clone(),
                label: id,
                // The probe needs a real endpoint: an empty base URL made the
                // running model read as offline in its own badge.
                base_url: base_url.to_string(),
                context_window: axo_core::DEFAULT_CONTEXT_WINDOW,
                note: "model yang dipakai saat axo dijalankan".into(),
                hf_repo: None,
                quant: None,
                hf_file: None,
                local: false,
                api_key_env: None,
                compact_prompt: false,
                tools: axo_core::models::ToolScope::All(true),
            },
        );
    }
    catalog
}

/// Re-applies the model picked before the restart, when the catalogue still
/// knows it. Returns the model id that is actually active.
fn restore_model(agent: &mut Agent<LlmClient>, catalog: &Catalog) -> String {
    let current = client_model(agent);
    let stored = agent
        .store()
        .kv_get(ACTIVE_MODEL_KEY)
        .ok()
        .flatten()
        .filter(|id| catalog.find(id).is_some());
    let Some(id) = stored else {
        return current;
    };
    if id == current {
        return current;
    }
    let Some(entry) = catalog.find(&id) else {
        return current;
    };
    agent
        .backend()
        .set_model(entry.id.clone(), entry.base_url.clone());
    agent.set_context_window(entry.context_window);
    agent.set_tool_names(entry.tools.names());
    agent.set_compact_prompt(entry.compact_prompt);
    tracing::info!("resumed with model {id}");
    id
}

fn spawn_scheduler(state: AppState) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(30));
        loop {
            ticker.tick().await;
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            let executor = axo_core::tools::ToolExecutor::with_home(&state.workspace, &state.home);
            for job in executor.due_jobs(now) {
                tracing::info!("running cron job {} ({})", job.id, job.name);
                if let Err(err) = executor.mark_ran(&job.id, now) {
                    tracing::warn!("cannot mark {} as run: {err}", job.id);
                }
                let mut guard = state.agent.lock().await;
                let mut observer = ();
                let prompt = format!("[scheduled job {} — {}]\n{}", job.id, job.name, job.prompt);
                if let Err(err) = guard.run_turn(&prompt, &mut observer).await {
                    tracing::warn!("cron job {} failed: {err}", job.id);
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh_dir() -> std::path::PathBuf {
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let dir = std::env::temp_dir().join(format!(
            "axo-web-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn state() -> AppState {
        state_in(&fresh_dir())
    }

    fn state_in(dir: &std::path::Path) -> AppState {
        let dir = dir.to_path_buf();
        let client = LlmClient::new(axo_core::LlmConfig::new(
            "http://127.0.0.1:1",
            "key",
            "model",
        ))
        .unwrap();
        let store = Store::open(dir.join("sessions.db")).unwrap();
        let executor = axo_core::tools::ToolExecutor::with_home(&dir, &dir);
        let mut agent = Agent::new(
            client,
            executor,
            store,
            MemoryFiles::new(&dir),
            "web",
            axo_core::AgentConfig::default(),
        );
        let shared = agent.backend().clone();
        agent.hydrate().unwrap();
        AppState {
            client: shared,
            agent: Arc::new(Mutex::new(agent)),
            model: Arc::new(Mutex::new("model".to_string())),
            catalog: Arc::new(Mutex::new(Catalog::bundled())),
            probe: Arc::new(Mutex::new(HashMap::new())),
            session_id: "web".into(),
            home: dir.clone(),
            workspace: dir,
            started: std::time::Instant::now(),
            token: None,
            cancel: Arc::new(Mutex::new(None)),
        }
    }

    #[test]
    fn embedded_assets_are_present() {
        for path in [
            "index.html",
            "app.css",
            "app.js",
            "companion-avatar.css",
            "favicon.svg",
            "axo-mark.svg",
            "axo-mascot.png",
        ] {
            assert!(
                Assets::get(path).is_some(),
                "missing embedded asset: {path}"
            );
        }
    }

    #[test]
    fn index_is_branded_axo() {
        let file = Assets::get("index.html").unwrap();
        let html = String::from_utf8_lossy(&file.data);
        assert!(html.contains("AXO AGENT"));
        assert!(html.contains("/assets/companion-avatar.css"));
        assert!(html.contains("/assets/favicon.svg"));
    }

    #[test]
    fn the_page_offers_a_stop_control_and_sends_the_token() {
        let html = String::from_utf8_lossy(&Assets::get("index.html").unwrap().data).to_string();
        assert!(html.contains(r#"id="stop""#), "no stop button in the page");
        let js = String::from_utf8_lossy(&Assets::get("app.js").unwrap().data).to_string();
        assert!(
            js.contains("Bearer"),
            "the client never sends a bearer token"
        );
        assert!(
            js.contains("/api/cancel"),
            "the client cannot cancel a turn"
        );
        assert!(
            html.contains(r#"id="session-list""#),
            "no session switcher in the page"
        );
        assert!(
            js.contains("/activate"),
            "the client cannot switch conversations"
        );
    }

    #[test]
    fn every_presence_phase_has_a_style() {
        let css = String::from_utf8_lossy(&Assets::get("app.css").unwrap().data).to_string();
        for phase in ["idle", "thinking", "working", "waiting", "error"] {
            assert!(
                css.contains(&format!(".avatar-ring[data-phase=\"{phase}\"]")),
                "app.css has no ring styling for the {phase} phase"
            );
        }
    }

    /// The ring colour alone is not a reaction: each phase has to move the
    /// mascot itself, in the nav bar and on the home screen.
    #[test]
    fn every_presence_phase_moves_the_mascot() {
        let css = String::from_utf8_lossy(&Assets::get("app.css").unwrap().data).to_string();
        for phase in ["thinking", "working", "waiting", "error"] {
            let rule = format!(".axo-frame[data-phase=\"{phase}\"] .companion-avatar");
            assert!(
                css.contains(&rule),
                "the {phase} phase leaves the mascot still"
            );
        }
        let js = String::from_utf8_lossy(&Assets::get("app.js").unwrap().data).to_string();
        assert!(
            js.contains("axo.classList.add(\"alive\")"),
            "the mascot must keep its idle loop while it rests"
        );
        assert!(
            !js.contains("classList.toggle(\"alive\""),
            "dropping `alive` on idle freezes the mascot"
        );
    }

    #[tokio::test]
    async fn repeated_phases_are_not_repeated_on_the_wire() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        {
            let mut observer = SseObserver {
                tx,
                last_phase: None,
            };
            for _ in 0..5 {
                observer.phase(Phase::Working);
            }
            observer.text("a");
            observer.text("b");
            for _ in 0..4 {
                observer.phase(Phase::Working);
            }
            observer.phase(Phase::Idle);
            observer.finished("ok");
        }
        let mut sent = 0;
        while rx.try_recv().is_ok() {
            sent += 1;
        }
        // One `working`, two text deltas, one `idle`. A provider streaming 5k
        // tokens must not cost 5k phase events, and the turn end must not
        // repeat the idle already announced.
        assert_eq!(sent, 4, "phase events were not collapsed");
    }

    #[tokio::test]
    async fn status_reports_tool_coverage() {
        let body = status(State(state())).await.0;
        assert_eq!(body.name, WEB_NAME);
        assert_eq!(body.tools, 60);
        assert!(body.functional_tools >= 30);
        assert_eq!(body.functional_tools + body.gated_tools.len(), 60);
        assert!(body.uptime_secs < 60);
    }

    #[tokio::test]
    async fn tools_endpoint_marks_desktop_tools_unavailable() {
        let body = tools().await.0;
        assert_eq!(body.len(), 60);
        let computer = body
            .iter()
            .find(|tool| tool.name == "computer_use")
            .unwrap();
        assert!(!computer.available);
        let terminal = body.iter().find(|tool| tool.name == "terminal").unwrap();
        assert!(terminal.available);
    }

    #[tokio::test]
    async fn memory_endpoint_round_trips() {
        let state = state();
        let files = MemoryFiles::new(&state.home);
        files.write_memory("- repo uses Rust\n").unwrap();
        let body = memory(State(state.clone())).await.0;
        assert!(body.memory.unwrap().contains("repo uses Rust"));

        let response = write_memory(
            State(state.clone()),
            Json(MemoryWrite {
                target: "user".into(),
                content: "- suka bahasa Indonesia\n".into(),
            }),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert!(files.user().unwrap().unwrap().contains("bahasa Indonesia"));
    }

    #[tokio::test]
    async fn an_over_budget_memory_write_is_rejected() {
        let response = write_memory(
            State(state()),
            Json(MemoryWrite {
                target: "memory".into(),
                content: "x".repeat(9_000),
            }),
        )
        .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    async fn spawn_server(state: AppState) -> std::net::SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, router(state)).await.unwrap();
        });
        addr
    }

    #[tokio::test]
    async fn api_is_gated_when_a_token_is_set() {
        let mut state = state();
        state.token = Some("rahasia".into());
        let addr = spawn_server(state).await;
        let client = reqwest::Client::new();

        let anonymous = client
            .get(format!("http://{addr}/api/status"))
            .send()
            .await
            .unwrap();
        assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);

        let wrong = client
            .get(format!("http://{addr}/api/status"))
            .bearer_auth("tebakan")
            .send()
            .await
            .unwrap();
        assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);

        let bearer = client
            .get(format!("http://{addr}/api/status"))
            .bearer_auth("rahasia")
            .send()
            .await
            .unwrap();
        assert_eq!(bearer.status(), StatusCode::OK);

        let cookie = client
            .get(format!("http://{addr}/api/tools"))
            .header(reqwest::header::COOKIE, "axo_token=rahasia")
            .send()
            .await
            .unwrap();
        assert_eq!(cookie.status(), StatusCode::OK);

        // The static shell stays reachable so the page can ask for the token.
        let page = client.get(format!("http://{addr}/")).send().await.unwrap();
        assert_eq!(page.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn a_loopback_server_without_a_token_stays_open() {
        let addr = spawn_server(state()).await;
        let response = reqwest::Client::new()
            .get(format!("http://{addr}/api/status"))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[test]
    fn a_public_bind_requires_a_token() {
        assert!(check_bind("127.0.0.1:8787", None).is_ok());
        assert!(check_bind("localhost:8787", None).is_ok());
        assert!(check_bind("[::1]:8787", None).is_ok());
        let refused = check_bind("0.0.0.0:12001", None).unwrap_err();
        assert!(refused.contains("AXO_WEB_TOKEN"), "{refused}");
        assert!(check_bind("0.0.0.0:12001", Some("rahasia")).is_ok());
        assert!(check_bind("0.0.0.0:12001", Some("   ")).is_err());
    }

    #[test]
    fn token_comparison_is_exact() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"abcd"));
    }

    #[tokio::test]
    async fn a_restart_reopens_the_last_conversation() {
        let dir = fresh_dir();
        let addr = spawn_server(state_in(&dir)).await;
        let created: serde_json::Value = reqwest::Client::new()
            .post(format!("http://{addr}/api/sessions"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let id = created["id"].as_str().unwrap().to_string();

        let restarted = state_in(&dir);
        let mut agent = restarted.agent.lock().await;
        assert_eq!(agent.session_id(), DEFAULT_SESSION_ID, "not resumed yet");
        resume_last_session(&mut agent).unwrap();
        assert_eq!(agent.session_id(), id, "the last conversation comes back");
    }

    #[tokio::test]
    async fn assets_are_revalidated_instead_of_cached_for_a_day() {
        let addr = spawn_server(state()).await;
        let client = reqwest::Client::new();
        let first = client
            .get(format!("http://{addr}/assets/app.js"))
            .send()
            .await
            .unwrap();
        assert_eq!(first.status(), StatusCode::OK);
        assert_eq!(
            first
                .headers()
                .get("cache-control")
                .and_then(|value| value.to_str().ok()),
            Some("no-cache"),
            "a replaced binary must not leave a stale client on the phone"
        );
        let etag = first
            .headers()
            .get("etag")
            .and_then(|value| value.to_str().ok())
            .expect("an etag is required for revalidation")
            .to_string();

        let again = client
            .get(format!("http://{addr}/assets/app.js"))
            .header("if-none-match", etag)
            .send()
            .await
            .unwrap();
        assert_eq!(again.status(), StatusCode::NOT_MODIFIED);
    }

    #[tokio::test]
    async fn sessions_can_be_created_activated_and_deleted() {
        let state = state();
        let addr = spawn_server(state).await;
        let client = reqwest::Client::new();
        let base = format!("http://{addr}/api");

        let created: serde_json::Value = client
            .post(format!("{base}/sessions"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let new_id = created["id"].as_str().unwrap().to_string();
        assert!(new_id.starts_with("sess-"));

        let list: Vec<serde_json::Value> = client
            .get(format!("{base}/sessions"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let active = list
            .iter()
            .find(|entry| entry["active"] == true)
            .expect("one session must be active");
        assert_eq!(
            active["id"],
            serde_json::json!(new_id),
            "the new session becomes active"
        );
        assert_eq!(list.len(), 2, "the original session is still listed");

        let activated = client
            .post(format!("{base}/sessions/web/activate"))
            .send()
            .await
            .unwrap();
        assert_eq!(activated.status(), StatusCode::OK);
        let list: Vec<serde_json::Value> = client
            .get(format!("{base}/sessions"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(
            list.iter().find(|entry| entry["active"] == true).unwrap()["id"],
            serde_json::json!("web")
        );

        let deleted = client
            .delete(format!("{base}/sessions/{new_id}"))
            .send()
            .await
            .unwrap();
        assert_eq!(deleted.status(), StatusCode::OK);
        let refusing = client
            .delete(format!("{base}/sessions/web"))
            .send()
            .await
            .unwrap();
        assert_eq!(refusing.status(), StatusCode::CONFLICT);

        let missing = client
            .post(format!("{base}/sessions/tidak-ada/activate"))
            .send()
            .await
            .unwrap();
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn cancel_reports_when_nothing_is_running() {
        let response = cancel_turn(State(state())).await;
        assert_eq!(response.status(), StatusCode::CONFLICT);
    }

    #[tokio::test]
    async fn cancel_flips_the_running_turn_token() {
        let state = state();
        let token = CancelToken::new();
        *state.cancel.lock().await = Some(token.clone());
        let response = cancel_turn(State(state.clone())).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert!(token.is_cancelled());
        assert!(
            state.cancel.lock().await.is_some(),
            "the slot is cleared by the turn task"
        );
    }

    #[tokio::test]
    async fn the_picker_offers_the_uncensored_model_in_its_own_group() {
        let groups = models(State(state())).await.0;
        let uncensored = groups
            .iter()
            .find(|group| group.id == "uncensored")
            .expect("uncensored group");
        assert_eq!(uncensored.models.len(), 2);
        assert_eq!(uncensored.models[0].id, "dolphin3.0-qwen2.5-0.5b");
        assert!(uncensored.models[0].local, "dolphin runs inside axo");
        assert_eq!(uncensored.models[1].id, "LFM2.5-350M-Uncensored-i1");
        assert_eq!(
            uncensored.models[1].hf_repo.as_deref(),
            Some("mradermacher/LFM2.5-350M-Uncensored-i1-GGUF")
        );
        let umum = groups.iter().find(|group| group.id == "umum").unwrap();
        assert!(
            umum.models
                .iter()
                .all(|model| !model.id.contains("Uncensored")),
            "uncensored models must not be mixed into the general group"
        );
    }

    #[tokio::test]
    async fn selecting_a_model_repoints_the_shared_client() {
        let state = state();
        let response = select_model(
            State(state.clone()),
            Json(SelectModel {
                id: "LFM2.5-350M-Uncensored-i1".into(),
            }),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(*state.model.lock().await, "LFM2.5-350M-Uncensored-i1");

        let agent = state.agent.lock().await;
        let config = agent.backend().config();
        assert_eq!(config.model, "LFM2.5-350M-Uncensored-i1");
        assert_eq!(config.base_url, "http://127.0.0.1:8976/v1");
        assert_eq!(
            agent.store().kv_get(ACTIVE_MODEL_KEY).unwrap().as_deref(),
            Some("LFM2.5-350M-Uncensored-i1"),
            "the choice has to survive a restart"
        );
    }

    #[test]
    fn a_failed_tool_event_carries_the_reason() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut observer = SseObserver {
            tx,
            last_phase: None,
        };
        observer.tool_finished(&ToolResult::error("terminal", "mail: command not found"));
        let frame = rx.try_recv().expect("one frame");
        let text = format!("{frame:?}");
        assert!(text.contains("event: tool"), "{text}");
        assert!(text.contains("terminal: mail: command not found"), "{text}");
    }

    #[tokio::test]
    async fn switching_is_refused_while_a_turn_runs() {
        let state = state();
        *state.cancel.lock().await = Some(CancelToken::new());
        let response = select_model(
            State(state.clone()),
            Json(SelectModel {
                id: "LFM2.5-350M-Uncensored-i1".into(),
            }),
        )
        .await;
        assert_eq!(
            response.status(),
            StatusCode::CONFLICT,
            "the picker must answer instead of waiting on the turn"
        );
        assert_eq!(*state.model.lock().await, "model");
    }

    #[tokio::test]
    async fn the_uncensored_model_narrows_the_tool_contract() {
        let state = state();
        select_model(
            State(state.clone()),
            Json(SelectModel {
                id: "LFM2.5-350M-Uncensored-i1".into(),
            }),
        )
        .await;
        let agent = state.agent.lock().await;
        assert_eq!(
            agent.tool_names(),
            vec!["terminal".to_string()],
            "a 350M model is only asked to run one tool"
        );
        drop(agent);

        select_model(
            State(state.clone()),
            Json(SelectModel {
                id: "qwen2.5-7b-instruct".into(),
            }),
        )
        .await;
        let agent = state.agent.lock().await;
        assert!(
            agent.tool_names().len() > 1,
            "the full contract comes back with a bigger model"
        );
    }

    #[tokio::test]
    async fn the_state_handle_and_the_agent_share_one_client() {
        let state = state();
        state.client.set_model("lain", "http://127.0.0.1:9999/v1");
        let agent = state.agent.lock().await;
        assert_eq!(agent.backend().config().model, "lain");
        assert_eq!(
            agent.backend().config().base_url,
            "http://127.0.0.1:9999/v1"
        );
    }

    #[tokio::test]
    async fn an_unknown_model_is_refused() {
        let state = state();
        let response = select_model(
            State(state.clone()),
            Json(SelectModel {
                id: "tidak-ada".into(),
            }),
        )
        .await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(*state.model.lock().await, "model", "nothing changed");
    }

    #[test]
    fn the_model_started_with_is_always_offered() {
        let catalog = catalog_for(
            &fresh_dir(),
            "mistral-small",
            "mistral-small".into(),
            "http://127.0.0.1:8080/v1",
        );
        let entry = catalog
            .find("mistral-small")
            .expect("the env model is listed");
        assert_eq!(entry.label, "mistral-small");
        assert_eq!(catalog.groups.last().unwrap().id, "aktif");
    }

    /// A model the catalogue does not know still has to be reachable through
    /// the picker, or its own badge claims it is offline while it answers.
    #[test]
    fn the_env_model_keeps_the_endpoint_it_was_started_with() {
        let catalog = catalog_for(
            &fresh_dir(),
            "qwen2.5-3b-instruct",
            "qwen2.5-3b-instruct".into(),
            "http://127.0.0.1:8975/v1",
        );
        let entry = catalog.find("qwen2.5-3b-instruct").expect("listed");
        assert_eq!(entry.base_url, "http://127.0.0.1:8975/v1");
    }

    #[test]
    fn a_saved_model_is_reapplied_on_startup() {
        let dir = fresh_dir();
        let state = state_in(&dir);
        {
            let agent = state.agent.blocking_lock();
            agent
                .store()
                .kv_set(ACTIVE_MODEL_KEY, "LFM2.5-350M-Uncensored-i1")
                .unwrap();
        }
        let catalog = Catalog::bundled();
        let mut agent = state.agent.blocking_lock();
        let active = restore_model(&mut agent, &catalog);
        assert_eq!(active, "LFM2.5-350M-Uncensored-i1");
        assert_eq!(
            agent.backend().config().base_url,
            "http://127.0.0.1:8976/v1"
        );
    }

    #[tokio::test]
    async fn todo_and_skills_endpoints_are_empty_but_valid() {
        let state = state();
        let plan = todos(State(state.clone())).await.0;
        assert_eq!(plan["total"], 0);
        let skills = skills(State(state)).await.0;
        assert!(skills.is_empty());
    }
}
