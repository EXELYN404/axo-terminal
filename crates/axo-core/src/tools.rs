//! Tool execution.
//!
//! Every tool keeps its upstream name, toolset and argument schema; this module
//! only decides *how* a call runs. Results are truncated at the schema's own
//! `max_result_size_chars`, the same budget Hermes applies, so a runaway command
//! cannot balloon the context.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

use crate::contract::{self, ToolContract};

pub const DEFAULT_MAX_RESULT_CHARS: u64 = 30_000;

#[derive(Debug, Clone)]
pub struct ToolResult {
    pub name: String,
    pub ok: bool,
    pub content: String,
    pub truncated: bool,
}

impl ToolResult {
    pub fn ok(name: impl Into<String>, content: impl Into<String>) -> Self {
        Self { name: name.into(), ok: true, content: content.into(), truncated: false }
    }

    pub fn error(name: impl Into<String>, content: impl Into<String>) -> Self {
        Self { name: name.into(), ok: false, content: content.into(), truncated: false }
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
    #[error("not implemented in this build: {0}")]
    Unsupported(String),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

pub struct ToolExecutor {
    workdir: PathBuf,
}

impl ToolExecutor {
    pub fn new(workdir: impl AsRef<Path>) -> Self {
        Self { workdir: workdir.as_ref().to_path_buf() }
    }

    pub fn workdir(&self) -> &Path {
        &self.workdir
    }

    /// Dispatches one call. `arguments` is the raw JSON string from the model:
    /// a malformed argument object is reported back to the model instead of
    /// aborting the turn, the way Hermes' arg-coercion layer does.
    pub async fn execute(&self, name: &str, arguments: &str) -> ToolResult {
        let contract = match contract::tool(name) {
            Some(contract) => contract,
            None => return ToolResult::error(name, format!("unknown tool '{name}'")),
        };
        let args: Value = match parse_arguments(arguments) {
            Ok(args) => args,
            Err(err) => return ToolResult::error(name, err.to_string()),
        };

        let outcome = match name {
            "terminal" => self.terminal(&args).await,
            "read_file" => self.read_file(&args).await,
            "write_file" => self.write_file(&args).await,
            "search_files" => self.search_files(&args).await,
            other => Err(ToolError::Unsupported(other.to_string())),
        };

        match outcome {
            Ok(text) => truncate(ToolResult::ok(name, text), contract),
            Err(ToolError::UnknownTool(n)) => ToolResult::error(name, format!("unknown tool '{n}'")),
            Err(err) => ToolResult::error(name, err.to_string()),
        }
    }

    async fn terminal(&self, args: &Value) -> Result<String, ToolError> {
        let command = args
            .get("command")
            .and_then(Value::as_str)
            .ok_or_else(|| ToolError::BadArguments("command is required".into()))?;
        let timeout = args.get("timeout").and_then(Value::as_u64).unwrap_or(180).min(3600);
        let cwd = args
            .get("workdir")
            .and_then(Value::as_str)
            .map(PathBuf::from)
            .unwrap_or_else(|| self.workdir.clone());

        let mut child = tokio::process::Command::new("sh");
        child.arg("-lc").arg(command).current_dir(&cwd).kill_on_drop(true);
        child.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());

        let output = tokio::time::timeout(Duration::from_secs(timeout), child.output())
            .await
            .map_err(|_| ToolError::Io(std::io::Error::new(std::io::ErrorKind::TimedOut, format!("timed out after {timeout}s"))))??;

        let mut text = String::new();
        text.push_str(&String::from_utf8_lossy(&output.stdout));
        if !output.stderr.is_empty() {
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            text.push_str(&String::from_utf8_lossy(&output.stderr));
        }
        if text.trim().is_empty() {
            text.push_str(&format!("(no output, exit code {})", output.status.code().unwrap_or(-1)));
        }
        Ok(text)
    }

    fn resolve(&self, path: &str) -> PathBuf {
        let candidate = Path::new(path);
        if candidate.is_absolute() {
            candidate.to_path_buf()
        } else {
            self.workdir.join(candidate)
        }
    }

    async fn read_file(&self, args: &Value) -> Result<String, ToolError> {
        let path = args
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| ToolError::BadArguments("path is required".into()))?;
        let text = tokio::fs::read_to_string(self.resolve(path)).await?;
        Ok(text)
    }

    async fn write_file(&self, args: &Value) -> Result<String, ToolError> {
        let path = args
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| ToolError::BadArguments("path is required".into()))?;
        let content = args
            .get("content")
            .and_then(Value::as_str)
            .ok_or_else(|| ToolError::BadArguments("content is required".into()))?;
        let target = self.resolve(path);
        if let Some(parent) = target.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        tokio::fs::write(&target, content).await?;
        Ok(format!("wrote {} bytes to {}", content.len(), target.display()))
    }

    async fn search_files(&self, args: &Value) -> Result<String, ToolError> {
        let pattern = args
            .get("pattern")
            .and_then(Value::as_str)
            .ok_or_else(|| ToolError::BadArguments("pattern is required".into()))?;
        let dir = args
            .get("path")
            .and_then(Value::as_str)
            .map(|p| self.resolve(p))
            .unwrap_or_else(|| self.workdir.clone());
        let mut hits = Vec::new();
        collect_matches(&dir, pattern, &mut hits, 200)?;
        if hits.is_empty() {
            return Ok(format!("no matches for '{pattern}'"));
        }
        Ok(hits.join("\n"))
    }
}

fn parse_arguments(arguments: &str) -> Result<Value, ToolError> {
    let trimmed = arguments.trim();
    if trimmed.is_empty() {
        return Ok(Value::Object(Default::default()));
    }
    serde_json::from_str(trimmed).map_err(|err| ToolError::BadArguments(err.to_string()))
}

fn truncate(mut result: ToolResult, contract: &ToolContract) -> ToolResult {
    let budget = contract.max_result_size_chars.unwrap_or(DEFAULT_MAX_RESULT_CHARS) as usize;
    if result.content.chars().count() <= budget {
        return result;
    }
    result.content = result.content.chars().take(budget).collect();
    result.content.push_str(&format!("\n…[truncated at {budget} chars]"));
    result.truncated = true;
    result
}

fn collect_matches(dir: &Path, pattern: &str, hits: &mut Vec<String>, limit: usize) -> Result<(), ToolError> {
    if hits.len() >= limit {
        return Ok(());
    }
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return Ok(()),
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_matches(&path, pattern, hits, limit)?;
        } else if path.to_string_lossy().contains(pattern) {
            hits.push(path.display().to_string());
            if hits.len() >= limit {
                break;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("axo-tools-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[tokio::test]
    async fn terminal_runs_and_reports_output() {
        let dir = temp_dir("terminal");
        let executor = ToolExecutor::new(&dir);
        let result = executor.execute("terminal", r#"{"command":"echo axo"}"#).await;
        assert!(result.ok, "{}", result.content);
        assert_eq!(result.content.trim(), "axo");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn terminal_enforces_its_timeout() {
        let dir = temp_dir("timeout");
        let executor = ToolExecutor::new(&dir);
        let result = executor.execute("terminal", r#"{"command":"sleep 5","timeout":1}"#).await;
        assert!(!result.ok);
        assert!(result.content.contains("timed out"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn file_tools_roundtrip_inside_the_workdir() {
        let dir = temp_dir("files");
        let executor = ToolExecutor::new(&dir);
        let write = executor.execute("write_file", r#"{"path":"notes/a.txt","content":"halo"}"#).await;
        assert!(write.ok, "{}", write.content);
        let read = executor.execute("read_file", r#"{"path":"notes/a.txt"}"#).await;
        assert_eq!(read.content, "halo");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn unknown_and_broken_calls_are_reported_to_the_model() {
        let dir = temp_dir("errors");
        let executor = ToolExecutor::new(&dir);
        assert!(!executor.execute("nope", "{}").await.ok);
        let broken = executor.execute("terminal", "{not json").await;
        assert!(!broken.ok);
        assert!(broken.wire().starts_with("ERROR:"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn results_are_truncated_at_the_contract_budget() {
        let dir = temp_dir("truncate");
        let executor = ToolExecutor::new(&dir);
        let big = "x".repeat(200_000);
        tokio::fs::write(dir.join("big.txt"), big).await.unwrap();
        let result = executor.execute("read_file", r#"{"path":"big.txt"}"#).await;
        assert!(result.truncated);
        let budget = contract::tool("read_file").unwrap().max_result_size_chars.unwrap() as usize;
        assert!(result.content.chars().count() <= budget + 40);
        std::fs::remove_dir_all(&dir).ok();
    }
}
