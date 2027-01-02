//! Release metadata for the update sheet.
//!
//! The shell runs on the local origin (`http://127.0.0.1:8787`), and GitHub
//! serves release assets from a host that sends no CORS headers, so a browser
//! `fetch` of `version.json` is blocked before the body is readable. The engine
//! fetches it once a minute and answers the shell same-origin instead.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use axum::extract::State;
use axum::http::header::CONTENT_TYPE;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::json;
use tokio::sync::Mutex;

use crate::{authorized, AppState};

const VERSION_URL: &str =
    "https://github.com/EXELYN404/axo-terminal/releases/download/android/version.json";
const TTL: Duration = Duration::from_secs(60);

static CACHE: OnceLock<Mutex<Option<(Instant, String)>>> = OnceLock::new();

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/update", get(release_metadata))
}

async fn release_metadata(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !authorized(&state, &headers, None) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let cache = CACHE.get_or_init(|| Mutex::new(None));
    if let Some((at, body)) = cache.lock().await.as_ref() {
        if at.elapsed() < TTL {
            return json_body(body);
        }
    }
    match fetch().await {
        Ok(body) => {
            *cache.lock().await = Some((Instant::now(), body.clone()));
            json_body(&body)
        }
        Err(error) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": error })),
        )
            .into_response(),
    }
}

fn json_body(body: &str) -> Response {
    ([(CONTENT_TYPE, "application/json")], body.to_string()).into_response()
}

async fn fetch() -> Result<String, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|error| error.to_string())?;
    let response = client
        .get(VERSION_URL)
        .header("User-Agent", "axo-agent")
        .send()
        .await
        .map_err(|error| error.to_string())?;
    if !response.status().is_success() {
        return Err(format!("server menjawab HTTP {}", response.status().as_u16()));
    }
    response.text().await.map_err(|error| error.to_string())
}
