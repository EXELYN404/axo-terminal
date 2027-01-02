//! AxoLLM: the default provider.
//!
//! A native port of the gateway from tashfeenahmed/freellmapi: one
//! OpenAI-compatible surface in front of a pool of free upstreams. A fresh
//! install talks to a model with no key at all, and when an upstream answers
//! 429 or 5xx the router benches it for exactly as long as the upstream asked
//! and moves to the next one.
//!
//! Three mechanisms from the original matter and are reproduced here:
//!
//! * **Caller identity.** Free gateways fingerprint their callers; a bare
//!   `axo/0.1.5` User-Agent gets challenged by Cloudflare or bucketed into a
//!   shared abusive-client quota. Every attempt therefore carries a browser
//!   User-Agent from a rotating pool, a stable per-install session id, and a
//!   unique request id.
//! * **Back-off that is honoured.** `Retry-After` (delta-seconds) and the prose
//!   forms providers actually emit ("Please try again in 7.66s", "try again in
//!   1m26s") both become the cooldown, clamped to a day.
//! * **Host-level benching.** The previous build benched one model at a time,
//!   so ten models on the same rate-limited host each cost a full round trip
//!   and the first chat failed ten times over. A 429 now benches the host, and
//!   the next attempt goes to a different upstream.

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, Result};
use regex::Regex;
use serde_json::Value;

use crate::config::Config;
use crate::llm::{stream_chat, ChatRequest, Completion, Delta, Endpoint, Message};

/// One free upstream: where it lives, what it serves, and how it wants to be
/// addressed. Order in [`HOSTS`] is preference: the router walks the model list
/// in order and benches whatever refuses.
struct Host {
    name: &'static str,
    base_url: &'static str,
    /// Some upstreams accept a documented anonymous key rather than nothing.
    api_key: Option<&'static str>,
    /// Whether the host answers OpenAI tool calls. The agent loop depends on
    /// structured tool calls, so a host without them is a last resort.
    tools: bool,
    headers: &'static [(&'static str, &'static str)],
    models: &'static [(&'static str, &'static str)],
}

const HOSTS: &[Host] = &[
    Host {
        name: "Kilo Gateway",
        base_url: "https://api.kilo.ai/api/gateway/v1",
        api_key: None,
        tools: true,
        headers: &[("X-Title", "AXO AGENT")],
        // `kilo-auto/free` is the gateway's own keyless route: it picks a free
        // upstream per request, so one provider's quota is not the whole story.
        models: &[("kilo-auto/free", "Kilo Auto Free")],
    },
    Host {
        name: "Pollinations",
        base_url: "https://text.pollinations.ai/openai",
        api_key: None,
        tools: true,
        headers: &[("HTTP-Referer", "https://axo.exelyn.dev"), ("X-Title", "AXO AGENT")],
        models: &[("openai-fast", "Nemotron 3.5 Lightning")],
    },
    Host {
        name: "OVH AI Endpoints",
        base_url: "https://oai.endpoints.kepler.ai.cloud.ovh.net/v1",
        api_key: None,
        tools: true,
        headers: &[],
        models: &[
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
        ],
    },
    Host {
        name: "AI Horde",
        base_url: "https://oai.aihorde.net/v1",
        api_key: Some("0000000000"),
        tools: false,
        headers: &[("X-Client-Agent", "AXO-AGENT:1.0:dev.axo.agent")],
        models: &[
            ("koboldcpp/Llama-3.2-3B-Instruct", "Horde Llama 3.2 3B"),
            ("koboldcpp/gemma-4-E4B-it", "Horde Gemma 4 E4B"),
        ],
    },
];

/// Browser identities the router rotates through. A rotating, current-looking
/// UA is what keeps a shared IP out of the "obvious bot" bucket on the
/// Cloudflare-fronted gateways.
const USER_AGENTS: &[&str] = &[
    "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36",
    "Mozilla/5.0 (Linux; Android 14; SM-S918B) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Mobile Safari/537.36",
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
];

const SESSION_FILE: &str = "axollm-session";
/// A day is longer than any real free-tier reset window, so clamping here
/// cannot mask a genuine hint.
const MAX_BACKOFF: Duration = Duration::from_secs(24 * 60 * 60);
const DEFAULT_RATE_LIMIT: u64 = 60;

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
    /// Stable per-install identity, sent with every attempt.
    session: String,
    turns: AtomicU64,
}

impl AxoLlm {
    pub fn new(config: &Config) -> Result<Self> {
        let client = crate::llm::http_client()?;
        let session = load_session(&config.home);

        let mut entries: Vec<Endpoint> = Vec::new();
        for host in HOSTS {
            for (model, label) in host.models {
                entries.push(Endpoint {
                    label: (*label).to_string(),
                    base_url: host.base_url.to_string(),
                    api_key: host.api_key.map(|key| key.to_string()),
                    model: (*model).to_string(),
                    headers: host
                        .headers
                        .iter()
                        .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
                        .collect(),
                });
            }
        }

        // A pinned model narrows the catalogue to that model only.
        if let Some(pinned) = &config.model {
            entries.retain(|entry| &entry.model == pinned);
            if entries.is_empty() {
                entries.push(Endpoint {
                    label: pinned.clone(),
                    base_url: config.base_url.clone().unwrap_or_else(|| HOSTS[0].base_url.to_string()),
                    api_key: config.api_key.clone(),
                    model: pinned.clone(),
                    headers: Vec::new(),
                });
            }
        }

        let byok = match (&config.api_key, &config.base_url) {
            (Some(key), base) => Some(Endpoint {
                label: "BYOK".to_string(),
                base_url: base.clone().unwrap_or_else(|| "https://api.openai.com/v1".to_string()),
                api_key: Some(key.clone()),
                model: config.model.clone().unwrap_or_else(|| "gpt-4o-mini".to_string()),
                headers: Vec::new(),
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
            session,
            turns: AtomicU64::new(0),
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

    /// The identity stamped on this attempt: rotating browser UA, stable
    /// session, unique request id.
    fn stamped(&self, endpoint: &Endpoint) -> Endpoint {
        let turn = self.turns.fetch_add(1, Ordering::Relaxed);
        let mut clone = endpoint.clone();
        clone
            .headers
            .push(("User-Agent".to_string(), USER_AGENTS[turn as usize % USER_AGENTS.len()].to_string()));
        clone
            .headers
            .push(("X-Axo-Session".to_string(), self.session.clone()));
        clone
            .headers
            .push(("X-Request-Id".to_string(), format!("{}-{:x}", self.session, turn)));
        clone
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

    fn bench(&self, key: &str, wait: Duration, reason: &str) {
        let wait = wait.min(MAX_BACKOFF);
        if let Ok(mut cooldowns) = self.cooldowns.lock() {
            cooldowns.insert(
                key.to_string(),
                Cooldown { until: Instant::now() + wait, reason: reason.to_string() },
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
        let mut skipped: Vec<String> = Vec::new();
        for endpoint in order {
            let model_key = format!("{}|{}", endpoint.base_url, endpoint.model);
            if let Some(reason) = self.cooling(&model_key) {
                skipped.push(format!("{} benched ({})", endpoint.model, reason));
                continue;
            }
            if let Some(reason) = self.cooling(&endpoint.base_url) {
                skipped.push(format!("{} host benched ({})", endpoint.label, reason));
                continue;
            }
            let attempt = self.stamped(endpoint);
            match stream_chat(&self.client, &attempt, request, on_delta, cancel).await {
                Ok(completion) => {
                    self.cursor.store(start.wrapping_add(1) % self.entries.len().max(1), Ordering::Relaxed);
                    if let Ok(mut last) = self.last_model.lock() {
                        *last = Some(endpoint.model.clone());
                    }
                    return Ok((completion, endpoint.model.clone()));
                }
                Err(error) => {
                    // A user stop is not an endpoint failure: report it as-is
                    // instead of benching the model and rotating.
                    if crate::llm::cancelled(cancel) {
                        return Err(anyhow!(crate::llm::CANCELLED));
                    }
                    let message = error.to_string();
                    let snippet = crate::llm::snippet(&message, 120);
                    if message.contains("429") {
                        // The whole host is rate limited, not just this model:
                        // benching one model at a time is what made ten models
                        // fail in a row on the first chat.
                        let wait = retry_after_secs(&message).unwrap_or(DEFAULT_RATE_LIMIT);
                        self.bench(&endpoint.base_url, Duration::from_secs(wait), "rate limited");
                        self.bench(&model_key, Duration::from_secs(wait), "rate limited");
                        errors.push(format!("{} {}s: {}", endpoint.model, wait, snippet));
                    } else {
                        let wait = if message.contains("HTTP 5") {
                            45
                        } else if message.contains("stalled") {
                            20
                        } else if message.contains("HTTP 401")
                            || message.contains("HTTP 403")
                            || message.contains("HTTP 404")
                        {
                            900
                        } else {
                            15
                        };
                        self.bench(&model_key, Duration::from_secs(wait), "failed");
                        errors.push(format!("{}: {}", endpoint.model, snippet));
                    }
                }
            }
        }
        let mut report = errors.join(" | ");
        if !skipped.is_empty() {
            report.push_str(&format!(" (skipped: {})", skipped.join(" | ")));
        }
        Err(anyhow!("AxoLLM: no endpoint answered. {}", report))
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

/// Read the per-install session id, creating it on first run. It is not a
/// credential: it only gives the upstreams a stable, non-repeating caller.
fn load_session(home: &std::path::Path) -> String {
    let path = home.join(SESSION_FILE);
    if let Ok(existing) = std::fs::read_to_string(&path) {
        let trimmed = existing.trim().to_string();
        if trimmed.len() >= 8 {
            return trimmed;
        }
    }
    let session = fresh_session();
    let _ = std::fs::create_dir_all(home);
    let _ = std::fs::write(&path, &session);
    session
}

fn fresh_session() -> String {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let mut hasher = DefaultHasher::new();
    nanos.hash(&mut hasher);
    std::process::id().hash(&mut hasher);
    Instant::now().hash(&mut hasher);
    let first = hasher.finish();
    (&nanos as *const u128 as usize).hash(&mut hasher);
    format!("{:016x}{:016x}", first, hasher.finish())
}

/// How long the upstream asked us to wait, in seconds.
///
/// Two shapes reach here: the `retry_after=<header>` token that
/// [`crate::llm::stream_chat`] appends, and prose inside the error body
/// ("Please try again in 7.66s", "try again in 1m26s").
pub fn retry_after_secs(message: &str) -> Option<u64> {
    if let Some(rest) = message.split("retry_after=").nth(1) {
        let token: String = rest
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        if let Ok(value) = token.parse::<f64>() {
            if value > 0.0 {
                return Some(value.round().max(1.0) as u64);
            }
        }
    }
    static PROSE: OnceLock<Regex> = OnceLock::new();
    let pattern = PROSE.get_or_init(|| {
        Regex::new(r"(?i)(?:try again|retry)\s+(?:in|after)\s+((?:\d+(?:\.\d+)?\s*[a-z]+\s*)+)")
            .expect("retry prose pattern")
    });
    let captured = pattern.captures(message)?;
    let parts = captured.get(1)?.as_str();
    static PART: OnceLock<Regex> = OnceLock::new();
    let part = PART.get_or_init(|| {
        Regex::new(r"(?i)(\d+(?:\.\d+)?)\s*([a-z]+)").expect("duration part pattern")
    });
    let mut total = 0f64;
    for piece in part.captures_iter(parts) {
        let amount: f64 = piece.get(1)?.as_str().parse().ok()?;
        let unit = piece.get(2)?.as_str().to_ascii_lowercase();
        let seconds = match unit.as_str() {
            "ms" => amount / 1000.0,
            "s" | "sec" | "secs" | "second" | "seconds" => amount,
            "m" | "min" | "mins" | "minute" | "minutes" => amount * 60.0,
            "h" | "hr" | "hrs" | "hour" | "hours" => amount * 3600.0,
            _ => continue,
        };
        total += seconds;
    }
    (total > 0.0).then(|| total.round().max(1.0) as u64)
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

    #[test]
    fn every_host_contributes_models_and_a_tool_capable_one_leads() {
        let router = router();
        assert!(HOSTS.len() >= 3, "several upstreams, so one 429 cannot stop a chat");
        assert!(HOSTS[0].tools, "the preferred host must answer tool calls");
        let bases: Vec<&str> = router.entries.iter().map(|entry| entry.base_url.as_str()).collect();
        for host in HOSTS {
            assert!(bases.contains(&host.base_url), "{} missing from the catalogue", host.name);
        }
    }

    #[test]
    fn attempts_carry_a_rotating_browser_identity() {
        let router = router();
        let endpoint = router.entries[0].clone();
        let first = router.stamped(&endpoint);
        let second = router.stamped(&endpoint);
        let header = |attempt: &Endpoint, name: &str| {
            attempt
                .headers
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.clone())
                .unwrap_or_default()
        };
        assert!(header(&first, "User-Agent").starts_with("Mozilla/5.0"));
        assert_ne!(header(&first, "User-Agent"), header(&second, "User-Agent"));
        assert_eq!(header(&first, "X-Axo-Session"), header(&second, "X-Axo-Session"));
        assert_ne!(header(&first, "X-Request-Id"), header(&second, "X-Request-Id"));
    }

    #[test]
    fn retry_after_reads_the_header_token() {
        assert_eq!(retry_after_secs("HTTP 429 retry_after=42: rate limited"), Some(42));
        assert_eq!(retry_after_secs("HTTP 429 retry_after=0.5: slow down"), Some(1));
    }

    #[test]
    fn retry_after_reads_prose_forms() {
        assert_eq!(
            retry_after_secs("HTTP 429: {\"error\":\"Please try again in 7.66s\"}"),
            Some(8)
        );
        assert_eq!(retry_after_secs("HTTP 429: try again in 1m26s"), Some(86));
        assert_eq!(retry_after_secs("HTTP 429: retry after 30 seconds"), Some(30));
        assert_eq!(retry_after_secs("HTTP 500: upstream exploded"), None);
    }

    #[test]
    fn a_rate_limited_host_is_benched_for_the_stated_window() {
        let router = router();
        let host = router.entries[0].base_url.clone();
        router.bench(&host, Duration::from_secs(30), "rate limited");
        assert!(router.cooling(&host).is_some());
        router.bench(&host, Duration::from_secs(0), "rate limited");
        assert!(router.cooling(&host).is_none(), "an expired bench is not a bench");
    }
}
