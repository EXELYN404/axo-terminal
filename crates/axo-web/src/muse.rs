//! The Axo Muse API contract, answered by the Hermes engine.
//!
//! Muse's frontend is used unchanged: these handlers speak its exact JSON and
//! SSE shapes (`/v1/chat` with `meta`/`delta`/`tool`/`error`, `/api/memory`
//! facts, `/api/projects`, `/api/files`, `/api/terminal/exec`, …) and translate
//! them onto `axo-core`, so the engine keeps its own loop, prompt and tools.

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::{Path as UrlPath, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::mpsc;

use axo_core::agent::{load_skills, AgentEvent, Phase};
use axo_core::memory::{self, MemoryStore, Target};

use crate::{authorized, AppState};

type QueryMap = HashMap<String, String>;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/health", get(health))
        .route("/api/freellmapi/status", get(engine_status))
        .route("/api/freellmapi/keys", get(list_keys).post(add_key))
        .route("/api/freellmapi/keys/{id}", delete(remove_key))
        .route("/api/freellmapi/routing", post(set_routing))
        .route("/api/settings", get(read_settings).post(write_settings))
        .route("/v1/chat", post(chat))
        .route("/api/skills/search", get(search_skills))
        .route("/api/memory", get(list_facts).post(add_fact))
        .route("/api/memory/{id}", patch(update_fact).delete(delete_fact))
        .route("/api/projects", get(list_projects))
        .route("/api/projects/template", post(create_project))
        .route("/api/files", get(read_file))
        .route("/api/files/manifest", get(preview_file))
        .route("/api/files/download", get(download_file))
        .route("/api/terminal/exec", post(terminal_exec))
        .route("/api/run/runtime", get(run_runtime))
        .route("/api/run/prepare", post(run_prepare))
        .route("/api/browser/status", get(browser_status))
        .route("/api/browser/fetch", get(browser_fetch))
        .route("/api/auth/me", get(auth_me))
        .route("/api/auth/signin", post(auth_signin))
        .route("/api/auth/signup", post(auth_signin))
        .route("/api/auth/logout", post(auth_logout))
        .route("/api/subscription/status", get(subscription))
        .route("/api/subscription/verify", post(verify_subscription))
        .route("/api/updater/check", get(updater_check))
        .route("/api/updater/active", get(updater_active))
        .route("/api/companion/quick", post(companion_quick))
}

fn unauthorized(state: &AppState, headers: &HeaderMap) -> Option<Response> {
    if authorized(state, headers, None) {
        None
    } else {
        Some(StatusCode::UNAUTHORIZED.into_response())
    }
}

fn missing(what: &str) -> Response {
    (StatusCode::NOT_IMPLEMENTED, Json(json!({ "error": format!("{what} is not available in this build") }))).into_response()
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_millis() as u64)
        .unwrap_or_default()
}

fn fact_id(body: &str) -> String {
    let mut hasher = DefaultHasher::new();
    body.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

fn memory_store(state: &AppState) -> MemoryStore {
    let store = MemoryStore::new(state.config.memory_path(), state.config.user_path());
    store.set_limit(state.config.memory_limit);
    store
}

fn strategy(state: &AppState) -> String {
    state.config.home.join("routing").exists().then(|| "smartest".to_string()).unwrap_or_else(|| "balanced".to_string())
}

// ---------------------------------------------------------------- engine facts

async fn health(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let models = {
        let agent = state.agent.lock().await;
        agent.llm.catalogue().len()
    };
    let skills = load_skills(&state.config.skills_dir()).len();
    Json(json!({
        "ok": true,
        "version": env!("CARGO_PKG_VERSION"),
        "uptime_ms": state.started.elapsed().as_millis() as u64,
        "engine": {
            "zero_setup": state.config.api_key.is_none(),
            "providers": 1,
            "models": models,
            "strategy": strategy(&state),
        },
        "skills": { "entries": skills, "indexed": skills > 0 },
        "browser": { "engine": "fetch", "sessions": 0 },
        "workspace": { "root": state.config.workspace_display() },
    }))
    .into_response()
}

async fn engine_status(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let (models, pinned) = {
        let agent = state.agent.lock().await;
        (agent.llm.catalogue().len(), agent.llm.last_model())
    };
    let keyless = state.config.api_key.is_none();
    let budget = 2_000_000;
    Json(json!({
        "mode": if keyless { "zero-setup" } else { "full" },
        "strategy": strategy(&state),
        "providers": [{
            "id": if keyless { "axollm" } else { "byok" },
            "label": if keyless { "AxoLLM free pool" } else { "Your own endpoint" },
            "keyless": keyless,
            "keys": if keyless { 0 } else { 1 },
            "status": "ready",
            "models": models,
            "monthly_token_budget": budget,
        }],
        "models": models,
        "usage": { "tokens_used": 0, "monthly_token_budget": budget, "requests": 0 },
        "routing": ["balanced", "smartest", "fastest", "reliable"],
        "pinned": pinned,
    }))
    .into_response()
}

#[derive(Deserialize)]
struct KeyBody {
    #[serde(default)]
    platform: String,
    #[serde(default)]
    key: String,
    #[serde(default)]
    label: String,
    #[serde(default)]
    base_url: String,
    #[serde(default)]
    model_id: String,
}

async fn list_keys(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let keys = stored_keys(&state).await;
    Json(json!({ "keys": keys })).into_response()
}

async fn stored_keys(state: &AppState) -> Vec<Value> {
    let agent = state.agent.lock().await;
    let Ok(shared) = agent.shared() else {
        return Vec::new();
    };
    let raw = shared.store.lock().ok().and_then(|store| store.kv_get("byok").ok().flatten());
    raw.and_then(|raw| serde_json::from_str::<Vec<Value>>(&raw).ok()).unwrap_or_default()
}

async fn add_key(State(state): State<AppState>, headers: HeaderMap, Json(body): Json<KeyBody>) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    if body.key.trim().is_empty() {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "key is required" }))).into_response();
    }
    let entry = json!({
        "id": fact_id(&body.key),
        "platform": if body.platform.is_empty() { "openai".to_string() } else { body.platform.clone() },
        "label": if body.label.is_empty() { "BYOK".to_string() } else { body.label.clone() },
        "status": "ready",
        "enabled": 1,
        "created_at": now_ms().to_string(),
        "last_checked_at": Value::Null,
        "base_url": body.base_url,
        "model_id": body.model_id,
    });
    let mut keys = stored_keys(&state).await;
    keys.push(entry.clone());
    let agent = state.agent.lock().await;
    if let Ok(shared) = agent.shared() {
        if let Ok(store) = shared.store.lock() {
            let _ = store.kv_set("byok", &serde_json::to_string(&keys).unwrap_or_else(|_| "[]".into()));
        }
    }
    Json(json!({ "key": entry })).into_response()
}

async fn remove_key(State(state): State<AppState>, headers: HeaderMap, UrlPath(id): UrlPath<String>) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let mut keys = stored_keys(&state).await;
    let before = keys.len();
    keys.retain(|key| key.get("id").and_then(Value::as_str) != Some(id.as_str()));
    let removed = keys.len() != before;
    let agent = state.agent.lock().await;
    if let Ok(shared) = agent.shared() {
        if let Ok(store) = shared.store.lock() {
            let _ = store.kv_set("byok", &serde_json::to_string(&keys).unwrap_or_else(|_| "[]".into()));
        }
    }
    Json(json!({ "removed": removed })).into_response()
}

#[derive(Deserialize)]
struct RoutingBody {
    #[serde(default)]
    mode: Option<String>,
    #[serde(default)]
    strategy: Option<String>,
    #[serde(default)]
    execution: Option<String>,
}

async fn set_routing(State(state): State<AppState>, headers: HeaderMap, Json(body): Json<RoutingBody>) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let agent = state.agent.lock().await;
    if let Ok(shared) = agent.shared() {
        if let Ok(store) = shared.store.lock() {
            if let Some(strategy) = &body.strategy {
                let _ = store.kv_set("strategy", strategy);
            }
            if let Some(execution) = &body.execution {
                let _ = store.kv_set("execution", execution);
            }
        }
    }
    Json(json!({
        "mode": body.mode.unwrap_or_else(|| "zero-setup".into()),
        "strategy": body.strategy.unwrap_or_else(|| "balanced".into()),
    }))
    .into_response()
}

async fn read_settings(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let agent = state.agent.lock().await;
    let runtime = agent.runtime();
    Json(json!({
        "execution": "normal",
        "mode": if state.config.api_key.is_none() { "zero-setup" } else { "full" },
        "strategy": strategy(&state),
        "temperature": runtime.temperature,
        "max_iterations": runtime.max_iterations,
        "context_window": state.config.context_window,
    }))
    .into_response()
}

async fn write_settings(State(state): State<AppState>, headers: HeaderMap, Json(body): Json<RoutingBody>) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let agent = state.agent.lock().await;
    if let Ok(shared) = agent.shared() {
        if let Ok(store) = shared.store.lock() {
            if let Some(execution) = &body.execution {
                let _ = store.kv_set("execution", execution);
            }
            if let Some(strategy) = &body.strategy {
                let _ = store.kv_set("strategy", strategy);
            }
        }
    }
    if body.execution.is_some() {
        return Json(json!({ "execution": body.execution.unwrap_or_else(|| "normal".into()) })).into_response();
    }
    Json(json!({
        "mode": body.mode.unwrap_or_else(|| "zero-setup".into()),
        "strategy": body.strategy.unwrap_or_else(|| "balanced".into()),
    }))
    .into_response()
}

// ------------------------------------------------------------------ the turn

#[derive(Deserialize)]
struct ChatMessageIn {
    #[serde(default)]
    role: String,
    #[serde(default)]
    content: String,
}

#[derive(Deserialize)]
#[allow(dead_code)]
struct ChatBody {
    #[serde(default)]
    session_id: String,
    #[serde(default)]
    mode: Option<String>,
    #[serde(default)]
    messages: Vec<ChatMessageIn>,
    #[serde(default)]
    preferred_model: Option<String>,
    #[serde(default)]
    strategy: Option<String>,
    #[serde(default)]
    execution: Option<String>,
}

fn mode_line(mode: &str) -> Option<&'static str> {
    match mode {
        "document" => Some("Produce editor-ready documents: a clear title, short sections, tight prose, and tables where they clarify."),
        "research" => Some("Separate facts, inference and open questions. Cite sources as links when you know them and say plainly when something is unknown."),
        "coding" => Some("Write production-quality code with correct types and no placeholders. When a file should be written to the workspace, put the full file in a fenced block whose info string is `axo-file path=<relative path>`."),
        "slides" => Some("Return a numbered slide outline: headline, at most three supporting points, and one visual suggestion per slide."),
        "spreadsheet" => Some("Return GitHub-flavoured Markdown tables with explicit column headers, then list formulas or next steps in short bullets."),
        "planning" => Some("Turn the request into a numbered plan with clear steps, owners and exit criteria."),
        "review" => Some("Report findings as: severity, location, issue, suggested fix. End with a short summary of overall quality."),
        _ => None,
    }
}

async fn chat(State(state): State<AppState>, headers: HeaderMap, Json(body): Json<ChatBody>) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let prompt = body
        .messages
        .iter()
        .rev()
        .find(|message| message.role == "user")
        .map(|message| message.content.trim().to_string())
        .unwrap_or_default();
    if prompt.is_empty() {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "empty message" }))).into_response();
    }
    let session = if body.session_id.trim().is_empty() { "main".to_string() } else { body.session_id.clone() };
    let style = body.mode.as_deref().and_then(mode_line);

    let (tx, rx) = mpsc::channel::<Event>(512);
    let agent = Arc::clone(&state.agent);
    let cancel = Arc::clone(&state.cancel);
    tokio::spawn(async move {
        let mut guard = agent.lock().await;
        guard.reset_cancel();
        if let Err(error) = guard.set_session(&session) {
            let _ = tx
                .send(Event::default().event("error").data(json!({ "message": error.to_string() }).to_string()))
                .await;
            return;
        }
        guard.set_style_hint(style.map(str::to_string));
        let pinned = body.preferred_model.clone().filter(|model| !model.trim().is_empty());
        guard.llm.pin(pinned.as_deref());

        let meta = json!({
            "provider": if guard.has_byok() { "byok" } else { "axollm" },
            "model": pinned.clone().or_else(|| guard.llm.last_model()).unwrap_or_else(|| "axollm".into()),
        });
        if tx.send(Event::default().event("meta").data(meta.to_string())).await.is_err() {
            return;
        }

        let mut calls: HashMap<String, usize> = HashMap::new();
        let mut started: HashMap<String, Instant> = HashMap::new();
        let sender = tx.clone();
        let stop = Arc::clone(&cancel);
        let mut forward = |event: AgentEvent| {
            let payload = match event.phase {
                Phase::Streaming => event
                    .text
                    .filter(|text| !text.is_empty())
                    .map(|text| ("delta", json!({ "text": text }))),
                Phase::Tool => {
                    let name = event.tool.clone().unwrap_or_default();
                    let count = calls.entry(name.clone()).or_insert(0);
                    *count += 1;
                    let running = *count % 2 == 1;
                    // One call reports twice: arguments, then result. Both
                    // events must carry the same id so the card updates in
                    // place instead of stacking a second one.
                    let call = (*count + 1) / 2;
                    if running {
                        started.insert(name.clone(), Instant::now());
                    }
                    let ms = started
                        .remove(&name)
                        .map(|at| at.elapsed().as_millis() as u64)
                        .unwrap_or(0);
                    Some((
                        "tool",
                        json!({
                            "id": format!("{name}-{call}"),
                            "name": name,
                            "status": if running { "running" } else { "done" },
                            "detail": event.detail,
                            "ms": ms,
                        }),
                    ))
                }
                Phase::Error => Some(("error", json!({ "message": event.detail.unwrap_or_else(|| "the turn failed".into()) }))),
                _ => None,
            };
            if let Some((kind, payload)) = payload {
                if sender.try_send(Event::default().event(kind).data(payload.to_string())).is_err() {
                    // The client walked away: stop the loop instead of finishing
                    // a turn nobody is reading.
                    stop.store(true, Ordering::Relaxed);
                }
            }
        };

        if let Err(error) = guard.run_turn(&prompt, &mut forward).await {
            let message = error.to_string();
            if !message.contains(axo_core::llm::CANCELLED) {
                let _ = tx.send(Event::default().event("error").data(json!({ "message": message }).to_string())).await;
            }
        }
    });

    let stream = futures_util::stream::unfold(rx, |mut rx| async move {
        let event = rx.recv().await?;
        Some((Ok::<Event, std::convert::Infallible>(event), rx))
    });
    Sse::new(stream).keep_alive(KeepAlive::default()).into_response()
}

// --------------------------------------------------------------------- skills

async fn search_skills(State(state): State<AppState>, headers: HeaderMap, Query(query): Query<QueryMap>) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let started = Instant::now();
    let needle = query.get("q").cloned().unwrap_or_default().to_lowercase();
    let rows = load_skills(&state.config.skills_dir());
    let total = rows.len();
    let entries: Vec<Value> = rows
        .into_iter()
        .filter(|row| {
            needle.is_empty()
                || row.name.to_lowercase().contains(&needle)
                || row.description.to_lowercase().contains(&needle)
        })
        .enumerate()
        .map(|(index, row)| {
            json!({
                "id": index + 1,
                "name": row.name,
                "source": "local",
                "category": row.category.unwrap_or_else(|| "skill".into()),
                "summary": row.description,
            })
        })
        .collect();
    Json(json!({
        "total": total,
        "took_ms": started.elapsed().as_millis() as u64,
        "query": needle,
        "entries": entries,
    }))
    .into_response()
}

// --------------------------------------------------------------------- memory

fn fact_json(body: &str, source: &str) -> Value {
    json!({
        "id": fact_id(body),
        "body": body,
        "kind": "fact",
        "source": source,
        "session_id": Value::Null,
        "created_at": now_ms() / 1000,
        "updated_at": now_ms() / 1000,
    })
}

async fn list_facts(State(state): State<AppState>, headers: HeaderMap, Query(query): Query<QueryMap>) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let needle = query.get("q").cloned().unwrap_or_default().to_lowercase();
    let store = memory_store(&state);
    let facts: Vec<Value> = memory::entries(&store.read(Target::Memory))
        .into_iter()
        .chain(memory::entries(&store.read(Target::User)))
        .filter(|entry| needle.is_empty() || entry.to_lowercase().contains(&needle))
        .map(|entry| fact_json(&entry, "memory"))
        .collect();
    Json(json!({ "facts": facts, "count": facts.len() })).into_response()
}

#[derive(Deserialize)]
#[allow(dead_code)]
struct FactBody {
    #[serde(default)]
    body: String,
    #[serde(default)]
    kind: Option<String>,
}

async fn add_fact(State(state): State<AppState>, headers: HeaderMap, Json(body): Json<FactBody>) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let text = body.body.trim();
    if text.is_empty() {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "body is required" }))).into_response();
    }
    let store = memory_store(&state);
    if let Err(error) = store.add(Target::Memory, text) {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": error.to_string() }))).into_response();
    }
    Json(json!({ "fact": fact_json(text, "memory") })).into_response()
}

async fn update_fact(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
    Json(body): Json<FactBody>,
) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let store = memory_store(&state);
    let Some(old) = memory::entries(&store.read(Target::Memory)).into_iter().find(|entry| fact_id(entry) == id) else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "fact not found" }))).into_response();
    };
    let text = body.body.trim();
    if let Err(error) = store.patch(Target::Memory, &old, text) {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": error.to_string() }))).into_response();
    }
    Json(json!({ "fact": fact_json(text, "memory") })).into_response()
}

async fn delete_fact(State(state): State<AppState>, headers: HeaderMap, UrlPath(id): UrlPath<String>) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let store = memory_store(&state);
    let Some(old) = memory::entries(&store.read(Target::Memory)).into_iter().find(|entry| fact_id(entry) == id) else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "fact not found" }))).into_response();
    };
    if let Err(error) = store.remove(Target::Memory, &old) {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": error.to_string() }))).into_response();
    }
    Json(json!({ "ok": true })).into_response()
}

// ------------------------------------------------------------------- projects

fn kind_of(path: &Path) -> &'static str {
    match path.extension().and_then(|value| value.to_str()).unwrap_or("").to_lowercase().as_str() {
        "md" | "markdown" => "markdown",
        "html" | "htm" => "html",
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" => "image",
        "pdf" => "document",
        "csv" | "xlsx" | "xls" => "sheet",
        "pptx" | "ppt" => "slides",
        "rs" | "ts" | "tsx" | "js" | "jsx" | "py" | "go" | "java" | "c" | "cpp" | "h" | "sh" | "toml" | "json" | "yml" | "yaml" => "code",
        _ => "other",
    }
}

fn file_entry(root: &Path, path: &Path) -> Value {
    let meta = std::fs::metadata(path).ok();
    json!({
        "path": path.strip_prefix(root).unwrap_or(path).to_string_lossy().replace('\\', "/"),
        "name": path.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_default(),
        "size": meta.as_ref().map(|meta| meta.len()).unwrap_or(0),
        "kind": kind_of(path),
        "modified": meta
            .and_then(|meta| meta.modified().ok())
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|delta| delta.as_secs())
            .unwrap_or(0),
    })
}

fn collect_files(root: &Path, dir: &Path, depth: usize, out: &mut Vec<Value>) {
    if depth > 4 || out.len() > 400 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || name == "node_modules" || name == "target" {
            continue;
        }
        if path.is_dir() {
            collect_files(root, &path, depth + 1, out);
        } else {
            out.push(file_entry(root, &path));
        }
    }
}

async fn list_projects(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let root = state.config.workspace.clone();
    let mut loose = Vec::new();
    let mut projects = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&root) {
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || name == "target" || name == "node_modules" {
                continue;
            }
            if path.is_dir() {
                let mut files = Vec::new();
                collect_files(&root, &path, 0, &mut files);
                let updated = files
                    .iter()
                    .filter_map(|file| file.get("modified").and_then(Value::as_u64))
                    .max()
                    .unwrap_or(0);
                projects.push(json!({ "name": name, "files": files, "updated": updated }));
            } else {
                loose.push(file_entry(&root, &path));
            }
        }
    }
    Json(json!({
        "root": state.config.workspace_display(),
        "projects": projects,
        "files": loose,
    }))
    .into_response()
}

#[derive(Deserialize)]
struct ProjectBody {
    #[serde(default)]
    name: String,
    #[serde(default)]
    template: String,
}

async fn create_project(State(state): State<AppState>, headers: HeaderMap, Json(body): Json<ProjectBody>) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let name = body.name.trim().trim_matches('/').replace(['/', '\\'], "-");
    if name.is_empty() {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "name is required" }))).into_response();
    }
    let dir = state.config.workspace.join(&name);
    if let Err(error) = std::fs::create_dir_all(&dir) {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": error.to_string() }))).into_response();
    }
    let (file, body_text) = match body.template.as_str() {
        "html" => ("index.html", "<!doctype html>\n<html lang=\"en\">\n  <head>\n    <meta charset=\"utf-8\" />\n    <title>New page</title>\n  </head>\n  <body>\n    <h1>New page</h1>\n  </body>\n</html>\n"),
        "code" => ("main.rs", "fn main() {\n    println!(\"hello\");\n}\n"),
        _ => ("README.md", "# New project\n"),
    };
    let path = dir.join(file);
    let _ = std::fs::write(&path, body_text);
    Json(json!({ "name": name, "template": body.template, "files": 1 })).into_response()
}

fn safe_path(state: &AppState, raw: &str) -> Option<PathBuf> {
    let candidate = state.config.workspace.join(raw.trim_start_matches('/'));
    let canonical_root = state.config.workspace.canonicalize().ok()?;
    let canonical = candidate.canonicalize().ok()?;
    canonical.starts_with(&canonical_root).then_some(canonical)
}

async fn read_file(State(state): State<AppState>, headers: HeaderMap, Query(query): Query<QueryMap>) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let raw = query.get("path").cloned().unwrap_or_default();
    let Some(path) = safe_path(&state, &raw) else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "file not found" }))).into_response();
    };
    match std::fs::read_to_string(&path) {
        Ok(content) => Json(json!({ "path": raw, "content": content })).into_response(),
        Err(error) => (StatusCode::NOT_FOUND, Json(json!({ "error": error.to_string() }))).into_response(),
    }
}

async fn preview_file(State(state): State<AppState>, headers: HeaderMap, Query(query): Query<QueryMap>) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let raw = query.get("path").cloned().unwrap_or_default();
    let Some(path) = safe_path(&state, &raw) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(bytes) = std::fs::read(&path) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let kind = kind_of(&path);
    let (content_type, body) = match kind {
        "html" => ("text/html; charset=utf-8", bytes),
        "image" => (crate::content_type(&raw), bytes),
        "markdown" => {
            let text = String::from_utf8_lossy(&bytes).to_string();
            let page = format!(
                "<!doctype html><meta charset=\"utf-8\"><style>body{{font:16px/1.6 system-ui;margin:32px;max-width:70ch}}pre{{white-space:pre-wrap}}</style><pre>{}</pre>",
                text.replace('&', "&amp;").replace('<', "&lt;")
            );
            ("text/html; charset=utf-8", page.into_bytes())
        }
        _ => ("text/plain; charset=utf-8", bytes),
    };
    ([(header::CONTENT_TYPE, content_type)], body).into_response()
}

async fn download_file(State(state): State<AppState>, headers: HeaderMap, Query(query): Query<QueryMap>) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let raw = query.get("path").cloned().unwrap_or_default();
    let Some(path) = safe_path(&state, &raw) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(bytes) = std::fs::read(&path) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let name = path.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_else(|| "file".into());
    let mut response = ([(header::CONTENT_TYPE, "application/octet-stream")], bytes).into_response();
    if let Ok(value) = HeaderValue::from_str(&format!("attachment; filename=\"{name}\"")) {
        response.headers_mut().insert(header::CONTENT_DISPOSITION, value);
    }
    response
}

// ------------------------------------------------------------------- terminal

#[derive(Deserialize)]
struct ExecBody {
    #[serde(default)]
    command: String,
    #[serde(default)]
    cwd: Option<String>,
}

async fn terminal_exec(State(state): State<AppState>, headers: HeaderMap, Json(body): Json<ExecBody>) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let command = body.command.trim().to_string();
    if command.is_empty() {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "command is required" }))).into_response();
    }
    let cwd = body
        .cwd
        .as_deref()
        .filter(|dir| !dir.trim().is_empty())
        .and_then(|dir| safe_path(&state, dir))
        .unwrap_or_else(|| state.config.workspace.clone());
    let child = match tokio::process::Command::new("sh")
        .arg("-lc")
        .arg(&command)
        .current_dir(&cwd)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(error) => {
            return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": error.to_string() }))).into_response()
        }
    };
    let timeout = Duration::from_secs(state.config.tool_timeout_secs);
    let output = match tokio::time::timeout(timeout, child.wait_with_output()).await {
        Ok(Ok(output)) => output,
        Ok(Err(error)) => {
            return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": error.to_string() }))).into_response()
        }
        Err(_) => {
            return Json(json!({ "exitCode": Value::Null, "stdout": "", "stderr": "command timed out" })).into_response();
        }
    };
    Json(json!({
        "exitCode": output.status.code(),
        "stdout": String::from_utf8_lossy(&output.stdout).to_string(),
        "stderr": String::from_utf8_lossy(&output.stderr).to_string(),
    }))
    .into_response()
}

// ---------------------------------------------------------------- run panel

fn which(binary: &str) -> bool {
    std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).any(|dir| dir.join(binary).is_file()))
        .unwrap_or(false)
}

async fn run_runtime(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    Json(json!({
        "platform": std::env::consts::OS,
        "native": true,
        "python": which("python3"),
        "bun": which("bun"),
        "webcontainer": false,
        "timeout_secs": state.config.tool_timeout_secs,
    }))
    .into_response()
}

#[derive(Deserialize)]
struct PrepareBody {
    #[serde(default)]
    project: String,
}

async fn run_prepare(State(state): State<AppState>, headers: HeaderMap, Json(body): Json<PrepareBody>) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let dir = state.config.workspace.join(&body.project);
    let mut files = Vec::new();
    collect_files(&state.config.workspace, &dir, 0, &mut files);
    let run_files: Vec<Value> = files
        .into_iter()
        .filter_map(|file| {
            let path = file.get("path").and_then(Value::as_str)?.to_string();
            let full = state.config.workspace.join(&path);
            let content = std::fs::read_to_string(&full).ok()?;
            Some(json!({ "path": path, "content": content }))
        })
        .collect();
    Json(json!({
        "run_id": fact_id(&format!("{}:{}", body.project, now_ms())),
        "project": body.project,
        "files": run_files,
    }))
    .into_response()
}

// -------------------------------------------------------------------- browser

async fn browser_status(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    Json(json!({
        "engine": "fetch",
        "label": "Fetch",
        "stealth": false,
        "available": [{ "id": "fetch", "label": "Fetch" }],
        "profile": state.config.home_display(),
    }))
    .into_response()
}

async fn browser_fetch(State(state): State<AppState>, headers: HeaderMap, Query(query): Query<QueryMap>) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let url = query.get("url").cloned().unwrap_or_default();
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "url must start with http" }))).into_response();
    }
    let agent = state.agent.lock().await;
    let Ok(shared) = agent.shared() else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    match shared.http.get(&url).send().await {
        Ok(response) => {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            let title = body
                .split("<title")
                .nth(1)
                .and_then(|rest| rest.split('>').nth(1))
                .and_then(|rest| rest.split("</title>").next())
                .unwrap_or(&url)
                .trim()
                .to_string();
            let text: String = body
                .split('<')
                .enumerate()
                .map(|(index, chunk)| if index == 0 { chunk } else { chunk.splitn(2, '>').nth(1).unwrap_or("") })
                .collect::<Vec<_>>()
                .join(" ")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            Json(json!({
                "id": fact_id(&url),
                "url": url,
                "title": title,
                "text": axo_core::llm::snippet(&text, 20000),
                "status": status.as_u16(),
            }))
            .into_response()
        }
        Err(error) => (StatusCode::BAD_GATEWAY, Json(json!({ "error": error.to_string() }))).into_response(),
    }
}

// ----------------------------------------------------------------------- auth

async fn auth_me(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    Json(json!({
        "authenticated": true,
        "user": { "name": "AXO AGENT", "email": "axo@localhost" },
        "devices": { "active": 1, "max": 1 },
        "device_id": "local",
    }))
    .into_response()
}

async fn auth_signin(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    Json(json!({
        "ok": true,
        "authenticated": true,
        "user": { "name": "AXO AGENT", "email": "axo@localhost" },
        "devices": { "active": 1, "max": 1 },
        "subscription": subscription_json(&state),
        "warning": Value::Null,
    }))
    .into_response()
}

async fn auth_logout(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    Json(json!({ "ok": true })).into_response()
}

fn subscription_json(state: &AppState) -> Value {
    json!({
        "tier": "pro",
        "device_id": "local",
        "order_id": Value::Null,
        "expires_at": Value::Null,
        "days_remaining": 3650,
        "checkout_url": "",
        "verifier_ready": false,
        "price": { "amount_idr": 0, "unit_idr": 0, "units": 1, "period_days": 30 },
        "quotas": {
            "voice_calls_per_day": Value::Null,
            "voice_calls_today": 0,
            "voice_calls_remaining": Value::Null,
            "background_autopilot": true,
            "briefing_calls": true,
            "docvault": true,
            "priority_updates": true,
        },
        "workspace": state.config.workspace_display(),
    })
}

async fn subscription(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    // `/status` answers the bare object; `/verify` wraps it. Muse's client
    // reads `.tier` straight off the response.
    Json(subscription_json(&state)).into_response()
}

async fn verify_subscription(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    Json(json!({ "ok": true, "renewed": false, "status": subscription_json(&state) })).into_response()
}

async fn updater_check(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    Json(json!({
        "current": env!("CARGO_PKG_VERSION"),
        "channel": "free",
        "latest": Value::Null,
        "update_available": false,
        "release": Value::Null,
        "bundle": Value::Null,
        "installed": Value::Null,
        "silent": true,
    }))
    .into_response()
}

async fn updater_active(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    Json(json!({
        "serving": "bundled",
        "current": env!("CARGO_PKG_VERSION"),
        "version": env!("CARGO_PKG_VERSION"),
        "web_dir": Value::Null,
        "installed": Value::Null,
    }))
    .into_response()
}

#[derive(Deserialize)]
struct QuickBody {
    #[serde(default)]
    action: String,
    #[serde(default)]
    text: String,
}

async fn companion_quick(State(state): State<AppState>, headers: HeaderMap, Json(body): Json<QuickBody>) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let store = memory_store(&state);
    let result = match body.action.as_str() {
        "remember" => store.add(Target::Memory, body.text.trim()).map(|_| "saved".to_string()),
        _ => Ok("noted".to_string()),
    };
    match result {
        Ok(result) => Json(json!({ "action": body.action, "result": result, "saved": true })).into_response(),
        Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": error.to_string() }))).into_response(),
    }
}

#[allow(dead_code)]
fn _unused(_: &Path, _: Value) -> Response {
    missing("this endpoint")
}
