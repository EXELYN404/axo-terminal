//! The AXO AGENT web server: axum + rust-embed, one static binary.
//!
//! The page is Hermes' web chat layout with Axo swapped in (animated mascot,
//! favicon, wordmark). Assets are embedded at compile time, so the phone carries
//! no separate web root and no Node runtime.
//!
//! Endpoints the page needs (all of them, not a subset):
//!
//! * `GET  /`                     — the chat page
//! * `GET  /api/status`           — name, model, session, tool coverage, phase
//! * `POST /api/chat`             — a turn, streamed as SSE (`phase`/`text`/`tool`)
//! * `GET  /api/sessions`         — conversation list
//! * `GET  /api/sessions/:id`     — one conversation's messages
//! * `GET  /api/tools`            — the 60 contract tools and what they need
//! * `GET/PUT /api/memory`        — MEMORY.md and USER.md
//! * `GET  /api/skills`           — the skills index
//! * `GET  /api/todos`            — the plan
//! * `GET  /healthz`              — liveness for a 24-hour run

use std::convert::Infallible;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::{Path, Request, State};
use axum::http::{header, StatusCode};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures::stream::Stream;
use rust_embed::RustEmbed;
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, Mutex};
use tokio_stream::wrappers::UnboundedReceiverStream;

use axo_core::agent::{Agent, AgentError, TurnObserver};
use axo_core::cancel::CancelToken;
use axo_core::llm::LlmClient;
use axo_core::memory::{MemoryFiles, Store};
use axo_core::presence::Phase;
use axo_core::tools::ToolResult;

pub const WEB_NAME: &str = "AXO AGENT";

#[derive(RustEmbed)]
#[folder = "../../assets/web/"]
struct Assets;

#[derive(Clone)]
pub struct AppState {
    pub agent: Arc<Mutex<Agent<LlmClient>>>,
    pub model: String,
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
        .route("/sessions", get(sessions))
        .route("/sessions/{id}", get(session_messages))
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

async fn index() -> Response {
    serve_embedded("index.html")
}

async fn asset(Path(path): Path<String>) -> Response {
    serve_embedded(&path)
}

async fn plush() -> Response {
    serve_embedded("axo-mascot.png")
}

async fn healthz() -> &'static str {
    "ok"
}

fn serve_embedded(path: &str) -> Response {
    let path = path.trim_start_matches('/');
    match Assets::get(path) {
        Some(file) => {
            let mime = mime_guess::from_path(path).first_or_octet_stream();
            let cache = if path.ends_with(".html") {
                "no-cache"
            } else {
                "public, max-age=86400"
            };
            (
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, mime.as_ref()),
                    (header::CACHE_CONTROL, cache),
                ],
                file.data,
            )
                .into_response()
        }
        None => (StatusCode::NOT_FOUND, "not found").into_response(),
    }
}

#[derive(Serialize)]
struct StatusBody {
    name: &'static str,
    version: &'static str,
    model: String,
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
    Json(StatusBody {
        name: WEB_NAME,
        version: env!("CARGO_PKG_VERSION"),
        model: state.model.clone(),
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
}

async fn sessions(State(state): State<AppState>) -> Response {
    let store = match Store::open(state.home.join("sessions.db")) {
        Ok(store) => store,
        Err(err) => return (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response(),
    };
    match store.list_sessions(50) {
        Ok(list) => Json(
            list.into_iter()
                .map(|(id, title, updated_at, messages)| SessionBody {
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
        self.emit("phase", phase.css_state());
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
        let mark = if result.ok { "✓" } else { "✗" };
        self.emit("tool", format!("{mark} {}", result.name));
    }

    fn finished(&mut self, _text: &str) {
        self.emit("phase", Phase::Idle.css_state());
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
        let mut observer = SseObserver { tx: tx.clone() };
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

    let state = AppState {
        agent: Arc::new(Mutex::new(agent)),
        model: options.model.clone(),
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

    fn state() -> AppState {
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let dir = std::env::temp_dir().join(format!(
            "axo-web-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let client = LlmClient::new(axo_core::LlmConfig::new(
            "http://127.0.0.1:1",
            "key",
            "model",
        ))
        .unwrap();
        let store = Store::open(dir.join("sessions.db")).unwrap();
        let executor = axo_core::tools::ToolExecutor::with_home(&dir, &dir);
        let agent = Agent::new(
            client,
            executor,
            store,
            MemoryFiles::new(&dir),
            "web",
            axo_core::AgentConfig::default(),
        );
        AppState {
            agent: Arc::new(Mutex::new(agent)),
            model: "model".into(),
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
    }

    #[test]
    fn every_presence_phase_has_a_style() {
        let css = String::from_utf8_lossy(&Assets::get("app.css").unwrap().data).to_string();
        for phase in ["thinking", "working", "waiting", "error"] {
            assert!(
                css.contains(&format!("[data-phase=\"{phase}\"]")),
                "app.css has no styling for the {phase} phase"
            );
        }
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
    async fn todo_and_skills_endpoints_are_empty_but_valid() {
        let state = state();
        let plan = todos(State(state.clone())).await.0;
        assert_eq!(plan["total"], 0);
        let skills = skills(State(state)).await.0;
        assert!(skills.is_empty());
    }
}
