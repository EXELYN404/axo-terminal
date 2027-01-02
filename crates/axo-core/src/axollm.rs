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
            entries,
            byok,
            cursor: AtomicUsize::new(0),
            cooldowns: Mutex::new(HashMap::new()),
            last_model: Mutex::new(None),
        })
    }

    pub fn catalogue(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .entries
            .iter()
            .map(|entry| format!("{}|{}", entry.model, entry.label))
            .collect();
        if let Some(byok) = &self.byok {
            names.insert(0, format!("{}|{}", byok.model, byok.label));
        }
        names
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
            match stream_chat(&self.client, endpoint, request, on_delta).await {
                Ok(completion) => {
                    self.cursor.store(start.wrapping_add(1) % self.entries.len().max(1), Ordering::Relaxed);
                    if let Ok(mut last) = self.last_model.lock() {
                        *last = Some(endpoint.model.clone());
                    }
                    return Ok((completion, endpoint.model.clone()));
                }
                Err(error) => {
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
        let (completion, _) = self.complete(&request, &mut |_delta| {}).await?;
        Ok(completion.content)
    }

    pub fn tool_schemas_are_ignored(&self) -> Value {
        Value::Null
    }
}
