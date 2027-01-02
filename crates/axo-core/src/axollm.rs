//! AxoLLM: the default provider.
//!
//! AxoLLM is a native port of the gateway idea from tashfeenahmed/freellmapi:
//! one OpenAI-compatible surface in front of a catalogue of free endpoints.
//! Free endpoints are anonymous (no API key), so a fresh install can talk to a
//! model immediately. When an endpoint answers 429 or 5xx the router cools it
//! down and moves to the next model, which is what keeps a keyless setup usable
//! under per-IP limits. BYOK endpoints (OpenAI, OpenRouter, a local server) are
//! tried first when configured.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use serde_json::Value;

use crate::config::Config;
use crate::llm::{stream_chat, ChatRequest, Completion, Delta, Endpoint, Message};

/// Anonymous OpenAI-compatible endpoints. Order is preference: strongest
/// tool-calling models first, because the agent loop depends on structured
/// tool calls rather than prose.
const KEYLESS_BASE: &str = "https://oai.endpoints.kepler.ai.cloud.ovh.net/v1";
const KEYLESS_MODELS: &[(&str, &str)] = &[
    ("gpt-oss-120b", "GPT-OSS 120B"),
    ("DeepSeek-V4.1-Flash-1017", "DeepSeek V4.1 Flash"),
    ("Qwen3.5-397B-A17B", "Qwen3.5 397B"),
    ("gpt-oss-20b", "GPT-OSS 20B"),
    ("Qwen3.6-27B", "Qwen3.6 27B"),
    ("Mistral-Small-3.2-24B-Instruct-2506", "Mistral Small 3.2"),
    ("Meta-Llama-3_3-70B-Instruct", "Llama 3.3 70B"),
    ("gemma-4-26b-a4b", "Gemma 4 26B"),
    ("nemotron3-nano-30b", "Nemotron 3 Nano"),
    ("Qwen3.5-9B", "Qwen3.5 9B"),
];

struct Cooldown {
    until: Instant,
    reason: String,
}

pub struct AxoLlm {
    client: reqwest::Client,
    /// The full catalogue, kept so a pinned choice can be undone.
    all: Vec<Endpoint>,
    entries: Vec<Endpoint>,
    byok: Option<Endpoint>,
    cursor: AtomicUsize,
    cooldowns: Mutex<HashMap<String, Cooldown>>,
    last_model: Mutex<Option<String>>,
}

impl AxoLlm {
    pub fn new(config: &Config) -> Result<Self> {
        let client = crate::llm::http_client()?;
        let mut entries: Vec<Endpoint> = KEYLESS_MODELS
            .iter()
            .map(|(model, label)| Endpoint {
                label: (*label).to_string(),
                base_url: KEYLESS_BASE.to_string(),
                api_key: None,
                model: (*model).to_string(),
            })
            .collect();

        // A pinned model narrows the catalogue to that model only.
        if let Some(pinned) = &config.model {
            entries.retain(|entry| &entry.model == pinned);
            if entries.is_empty() {
                entries.push(Endpoint {
                    label: pinned.clone(),
                    base_url: config.base_url.clone().unwrap_or_else(|| KEYLESS_BASE.to_string()),
                    api_key: config.api_key.clone(),
                    model: pinned.clone(),
                });
            }
        }

        let byok = match (&config.api_key, &config.base_url) {
            (Some(key), base) => Some(Endpoint {
                label: "BYOK".to_string(),
                base_url: base.clone().unwrap_or_else(|| "https://api.openai.com/v1".to_string()),
                api_key: Some(key.clone()),
                model: config.model.clone().unwrap_or_else(|| "gpt-4o-mini".to_string()),
            }),
            _ => None,
        };

        Ok(Self {
            client,
            all: entries.clone(),
            entries,
            byok,
            cursor: AtomicUsize::new(0),
            cooldowns: Mutex::new(HashMap::new()),
            last_model: Mutex::new(None),
        })
    }

    /// Restrict the next turns to one model, or `None` to rotate again.
    /// The router's rotation is what makes a keyless install survive rate
    /// limits, so the choice is a preference, not a lock: a pinned endpoint
    /// that starts failing still reports its error instead of falling back.
    pub fn pin(&mut self, model: Option<&str>) {
        self.entries = match model {
            Some(model) => self
                .all
                .iter()
                .filter(|entry| entry.model == model)
                .cloned()
                .collect(),
            None => self.all.clone(),
        };
        if self.entries.is_empty() {
            self.entries = self.all.clone();
        }
        self.cursor.store(0, Ordering::Relaxed);
        if let Ok(mut cooldowns) = self.cooldowns.lock() {
            cooldowns.clear();
        }
    }

    pub fn catalogue(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .all
            .iter()
            .map(|entry| format!("{}|{}", entry.model, entry.label))
            .collect();
        if let Some(byok) = &self.byok {
            names.insert(0, format!("{}|{}", byok.model, byok.label));
        }
        names
    }

    /// Install (or clear) the user's own endpoint. The next turn uses it
    /// before the free pool, which is what "bring your own key" promises.
    pub fn set_byok(&mut self, endpoint: Option<Endpoint>) {
        self.byok = endpoint;
        if let Ok(mut cooldowns) = self.cooldowns.lock() {
            cooldowns.clear();
        }
    }

    pub fn has_byok(&self) -> bool {
        self.byok.is_some()
    }

    pub fn last_model(&self) -> Option<String> {
        self.last_model.lock().ok().and_then(|m| m.clone())
    }

    fn cooling(&self, key: &str) -> Option<String> {
        let mut cooldowns = self.cooldowns.lock().unwrap();
        match cooldowns.get(key) {
            Some(entry) if entry.until > Instant::now() => Some(entry.reason.clone()),
            Some(_) => {
                cooldowns.remove(key);
                None
            }
            None => None,
        }
    }

    fn cool_down(&self, key: &str, seconds: u64, reason: &str) {
        if let Ok(mut cooldowns) = self.cooldowns.lock() {
            cooldowns.insert(
                key.to_string(),
                Cooldown { until: Instant::now() + Duration::from_secs(seconds), reason: reason.to_string() },
            );
        }
    }

    /// One completion, rotating across endpoints until one answers.
    pub async fn complete(
        &self,
        request: &ChatRequest,
        on_delta: &mut (dyn FnMut(Delta) + Send),
        cancel: Option<&std::sync::atomic::AtomicBool>,
    ) -> Result<(Completion, String)> {
        let mut order: Vec<&Endpoint> = Vec::new();
        if let Some(byok) = &self.byok {
            order.push(byok);
        }
        let start = self.cursor.load(Ordering::Relaxed);
        for offset in 0..self.entries.len() {
            order.push(&self.entries[(start + offset) % self.entries.len()]);
        }

        let mut errors: Vec<String> = Vec::new();
        for endpoint in order {
            let key = format!("{}|{}", endpoint.base_url, endpoint.model);
            if let Some(reason) = self.cooling(&key) {
                errors.push(format!("{} cooling down ({})", endpoint.model, reason));
                continue;
            }
            match stream_chat(&self.client, endpoint, request, on_delta, cancel).await {
                Ok(completion) => {
                    self.cursor.store(start.wrapping_add(1) % self.entries.len().max(1), Ordering::Relaxed);
                    if let Ok(mut last) = self.last_model.lock() {
                        *last = Some(endpoint.model.clone());
                    }
                    return Ok((completion, endpoint.model.clone()));
                }
                Err(error) => {
                    // A user stop is not an endpoint failure: report it as-is
                    // instead of cooling the model down and rotating.
                    if crate::llm::cancelled(cancel) {
                        return Err(anyhow!(crate::llm::CANCELLED));
                    }
                    let message = error.to_string();
                    let cooldown = if message.contains("429") {
                        90
                    } else if message.contains("HTTP 5") {
                        45
                    } else if message.contains("stalled") {
                        20
                    } else {
                        15
                    };
                    self.cool_down(&key, cooldown, &crate::llm::snippet(&message, 80));
                    errors.push(format!("{}: {}", endpoint.model, crate::llm::snippet(&message, 160)));
                }
            }
        }
        Err(anyhow!("AxoLLM: no endpoint answered. {}", errors.join(" | ")))
    }

    /// Non-streaming helper used by context compaction.
    pub async fn summarize(&self, messages: Vec<Message>, instruction: &str) -> Result<String> {
        let mut payload = vec![Message::system(instruction)];
        payload.extend(messages);
        let request = ChatRequest { messages: payload, tools: Vec::new(), temperature: 0.2, max_tokens: 900 };
        let (completion, _) = self.complete(&request, &mut |_delta| {}, None).await?;
        Ok(completion.content)
    }

    pub fn tool_schemas_are_ignored(&self) -> Value {
        Value::Null
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn router() -> AxoLlm {
        AxoLlm::new(&Config::default()).expect("router")
    }

    #[test]
    fn pin_narrows_the_rotation_and_auto_restores_it() {
        let mut router = router();
        let catalogue = router.catalogue();
        assert!(catalogue.len() > 1, "catalogue should list several models");

        let pinned = catalogue[1].split('|').next().unwrap().to_string();
        router.pin(Some(&pinned));
        assert_eq!(router.entries.len(), 1);
        assert_eq!(router.entries[0].model, pinned);
        assert_eq!(router.catalogue().len(), catalogue.len(), "catalogue stays complete");

        router.pin(None);
        assert_eq!(router.entries.len(), catalogue.len());
    }

    #[test]
    fn pin_ignores_an_unknown_model() {
        let mut router = router();
        let before = router.entries.len();
        router.pin(Some("does-not-exist"));
        assert_eq!(router.entries.len(), before);
    }
}
