//! axo-web: the Axo Muse shell served from the Hermes engine.
//!
//! The frontend in `web/` is Axo Muse's own app, built by Vite into
//! `web/dist` and embedded with rust-embed, so `axo serve` stays one static
//! binary with no Node runtime on the device.

mod download;
mod gateway_api;
mod hermes;
mod muse;
mod provider;
mod update;

use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Instant;

use anyhow::Result;
use axum::extract::State;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use rust_embed::RustEmbed;

use axo_core::agent::Agent;
use axo_core::gateway::Gateway;
use axo_core::prompt::Platform;
use axo_core::Config;

#[derive(RustEmbed)]
#[folder = "../../web/dist/"]
struct Dist;

#[derive(Clone)]
pub struct AppState {
    pub agent: Arc<tokio::sync::Mutex<Agent>>,
    pub config: Arc<Config>,
    pub token: String,
    /// Held outside the agent lock: a turn holds that lock for its whole
    /// duration, so a stop that needed it could never arrive in time.
    pub cancel: Arc<AtomicBool>,
    pub started: Instant,
    pub gateway: Arc<Gateway>,
}

pub fn router(agent: Agent, config: Arc<Config>) -> Router {
    let cancel = agent.cancel_handle();
    let gateway = Arc::new(Gateway::new(Arc::clone(&config)));
    let state = AppState {
        agent: Arc::new(tokio::sync::Mutex::new(agent)),
        token: config.token.clone(),
        config,
        cancel,
        started: Instant::now(),
        gateway: Arc::clone(&gateway),
    };
    // A saved, enabled Telegram bot resumes on every start: the phone may have
    // been rebooted and the operator expects the chat to keep working.
    tokio::spawn(async move {
        let settings = gateway.snapshot().await;
        if settings.telegram.enabled && !settings.telegram.token.trim().is_empty() {
            gateway.start_telegram();
        }
    });
    Router::new()
        .route("/", get(root))
        .route("/preview/{*path}", get(preview))
        .route("/{*path}", get(asset))
        .merge(muse::routes())
        .merge(hermes::routes())
        .merge(gateway_api::routes())
        .merge(update::routes())
        .merge(provider::routes())
        .merge(download::routes())
        .with_state(state)
}

pub async fn serve(config: Config, bind: String) -> Result<()> {
    // The shell lists and runs things in the workspace, so it has to exist
    // before the first request arrives.
    std::fs::create_dir_all(&config.workspace)?;
    let config = Arc::new(config);
    let agent = Agent::new(Arc::clone(&config), "main", Platform::Web)?;
    hermes::start_scheduler(Arc::clone(&config));
    let app = router(agent, config);
    let listener = tokio::net::TcpListener::bind(&bind).await?;
    println!("AXO AGENT web ready on http://{bind}");
    axum::serve(listener, app).await?;
    Ok(())
}

/// Merge provider keys into `<home>/config.json` without dropping the runtime
/// numbers that live there too.
pub(crate) fn persist_config(home: &std::path::Path, patch: &serde_json::Value) {
    let path = home.join("config.json");
    let mut current: serde_json::Value = std::fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_else(|| serde_json::json!({}));
    let Some(target) = current.as_object_mut() else { return };
    if let Some(patch) = patch.as_object() {
        for (key, value) in patch {
            if value.is_null() {
                target.remove(key);
            } else {
                target.insert(key.clone(), value.clone());
            }
        }
    }
    let _ = std::fs::create_dir_all(home);
    if let Ok(body) = serde_json::to_string_pretty(&current) {
        let _ = std::fs::write(path, body);
    }
}

pub(crate) fn authorized(state: &AppState, headers: &HeaderMap, query_token: Option<&str>) -> bool {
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

fn content_type(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "webmanifest" => "application/manifest+json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "wasm" => "application/wasm",
        "map" => "application/json",
        "txt" => "text/plain; charset=utf-8",
        "md" => "text/markdown; charset=utf-8",
        _ => "application/octet-stream",
    }
}

fn respond(path: &str, body: Vec<u8>, token: Option<&str>) -> Response {
    let mut response = ([(header::CONTENT_TYPE, content_type(path))], body).into_response();
    if path.ends_with("index.html") || path.ends_with(".webmanifest") {
        response.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    }
    if let Some(token) = token.filter(|token| !token.is_empty()) {
        if let Ok(value) = HeaderValue::from_str(&format!(
            "axo_token={token}; Path=/; Max-Age=2592000; SameSite=Lax"
        )) {
            response.headers_mut().insert(header::SET_COOKIE, value);
        }
    }
    response
}

async fn root(
    State(state): State<AppState>,
    axum::extract::Query(query): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> Response {
    let provided = query.get("token").map(|value| value.as_str());
    if !authorized(&state, &HeaderMap::new(), provided) {
        return (StatusCode::UNAUTHORIZED, "AXO AGENT: token required (?token=…)").into_response();
    }
    let Some(asset) = Dist::get("index.html") else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "web/dist is missing from the binary").into_response();
    };
    respond("index.html", asset.data.to_vec(), provided)
}

async fn asset(
    State(state): State<AppState>,
    headers: HeaderMap,
    axum::extract::Path(path): axum::extract::Path<String>,
) -> Response {
    if !authorized(&state, &headers, None) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if let Some(asset) = Dist::get(&path) {
        return respond(&path, asset.data.to_vec(), None);
    }
    // Unknown extensionless paths fall back to the app shell so a deep link
    // still boots the SPA instead of 404ing.
    if !path.contains('.') {
        if let Some(index) = Dist::get("index.html") {
            return respond("index.html", index.data.to_vec(), None);
        }
    }
    StatusCode::NOT_FOUND.into_response()
}

/// Serve a workspace file to the chat's Live Preview iframe.
///
/// The iframe cannot set an Authorization header, so the token may arrive as
/// `?token=` (the same rule `authorized` already applies to `/`). Everything is
/// confined to the workspace root: the preview is a view of the agent's own
/// files, not a second file server.
async fn preview(
    State(state): State<AppState>,
    headers: HeaderMap,
    axum::extract::Path(path): axum::extract::Path<String>,
    axum::extract::Query(query): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> Response {
    let provided = query.get("token").map(|value| value.as_str());
    if !authorized(&state, &headers, provided) {
        return (StatusCode::UNAUTHORIZED, "AXO AGENT: token required (?token=…)").into_response();
    }
    let Some(resolved) = hermes::safe_join(&state.config.workspace, &path) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let file = if resolved.is_dir() { resolved.join("index.html") } else { resolved };
    let Ok(bytes) = std::fs::read(&file) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let name = file.to_string_lossy().to_string();
    let mut response = ([(header::CONTENT_TYPE, content_type(&name))], bytes).into_response();
    // The agent rewrites these files while the panel is open; a stale page is
    // worse than a reload.
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}
