//! Provider helpers for the Settings screen: model discovery and the
//! OpenRouter one-click login.
//!
//! Both calls have to run in the engine rather than the shell. A browser
//! `fetch` to `https://openrouter.ai/api/v1/models` is blocked (no CORS headers
//! on some paths), and the PKCE token exchange must post a secret verifier that
//! should never be part of a URL the user can copy.

use std::time::Duration;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{authorized, AppState};

const OPENROUTER_EXCHANGE: &str = "https://openrouter.ai/api/v1/auth/keys";

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/provider/models", post(list_models))
        .route("/api/provider/openrouter/exchange", post(exchange_code))
}

#[derive(Deserialize)]
struct ModelsBody {
    base_url: String,
    #[serde(default)]
    api_key: Option<String>,
}

async fn list_models(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ModelsBody>,
) -> Response {
    if !authorized(&state, &headers, None) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let base = body.base_url.trim().trim_end_matches('/');
    if !(base.starts_with("https://") || base.starts_with("http://127.0.0.1") || base.starts_with("http://localhost")) {
        return bad_request("base_url must be an https endpoint");
    }
    let client = match client() {
        Ok(client) => client,
        Err(error) => return server_error(error),
    };
    let mut request = client.get(format!("{base}/models"));
    if let Some(key) = body.api_key.as_deref().map(str::trim).filter(|key| !key.is_empty()) {
        request = request.bearer_auth(key);
    }
    let response = match request.send().await {
        Ok(response) => response,
        Err(error) => return server_error(format!("{error}")),
    };
    if !response.status().is_success() {
        let status = response.status().as_u16();
        let text = response.text().await.unwrap_or_default();
        return (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": format!("HTTP {status}: {}", text.chars().take(200).collect::<String>()) })),
        )
            .into_response();
    }
    let payload: Value = match response.json().await {
        Ok(payload) => payload,
        Err(error) => return server_error(format!("{error}")),
    };
    let mut models: Vec<String> = payload
        .get("data")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|row| row.get("id").and_then(Value::as_str).map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    models.sort();
    models.dedup();
    Json(json!({ "models": models })).into_response()
}

#[derive(Deserialize)]
struct ExchangeBody {
    code: String,
    code_verifier: String,
}

/// Finish the OpenRouter PKCE login: swap the authorization code for a key.
async fn exchange_code(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ExchangeBody>,
) -> Response {
    if !authorized(&state, &headers, None) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let client = match client() {
        Ok(client) => client,
        Err(error) => return server_error(error),
    };
    let response = match client
        .post(OPENROUTER_EXCHANGE)
        .json(&json!({
            "code": body.code,
            "code_verifier": body.code_verifier,
            "code_challenge_method": "S256",
        }))
        .send()
        .await
    {
        Ok(response) => response,
        Err(error) => return server_error(format!("{error}")),
    };
    let status = response.status();
    let payload: Value = response.json().await.unwrap_or_else(|_| json!({}));
    if !status.is_success() {
        return (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": payload.get("error").cloned().unwrap_or(json!("login failed")) })),
        )
            .into_response();
    }
    match payload.get("key").and_then(Value::as_str) {
        Some(key) => Json(json!({ "api_key": key })).into_response(),
        None => server_error("OpenRouter returned no key".to_string()),
    }
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent("axo-agent")
        .build()
        .map_err(|error| error.to_string())
}

fn bad_request(message: &str) -> Response {
    (StatusCode::BAD_REQUEST, Json(json!({ "error": message }))).into_response()
}

fn server_error(message: String) -> Response {
    (StatusCode::BAD_GATEWAY, Json(json!({ "error": message }))).into_response()
}
