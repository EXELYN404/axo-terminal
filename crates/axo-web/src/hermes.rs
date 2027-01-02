//! Hermes-native surfaces: skills, memory files, workspace, cron, toolsets.
//!
//! Each route reads or writes real engine state: `AXO_HOME/skills/` on disk,
//! `MEMORY.md` and `USER.md`, the workspace tree, the tool registry, and a
//! scheduler that runs actual turns in the background.

use std::collections::HashMap;
use std::path::{Path as FsPath, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::extract::{Path as UrlPath, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::Mutex as AsyncMutex;

use axo_core::agent::{load_skills, Agent};
use axo_core::memory::{MemoryStore, Target};
use axo_core::prompt::Platform;
use axo_core::cron::Job;
use axo_core::store::Store;
use axo_core::Config;

use crate::{authorized, AppState};

type QueryMap = HashMap<String, String>;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/skills", get(list_skills).post(create_skill))
        .route("/api/skills/install", post(install_skill))
        .route("/api/skills/{name}", get(read_skill).put(write_skill).delete(drop_skill))
        .route("/api/memory/file", get(read_memory_file).put(write_memory_file))
        .route("/api/workspace", get(list_dir))
        .route("/api/workspace/file", get(read_workspace_file))
        .route("/api/preview", get(list_preview))
        .route("/api/tools", get(list_tools))
        .route("/api/engine", get(engine_info).post(set_engine))
        .route("/api/cron", get(list_jobs).post(create_job))
        .route("/api/cron/{id}", patch(toggle_job).delete(delete_job))
        .route("/api/cron/{id}/run", post(run_now))
        .route("/api/tasks", get(list_tasks))
        .route("/api/runtime", get(read_runtime).post(write_runtime))
        .route("/api/runtime/install", post(install_runtime))
        .route("/api/runtime/reset", post(reset_runtime))
}

fn unauthorized(state: &AppState, headers: &HeaderMap) -> Option<Response> {
    if authorized(state, headers, None) {
        None
    } else {
        Some(StatusCode::UNAUTHORIZED.into_response())
    }
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|delta| delta.as_secs()).unwrap_or_default()
}

fn bad(message: &str) -> Response {
    (StatusCode::BAD_REQUEST, Json(json!({ "error": message }))).into_response()
}

fn failed(message: String) -> Response {
    (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": message }))).into_response()
}

fn skill_path(config: &Config, name: &str) -> Option<PathBuf> {
    let clean = name.trim().trim_matches('/');
    if clean.is_empty() || clean.contains("..") || clean.contains('/') {
        return None;
    }
    Some(config.skills_dir().join(clean))
}

// --------------------------------------------------------------------- skills

async fn list_skills(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let dir = state.config.skills_dir();
    let skills: Vec<Value> = load_skills(&dir)
        .into_iter()
        .map(|row| {
            let path = dir.join(&row.name).join("SKILL.md");
            let bytes = std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
            json!({
                "name": row.name,
                "description": row.description,
                "category": row.category,
                "bytes": bytes,
                "path": path.display().to_string(),
            })
        })
        .collect();
    Json(json!({ "skills": skills, "count": skills.len(), "dir": dir.display().to_string() }))
        .into_response()
}

async fn read_skill(State(state): State<AppState>, headers: HeaderMap, UrlPath(name): UrlPath<String>) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let Some(dir) = skill_path(&state.config, &name) else {
        return bad("invalid skill name");
    };
    match std::fs::read_to_string(dir.join("SKILL.md")) {
        Ok(content) => Json(json!({ "name": name, "content": content })).into_response(),
        Err(error) => (StatusCode::NOT_FOUND, Json(json!({ "error": error.to_string() }))).into_response(),
    }
}

#[derive(Deserialize)]
struct SkillBody {
    #[serde(default)]
    name: String,
    #[serde(default)]
    content: String,
}

async fn write_skill(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(name): UrlPath<String>,
    Json(body): Json<SkillBody>,
) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let Some(dir) = skill_path(&state.config, &name) else {
        return bad("invalid skill name");
    };
    if std::fs::create_dir_all(&dir).is_err() {
        return failed("cannot create the skill directory".into());
    }
    match std::fs::write(dir.join("SKILL.md"), &body.content) {
        Ok(()) => Json(json!({ "name": name, "bytes": body.content.len() })).into_response(),
        Err(error) => failed(error.to_string()),
    }
}

async fn create_skill(State(state): State<AppState>, headers: HeaderMap, Json(body): Json<SkillBody>) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let name = body.name.trim().to_lowercase().replace(' ', "-");
    let Some(dir) = skill_path(&state.config, &name) else {
        return bad("invalid skill name");
    };
    if std::fs::create_dir_all(&dir).is_err() {
        return failed("cannot create the skill directory".into());
    }
    let content = if body.content.trim().is_empty() {
        format!(
            "---\nname: {name}\ndescription: One line that tells the agent when to use this skill.\n---\n\n# {name}\n\n## When to use\n\n## Steps\n\n1. \n"
        )
    } else {
        body.content
    };
    match std::fs::write(dir.join("SKILL.md"), &content) {
        Ok(()) => Json(json!({ "name": name, "bytes": content.len() })).into_response(),
        Err(error) => failed(error.to_string()),
    }
}

async fn drop_skill(State(state): State<AppState>, headers: HeaderMap, UrlPath(name): UrlPath<String>) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let Some(dir) = skill_path(&state.config, &name) else {
        return bad("invalid skill name");
    };
    match std::fs::remove_dir_all(&dir) {
        Ok(()) => Json(json!({ "removed": name })).into_response(),
        Err(error) => (StatusCode::NOT_FOUND, Json(json!({ "error": error.to_string() }))).into_response(),
    }
}

#[derive(Deserialize)]
struct InstallBody {
    #[serde(default)]
    url: String,
    #[serde(default)]
    name: String,
}

/// Pull one SKILL.md over HTTP. Hermes skills are single markdown files, so an
/// install is a fetch plus a write — no package manager, no code execution.
async fn install_skill(State(state): State<AppState>, headers: HeaderMap, Json(body): Json<InstallBody>) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let url = body.url.trim().to_string();
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return bad("url must start with http");
    }
    let name = if body.name.trim().is_empty() {
        url.trim_end_matches('/')
            .rsplit('/')
            .find(|segment| !segment.is_empty() && *segment != "SKILL.md")
            .unwrap_or("imported-skill")
            .trim_end_matches(".md")
            .to_lowercase()
    } else {
        body.name.trim().to_lowercase().replace(' ', "-")
    };
    let Some(dir) = skill_path(&state.config, &name) else {
        return bad("invalid skill name");
    };
    let agent = state.agent.lock().await;
    let Ok(shared) = agent.shared() else {
        return failed("engine is not ready".into());
    };
    let fetched = match shared.http.get(&url).send().await {
        Ok(response) => match response.text().await {
            Ok(text) => text,
            Err(error) => return failed(error.to_string()),
        },
        Err(error) => return failed(error.to_string()),
    };
    if !fetched.contains("#") && fetched.len() < 20 {
        return bad("that URL did not return a skill file");
    }
    if std::fs::create_dir_all(&dir).is_err() {
        return failed("cannot create the skill directory".into());
    }
    match std::fs::write(dir.join("SKILL.md"), &fetched) {
        Ok(()) => Json(json!({ "name": name, "bytes": fetched.len(), "url": url })).into_response(),
        Err(error) => failed(error.to_string()),
    }
}

// --------------------------------------------------------------- memory files

fn memory_target(raw: Option<&String>) -> Target {
    match raw.map(|value| value.as_str()) {
        Some("user") => Target::User,
        _ => Target::Memory,
    }
}

async fn read_memory_file(State(state): State<AppState>, headers: HeaderMap, Query(query): Query<QueryMap>) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let target = memory_target(query.get("target"));
    let store = MemoryStore::new(state.config.memory_path(), state.config.user_path());
    let content = store.read(target);
    Json(json!({
        "target": if matches!(target, Target::User) { "user" } else { "memory" },
        "file": if matches!(target, Target::User) { "USER.md" } else { "MEMORY.md" },
        "content": content,
        "bytes": content.len(),
        "limit": state.config.memory_limit,
        "path": store_path(&state.config, target).display().to_string(),
    }))
    .into_response()
}

fn store_path(config: &Config, target: Target) -> PathBuf {
    if matches!(target, Target::User) {
        config.user_path()
    } else {
        config.memory_path()
    }
}

#[derive(Deserialize)]
struct MemoryFileBody {
    #[serde(default)]
    target: String,
    #[serde(default)]
    content: String,
}

async fn write_memory_file(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<MemoryFileBody>,
) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let target = memory_target(Some(&body.target));
    if body.content.len() > state.config.memory_limit * 4 {
        return bad("that is far past the memory budget; trim it first");
    }
    let store = MemoryStore::new(state.config.memory_path(), state.config.user_path());
    store.set_limit(state.config.memory_limit);
    match store.write(target, &body.content) {
        Ok(()) => Json(json!({
            "target": if matches!(target, Target::User) { "user" } else { "memory" },
            "bytes": body.content.len(),
        }))
        .into_response(),
        Err(error) => failed(error.to_string()),
    }
}

// ------------------------------------------------------------------ workspace

pub(crate) fn entry_kind(path: &FsPath) -> &'static str {
    match path.extension().and_then(|value| value.to_str()).unwrap_or("").to_lowercase().as_str() {
        "md" | "markdown" => "markdown",
        "html" | "htm" => "html",
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" => "image",
        "pdf" => "document",
        "csv" | "xlsx" | "xls" => "sheet",
        "rs" | "ts" | "tsx" | "js" | "jsx" | "py" | "go" | "java" | "c" | "cpp" | "h" | "sh" | "toml" | "json" | "yml" | "yaml" => "code",
        _ => "file",
    }
}

pub(crate) fn safe_join(root: &FsPath, raw: &str) -> Option<PathBuf> {
    let root = root.canonicalize().ok()?;
    let candidate = root.join(raw.trim_start_matches('/'));
    let resolved = candidate.canonicalize().ok()?;
    resolved.starts_with(&root).then_some(resolved)
}

async fn list_dir(State(state): State<AppState>, headers: HeaderMap, Query(query): Query<QueryMap>) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let raw = query.get("path").cloned().unwrap_or_default();
    let dir = safe_join(&state.config.workspace, &raw).unwrap_or_else(|| state.config.workspace.clone());
    let mut entries = Vec::new();
    if let Ok(listing) = std::fs::read_dir(&dir) {
        for entry in listing.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if name == "node_modules" || name == "target" || name == ".git" {
                continue;
            }
            let meta = entry.metadata().ok();
            entries.push(json!({
                "name": name,
                "path": path
                    .strip_prefix(&state.config.workspace)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/"),
                "dir": path.is_dir(),
                "size": meta.as_ref().map(|meta| meta.len()).unwrap_or(0),
                "modified": meta
                    .and_then(|meta| meta.modified().ok())
                    .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                    .map(|delta| delta.as_secs())
                    .unwrap_or(0),
                "kind": if path.is_dir() { "dir" } else { entry_kind(&path) },
            }));
        }
    }
    entries.sort_by(|left, right| {
        let left_dir = left.get("dir").and_then(Value::as_bool).unwrap_or(false);
        let right_dir = right.get("dir").and_then(Value::as_bool).unwrap_or(false);
        right_dir.cmp(&left_dir).then_with(|| {
            left.get("name").and_then(Value::as_str).unwrap_or("").cmp(right.get("name").and_then(Value::as_str).unwrap_or(""))
        })
    });
    Json(json!({
        "path": raw,
        "root": state.config.workspace_display(),
        "entries": entries,
    }))
    .into_response()
}

async fn read_workspace_file(State(state): State<AppState>, headers: HeaderMap, Query(query): Query<QueryMap>) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let raw = query.get("path").cloned().unwrap_or_default();
    let Some(path) = safe_join(&state.config.workspace, &raw) else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "file not found" }))).into_response();
    };
    match std::fs::read(&path) {
        Ok(bytes) => {
            let kind = entry_kind(&path);
            let text = String::from_utf8(bytes);
            match text {
                Ok(content) => Json(json!({ "path": raw, "content": content, "kind": kind, "binary": false })).into_response(),
                Err(error) => Json(json!({
                    "path": raw,
                    "content": "",
                    "kind": kind,
                    "binary": true,
                    "bytes": error.into_bytes().len(),
                }))
                .into_response(),
            }
        }
        Err(error) => (StatusCode::NOT_FOUND, Json(json!({ "error": error.to_string() }))).into_response(),
    }
}

// ------------------------------------------------------------------- toolsets

/// The sandbox the terminal tool uses, plus its install progress.
async fn read_runtime(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let runtime = axo_core::runtime::global(
        &state.config.home,
        state.config.runtime_mode,
        state.config.proot.clone(),
        state.config.rootfs_url.clone(),
    );
    Json(runtime.status_json()).into_response()
}

#[derive(Deserialize)]
struct RuntimeChoice {
    mode: Option<String>,
}

/// Switch between the device shell and Alpine; the choice outlives a restart.
async fn write_runtime(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RuntimeChoice>,
) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let runtime = axo_core::runtime::global(
        &state.config.home,
        state.config.runtime_mode,
        state.config.proot.clone(),
        state.config.rootfs_url.clone(),
    );
    if let Some(raw) = body.mode.as_deref() {
        let Some(mode) = axo_core::runtime::Mode::parse(raw) else {
            return (StatusCode::BAD_REQUEST, "mode harus 'standard' atau 'isolated'").into_response();
        };
        if mode == axo_core::runtime::Mode::Isolated && !runtime.installed() {
            return (
                StatusCode::CONFLICT,
                "lingkungan Isolated Linux belum dipasang; tekan Install Environment dulu",
            )
                .into_response();
        }
        if let Err(error) = runtime.set_mode(mode) {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
    }
    Json(runtime.status_json()).into_response()
}

/// Kick off the rootfs download; the UI polls `read_runtime` for the percent.
async fn install_runtime(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let runtime = axo_core::runtime::global(
        &state.config.home,
        state.config.runtime_mode,
        state.config.proot.clone(),
        state.config.rootfs_url.clone(),
    );
    if runtime.status().busy {
        return Json(runtime.status_json()).into_response();
    }
    let worker = Arc::clone(&runtime);
    tokio::spawn(async move {
        if let Err(error) = worker.install().await {
            eprintln!("axo: rootfs install failed: {error:#}");
        }
    });
    Json(runtime.status_json()).into_response()
}

async fn reset_runtime(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let runtime = axo_core::runtime::global(
        &state.config.home,
        state.config.runtime_mode,
        state.config.proot.clone(),
        state.config.rootfs_url.clone(),
    );
    if let Err(error) = runtime.reset() {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }
    // Isolated mode cannot outlive the environment it points at.
    if runtime.mode() == axo_core::runtime::Mode::Isolated {
        let _ = runtime.set_mode(axo_core::runtime::Mode::Standard);
    }
    Json(runtime.status_json()).into_response()
}

async fn list_tools(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let agent = state.agent.lock().await;
    let tools: Vec<Value> = agent
        .registry
        .schemas()
        .iter()
        .filter_map(|schema| {
            let function = schema.get("function")?;
            Some(json!({
                "name": function.get("name").and_then(Value::as_str).unwrap_or_default(),
                "description": function.get("description").and_then(Value::as_str).unwrap_or_default(),
                "parameters": function.get("parameters").cloned().unwrap_or(Value::Null),
            }))
        })
        .collect();
    Json(json!({ "count": tools.len(), "tools": tools })).into_response()
}

async fn engine_info(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let agent = state.agent.lock().await;
    let mut seen = std::collections::HashSet::new();
    let catalogue: Vec<Value> = agent
        .llm
        .catalogue()
        .into_iter()
        .filter_map(|entry| {
            let mut parts = entry.splitn(2, '|');
            let model = parts.next().unwrap_or_default().to_string();
            let label = parts.next().unwrap_or_default().to_string();
            seen.insert(model.clone()).then(|| json!({ "model": model, "label": label }))
        })
        .collect();
    Json(json!({
        "provider": if agent.has_byok() { "byok" } else { "axollm" },
        "label": if agent.has_byok() { "BYOK" } else { "AxoLLM" },
        "model": agent.model,
        "pinned": agent.llm.last_model(),
        "models": catalogue,
        "tools": agent.registry.names().len(),
        "zero_setup": !agent.has_byok(),
        "workspace": state.config.workspace_display(),
        "home": state.config.home_display(),
        "version": env!("CARGO_PKG_VERSION"),
    }))
    .into_response()
}

#[derive(Deserialize)]
struct EngineBody {
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    api_key: Option<String>,
    #[serde(default)]
    base_url: Option<String>,
}

async fn set_engine(State(state): State<AppState>, headers: HeaderMap, Json(body): Json<EngineBody>) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let mut agent = state.agent.lock().await;
    let clearing = body.api_key.as_deref().map(|key| key.trim().is_empty()).unwrap_or(false);
    let mut saved = serde_json::json!({});
    if clearing {
        agent.set_provider(None, None, body.model.clone());
        saved["api_key"] = serde_json::Value::Null;
        saved["base_url"] = serde_json::Value::Null;
    } else if body.api_key.is_some() || body.base_url.is_some() {
        let base_url = body
            .base_url
            .clone()
            .filter(|value| !value.trim().is_empty())
            .or_else(|| state.config.base_url.clone());
        let api_key = body.api_key.clone().or_else(|| state.config.api_key.clone());
        agent.set_provider(base_url.clone(), api_key.clone(), body.model.clone());
        if let Some(key) = api_key {
            saved["api_key"] = serde_json::Value::String(key);
        }
        if let Some(url) = base_url {
            saved["base_url"] = serde_json::Value::String(url);
        }
    } else if let Some(model) = body.model.clone() {
        agent.llm.pin(Some(&model));
        agent.model = model;
    }
    if let Some(model) = body.model.clone().filter(|model| !model.trim().is_empty()) {
        saved["model"] = serde_json::Value::String(model);
    }
    // Gateway and cron turns build their own agent, so the choice has to live
    // on disk as well as in this process.
    if let Some(object) = saved.as_object() {
        if !object.is_empty() {
            crate::persist_config(&state.config.home, &saved);
        }
    }
    Json(json!({
        "provider": if agent.has_byok() { "byok" } else { "axollm" },
        "model": agent.model,
    }))
    .into_response()
}

// ----------------------------------------------------------------------- cron

#[derive(Clone, Serialize)]
struct Task {
    id: String,
    name: String,
    started_at: u64,
    session: String,
}

fn jobs_lock() -> &'static AsyncMutex<()> {
    static LOCK: OnceLock<AsyncMutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| AsyncMutex::new(()))
}

fn tasks() -> &'static Mutex<Vec<Task>> {
    static TASKS: OnceLock<Mutex<Vec<Task>>> = OnceLock::new();
    TASKS.get_or_init(|| Mutex::new(Vec::new()))
}

fn open_store(config: &Config) -> Option<Store> {
    Store::open(&config.database_path()).ok()
}

/// One store for the UI, the scheduler and the agent's `cronjob_manage` tool:
/// a job created from a Telegram chat has to appear here, and vice versa.
fn load_jobs(config: &Config) -> Vec<Job> {
    axo_core::cron::load_file(&config.database_path())
}

fn save_jobs(config: &Config, jobs: &[Job]) {
    axo_core::cron::save_file(&config.database_path(), jobs);
}

async fn list_jobs(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let jobs = load_jobs(&state.config);
    let running: Vec<Task> = tasks().lock().map(|list| list.clone()).unwrap_or_default();
    Json(json!({ "jobs": jobs, "running": running, "now": now_secs() })).into_response()
}

#[derive(Deserialize)]
struct JobBody {
    #[serde(default)]
    name: String,
    #[serde(default)]
    prompt: String,
    #[serde(default)]
    every_minutes: u64,
}

async fn create_job(State(state): State<AppState>, headers: HeaderMap, Json(body): Json<JobBody>) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    if body.prompt.trim().is_empty() {
        return bad("prompt is required");
    }
    let every = body
        .every_minutes
        .clamp(axo_core::cron::MIN_INTERVAL_MINUTES, axo_core::cron::MAX_INTERVAL_MINUTES);
    let _guard = jobs_lock().lock().await;
    let mut jobs = load_jobs(&state.config);
    let job = axo_core::cron::build(
        body.name.trim(),
        &body.prompt,
        axo_core::cron::Schedule::Every { minutes: every },
        now_secs(),
        true,
    );
    jobs.push(job.clone());
    save_jobs(&state.config, &jobs);
    Json(json!({ "job": job })).into_response()
}

#[derive(Deserialize)]
struct ToggleBody {
    #[serde(default)]
    enabled: Option<bool>,
}

async fn toggle_job(
    State(state): State<AppState>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
    Json(body): Json<ToggleBody>,
) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let _guard = jobs_lock().lock().await;
    let mut jobs = load_jobs(&state.config);
    let Some(job) = jobs.iter_mut().find(|job| job.id == id) else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "job not found" }))).into_response();
    };
    if let Some(enabled) = body.enabled {
        job.enabled = enabled;
        if enabled && !job.is_once() {
            job.next_run = now_secs() + job.every_minutes.max(1) * 60;
        }
    }
    let job = job.clone();
    save_jobs(&state.config, &jobs);
    Json(json!({ "job": job })).into_response()
}

async fn delete_job(State(state): State<AppState>, headers: HeaderMap, UrlPath(id): UrlPath<String>) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let _guard = jobs_lock().lock().await;
    let mut jobs = load_jobs(&state.config);
    let before = jobs.len();
    jobs.retain(|job| job.id != id);
    save_jobs(&state.config, &jobs);
    Json(json!({ "removed": jobs.len() != before })).into_response()
}

async fn run_now(State(state): State<AppState>, headers: HeaderMap, UrlPath(id): UrlPath<String>) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let jobs = load_jobs(&state.config);
    let Some(job) = jobs.into_iter().find(|job| job.id == id) else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "job not found" }))).into_response();
    };
    let config = Arc::clone(&state.config);
    tokio::spawn(execute(config, job.clone()));
    Json(json!({ "started": job.id })).into_response()
}

async fn list_tasks(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let running: Vec<Task> = tasks().lock().map(|list| list.clone()).unwrap_or_default();
    Json(json!({ "running": running, "count": running.len() })).into_response()
}

/// One scheduled turn: a fresh agent on its own session, so a cron job never
/// blocks the conversation the person is having.
async fn execute(config: Arc<Config>, job: Job) {
    let session = format!("cron-{}", job.id);
    {
        if let Ok(mut list) = tasks().lock() {
            list.push(Task { id: job.id.clone(), name: job.name.clone(), started_at: now_secs(), session: session.clone() });
        }
    }
    let outcome = match Agent::new(Arc::clone(&config), session.clone(), Platform::Cli) {
        Ok(mut agent) => {
            let mut ignore = |_event: axo_core::agent::AgentEvent| {};
            match agent.run_turn(&job.prompt, &mut ignore).await {
                Ok(text) => Ok(text),
                Err(error) => Err(error.to_string()),
            }
        }
        Err(error) => Err(error.to_string()),
    };
    {
        if let Ok(mut list) = tasks().lock() {
            list.retain(|task| task.id != job.id);
        }
    }
    let _guard = jobs_lock().lock().await;
    let mut jobs = load_jobs(&config);
    if let Some(stored) = jobs.iter_mut().find(|stored| stored.id == job.id) {
        stored.record(&outcome, now_secs());
    }
    save_jobs(&config, &jobs);
}

/// Tick every 15 seconds and run whatever is due. One turn per job at a time.
pub fn start_scheduler(config: Arc<Config>) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(15)).await;
            let now = now_secs();
            let busy: Vec<String> = tasks().lock().map(|list| list.iter().map(|task| task.id.clone()).collect()).unwrap_or_default();
            for job in load_jobs(&config) {
                if !job.due(now) || busy.contains(&job.id) {
                    continue;
                }
                tokio::spawn(execute(Arc::clone(&config), job));
            }
        }
    });
}

// ------------------------------------------------------------------- preview

/// Files the chat's Live Preview can render: pages, standalone SVG, and the
/// markdown the workspace already uses for notes. Deep trees are capped so a
/// phone never walks a whole checkout to fill a picker.
fn collect_preview(dir: &FsPath, root: &FsPath, out: &mut Vec<Value>, depth: usize) {
    const LIMIT: usize = 120;
    const MAX_DEPTH: usize = 4;
    if depth > MAX_DEPTH || out.len() >= LIMIT {
        return;
    }
    let Ok(listing) = std::fs::read_dir(dir) else { return };
    let mut children: Vec<PathBuf> = listing.flatten().map(|entry| entry.path()).collect();
    children.sort();
    for path in children {
        if out.len() >= LIMIT {
            return;
        }
        let name = path.file_name().map(|value| value.to_string_lossy().to_string()).unwrap_or_default();
        if name.starts_with('.') || matches!(name.as_str(), "node_modules" | "target" | "dist" | "build") {
            continue;
        }
        if path.is_dir() {
            collect_preview(&path, root, out, depth + 1);
            continue;
        }
        let ext = path.extension().and_then(|value| value.to_str()).unwrap_or("").to_lowercase();
        if !matches!(ext.as_str(), "html" | "htm" | "svg" | "md") {
            continue;
        }
        let meta = std::fs::metadata(&path).ok();
        out.push(json!({
            "path": path.strip_prefix(root).unwrap_or(&path).to_string_lossy().replace('\\', "/"),
            "name": name,
            "kind": if ext == "md" { "markdown" } else { "page" },
            "size": meta.as_ref().map(|meta| meta.len()).unwrap_or(0),
            "modified": meta
                .and_then(|meta| meta.modified().ok())
                .and_then(|stamp| stamp.duration_since(UNIX_EPOCH).ok())
                .map(|delta| delta.as_secs())
                .unwrap_or_default(),
        }));
    }
}

async fn list_preview(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let root = state.config.workspace.clone();
    let mut files = Vec::new();
    collect_preview(&root, &root, &mut files, 0);
    // Newest first: the page the agent just wrote is the one worth showing.
    files.sort_by(|left, right| {
        let left = left.get("modified").and_then(Value::as_u64).unwrap_or_default();
        let right = right.get("modified").and_then(Value::as_u64).unwrap_or_default();
        right.cmp(&left)
    });
    Json(json!({ "root": state.config.workspace_display(), "files": files })).into_response()
}
