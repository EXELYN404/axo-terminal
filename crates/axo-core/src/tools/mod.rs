//! Tool execution.
//!
//! Every tool keeps its upstream name, toolset and argument schema; this module
//! only decides *how* a call runs. Results are truncated at the schema's own
//! `max_result_size_chars`, the same budget Hermes applies, so a runaway command
//! cannot balloon the context.
//!
//! Dispatch is exhaustive on purpose: `every_contract_tool_is_dispatched` walks
//! all 60 tools from `spec/hermes-contract.json` and fails if any of them falls
//! through to "unknown tool". Tools that need a desktop session that this
//! runtime does not have say so explicitly (`desktop::capability`) instead of
//! pretending to work.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::Value;
use tokio::sync::Mutex;

use crate::cancel::CancelToken;
use crate::contract::{self, ToolContract};
use crate::llm::LlmClient;

pub mod cron;
pub mod delegate;
pub mod desktop;
pub mod fs;
pub mod kanban;
pub mod media;
pub mod memory_tool;
pub mod messaging;
pub mod session;
pub mod shell;
pub mod skills;
pub mod todo;
pub mod web;

pub use delegate::{LlmSubAgent, SubAgentRunner};

pub const DEFAULT_MAX_RESULT_CHARS: u64 = 30_000;
/// Background process logs kept in memory: a 24-hour session must not grow.
pub const MAX_BACKGROUND_LOG_LINES: usize = 2_000;

#[derive(Debug, Clone)]
pub struct ToolResult {
    pub name: String,
    pub ok: bool,
    pub content: String,
    pub truncated: bool,
}

impl ToolResult {
    pub fn ok(name: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ok: true,
            content: content.into(),
            truncated: false,
        }
    }

    pub fn error(name: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ok: false,
            content: content.into(),
            truncated: false,
        }
    }

    /// The text the model receives as `role: tool` content.
    pub fn wire(&self) -> String {
        if self.ok {
            self.content.clone()
        } else {
            format!("ERROR: {}", self.content)
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ToolError {
    #[error("unknown tool '{0}'")]
    UnknownTool(String),
    #[error("missing or invalid argument: {0}")]
    BadArguments(String),
    #[error("not available in this build: {0}")]
    Unavailable(String),
    #[error("{0}")]
    Failed(String),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
}

pub type ToolOutcome = Result<String, ToolError>;

/// A background `terminal` run, with its output kept in a bounded buffer.
pub struct BackgroundProcess {
    pub id: String,
    pub command: String,
    pub child: tokio::process::Child,
    pub log: Arc<Mutex<Vec<String>>>,
    pub exited: Arc<Mutex<Option<i32>>>,
}

pub struct ToolExecutor {
    workdir: PathBuf,
    home: PathBuf,
    http: reqwest::Client,
    media: Option<Arc<LlmClient>>,
    runner: Option<Arc<dyn SubAgentRunner>>,
    processes: Mutex<HashMap<String, BackgroundProcess>>,
    counter: std::sync::atomic::AtomicU64,
}

impl ToolExecutor {
    /// Tools rooted at `workdir`, with state in `workdir/.axo`.
    pub fn new(workdir: impl AsRef<Path>) -> Self {
        let workdir = workdir.as_ref().to_path_buf();
        let home = workdir.join(".axo");
        Self::with_home(workdir, home)
    }

    /// Tools rooted at `workdir`, with memory/skills/todos/kanban in `home`.
    pub fn with_home(workdir: impl AsRef<Path>, home: impl AsRef<Path>) -> Self {
        Self {
            workdir: workdir.as_ref().to_path_buf(),
            home: home.as_ref().to_path_buf(),
            http: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(120))
                .user_agent(concat!("axo-agent/", env!("CARGO_PKG_VERSION")))
                .build()
                .expect("http client"),
            media: None,
            runner: None,
            processes: Mutex::new(HashMap::new()),
            counter: std::sync::atomic::AtomicU64::new(1),
        }
    }

    /// Enables `image_generate`, `text_to_speech` and `vision_analyze`.
    pub fn with_media(mut self, client: Arc<LlmClient>) -> Self {
        self.media = Some(client);
        self
    }

    /// Enables `delegate_task`.
    pub fn with_runner(mut self, runner: Arc<dyn SubAgentRunner>) -> Self {
        self.runner = Some(runner);
        self
    }

    pub fn workdir(&self) -> &Path {
        &self.workdir
    }

    pub fn home(&self) -> &Path {
        &self.home
    }

    /// Dispatches one call. `arguments` is the raw JSON string from the model:
    /// a malformed argument object is reported back to the model instead of
    /// aborting the turn, the way Hermes' arg-coercion layer does.
    pub async fn execute(&self, name: &str, arguments: &str) -> ToolResult {
        self.execute_cancellable(name, arguments, None).await
    }

    /// Runs one call, stopping a foreground command if `cancel` fires.
    pub async fn execute_cancellable(
        &self,
        name: &str,
        arguments: &str,
        cancel: Option<&CancelToken>,
    ) -> ToolResult {
        let contract = match contract::tool(name) {
            Some(contract) => contract,
            None => return ToolResult::error(name, format!("unknown tool '{name}'")),
        };
        let args: Value = match parse_arguments(arguments) {
            Ok(args) => args,
            Err(err) => return ToolResult::error(name, err.to_string()),
        };

        let outcome = match name {
            "terminal" => self.terminal(&args, cancel).await,
            "process_manage" => self.process_manage(&args).await,
            "read_file" => self.read_file(&args).await,
            "write_file" => self.write_file(&args).await,
            "patch" => self.patch(&args).await,
            "search_files" => self.search_files(&args).await,
            "web_search" => self.web_search(&args).await,
            "web_extract" => self.web_extract(&args).await,
            "memory" => self.memory(&args).await,
            "skills_list" => self.skills_list(&args).await,
            "skill_view" => self.skill_view(&args).await,
            "skill_manage" => self.skill_manage(&args).await,
            "todo_list" => self.todo_list(&args).await,
            "session_search" => self.session_search(&args).await,
            "cronjob_manage" => self.cronjob_manage(&args).await,
            "image_generate" => self.image_generate(&args).await,
            "text_to_speech" => self.text_to_speech(&args).await,
            "vision_analyze" => self.vision_analyze(&args).await,
            "video_analyze" => self.video_analyze(&args).await,
            "video_generate" => self.video_generate(&args).await,
            "discord" | "discord_admin" => self.discord(name, &args).await,
            "delegate_task" => self.delegate_task(&args).await,
            other => self.kanban_or_capability(other, &args).await,
        };

        match outcome {
            Ok(text) => truncate(ToolResult::ok(name, text), contract),
            Err(ToolError::UnknownTool(n)) => {
                ToolResult::error(name, format!("unknown tool '{n}'"))
            }
            Err(err) => ToolResult::error(name, err.to_string()),
        }
    }

    async fn kanban_or_capability(&self, name: &str, args: &Value) -> ToolOutcome {
        if name.starts_with("kanban_") {
            return self.kanban(name, args).await;
        }
        desktop::capability(name, args)
    }
}

pub fn parse_arguments(arguments: &str) -> Result<Value, ToolError> {
    let trimmed = arguments.trim();
    if trimmed.is_empty() {
        return Ok(Value::Object(Default::default()));
    }
    serde_json::from_str(trimmed).map_err(|err| ToolError::BadArguments(err.to_string()))
}

pub fn truncate(mut result: ToolResult, contract: &ToolContract) -> ToolResult {
    let budget = contract
        .max_result_size_chars
        .unwrap_or(DEFAULT_MAX_RESULT_CHARS) as usize;
    if result.content.chars().count() <= budget {
        return result;
    }
    result.content = result.content.chars().take(budget).collect();
    result
        .content
        .push_str(&format!("\n…[truncated at {budget} chars]"));
    result.truncated = true;
    result
}

/// Helpers shared by the tool modules.
pub fn arg_str<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

pub fn require_str<'a>(args: &'a Value, key: &str) -> Result<&'a str, ToolError> {
    arg_str(args, key).ok_or_else(|| ToolError::BadArguments(format!("{key} is required")))
}

pub fn arg_usize(args: &Value, key: &str) -> Option<usize> {
    args.get(key).and_then(|v| v.as_u64()).map(|v| v as usize)
}

pub fn arg_bool(args: &Value, key: &str) -> Option<bool> {
    args.get(key).and_then(Value::as_bool)
}

/// Which contract tools can act on their own and which need a desktop session
/// this runtime does not provide. Used by `axo doctor`.
pub fn coverage() -> (usize, Vec<&'static str>) {
    let gated: Vec<&'static str> = contract::tools()
        .iter()
        .map(|t| t.name.as_str())
        .filter(|name| desktop::is_desktop_only(name))
        .collect();
    (contract::tools().len() - gated.len(), gated)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("axo-tools-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn executor(tag: &str) -> (ToolExecutor, PathBuf) {
        let dir = temp_dir(tag);
        let executor = ToolExecutor::with_home(&dir, dir.join(".axo"));
        (executor, dir)
    }

    #[tokio::test]
    async fn terminal_runs_and_reports_output() {
        let (executor, dir) = executor("terminal");
        let result = executor
            .execute("terminal", r#"{"command":"echo axo"}"#)
            .await;
        assert!(result.ok, "{}", result.content);
        assert_eq!(result.content.trim(), "axo");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn terminal_enforces_its_timeout() {
        let (executor, dir) = executor("timeout");
        let result = executor
            .execute("terminal", r#"{"command":"sleep 5","timeout":1}"#)
            .await;
        assert!(!result.ok);
        assert!(result.content.contains("timed out"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn file_tools_roundtrip_inside_the_workdir() {
        let (executor, dir) = executor("files");
        let write = executor
            .execute("write_file", r#"{"path":"notes/a.txt","content":"halo"}"#)
            .await;
        assert!(write.ok, "{}", write.content);
        let read = executor
            .execute("read_file", r#"{"path":"notes/a.txt"}"#)
            .await;
        assert!(read.content.contains("halo"), "{}", read.content);
        assert!(read.content.starts_with("     1\t"), "{}", read.content);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn unknown_and_broken_calls_are_reported_to_the_model() {
        let (executor, dir) = executor("errors");
        assert!(!executor.execute("nope", "{}").await.ok);
        let broken = executor.execute("terminal", "{not json").await;
        assert!(!broken.ok);
        assert!(broken.wire().starts_with("ERROR:"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn results_are_truncated_at_the_contract_budget() {
        let (executor, dir) = executor("truncate");
        let big = "x".repeat(200_000);
        tokio::fs::write(dir.join("big.txt"), big).await.unwrap();
        let result = executor.execute("read_file", r#"{"path":"big.txt"}"#).await;
        assert!(result.truncated);
        let budget = contract::tool("read_file")
            .unwrap()
            .max_result_size_chars
            .unwrap() as usize;
        assert!(result.content.chars().count() <= budget + 40);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn a_cancelled_terminal_is_killed_early() {
        let (executor, dir) = executor("cancel");
        let cancel = crate::cancel::CancelToken::new();
        let killer = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(150)).await;
            killer.cancel();
        });
        let started = std::time::Instant::now();
        let result = executor
            .execute_cancellable(
                "terminal",
                r#"{"command":"sleep 30","timeout":60}"#,
                Some(&cancel),
            )
            .await;
        assert!(!result.ok, "a cancelled command is not a success");
        assert!(result.content.contains("dibatalkan"), "{}", result.content);
        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "kill must be immediate"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn every_contract_tool_is_dispatched() {
        let (executor, dir) = executor("dispatch");
        for tool in contract::tools() {
            // Empty arguments exercise the "missing argument" path, never the
            // "unknown tool" path: every name in the contract has an owner.
            let result = executor.execute(&tool.name, "{}").await;
            assert!(
                !result.content.contains("unknown tool"),
                "{} is not dispatched",
                tool.name
            );
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn coverage_reports_desktop_only_tools() {
        let (functional, gated) = coverage();
        assert_eq!(functional + gated.len(), contract::tools().len());
        assert!(functional >= 30, "only {functional} tools are functional");
        assert!(gated.contains(&"computer_use"));
    }
}
