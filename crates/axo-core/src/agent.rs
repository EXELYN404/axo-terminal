//! The agent loop.
//!
//! Shape taken from Hermes (agent/conversation_loop.py): build the prompt once
//! per turn boundary, stream the completion, run every tool call the model
//! asks for, append the results as `tool` messages, and repeat until the model
//! answers without tool calls or the iteration budget runs out.

use std::path::Path;
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};

use crate::axollm::AxoLlm;
use crate::compact;
use crate::config::Config;
use crate::llm::{ChatRequest, Delta, Message, ToolCall};
use crate::memory::MemoryStore;
use crate::prompt::{self, Platform, PromptInputs, SkillRow};
use crate::store::{Store, WINDOW};
use crate::tools::{Registry, Shared};

/// What the mascot should be doing. The web UI maps each phase to an animation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Thinking,
    Streaming,
    Tool,
    Done,
    Error,
}

#[derive(Clone, Debug)]
pub struct AgentEvent {
    pub phase: Phase,
    pub text: Option<String>,
    pub tool: Option<String>,
    pub detail: Option<String>,
    /// Raw tool arguments, so a UI can name the target file or command and show
    /// the diff instead of a truncated one-line summary.
    pub arguments: Option<String>,
}

impl AgentEvent {
    pub fn new(phase: Phase) -> Self {
        Self { phase, text: None, tool: None, detail: None, arguments: None }
    }

    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    pub fn tool(mut self, tool: impl Into<String>) -> Self {
        self.tool = Some(tool.into());
        self
    }

    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn arguments(mut self, arguments: impl Into<String>) -> Self {
        self.arguments = Some(arguments.into());
        self
    }
}

pub struct Agent {
    pub config: Arc<Config>,
    pub store: Arc<Mutex<Store>>,
    pub memory: Arc<MemoryStore>,
    pub registry: Registry,
    pub llm: AxoLlm,
    pub session_id: String,
    pub platform: Platform,
    pub model: String,
    pub provider: String,
    window: Vec<Message>,
    summary: Option<String>,
    total_input_tokens: u64,
    total_output_tokens: u64,
    cancel: Arc<std::sync::atomic::AtomicBool>,
    /// Values a person can change while the process runs. Config holds the
    /// startup values; these are the ones the loop reads.
    runtime: RuntimeSettings,
    /// The shell's composer mode. Appended as a trailing section so the
    /// Hermes instructions above it stay byte-for-byte intact.
    style_hint: Option<String>,
}

#[derive(Clone, Debug)]
pub struct RuntimeSettings {
    pub temperature: f32,
    pub max_iterations: usize,
    pub context_window: usize,
    pub memory_limit: usize,
}

impl RuntimeSettings {
    /// Values saved by the settings surface win over the environment, so a
    /// restart does not silently undo a change made in the UI.
    pub fn with_saved(mut self, home: &std::path::Path) -> Self {
        let raw = std::fs::read_to_string(home.join("config.json")).ok();
        if let Some(raw) = raw {
            if let Ok(saved) = serde_json::from_str::<serde_json::Value>(&raw) {
                if let Some(value) = saved.get("temperature").and_then(|v| v.as_f64()) {
                    self.temperature = value as f32;
                }
                if let Some(value) = saved.get("max_iterations").and_then(|v| v.as_u64()) {
                    self.max_iterations = value as usize;
                }
                if let Some(value) = saved.get("context_window").and_then(|v| v.as_u64()) {
                    self.context_window = value as usize;
                }
                if let Some(value) = saved.get("memory_limit").and_then(|v| v.as_u64()) {
                    self.memory_limit = value as usize;
                }
            }
        }
        self
    }

    pub fn from_config(config: &Config) -> Self {
        Self {
            temperature: config.temperature,
            max_iterations: config.max_iterations,
            context_window: config.context_window,
            memory_limit: config.memory_limit,
        }
    }
}

impl Agent {
    pub fn new(config: Arc<Config>, session_id: impl Into<String>, platform: Platform) -> Result<Self> {
        Self::build(config, session_id, platform, None)
    }

    /// A subagent: same prompt and loop, but its own conversation, and a toolset
    /// without the tools Hermes keeps from children (delegate_task, memory, todo).
    pub fn new_child(config: Arc<Config>, session_id: impl Into<String>, platform: Platform) -> Result<Self> {
        let blocked = crate::tools::CHILD_BLOCKED_TOOLS;
        let allowed: Vec<String> = Registry::new(config.tools.as_deref())
            .names()
            .iter()
            .filter(|name| !blocked.contains(&name.as_str()))
            .cloned()
            .collect();
        Self::build(config, session_id, platform, Some(allowed))
    }

    fn build(
        config: Arc<Config>,
        session_id: impl Into<String>,
        platform: Platform,
        only: Option<Vec<String>>,
    ) -> Result<Self> {
        config.prepare().context("prepare AXO home")?;
        let store = Arc::new(Mutex::new(Store::open(&config.database_path())?));
        let memory = Arc::new(MemoryStore::new(config.memory_path(), config.user_path()));
        let registry = Registry::new(only.as_deref().or(config.tools.as_deref()));
        let llm = AxoLlm::new(&config)?;
        let runtime = RuntimeSettings::from_config(&config).with_saved(&config.home);
        let mut agent = Self {
            config,
            store,
            memory,
            registry,
            llm,
            session_id: session_id.into(),
            platform,
            model: String::new(),
            provider: "axollm".to_string(),
            window: Vec::new(),
            summary: None,
            total_input_tokens: 0,
            total_output_tokens: 0,
            cancel: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            runtime,
            style_hint: None,
        };
        agent.model = agent.config.model.clone().unwrap_or_else(|| "gpt-oss-120b".to_string());
        agent.hydrate()?;
        Ok(agent)
    }

    /// Load the tail of the session from SQLite; older turns stay on disk.
    pub fn hydrate(&mut self) -> Result<()> {
        let store = self.store.lock().map_err(|_| anyhow::anyhow!("store busy"))?;
        store.ensure_session(&self.session_id)?;
        self.window = store.window(&self.session_id, WINDOW)?;
        self.summary = store.kv_get(&format!("summary:{}", self.session_id))?;
        Ok(())
    }

    pub fn set_session(&mut self, session_id: impl Into<String>) -> Result<()> {
        self.session_id = session_id.into();
        self.summary = None;
        self.hydrate()
    }

    pub fn history_len(&self) -> usize {
        self.window.len()
    }

    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    /// Shared stop switch: the web server flips it, the loop reads it.
    pub fn runtime(&self) -> RuntimeSettings {
        self.runtime.clone()
    }

    /// Apply a change from the settings surface. Returns the values in force.
    pub fn set_runtime(&mut self, settings: RuntimeSettings) -> RuntimeSettings {
        self.runtime = settings;
        self.memory.set_limit(self.runtime.memory_limit);
        self.runtime.clone()
    }

    pub fn cancel_handle(&self) -> Arc<std::sync::atomic::AtomicBool> {
        Arc::clone(&self.cancel)
    }

    /// Arm the loop for the next turn.
    pub fn reset_cancel(&self) {
        self.cancel.store(false, std::sync::atomic::Ordering::Relaxed);
    }

    /// The current in-memory window (bounded by `store::WINDOW`).
    pub fn window(&self) -> &[Message] {
        &self.window
    }

    pub fn shared(&self) -> Result<Shared> {
        Ok(Shared {
            config: Arc::clone(&self.config),
            store: Arc::clone(&self.store),
            memory: Arc::clone(&self.memory),
            http: crate::llm::http_client()?,
            session_id: self.session_id.clone(),
            runtime: self.runtime_env(),
        })
    }

    /// The sandbox the terminal tool uses; one instance per process so the
    /// install progress is visible everywhere.
    pub fn runtime_env(&self) -> Arc<crate::runtime::Runtime> {
        crate::runtime::global(
            &self.config.home,
            self.config.runtime_mode,
            self.config.proot.clone(),
            self.config.rootfs_url.clone(),
        )
    }

    /// A one-line style directive from the UI mode picker.
    pub fn set_style_hint(&mut self, hint: Option<String>) {
        self.style_hint = hint.filter(|line| !line.trim().is_empty());
    }

    pub fn has_byok(&self) -> bool {
        self.llm.has_byok()
    }

    /// Apply a provider choice without restarting the process.
    pub fn set_provider(&mut self, base_url: Option<String>, api_key: Option<String>, model: Option<String>) {
        let endpoint = match (base_url, api_key) {
            (Some(base_url), Some(api_key)) if !base_url.trim().is_empty() && !api_key.trim().is_empty() => {
                Some(crate::llm::Endpoint {
                    label: "BYOK".to_string(),
                    base_url: base_url.trim().trim_end_matches('/').to_string(),
                    api_key: Some(api_key),
                    model: model.clone().unwrap_or_else(|| self.model.clone()),
                    headers: Vec::new(),
                })
            }
            _ => None,
        };
        self.llm.set_byok(endpoint);
        if let Some(model) = model.filter(|model| !model.trim().is_empty()) {
            self.model = model;
        }
    }

    fn system_prompt(&self) -> String {
        let inputs = PromptInputs {
            config: &self.config,
            memory: &self.memory,
            tool_names: self.registry.names().to_vec(),
            model: &self.model,
            provider: &self.provider,
            session_id: &self.session_id,
            platform: self.platform,
            skills: load_skills(&self.config.skills_dir()),
            summary: self.summary.as_deref(),
        };
        let base = prompt::build(&inputs);
        match &self.style_hint {
            Some(hint) => format!("{base}\n\n## Mode\n{hint}\n"),
            None => base,
        }
    }

    fn persist(&self, message: &Message) -> Result<()> {
        let store = self.store.lock().map_err(|_| anyhow::anyhow!("store busy"))?;
        store.append(&self.session_id, message)?;
        Ok(())
    }

    fn push(&mut self, message: Message) -> Result<()> {
        self.persist(&message)?;
        self.window.push(message);
        if self.window.len() > WINDOW {
            let drop = self.window.len() - WINDOW;
            self.window.drain(0..drop);
        }
        Ok(())
    }

    fn estimated_tokens(&self, system_prompt: &str) -> usize {
        let system = system_prompt.chars().count() / 4;
        let window: usize = self.window.iter().map(|message| message.approx_tokens()).sum();
        system + window
    }

    /// Compact when the window plus prompt passes 70% of the context budget.
    async fn maybe_compact(
        &mut self,
        system_prompt: &str,
        on_event: &mut (dyn FnMut(AgentEvent) + Send),
    ) -> Result<()> {
        let budget = self.runtime.context_window;
        if budget == 0 || self.estimated_tokens(system_prompt) < budget * 7 / 10 {
            return Ok(());
        }
        on_event(AgentEvent::new(Phase::Thinking).detail("Meringkas konteks lama"));
        let keep = (self.window.len() / 3).max(4);
        let split = self.window.len().saturating_sub(keep);
        if split < 2 {
            return Ok(());
        }
        let older: Vec<Message> = self.window[..split].to_vec();
        let summary = compact::summarize(&self.llm, &older, self.summary.as_deref()).await?;
        self.summary = Some(summary.clone());
        self.window.drain(0..split);
        if let Ok(store) = self.store.lock() {
            store.kv_set(&format!("summary:{}", self.session_id), &summary)?;
        }
        Ok(())
    }

    /// Run one user turn to completion, reporting phases as they happen.
    pub async fn run_turn(
        &mut self,
        user_text: &str,
        on_event: &mut (dyn FnMut(AgentEvent) + Send),
    ) -> Result<String> {
        let text = user_text.trim();
        if text.is_empty() {
            return Ok(String::new());
        }
        let first_message = self.window.is_empty();
        self.push(Message::user(text))?;
        if first_message {
            self.set_title_from(text)?;
        }

        let mut answer = String::new();
        for _iteration in 0..self.runtime.max_iterations {
            if crate::llm::cancelled(Some(&self.cancel)) {
                on_event(AgentEvent::new(Phase::Done).detail(crate::llm::CANCELLED));
                return Ok(answer);
            }
            let system_prompt = self.system_prompt();
            self.maybe_compact(&system_prompt, on_event).await?;

            let mut messages = Vec::with_capacity(self.window.len() + 1);
            messages.push(Message::system(self.system_prompt()));
            messages.extend(self.window.iter().cloned());
            let request = ChatRequest {
                messages,
                tools: self.registry.schemas().to_vec(),
                temperature: self.runtime.temperature,
                max_tokens: 0,
            };

            on_event(AgentEvent::new(Phase::Thinking));
            let mut streamed = String::new();
            let mut streaming_started = false;
            let mut sink = |delta: Delta| match delta {
                Delta::Text(chunk) => {
                    if !streaming_started {
                        streaming_started = true;
                        on_event(AgentEvent::new(Phase::Streaming));
                    }
                    streamed.push_str(&chunk);
                    on_event(AgentEvent::new(Phase::Streaming).text(chunk));
                }
                Delta::Usage(usage) => {
                    self.total_input_tokens += usage.input_tokens;
                    self.total_output_tokens += usage.output_tokens;
                }
                _ => {}
            };

            let (completion, model) =
                self.llm.complete(&request, &mut sink, Some(&self.cancel)).await?;
            self.model = model;

            if completion.tool_calls.is_empty() {
                let content = if completion.content.is_empty() { streamed } else { completion.content };
                self.push(Message::assistant(content.clone()))?;
                answer = content;
                on_event(AgentEvent::new(Phase::Done));
                return Ok(answer);
            }

            let calls: Vec<ToolCall> = completion.tool_calls.clone();
            self.push(Message::assistant_tool_calls(
                calls.clone(),
                if completion.content.trim().is_empty() { None } else { Some(completion.content.clone()) },
            ))?;

            for call in calls {
                if crate::llm::cancelled(Some(&self.cancel)) {
                    on_event(AgentEvent::new(Phase::Done).detail(crate::llm::CANCELLED));
                    return Ok(answer);
                }
                let arguments = call.arguments_value();
                on_event(
                    AgentEvent::new(Phase::Tool)
                        .tool(call.function.name.clone())
                        .detail(summarize_arguments(&arguments))
                        .arguments(raw_arguments(&arguments)),
                );
                let shared = self.shared()?;
                let result = self.registry.execute(&call.function.name, &arguments, &shared).await;
                on_event(
                    AgentEvent::new(Phase::Tool)
                        .tool(call.function.name.clone())
                        .detail(crate::llm::snippet(&result, 160)),
                );
                self.push(Message::tool_result(call.id.clone(), call.function.name.clone(), result))?;
            }
        }

        on_event(AgentEvent::new(Phase::Error).detail("iteration budget exhausted"));
        Ok(answer)
    }

    fn set_title_from(&self, text: &str) -> Result<()> {
        let title: String = text.lines().next().unwrap_or(text).chars().take(48).collect();
        let store = self.store.lock().map_err(|_| anyhow::anyhow!("store busy"))?;
        store.set_title(&self.session_id, title.trim())?;
        Ok(())
    }

    pub fn usage(&self) -> (u64, u64) {
        (self.total_input_tokens, self.total_output_tokens)
    }
}

/// The arguments as JSON, newlines intact so a UI can colour a diff, capped so
/// a large written file cannot flood the stream.
fn raw_arguments(arguments: &serde_json::Value) -> String {
    const LIMIT: usize = 4000;
    let text = arguments.to_string();
    if text.chars().count() <= LIMIT {
        return text;
    }
    let mut out: String = text.chars().take(LIMIT).collect();
    out.push('…');
    out
}

fn summarize_arguments(arguments: &serde_json::Value) -> String {
    if let Some(object) = arguments.as_object() {
        let mut parts: Vec<String> = Vec::new();
        for (key, value) in object {
            let rendered = match value {
                serde_json::Value::String(text) => crate::llm::snippet(text, 80),
                other => crate::llm::snippet(&other.to_string(), 60),
            };
            parts.push(format!("{key}={rendered}"));
        }
        crate::llm::snippet(&parts.join(" "), 160)
    } else {
        crate::llm::snippet(&arguments.to_string(), 120)
    }
}

/// Installed skills: `<skills>/<category>/<name>/SKILL.md` or `<skills>/<name>/SKILL.md`.
pub fn load_skills(dir: &Path) -> Vec<SkillRow> {
    let mut files = Vec::new();
    collect(dir, &mut files, 0);
    let mut rows: Vec<SkillRow> = Vec::new();
    for file in files {
        let Ok(body) = std::fs::read_to_string(&file) else { continue };
        let name = front_matter(&body, "name")
            .or_else(|| file.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()))
            .unwrap_or_else(|| "skill".to_string());
        let description = front_matter(&body, "description").unwrap_or_default();
        let category = file
            .parent()
            .and_then(|p| p.parent())
            .filter(|p| p != &dir)
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().to_string());
        rows.push(SkillRow { name, description: crate::llm::snippet(&description, 120), category });
    }
    rows.sort_by(|a, b| (a.category.clone(), a.name.clone()).cmp(&(b.category.clone(), b.name.clone())));
    rows
}

fn collect(dir: &Path, out: &mut Vec<std::path::PathBuf>, depth: usize) {
    if depth > 4 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, out, depth + 1);
        } else if path.file_name().map(|n| n == "SKILL.md").unwrap_or(false) {
            out.push(path);
        }
    }
}

fn front_matter(body: &str, key: &str) -> Option<String> {
    for line in body.lines().take(40) {
        let trimmed = line.trim_start_matches("- ").trim();
        if let Some(rest) = trimmed.strip_prefix(&format!("{key}:")) {
            let value = rest.trim().trim_matches('"').trim_matches('\'').trim();
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::RuntimeSettings;

    fn settings() -> RuntimeSettings {
        RuntimeSettings { temperature: 0.2, max_iterations: 10, context_window: 8_000, memory_limit: 2_000 }
    }

    #[test]
    fn saved_settings_win_over_the_environment() {
        let home = std::env::temp_dir().join(format!(
            "axo-settings-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&home).unwrap();

        let untouched = settings().with_saved(&home);
        assert_eq!(untouched.max_iterations, 10);
        assert!((untouched.temperature - 0.2).abs() < 1e-6);

        std::fs::write(
            home.join("config.json"),
            r#"{"temperature":0.9,"max_iterations":55,"context_window":64000,"memory_limit":3000}"#,
        )
        .unwrap();
        let loaded = settings().with_saved(&home);
        assert_eq!(loaded.max_iterations, 55);
        assert_eq!(loaded.context_window, 64_000);
        assert_eq!(loaded.memory_limit, 3_000);
        assert!((loaded.temperature - 0.9).abs() < 1e-6);

        std::fs::remove_dir_all(&home).ok();
    }
}
