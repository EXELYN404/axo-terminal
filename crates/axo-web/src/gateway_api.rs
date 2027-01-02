//! Settings surface and inbound webhook for the Telegram / WhatsApp gateways.

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use axo_core::gateway::{GatewaySettings, WhatsAppSettings};

use crate::AppState;

/// Same gate as the rest of the local API: the token from the URL or cookie.
fn unauthorized(state: &AppState, headers: &HeaderMap) -> Option<Response> {
    if crate::authorized(state, headers, None) {
        return None;
    }
    Some((StatusCode::UNAUTHORIZED, "missing or wrong token").into_response())
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/gateway", get(read_settings).post(write_settings))
        .route("/api/gateway/whatsapp/webhook", get(verify_webhook).post(receive_webhook))
}

fn masked(value: &str) -> String {
    if value.is_empty() {
        return String::new();
    }
    let visible: String = value.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
    format!("…{visible}")
}

async fn read_settings(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let settings = state.gateway.snapshot().await;
    Json(json!({
        "telegram": {
            "enabled": settings.telegram.enabled,
            "allow": settings.telegram.allow,
            "api_base": settings.telegram.api_base,
            // The token is never sent back; the UI shows whether one is stored.
            "token_set": !settings.telegram.token.trim().is_empty(),
            "token_hint": masked(&settings.telegram.token),
            "polling": state.gateway.is_polling(),
        },
        "whatsapp": {
            "enabled": settings.whatsapp.enabled,
            "allow": settings.whatsapp.allow,
            "phone_number_id": settings.whatsapp.phone_number_id,
            "verify_token_set": !settings.whatsapp.verify_token.trim().is_empty(),
            "access_token_set": !settings.whatsapp.access_token.trim().is_empty(),
            "access_token_hint": masked(&settings.whatsapp.access_token),
        },
        "webhook_path": "/api/gateway/whatsapp/webhook",
    }))
    .into_response()
}

#[derive(Debug, Deserialize)]
struct TelegramBody {
    #[serde(default)]
    enabled: bool,
    #[serde(default)]
    token: String,
    #[serde(default)]
    allow: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct WhatsAppBody {
    #[serde(default)]
    enabled: bool,
    #[serde(default)]
    verify_token: String,
    #[serde(default)]
    access_token: String,
    #[serde(default)]
    phone_number_id: String,
    #[serde(default)]
    allow: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct SettingsBody {
    telegram: TelegramBody,
    whatsapp: WhatsAppBody,
}

async fn write_settings(State(state): State<AppState>, headers: HeaderMap, Json(body): Json<SettingsBody>) -> Response {
    if let Some(response) = unauthorized(&state, &headers) {
        return response;
    }
    let current = state.gateway.snapshot().await;
    let mut next = GatewaySettings::default();
    next.telegram.enabled = body.telegram.enabled;
    next.telegram.allow = body.telegram.allow;
    next.telegram.api_base = current.telegram.api_base.clone();
    // An empty field means "keep what is stored": the UI never receives the secret.
    next.telegram.token = if body.telegram.token.trim().is_empty() {
        current.telegram.token.clone()
    } else {
        body.telegram.token.trim().to_string()
    };
    next.whatsapp.enabled = body.whatsapp.enabled;
    next.whatsapp.allow = body.whatsapp.allow;
    next.whatsapp.phone_number_id = body.whatsapp.phone_number_id.trim().to_string();
    next.whatsapp.graph_base = current.whatsapp.graph_base.clone();
    next.whatsapp.verify_token = if body.whatsapp.verify_token.trim().is_empty() {
        current.whatsapp.verify_token.clone()
    } else {
        body.whatsapp.verify_token.trim().to_string()
    };
    next.whatsapp.access_token = if body.whatsapp.access_token.trim().is_empty() {
        current.whatsapp.access_token.clone()
    } else {
        body.whatsapp.access_token.trim().to_string()
    };
    if next.telegram.enabled && next.telegram.token.trim().is_empty() {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": "Telegram needs a bot token before it can be enabled"})))
            .into_response();
    }
    if let Err(error) = state.gateway.replace(next).await {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": error.to_string()}))).into_response();
    }
    if body.telegram.enabled {
        state.gateway.start_telegram();
    }
    Json(json!({"ok": true})).into_response()
}

#[derive(Debug, Deserialize)]
struct HubChallenge {
    #[serde(rename = "hub.mode", default)]
    mode: String,
    #[serde(rename = "hub.verify_token", default)]
    verify_token: String,
    #[serde(rename = "hub.challenge", default)]
    challenge: String,
}

/// Meta's webhook handshake: echo the challenge when the token matches.
async fn verify_webhook(State(state): State<AppState>, Query(query): Query<HubChallenge>) -> Response {
    let settings = state.gateway.snapshot().await.whatsapp;
    if query.mode == "subscribe" && !settings.verify_token.is_empty() && query.verify_token == settings.verify_token {
        return (StatusCode::OK, query.challenge).into_response();
    }
    (StatusCode::FORBIDDEN, "verify token mismatch").into_response()
}

/// Inbound WhatsApp messages. Meta expects a fast 200, so the answer runs in
/// the background and the reply goes out over the Cloud API.
async fn receive_webhook(State(state): State<AppState>, Json(payload): Json<Value>) -> Response {
    let settings: WhatsAppSettings = state.gateway.snapshot().await.whatsapp;
    if !settings.enabled {
        return (StatusCode::OK, Json(json!({"ignored": "whatsapp gateway disabled"}))).into_response();
    }
    let gateway = state.gateway.clone();
    tokio::spawn(async move { gateway.handle_whatsapp(&payload).await });
    (StatusCode::OK, Json(json!({"ok": true}))).into_response()
}
