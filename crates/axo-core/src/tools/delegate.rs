//! `delegate_task`: sub-agents that run inside this process.
//!
//! A child gets its own in-memory transcript, the same tool executor (without
//! delegation itself, so recursion is impossible), a tight iteration budget and
//! a prompt that asks for a self-contained answer. Running in-process is the
//! whole point on a 2 GB phone: a second binary would double the resident set.

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;

use serde_json::Value;
use tokio::sync::Mutex;

use crate::agent::{Agent, AgentConfig};
use crate::llm::LlmClient;
use crate::memory::{MemoryFiles, Store};

use super::{arg_str, ToolError, ToolExecutor, ToolOutcome};

/// Tools a child may use: enough to read, write and run, nothing that can fan
/// out again.
pub const SUBAGENT_TOOLS: &[&str] = &[
    "terminal",
    "read_file",
    "write_file",
    "patch",
    "search_files",
    "web_search",
    "web_extract",
    "todo_list",
];

pub const SUBAGENT_MAX_ITERATIONS: usize = 16;
const MAX_TASKS_PER_CALL: usize = 4;

pub trait SubAgentRunner: Send + Sync {
    fn run<'a>(
        &'a self,
        goal: &'a str,
        context: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<String, String>> + Send + 'a>>;
}

pub struct LlmSubAgent {
    client: Arc<LlmClient>,
    workspace: PathBuf,
    home: PathBuf,
    max_iterations: usize,
    counter: Mutex<u64>,
}

impl LlmSubAgent {
    pub fn new(
        client: Arc<LlmClient>,
        workspace: impl Into<PathBuf>,
        home: impl Into<PathBuf>,
    ) -> Self {
        Self {
            client,
            workspace: workspace.into(),
            home: home.into(),
            max_iterations: SUBAGENT_MAX_ITERATIONS,
            counter: Mutex::new(1),
        }
    }

    pub fn with_max_iterations(mut self, iterations: usize) -> Self {
        self.max_iterations = iterations.clamp(1, 50);
        self
    }
}

impl SubAgentRunner for LlmSubAgent {
    fn run<'a>(
        &'a self,
        goal: &'a str,
        context: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<String, String>> + Send + 'a>> {
        Box::pin(async move {
            let session = {
                let mut counter = self.counter.lock().await;
                let id = format!("subagent-{}", *counter);
                *counter += 1;
                id
            };
            let store = Store::open_in_memory().map_err(|err| err.to_string())?;
            let executor = ToolExecutor::with_home(&self.workspace, &self.home);
            let config = AgentConfig {
                max_iterations: self.max_iterations,
                enabled_tools: SUBAGENT_TOOLS.iter().map(|name| name.to_string()).collect(),
                system_suffix: Some(
                    "You are a sub-agent of AXO AGENT. Work only on the goal you were given. You cannot delegate further. \
                     Use the tools you have, verify your work, and answer with a compact report: what you did, the exact \
                     paths or commands involved, and anything the parent needs to know. If you cannot finish, say what \
                     blocked you instead of guessing."
                        .to_string(),
                ),
                ..AgentConfig::default()
            };
            let mut agent = Agent::new(
                Arc::clone(&self.client),
                executor,
                store,
                MemoryFiles::new(&self.home),
                session,
                config,
            );
            let prompt = if context.trim().is_empty() {
                format!("Goal:\n{goal}")
            } else {
                format!("Goal:\n{goal}\n\nContext:\n{context}")
            };
            let outcome = agent
                .run_turn(&prompt, &mut ())
                .await
                .map_err(|err| err.to_string())?;
            Ok(outcome.text)
        })
    }
}

impl ToolExecutor {
    pub(super) async fn delegate_task(&self, args: &Value) -> ToolOutcome {
        let runner = self.runner.as_ref().ok_or_else(|| {
            ToolError::Unavailable(
                "delegate_task needs a model backend; it is enabled automatically when axo runs with an API key".into(),
            )
        })?;

        let action = arg_str(args, "action").unwrap_or("run");
        if action != "run" {
            return Err(ToolError::Failed(format!(
                "only action=run is supported (got '{action}'): children run to completion inside this call, so there is no background sub-agent to list, cancel or message"
            )));
        }

        let tasks = args
            .get("tasks")
            .and_then(Value::as_array)
            .ok_or_else(|| ToolError::BadArguments("tasks must be a list".into()))?;
        if tasks.is_empty() {
            return Err(ToolError::BadArguments("tasks is empty".into()));
        }
        if tasks.len() > MAX_TASKS_PER_CALL {
            return Err(ToolError::BadArguments(format!(
                "{} tasks requested; at most {MAX_TASKS_PER_CALL} run per call on this device",
                tasks.len()
            )));
        }

        let mut out = String::new();
        for (index, task) in tasks.iter().enumerate() {
            let goal = task
                .get("goal")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if goal.is_empty() {
                return Err(ToolError::BadArguments(format!(
                    "task {} has no goal",
                    index + 1
                )));
            }
            let context = task.get("context").and_then(Value::as_str).unwrap_or("");
            match runner.run(goal, context).await {
                Ok(answer) => {
                    out.push_str(&format!("## task {}: {goal}\n{answer}\n\n", index + 1));
                }
                Err(err) => {
                    out.push_str(&format!("## task {}: {goal}\nERROR: {err}\n\n", index + 1));
                }
            }
        }
        Ok(out.trim_end().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct EchoRunner {
        seen: Mutex<Vec<String>>,
    }

    impl SubAgentRunner for EchoRunner {
        fn run<'a>(
            &'a self,
            goal: &'a str,
            context: &'a str,
        ) -> Pin<Box<dyn Future<Output = Result<String, String>> + Send + 'a>> {
            Box::pin(async move {
                self.seen.lock().await.push(goal.to_string());
                if goal.contains("fail") {
                    return Err("no model".into());
                }
                Ok(format!("did: {goal} ({})", context.len()))
            })
        }
    }

    fn executor(tag: &str, runner: Arc<dyn SubAgentRunner>) -> (ToolExecutor, PathBuf) {
        let dir = std::env::temp_dir().join(format!("axo-delegate-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        (
            ToolExecutor::with_home(&dir, dir.join(".axo")).with_runner(runner),
            dir,
        )
    }

    #[tokio::test]
    async fn tasks_run_and_report() {
        let runner = Arc::new(EchoRunner {
            seen: Mutex::new(Vec::new()),
        });
        let (executor, dir) = executor("run", runner.clone());
        let result = executor
            .execute(
                "delegate_task",
                r#"{"tasks":[{"goal":"read the contract","context":"file is in spec/"},{"goal":"list the tools"}]}"#,
            )
            .await;
        assert!(result.ok, "{}", result.content);
        assert!(result.content.contains("## task 1: read the contract"));
        assert!(result.content.contains("did: list the tools"));
        assert_eq!(runner.seen.lock().await.len(), 2);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn a_failing_child_does_not_kill_the_batch() {
        let runner = Arc::new(EchoRunner {
            seen: Mutex::new(Vec::new()),
        });
        let (executor, dir) = executor("fail", runner);
        let result = executor
            .execute(
                "delegate_task",
                r#"{"tasks":[{"goal":"fail please"},{"goal":"ok"}]}"#,
            )
            .await;
        assert!(result.ok);
        assert!(result.content.contains("ERROR: no model"));
        assert!(result.content.contains("did: ok"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn without_a_runner_the_tool_says_why() {
        let dir = std::env::temp_dir().join(format!("axo-delegate-none-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let executor = ToolExecutor::with_home(&dir, dir.join(".axo"));
        let result = executor
            .execute("delegate_task", r#"{"tasks":[{"goal":"x"}]}"#)
            .await;
        assert!(!result.ok);
        assert!(result.content.contains("model backend"));
        std::fs::remove_dir_all(&dir).ok();
    }
}
