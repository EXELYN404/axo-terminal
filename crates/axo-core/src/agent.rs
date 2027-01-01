//! The agentic loop.
//!
//! Hermes' turn is: append the user message, build the cached prompt, call the
//! model with the tool schemas, run every tool call the model asked for, feed
//! the results back, and repeat until the model answers without a tool call or
//! the iteration budget runs out. Compaction runs before the budget is hit, not
//! after the prompt overflows. Nothing about that shape is negotiable: it is
//! where the agent's competence lives.

use std::future::Future;
use std::pin::Pin;

use futures::StreamExt;
use serde_json::Value;

use crate::cancel::CancelToken;
use crate::compaction;
use crate::contract;
use crate::llm::{DeltaStream, LlmClient, LlmError};
use crate::memory::{MemoryFiles, MessageWindow, Store};
use crate::message::{ChatMessage, StreamDelta, ToolCallBuilder};
use crate::presence::Phase;
use crate::prompt::{self, PromptInputs};
use crate::tokens::Budget;
use crate::tools::{ToolExecutor, ToolResult};

#[derive(Debug, thiserror::Error)]
pub enum AgentError {
    #[error("llm: {0}")]
    Llm(#[from] LlmError),
    #[error("memory: {0}")]
    Memory(#[from] crate::memory::MemoryError),
    #[error("iteration budget exhausted after {0} turns")]
    BudgetExhausted(usize),
    #[error("cancelled")]
    Cancelled,
    /// The provider closed the stream without a word and without a tool call,
    /// which tiny models do when the prompt is heavier than they can follow.
    #[error("model returned no text and no tool call")]
    EmptyResponse,
}

/// Anything that can stream a chat completion. Implemented by `LlmClient`; a
/// scripted implementation drives the loop in tests.
pub trait ChatBackend: Send + Sync {
    fn stream_chat<'a>(
        &'a self,
        messages: &'a [ChatMessage],
        tools: &'a [Value],
    ) -> Pin<Box<dyn Future<Output = Result<DeltaStream, LlmError>> + Send + 'a>>;
}

impl ChatBackend for std::sync::Arc<LlmClient> {
    fn stream_chat<'a>(
        &'a self,
        messages: &'a [ChatMessage],
        tools: &'a [Value],
    ) -> Pin<Box<dyn Future<Output = Result<DeltaStream, LlmError>> + Send + 'a>> {
        Box::pin(LlmClient::stream_chat(self, messages, tools))
    }
}

impl ChatBackend for LlmClient {
    fn stream_chat<'a>(
        &'a self,
        messages: &'a [ChatMessage],
        tools: &'a [Value],
    ) -> Pin<Box<dyn Future<Output = Result<DeltaStream, LlmError>> + Send + 'a>> {
        Box::pin(LlmClient::stream_chat(self, messages, tools))
    }
}

/// Observes a turn: the TUI banner and the web mascot both hang off this.
pub trait TurnObserver: Send {
    fn phase(&mut self, _phase: Phase) {}
    fn text(&mut self, _chunk: &str) {}
    fn reasoning(&mut self, _chunk: &str) {}
    fn tool_started(&mut self, _name: &str, _arguments: &str) {}
    fn tool_finished(&mut self, _result: &ToolResult) {}
    fn finished(&mut self, _text: &str) {}
}

impl TurnObserver for () {}

/// Placeholder title; the first user message replaces it.
pub const DEFAULT_SESSION_TITLE: &str = "axo session";

#[derive(Debug, Clone)]
pub struct AgentConfig {
    pub max_iterations: usize,
    /// Compact once the window has dropped this many messages to SQLite.
    pub compact_after_evicted: usize,
    /// Tools advertised in this session; empty means every contract tool.
    pub enabled_tools: Vec<String>,
    pub system_suffix: Option<String>,
    /// Context window of the model, in tokens. Used by the input budget.
    pub context_window: usize,
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            max_iterations: 40,
            compact_after_evicted: 24,
            enabled_tools: Vec::new(),
            system_suffix: None,
            context_window: crate::tokens::DEFAULT_CONTEXT_WINDOW,
        }
    }
}

#[derive(Debug, Default)]
pub struct TurnOutcome {
    pub text: String,
    pub iterations: usize,
    pub tool_calls: usize,
    pub compacted: bool,
    /// Messages left on disk by the input budget during this turn.
    pub messages_over_budget: usize,
    /// The handoff note written by the last compaction, if any.
    pub compaction_summary: Option<String>,
    /// Estimated input tokens of the last request.
    pub input_tokens: usize,
}

pub struct Agent<B: ChatBackend> {
    backend: B,
    executor: ToolExecutor,
    store: Store,
    memory: MemoryFiles,
    session_id: String,
    window: MessageWindow,
    config: AgentConfig,
    system_prompt: String,
    /// The full contract, kept so the compact mode can be turned off again.
    full_system_prompt: String,
    tools_payload: Vec<Value>,
    /// The schemas the contract gave at construction, restored when a model
    /// that can use tools is picked again.
    full_tools_payload: Vec<Value>,
    budget: Budget,
    /// Measured cost of the tool schemas, kept so the budget can be rebuilt.
    schema_tokens: usize,
    /// The last handoff note, so the next compaction merges instead of repeating.
    previous_summary: Option<String>,
    /// Messages the input budget left behind on the last request.
    over_budget: usize,
}

impl<B: ChatBackend> Agent<B> {
    pub fn new(
        backend: B,
        executor: ToolExecutor,
        store: Store,
        memory: MemoryFiles,
        session_id: impl Into<String>,
        config: AgentConfig,
    ) -> Self {
        let enabled: Vec<&str> = config.enabled_tools.iter().map(String::as_str).collect();
        let inputs = PromptInputs {
            soul: None,
            context_files: Vec::new(),
            skills_index: None,
            memory: memory.memory().ok().flatten(),
            user_profile: memory.user().ok().flatten(),
            session_line: None,
            runtime_line: Some(format!("cwd: {}", executor.workdir().display())),
        };
        let mut system_prompt = prompt::build(&inputs, &enabled).render();
        if let Some(suffix) = config.system_suffix.as_deref() {
            system_prompt.push_str("\n\n");
            system_prompt.push_str(suffix);
        }
        let tools_payload = contract::tools_payload(&enabled);
        // Measure what the schemas really cost instead of assuming: the
        // catalogue is ~30k tokens, and a low guess makes the budget lie about
        // how much room the transcript has.
        let schema_tokens = serde_json::to_string(&tools_payload)
            .map(|json| crate::tokens::estimate_text(&json))
            .unwrap_or(crate::tokens::TOOL_SCHEMA_TOKENS);
        let budget = Budget::new(config.context_window, crate::tokens::RESERVE_OUTPUT_TOKENS)
            .with_tool_schemas(schema_tokens);
        Self {
            backend,
            executor,
            store,
            memory,
            session_id: session_id.into(),
            window: MessageWindow::default(),
            config,
            full_system_prompt: system_prompt.clone(),
            system_prompt,
            full_tools_payload: tools_payload.clone(),
            tools_payload,
            budget,
            schema_tokens,
            previous_summary: None,
            over_budget: 0,
        }
    }

    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    /// The model client, so a caller can repoint it at another provider.
    pub fn backend(&self) -> &B {
        &self.backend
    }

    /// Adopts the context window of a newly selected model and rebuilds the
    /// input budget around it.
    /// Swaps the long contract for a few lines. A 350M model reads ~1.000
    /// tokens of rules as noise and answers with nothing.
    pub fn set_compact_prompt(&mut self, compact: bool) {
        self.system_prompt = if compact {
            format!(
                "You are AXO AGENT, a terminal agent on the user's device.\n\
                 Answer in the user's language, briefly.\n\
                 To act, call a tool; never claim a command ran without its result.\n\
                 Working directory: {}",
                self.executor.workdir().display()
            )
        } else {
            self.full_system_prompt.clone()
        };
    }

    /// Narrows the tool contract for small models that cannot follow it.
    /// `None` restores everything the agent was built with.
    pub fn set_tool_names(&mut self, names: Option<Vec<String>>) {
        self.tools_payload = match names {
            None => self.full_tools_payload.clone(),
            Some(names) => self
                .full_tools_payload
                .iter()
                .filter(|schema| {
                    schema
                        .pointer("/function/name")
                        .and_then(Value::as_str)
                        .map(|name| names.iter().any(|wanted| wanted == name))
                        .unwrap_or(false)
                })
                .cloned()
                .collect(),
        };
        self.schema_tokens = if self.tools_payload.is_empty() {
            0
        } else {
            serde_json::to_string(&self.tools_payload)
                .map(|json| crate::tokens::estimate_text(&json))
                .unwrap_or(crate::tokens::TOOL_SCHEMA_TOKENS)
        };
        self.budget = Budget::new(
            self.config.context_window,
            crate::tokens::RESERVE_OUTPUT_TOKENS,
        )
        .with_tool_schemas(self.schema_tokens);
    }

    pub fn tools_enabled(&self) -> bool {
        !self.tools_payload.is_empty()
    }

    pub fn tool_names(&self) -> Vec<String> {
        self.tools_payload
            .iter()
            .filter_map(|schema| schema.pointer("/function/name"))
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect()
    }

    pub fn set_context_window(&mut self, window: usize) {
        if window == 0 || window == self.config.context_window {
            return;
        }
        self.config.context_window = window;
        self.budget = Budget::new(window, crate::tokens::RESERVE_OUTPUT_TOKENS)
            .with_tool_schemas(self.schema_tokens);
    }

    pub fn store(&self) -> &crate::memory::Store {
        &self.store
    }

    /// Messages currently held in memory (the hydrated window).
    pub fn history_len(&self) -> usize {
        self.window.len()
    }

    /// Switches the live conversation: clears the window, forgets the old
    /// handoff note, and reloads the transcript from SQLite.
    pub fn set_session(&mut self, session_id: &str) -> Result<(), AgentError> {
        if session_id == self.session_id {
            return Ok(());
        }
        self.session_id = session_id.to_string();
        self.window.clear();
        self.previous_summary = None;
        self.hydrate()
    }

    pub fn system_prompt(&self) -> &str {
        &self.system_prompt
    }

    pub fn memory(&self) -> &MemoryFiles {
        &self.memory
    }

    /// Loads the resident window from SQLite (newest page only).
    pub fn hydrate(&mut self) -> Result<(), AgentError> {
        self.store
            .ensure_session(&self.session_id, DEFAULT_SESSION_TITLE, unix_now())?;
        let recent = self
            .store
            .recent(&self.session_id, crate::memory::IN_MEMORY_BUFFER_MESSAGES)?;
        if let Some(summary) = recent.first().and_then(compaction::parse_summary) {
            self.previous_summary = Some(summary);
        }
        self.window = MessageWindow::default();
        self.window.extend(recent);
        Ok(())
    }

    /// The handoff note currently in force.
    pub fn previous_summary(&self) -> Option<&str> {
        self.previous_summary.as_deref()
    }

    pub fn budget(&self) -> Budget {
        self.budget
    }

    /// The request actually sent: system prompt plus whatever of the window
    /// fits in the input budget. Older messages stay on disk and stay
    /// searchable; they are never silently truncated mid-turn.
    fn prepare_request(&mut self) -> (Vec<ChatMessage>, usize) {
        let system = ChatMessage::system(self.system_prompt.clone());
        let trimmed = self.budget.trim(&system, self.window.messages());
        self.over_budget = trimmed.dropped;
        let mut messages = Vec::with_capacity(trimmed.messages.len() + 1);
        messages.push(system);
        messages.extend(trimmed.messages);
        (messages, trimmed.tokens)
    }

    pub async fn run_turn<O: TurnObserver>(
        &mut self,
        input: &str,
        observer: &mut O,
    ) -> Result<TurnOutcome, AgentError> {
        self.run_turn_with(&CancelToken::new(), input, observer)
            .await
    }

    /// A turn that stops when `cancel` fires: between stream chunks, between
    /// iterations, and (through the executor) inside a running command.
    pub async fn run_turn_with<O: TurnObserver>(
        &mut self,
        cancel: &CancelToken,
        input: &str,
        observer: &mut O,
    ) -> Result<TurnOutcome, AgentError> {
        let now = unix_now();
        self.store
            .create_session(&self.session_id, DEFAULT_SESSION_TITLE, now)?;
        self.store.title_from_first_message(
            &self.session_id,
            &title_from(input),
            DEFAULT_SESSION_TITLE,
        )?;
        let user_message = ChatMessage::user(input);
        self.store.append(&self.session_id, &user_message, now)?;
        self.window.push(user_message);

        let mut outcome = TurnOutcome::default();

        for iteration in 0..self.config.max_iterations {
            if cancel.is_cancelled() {
                return self.finish_cancelled(observer, outcome);
            }
            outcome.iterations = iteration + 1;
            observer.phase(Phase::Thinking);

            let (messages, input_tokens) = self.prepare_request();
            outcome.input_tokens = input_tokens;
            outcome.messages_over_budget = outcome.messages_over_budget.max(self.over_budget);
            let mut stream = self
                .backend
                .stream_chat(&messages, &self.tools_payload)
                .await?;

            let mut text = String::new();
            let mut builder = ToolCallBuilder::default();
            let mut finished_reason: Option<String> = None;

            loop {
                let next = tokio::select! {
                    biased;
                    _ = cancel.wait() => None,
                    item = stream.next() => item,
                };
                if cancel.is_cancelled() {
                    drop(stream);
                    return self.finish_cancelled(observer, outcome);
                }
                let Some(item) = next else { break };
                match item? {
                    StreamDelta::Content(chunk) => {
                        observer.phase(Phase::Working);
                        text.push_str(&chunk);
                        observer.text(&chunk);
                    }
                    StreamDelta::Reasoning(chunk) => observer.reasoning(&chunk),
                    StreamDelta::ToolCall {
                        index,
                        id,
                        name,
                        arguments,
                    } => {
                        observer.phase(Phase::Thinking);
                        builder.apply(index, id.as_deref(), name.as_deref(), arguments.as_deref());
                    }
                    StreamDelta::Finish(reason) => finished_reason = Some(reason),
                }
            }
            // The stream is dropped here: the connection goes back to the pool
            // and nothing keeps buffering chunks.
            drop(stream);

            let calls = builder.finish();
            if calls.is_empty() {
                if text.trim().is_empty() {
                    observer.phase(Phase::Error);
                    return Err(AgentError::EmptyResponse);
                }
                let assistant = ChatMessage::assistant(text.clone());
                self.store
                    .append(&self.session_id, &assistant, unix_now())?;
                self.window.push(assistant);
                outcome.text = text;
                observer.phase(Phase::Idle);
                observer.finished(&outcome.text);
                self.maybe_compact(&mut outcome, observer).await?;
                return Ok(outcome);
            }

            let content = if text.is_empty() {
                None
            } else {
                Some(text.clone())
            };
            let assistant = ChatMessage::assistant_tool_calls(content, calls.clone());
            self.store
                .append(&self.session_id, &assistant, unix_now())?;
            self.window.push(assistant);
            if !text.is_empty() {
                outcome.text = text;
            }

            for call in calls {
                if cancel.is_cancelled() {
                    return self.finish_cancelled(observer, outcome);
                }
                outcome.tool_calls += 1;
                observer.tool_started(&call.function.name, &call.function.arguments);
                observer.phase(Phase::Working);
                let result = self
                    .executor
                    .execute_cancellable(
                        &call.function.name,
                        &call.function.arguments,
                        Some(cancel),
                    )
                    .await;
                observer.tool_finished(&result);
                let message = ChatMessage::tool_result(call.id.clone(), result.wire());
                self.store.append(&self.session_id, &message, unix_now())?;
                self.window.push(message);
            }

            let _ = finished_reason;
            self.maybe_compact(&mut outcome, observer).await?;
        }

        observer.phase(Phase::Error);
        Err(AgentError::BudgetExhausted(self.config.max_iterations))
    }

    /// Ends a cancelled turn: the transcript keeps whatever was already stored,
    /// the observer sees a resting mascot, and the caller gets `Cancelled` so it
    /// can tell the user the turn was stopped rather than failed.
    fn finish_cancelled<O: TurnObserver>(
        &self,
        observer: &mut O,
        outcome: TurnOutcome,
    ) -> Result<TurnOutcome, AgentError> {
        observer.phase(Phase::Idle);
        tracing::info!("turn cancelled after {} iteration(s)", outcome.iterations);
        Err(AgentError::Cancelled)
    }

    /// Folds the older part of the window into a handoff note.
    ///
    /// Runs when the window has evicted enough messages, or when the input
    /// budget had to leave messages behind. The model writes the note; if it
    /// fails, a deterministic digest is stored instead so the transcript is
    /// never left in a half-compacted state.
    async fn maybe_compact<O: TurnObserver>(
        &mut self,
        outcome: &mut TurnOutcome,
        observer: &mut O,
    ) -> Result<(), AgentError> {
        let pressure =
            self.window.evicted() >= self.config.compact_after_evicted || self.over_budget > 0;
        if !pressure {
            return Ok(());
        }
        let Some((folded, tail)) =
            compaction::split(self.window.messages(), compaction::COMPACT_KEEP_MESSAGES)
        else {
            return Ok(());
        };
        if folded.is_empty() {
            return Ok(());
        }

        observer.phase(Phase::Thinking);
        let request = compaction::summariser_messages(self.previous_summary.as_deref(), &folded);
        let note = match self.backend.stream_chat(&request, &[]).await {
            Ok(mut stream) => {
                let mut text = String::new();
                while let Some(item) = stream.next().await {
                    match item {
                        Ok(StreamDelta::Content(chunk)) => text.push_str(&chunk),
                        Ok(_) => {}
                        Err(err) => {
                            tracing::warn!("summariser stream failed: {err}");
                            break;
                        }
                    }
                }
                text
            }
            Err(err) => {
                tracing::warn!("summariser call failed: {err}");
                String::new()
            }
        };
        let note = if note.trim().is_empty() {
            compaction::deterministic_summary(&folded)
        } else {
            note
        };

        let summary = compaction::summary_message(&note);
        self.store
            .replace_with_summary(&self.session_id, &summary, &tail, unix_now())?;
        self.window = MessageWindow::default();
        self.window.extend(tail);
        self.previous_summary = compaction::parse_summary(&summary);
        outcome.compacted = true;
        outcome.compaction_summary = self.previous_summary.clone();
        self.over_budget = 0;
        observer.phase(Phase::Working);
        Ok(())
    }
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// One line of the first message, capped so the session list stays readable.
fn title_from(input: &str) -> String {
    let line = input
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("")
        .trim();
    if line.is_empty() {
        return DEFAULT_SESSION_TITLE.to_string();
    }
    let mut title: String = line.chars().take(48).collect();
    if line.chars().count() > 48 {
        title.push('…');
    }
    title
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::{FunctionCall, ToolCall};
    use futures::stream;
    use std::sync::Mutex;

    /// A scripted provider: each call plays back the next scripted chunk list.
    struct Scripted {
        rounds: Mutex<Vec<Vec<StreamDelta>>>,
        seen: Mutex<Vec<Vec<ChatMessage>>>,
    }

    impl Scripted {
        fn new(rounds: Vec<Vec<StreamDelta>>) -> Self {
            Self {
                rounds: Mutex::new(rounds.into_iter().rev().collect()),
                seen: Mutex::new(Vec::new()),
            }
        }
    }

    impl ChatBackend for Scripted {
        fn stream_chat<'a>(
            &'a self,
            messages: &'a [ChatMessage],
            _tools: &'a [Value],
        ) -> Pin<Box<dyn Future<Output = Result<DeltaStream, LlmError>> + Send + 'a>> {
            self.seen.lock().unwrap().push(messages.to_vec());
            let round = self.rounds.lock().unwrap().pop().unwrap_or_default();
            Box::pin(async move {
                let items: Vec<Result<StreamDelta, LlmError>> = round.into_iter().map(Ok).collect();
                let stream: DeltaStream = Box::pin(stream::iter(items));
                Ok(stream)
            })
        }
    }

    #[derive(Default)]
    struct Recorder {
        phases: Vec<Phase>,
        tools: Vec<String>,
        text: String,
    }

    impl TurnObserver for Recorder {
        fn phase(&mut self, phase: Phase) {
            if self.phases.last() != Some(&phase) {
                self.phases.push(phase);
            }
        }
        fn text(&mut self, chunk: &str) {
            self.text.push_str(chunk);
        }
        fn tool_started(&mut self, name: &str, _arguments: &str) {
            self.tools.push(name.to_string());
        }
    }

    fn agent_with(script: Vec<Vec<StreamDelta>>, dir: &std::path::Path) -> Agent<Scripted> {
        let store = Store::open_in_memory().unwrap();
        store.create_session("s1", "t", 0).unwrap();
        Agent::new(
            Scripted::new(script),
            ToolExecutor::new(dir),
            store,
            MemoryFiles::new(dir),
            "s1",
            AgentConfig::default(),
        )
    }

    #[tokio::test]
    async fn a_silent_model_is_an_error_not_an_empty_answer() {
        let dir = std::env::temp_dir().join(format!("axo-agent-silent-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut agent = agent_with(vec![Vec::new()], &dir);
        let mut rec = Recorder::default();
        let err = agent.run_turn("halo", &mut rec).await.unwrap_err();
        assert!(matches!(err, AgentError::EmptyResponse), "got {err:?}");
        assert_eq!(rec.phases.last(), Some(&Phase::Error));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn the_compact_prompt_keeps_the_identity_and_can_be_undone() {
        let dir = std::env::temp_dir().join(format!("axo-agent-compact-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut agent = agent_with(Vec::new(), &dir);
        let full = agent.system_prompt().to_string();

        agent.set_compact_prompt(true);
        let compact = agent.system_prompt().to_string();
        assert!(
            compact.len() * 10 < full.len(),
            "compact must be far shorter"
        );
        assert!(compact.contains("AXO AGENT"));

        agent.set_compact_prompt(false);
        assert_eq!(agent.system_prompt(), full);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn the_tool_contract_can_be_switched_off_and_back_on() {
        let dir = std::env::temp_dir().join(format!("axo-agent-tools-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut agent = agent_with(Vec::new(), &dir);
        let full = agent.tools_payload.len();
        assert!(full > 0);
        let schemas = agent.budget().tool_schema_tokens;

        agent.set_tool_names(Some(vec![]));
        assert!(!agent.tools_enabled());
        assert_eq!(agent.tools_payload.len(), 0);
        assert_eq!(agent.budget().tool_schema_tokens, 0);

        agent.set_tool_names(Some(vec!["terminal".into()]));
        assert_eq!(agent.tool_names(), vec!["terminal".to_string()]);

        agent.set_tool_names(None);
        assert!(agent.tools_enabled());
        assert_eq!(agent.tools_payload.len(), full);
        assert_eq!(agent.budget().tool_schema_tokens, schemas);
        assert_eq!(agent.tool_names().len(), full);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn input_tokens_counts_the_tool_schemas() {
        let dir = std::env::temp_dir().join(format!("axo-agent-schema-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut agent = agent_with(vec![vec![StreamDelta::Content("ok".into())]], &dir);
        let mut rec = Recorder::default();
        let outcome = agent.run_turn("hi", &mut rec).await.unwrap();

        // 60 schemas serialise to ~118k characters (~30k tokens). The old
        // constant assumed 1.5k, which made the budget claim room that the
        // provider would reject and showed users a false context reading.
        assert!(
            agent.budget().tool_schema_tokens > 25_000,
            "schema cost was not measured: {}",
            agent.budget().tool_schema_tokens
        );
        assert!(
            outcome.input_tokens > 25_000,
            "reported input size hides the schemas: {}",
            outcome.input_tokens
        );
    }

    #[tokio::test]
    async fn plain_answer_ends_the_turn() {
        let dir = std::env::temp_dir().join(format!("axo-agent-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut agent = agent_with(vec![vec![StreamDelta::Content("halo".into())]], &dir);
        let mut rec = Recorder::default();
        let outcome = agent.run_turn("hi", &mut rec).await.unwrap();
        assert_eq!(outcome.text, "halo");
        assert_eq!(rec.text, "halo");
        assert_eq!(rec.phases.first(), Some(&Phase::Thinking));
        assert_eq!(rec.phases.last(), Some(&Phase::Idle));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn tool_call_runs_then_the_model_answers() {
        let dir = std::env::temp_dir().join(format!("axo-agent-tool-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = vec![
            vec![StreamDelta::ToolCall {
                index: 0,
                id: Some("call_1".into()),
                name: Some("terminal".into()),
                arguments: Some(r#"{"command":"echo from-tool"}"#.into()),
            }],
            vec![StreamDelta::Content("done".into())],
        ];
        let mut agent = agent_with(script, &dir);
        let mut rec = Recorder::default();
        let outcome = agent.run_turn("run it", &mut rec).await.unwrap();
        assert_eq!(outcome.tool_calls, 1);
        assert_eq!(rec.tools, vec!["terminal".to_string()]);
        assert_eq!(outcome.text, "done");

        // The second request must carry the assistant tool_calls and the tool result.
        let seen = agent.backend.seen.lock().unwrap();
        let second = seen.last().unwrap();
        assert_eq!(second[0].role, crate::message::Role::System);
        assert!(second.iter().any(|m| m.tool_calls.is_some()));
        let tool_msg = second.iter().find(|m| m.tool_call_id.is_some()).unwrap();
        assert!(tool_msg.content.as_deref().unwrap().contains("from-tool"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn budget_is_enforced() {
        let dir = std::env::temp_dir().join(format!("axo-agent-budget-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let loop_round: Vec<StreamDelta> = vec![StreamDelta::ToolCall {
            index: 0,
            id: Some("call_1".into()),
            name: Some("terminal".into()),
            arguments: Some(r#"{"command":"true"}"#.into()),
        }];
        let script = vec![loop_round; 3];
        let store = Store::open_in_memory().unwrap();
        let mut agent = Agent::new(
            Scripted::new(script),
            ToolExecutor::new(&dir),
            store,
            MemoryFiles::new(&dir),
            "s1",
            AgentConfig {
                max_iterations: 2,
                ..Default::default()
            },
        );
        let mut rec = Recorder::default();
        let err = agent.run_turn("loop", &mut rec).await.unwrap_err();
        assert!(matches!(err, AgentError::BudgetExhausted(2)));
        assert_eq!(rec.phases.last(), Some(&Phase::Error));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn switching_conversations_keeps_each_transcript_and_title() {
        let dir = std::env::temp_dir().join(format!("axo-agent-sessions-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut agent = agent_with(
            vec![
                vec![StreamDelta::Content("satu".into())],
                vec![StreamDelta::Content("dua".into())],
            ],
            &dir,
        );
        let mut rec = Recorder::default();
        agent.run_turn("bangun fitur sesi", &mut rec).await.unwrap();
        let listed = agent.store().list_sessions(10).unwrap();
        assert_eq!(
            listed[0].1, "bangun fitur sesi",
            "title comes from the first message"
        );

        agent.set_session("s2").unwrap();
        assert_eq!(agent.history_len(), 0, "a fresh conversation starts empty");
        agent.run_turn("percakapan kedua", &mut rec).await.unwrap();
        assert_eq!(agent.store().list_sessions(10).unwrap().len(), 2);

        agent.set_session("s1").unwrap();
        assert_eq!(
            agent.history_len(),
            2,
            "user + assistant come back from SQLite"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn titles_are_one_short_line() {
        assert_eq!(title_from("  halo dunia  "), "halo dunia");
        assert_eq!(title_from(""), "axo session");
        assert_eq!(title_from("\n\n  baris kedua"), "baris kedua");
        let long = "x".repeat(80);
        let title = title_from(&long);
        assert_eq!(title.chars().count(), 49, "48 chars plus an ellipsis");
        assert!(title.ends_with('…'));
    }

    #[tokio::test]
    async fn a_cancelled_turn_stops_before_the_next_iteration() {
        let dir = std::env::temp_dir().join(format!("axo-agent-cancel-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let loop_round: Vec<StreamDelta> = vec![StreamDelta::ToolCall {
            index: 0,
            id: Some("call_1".into()),
            name: Some("terminal".into()),
            arguments: Some(r#"{"command":"true"}"#.into()),
        }];
        let mut agent = agent_with(vec![loop_round; 5], &dir);
        let cancel = CancelToken::new();
        cancel.cancel();
        let mut rec = Recorder::default();
        let error = agent
            .run_turn_with(&cancel, "loop", &mut rec)
            .await
            .unwrap_err();
        assert!(matches!(error, AgentError::Cancelled));
        assert_eq!(rec.tools.len(), 0, "no tool runs after a cancel");
        assert_eq!(rec.phases.last(), Some(&Phase::Idle));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn an_uncancelled_turn_matches_the_plain_run() {
        let dir = std::env::temp_dir().join(format!("axo-agent-nocancel-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut agent = agent_with(vec![vec![StreamDelta::Content("ok".into())]], &dir);
        let mut rec = Recorder::default();
        let outcome = agent
            .run_turn_with(&CancelToken::new(), "hi", &mut rec)
            .await
            .unwrap();
        assert_eq!(outcome.text, "ok");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn system_prompt_is_rebranded() {
        let dir = std::env::temp_dir().join(format!("axo-agent-prompt-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let agent = agent_with(vec![], &dir);
        assert!(agent.system_prompt().starts_with("You are AXO AGENT"));
        assert_eq!(agent.tools_payload.len(), 60);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn compaction_summary_is_deterministic() {
        let digest = compaction::deterministic_summary(&[ChatMessage::user(
            "a very long thought that goes on and on",
        )]);
        let msg = compaction::summary_message(&digest);
        let text = msg.content.unwrap();
        assert!(text.starts_with(compaction::SUMMARY_HEADER));
        assert!(text.contains("a very long thought"));
    }

    #[tokio::test]
    async fn a_tight_window_compacts_and_keeps_a_handoff_note() {
        let dir = std::env::temp_dir().join(format!("axo-agent-compact-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = Store::open_in_memory().unwrap();
        let mut agent = Agent::new(
            Scripted::new(vec![vec![StreamDelta::Content("noted".into())]]),
            ToolExecutor::new(&dir),
            store,
            MemoryFiles::new(&dir),
            "s1",
            AgentConfig {
                context_window: 200,
                ..Default::default()
            },
        );
        // Fill the window so the budget has to leave history behind.
        for i in 0..40 {
            agent.window.push(ChatMessage::user(format!(
                "message {i} with enough text to take space"
            )));
        }
        let mut rec = Recorder::default();
        let outcome = agent.run_turn("and now?", &mut rec).await.unwrap();
        assert!(
            outcome.messages_over_budget > 0,
            "the budget should have left messages on disk"
        );
        assert!(outcome.compacted, "pressure must trigger compaction");
        let note = outcome.compaction_summary.expect("a handoff note");
        assert!(!note.trim().is_empty());
        assert!(agent.window.len() <= compaction::COMPACT_KEEP_MESSAGES + 2);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn tool_contract_names_are_the_wire_names() {
        assert!(contract::tool("write_file").is_some());
        let call = ToolCall {
            id: "1".into(),
            kind: "function".into(),
            function: FunctionCall {
                name: "terminal".into(),
                arguments: "{}".into(),
            },
        };
        assert_eq!(call.function.name, "terminal");
    }
}
