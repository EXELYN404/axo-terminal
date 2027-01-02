//! Telegram and WhatsApp gateways: plain HTTP in Rust, no Python worker.
//!
//! Both platforms hand the agent a chat message and expect a reply in the same
//! conversation. AXO answers with the same loop, prompt and tools the local UI
//! uses; only the transport differs. Each chat gets its own session id, so a
//! Telegram thread and the terminal do not share a context window.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::RwLock;

use crate::agent::Agent;
use crate::config::Config;
use crate::prompt::Platform;

/// Telegram caps a message at 4096 characters; leave room for the split marker.
const TELEGRAM_CHUNK: usize = 4000;

fn default_telegram_base() -> String {
    "https://api.telegram.org".to_string()
}

fn default_graph_base() -> String {
    "https://graph.facebook.com".to_string()
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TelegramSettings {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub token: String,
    /// Chat ids allowed to talk to the agent. Empty means "the first chat that
    /// writes" (single-user phone setup); a filled list is an allowlist.
    #[serde(default)]
    pub allow: Vec<String>,
    /// Overridable so the poller can be tested against a local stub.
    #[serde(default = "default_telegram_base")]
    pub api_base: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WhatsAppSettings {
    #[serde(default)]
    pub enabled: bool,
    /// Meta's `hub.verify_token` for the webhook handshake.
    #[serde(default)]
    pub verify_token: String,
    /// Permanent access token of the WhatsApp Business account.
    #[serde(default)]
    pub access_token: String,
    #[serde(default)]
    pub phone_number_id: String,
    #[serde(default)]
    pub allow: Vec<String>,
    #[serde(default = "default_graph_base")]
    pub graph_base: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct GatewaySettings {
    #[serde(default)]
    pub telegram: TelegramSettings,
    #[serde(default)]
    pub whatsapp: WhatsAppSettings,
}

impl GatewaySettings {
    pub fn path(home: &Path) -> std::path::PathBuf {
        home.join("gateway.json")
    }

    pub fn load(home: &Path) -> Self {
        let mut settings: Self = std::fs::read_to_string(Self::path(home))
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
        if settings.telegram.api_base.is_empty() {
            settings.telegram.api_base = default_telegram_base();
        }
        if settings.whatsapp.graph_base.is_empty() {
            settings.whatsapp.graph_base = default_graph_base();
        }
        settings
    }

    pub fn save(&self, home: &Path) -> Result<()> {
        std::fs::create_dir_all(home)?;
        let body = serde_json::to_string_pretty(self)?;
        std::fs::write(Self::path(home), body).context("write gateway.json")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(Self::path(home), std::fs::Permissions::from_mode(0o600));
        }
        Ok(())
    }
}

/// One chat message, normalised across platforms.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Incoming {
    /// Platform chat id (Telegram) or phone number (WhatsApp).
    pub chat: String,
    pub text: String,
    /// Stable session id: one conversation per chat.
    pub session: String,
}

/// Telegram `getUpdates` payload -> messages. Non-text updates are skipped.
pub fn telegram_messages(payload: &Value) -> Vec<Incoming> {
    let mut out = Vec::new();
    let Some(updates) = payload.get("result").and_then(|value| value.as_array()) else {
        return out;
    };
    for update in updates {
        let Some(message) = update.get("message") else { continue };
        let Some(text) = message.get("text").and_then(|value| value.as_str()) else { continue };
        let Some(chat) = message.get("chat").and_then(|value| value.get("id")).and_then(as_id) else { continue };
        out.push(Incoming {
            session: format!("tg-{chat}"),
            chat,
            text: text.to_string(),
        });
    }
    out
}

/// The highest `update_id` in a `getUpdates` payload, for the next offset.
pub fn telegram_next_offset(payload: &Value) -> Option<i64> {
    payload
        .get("result")
        .and_then(|value| value.as_array())
        .and_then(|updates| updates.iter().filter_map(|item| item.get("update_id")?.as_i64()).max())
        .map(|id| id + 1)
}

/// WhatsApp Cloud API webhook payload -> messages.
pub fn whatsapp_messages(payload: &Value) -> Vec<Incoming> {
    let mut out = Vec::new();
    let Some(entries) = payload.get("entry").and_then(|value| value.as_array()) else {
        return out;
    };
    for entry in entries {
        let Some(changes) = entry.get("changes").and_then(|value| value.as_array()) else { continue };
        for change in changes {
            let value = change.get("value");
            let Some(messages) = value.and_then(|v| v.get("messages")).and_then(|v| v.as_array()) else { continue };
            for message in messages {
                let Some(from) = message.get("from").and_then(|value| value.as_str()) else { continue };
                let text = message
                    .get("text")
                    .and_then(|value| value.get("body"))
                    .and_then(|value| value.as_str())
                    .unwrap_or_default();
                if text.trim().is_empty() {
                    continue;
                }
                out.push(Incoming {
                    chat: from.to_string(),
                    session: format!("wa-{from}"),
                    text: text.to_string(),
                });
            }
        }
    }
    out
}

fn as_id(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

/// Split a long answer into platform-sized messages.
pub fn chunk(text: &str, limit: usize) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= limit {
        return vec![text.to_string()];
    }
    let mut out = Vec::new();
    let mut start = 0;
    while start < chars.len() {
        let end = (start + limit).min(chars.len());
        out.push(chars[start..end].iter().collect());
        start = end;
    }
    out
}

fn allowed(list: &[String], chat: &str) -> bool {
    list.is_empty() || list.iter().any(|item| item.trim() == chat)
}

pub struct Gateway {
    config: Arc<Config>,
    settings: Arc<RwLock<GatewaySettings>>,
    client: reqwest::Client,
    polling: Arc<AtomicBool>,
}

impl Gateway {
    pub fn new(config: Arc<Config>) -> Self {
        let settings = GatewaySettings::load(&config.home);
        Self {
            config,
            settings: Arc::new(RwLock::new(settings)),
            client: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(70))
                .build()
                .unwrap_or_default(),
            polling: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn settings(&self) -> Arc<RwLock<GatewaySettings>> {
        Arc::clone(&self.settings)
    }

    pub async fn snapshot(&self) -> GatewaySettings {
        self.settings.read().await.clone()
    }

    pub async fn replace(&self, next: GatewaySettings) -> Result<()> {
        next.save(&self.config.home)?;
        *self.settings.write().await = next;
        Ok(())
    }

    pub fn is_polling(&self) -> bool {
        self.polling.load(Ordering::Relaxed)
    }

    /// Answer one chat message with the full agent loop.
    pub async fn answer(&self, session: &str, text: &str) -> Result<String> {
        let mut config = (*self.config).clone();
        config.apply_saved_provider();
        let mut agent = Agent::new(Arc::new(config), session, Platform::Web)?;
        let mut sink = |_event: crate::agent::AgentEvent| {};
        agent.run_turn(text, &mut sink).await
    }

    /// Long-poll `getUpdates` until the token changes or the process stops.
    pub fn start_telegram(self: &Arc<Self>) {
        if self.polling.swap(true, Ordering::SeqCst) {
            return;
        }
        let gateway = Arc::clone(self);
        tokio::spawn(async move {
            let mut offset: Option<i64> = None;
            let mut backoff = 1u64;
            loop {
                let settings = gateway.snapshot().await.telegram;
                if !settings.enabled || settings.token.trim().is_empty() {
                    gateway.polling.store(false, Ordering::SeqCst);
                    return;
                }
                let url = format!("{}/bot{}/getUpdates", settings.api_base.trim_end_matches('/'), settings.token);
                let mut request = gateway.client.get(&url).query(&[("timeout", "50")]);
                if let Some(offset) = offset {
                    request = request.query(&[("offset", &offset.to_string())]);
                }
                match request.send().await {
                    Ok(response) => match response.json::<Value>().await {
                        Ok(payload) => {
                            backoff = 1;
                            if let Some(next) = telegram_next_offset(&payload) {
                                offset = Some(next);
                            }
                            for message in telegram_messages(&payload) {
                                if !allowed(&settings.allow, &message.chat) {
                                    let _ = gateway
                                        .send_telegram(
                                            &settings,
                                            &message.chat,
                                            "This AXO AGENT only answers the chats listed in Settings → Gateway.",
                                        )
                                        .await;
                                    continue;
                                }
                                let reply = match gateway.answer(&message.session, &message.text).await {
                                    Ok(answer) if answer.trim().is_empty() => "(no answer)".to_string(),
                                    Ok(answer) => answer,
                                    Err(error) => format!("AXO AGENT could not answer: {error:#}"),
                                };
                                let _ = gateway.send_telegram(&settings, &message.chat, &reply).await;
                            }
                        }
                        Err(_) => tokio::time::sleep(std::time::Duration::from_secs(backoff)).await,
                    },
                    Err(error) => {
                        eprintln!("axo: telegram poll failed: {error}");
                        tokio::time::sleep(std::time::Duration::from_secs(backoff)).await;
                    }
                }
                backoff = (backoff * 2).min(30);
            }
        });
    }

    pub async fn send_telegram(&self, settings: &TelegramSettings, chat: &str, text: &str) -> Result<()> {
        let url = format!("{}/bot{}/sendMessage", settings.api_base.trim_end_matches('/'), settings.token);
        for part in chunk(text, TELEGRAM_CHUNK) {
            let body = serde_json::json!({ "chat_id": chat, "text": part, "disable_web_page_preview": true });
            let response = self.client.post(&url).json(&body).send().await.context("telegram sendMessage")?;
            if !response.status().is_success() {
                let status = response.status();
                let detail = response.text().await.unwrap_or_default();
                anyhow::bail!("telegram sendMessage {status}: {detail}");
            }
        }
        Ok(())
    }

    pub async fn send_whatsapp(&self, settings: &WhatsAppSettings, to: &str, text: &str) -> Result<()> {
        if settings.access_token.trim().is_empty() || settings.phone_number_id.trim().is_empty() {
            anyhow::bail!("WhatsApp access token and phone number id are required to reply");
        }
        let url = format!(
            "{}/{}/messages",
            settings.graph_base.trim_end_matches('/'),
            settings.phone_number_id
        );
        let body = serde_json::json!({
            "messaging_product": "whatsapp",
            "to": to,
            "type": "text",
            "text": { "body": text }
        });
        let response = self
            .client
            .post(&url)
            .bearer_auth(&settings.access_token)
            .json(&body)
            .send()
            .await
            .context("whatsapp send")?;
        if !response.status().is_success() {
            let status = response.status();
            let detail = response.text().await.unwrap_or_default();
            anyhow::bail!("whatsapp send {status}: {detail}");
        }
        Ok(())
    }

    /// Answer every message in a WhatsApp webhook payload.
    pub async fn handle_whatsapp(self: &Arc<Self>, payload: &Value) {
        let settings = self.snapshot().await.whatsapp;
        for message in whatsapp_messages(payload) {
            if !allowed(&settings.allow, &message.chat) {
                continue;
            }
            let gateway = Arc::clone(self);
            let settings = settings.clone();
            tokio::spawn(async move {
                let reply = match gateway.answer(&message.session, &message.text).await {
                    Ok(answer) if answer.trim().is_empty() => "(no answer)".to_string(),
                    Ok(answer) => answer,
                    Err(error) => format!("AXO AGENT could not answer: {error:#}"),
                };
                if let Err(error) = gateway.send_whatsapp(&settings, &message.chat, &reply).await {
                    eprintln!("axo: whatsapp reply failed: {error:#}");
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn telegram_updates_become_one_session_per_chat() {
        let payload = serde_json::json!({"result": [
            {"update_id": 11, "message": {"chat": {"id": 555}, "text": "halo"}},
            {"update_id": 12, "message": {"chat": {"id": -100}, "text": "kedua"}},
            {"update_id": 13, "message": {"chat": {"id": 555}, "photo": []}}
        ]});
        let messages = telegram_messages(&payload);
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].session, "tg-555");
        assert_eq!(messages[1].chat, "-100");
        assert_eq!(telegram_next_offset(&payload), Some(14));
    }

    #[test]
    fn whatsapp_webhook_payload_is_read_without_the_echo() {
        let payload = serde_json::json!({"entry": [{"changes": [{"value": {
            "messages": [{"from": "628123", "type": "text", "text": {"body": "cek jadwal"}}]
        }}]}]});
        let messages = whatsapp_messages(&payload);
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].session, "wa-628123");
        assert_eq!(messages[0].text, "cek jadwal");
    }

    #[test]
    fn long_answers_are_split_for_telegram() {
        let text = "a".repeat(9000);
        let parts = chunk(&text, TELEGRAM_CHUNK);
        assert_eq!(parts.len(), 3);
        assert_eq!(parts.iter().map(|part| part.len()).sum::<usize>(), 9000);
    }

    #[test]
    fn empty_allowlist_accepts_any_chat_and_a_filled_one_does_not() {
        assert!(allowed(&[], "42"));
        assert!(allowed(&[" 42 ".to_string()], "42"));
        assert!(!allowed(&["42".to_string()], "43"));
    }

    #[test]
    fn settings_round_trip_through_gateway_json() {
        let dir = std::env::temp_dir().join(format!("axo-gateway-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let mut settings = GatewaySettings::default();
        settings.telegram.enabled = true;
        settings.telegram.token = "123:abc".into();
        settings.telegram.allow = vec!["555".into()];
        settings.save(&dir).unwrap();
        let loaded = GatewaySettings::load(&dir);
        assert!(loaded.telegram.enabled);
        assert_eq!(loaded.telegram.token, "123:abc");
        assert_eq!(loaded.telegram.allow, vec!["555".to_string()]);
        assert_eq!(loaded.telegram.api_base, "https://api.telegram.org");
        std::fs::remove_dir_all(&dir).ok();
    }
}
