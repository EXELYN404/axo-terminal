//! The AXO AGENT web server: axum + rust-embed, one static binary.
//!
//! The page is Hermes' web chat layout with Axo swapped in (mascot avatar,
//! favicon, wordmark). Assets are embedded at compile time, so the phone
//! carries no separate web root and no Node runtime.

use std::convert::Infallible;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures::stream::Stream;
use rust_embed::RustEmbed;
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, Mutex};
use tokio_stream::wrappers::UnboundedReceiverStream;

use axo_core::agent::{Agent, TurnObserver};
use axo_core::llm::LlmClient;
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
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/index.html", get(index))
        .route("/healthz", get(healthz))
        .route("/api/status", get(status))
        .route("/api/chat", post(chat))
        .route("/assets/{*path}", get(asset))
        .route("/brand/axo-plush.png", get(plush))
        .with_state(state)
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
    toolsets: usize,
    phase: &'static str,
}

async fn status(State(state): State<AppState>) -> Json<StatusBody> {
    Json(StatusBody {
        name: WEB_NAME,
        version: env!("CARGO_PKG_VERSION"),
        model: state.model.clone(),
        session: state.session_id.clone(),
        tools: axo_core::tools().len(),
        toolsets: axo_core::contract().toolsets.len(),
        phase: Phase::Idle.css_state(),
    })
}

#[derive(Deserialize)]
struct ChatRequest {
    message: String,
}

struct SseObserver {
    tx: mpsc::UnboundedSender<Result<Event, Infallible>>,
}

impl SseObserver {
    fn emit(&self, event: &str, data: impl Into<String>) {
        let _ = self.tx.send(Ok(Event::default().event(event).data(data.into())));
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

    fn tool_started(&mut self, name: &str, _arguments: &str) {
        self.emit("tool", format!("▸ {name}"));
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
    tokio::spawn(async move {
        let mut guard = agent.lock().await;
        let mut observer = SseObserver { tx: tx.clone() };
        observer.emit("phase", Phase::Thinking.css_state());
        if let Err(err) = guard.run_turn(&request.message, &mut observer).await {
            observer.emit("error", err.to_string());
            observer.emit("phase", Phase::Error.css_state());
        }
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
        }
    }
}

/// Builds the agent from options and serves until the process is killed.
pub async fn serve(options: ServeOptions, client: LlmClient) -> anyhow::Result<()> {
    let home = options.home.clone();
    std::fs::create_dir_all(&home)?;
    let store = axo_core::memory::Store::open(home.join("sessions.db"))?;
    let executor = axo_core::tools::ToolExecutor::new(&options.workspace);
    let memory = axo_core::memory::MemoryFiles::new(&home);
    let config = axo_core::agent::AgentConfig {
        enabled_tools: options.enabled_tools.clone(),
        ..axo_core::agent::AgentConfig::default()
    };
    let mut agent = Agent::new(client, executor, store, memory, options.session_id.clone(), config);
    agent.hydrate()?;

    let state = AppState {
        agent: Arc::new(Mutex::new(agent)),
        model: options.model.clone(),
        session_id: options.session_id.clone(),
    };

    let addr: SocketAddr = options.bind.parse()?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!("{WEB_NAME} web UI on http://{addr}");
    axum::serve(listener, router(state)).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
            assert!(Assets::get(path).is_some(), "missing embedded asset: {path}");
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
    fn plush_and_favicon_are_served() {
        assert!(Assets::get("axo-mascot.png").is_some());
        assert!(Assets::get("favicon.svg").is_some());
    }
}
