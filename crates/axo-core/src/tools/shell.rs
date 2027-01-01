//! Shell tools: `terminal` and `process_manage`.
//!
//! A foreground command is awaited with a timeout and `kill_on_drop`, so nothing
//! survives the call. A background command is kept in a registry whose output
//! buffer is capped at [`MAX_BACKGROUND_LOG_LINES`]: an agent that leaves a
//! server running for 24 hours must not accumulate its whole stdout in RAM.

use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use tokio::io::AsyncBufReadExt;
use tokio::sync::Mutex;

use super::{
    arg_bool, arg_str, arg_usize, require_str, BackgroundProcess, ToolError, ToolExecutor,
    ToolOutcome, MAX_BACKGROUND_LOG_LINES,
};

impl ToolExecutor {
    pub(super) async fn terminal(
        &self,
        args: &Value,
        cancel: Option<&crate::cancel::CancelToken>,
    ) -> ToolOutcome {
        let command = require_str(args, "command")?;
        if arg_bool(args, "pty").unwrap_or(false) {
            return Err(ToolError::Unavailable(
                "pty=true needs an interactive terminal; run the command without pty, or drive it with `background` + `process_manage`".into(),
            ));
        }
        let timeout = args
            .get("timeout")
            .and_then(Value::as_u64)
            .unwrap_or(180)
            .clamp(1, 3_600);
        let cwd = arg_str(args, "workdir")
            .map(PathBuf::from)
            .unwrap_or_else(|| self.workdir.clone());

        if arg_bool(args, "background").unwrap_or(false) {
            return self.spawn_background(command, &cwd).await;
        }

        let mut child = tokio::process::Command::new("sh");
        child
            .arg("-lc")
            .arg(command)
            .current_dir(&cwd)
            .kill_on_drop(true);
        child
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .stdin(Stdio::null());

        // `kill_on_drop` is what makes the cancel arm safe: dropping the future
        // drops the `Child`, and the child dies with it.
        let spawned = child.spawn()?;
        let wait = tokio::time::timeout(Duration::from_secs(timeout), spawned.wait_with_output());
        let output = match cancel {
            None => match wait.await {
                Ok(result) => result?,
                Err(_) => return Err(timed_out(timeout)),
            },
            Some(token) => {
                tokio::select! {
                    biased;
                    _ = token.wait() => {
                        return Err(ToolError::Failed(
                            "dibatalkan: perintah dihentikan karena turn dibatalkan".into(),
                        ));
                    }
                    outcome = wait => match outcome {
                        Ok(result) => result?,
                        Err(_) => return Err(timed_out(timeout)),
                    },
                }
            }
        };

        let mut text = String::from_utf8_lossy(&output.stdout).to_string();
        let stderr = String::from_utf8_lossy(&output.stderr);
        if !stderr.trim().is_empty() {
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            text.push_str(&stderr);
        }
        let code = output.status.code().unwrap_or(-1);
        if text.trim().is_empty() {
            text = format!("(no output, exit code {code})");
        } else if !output.status.success() {
            text.push_str(&format!("\n(exit code {code})"));
        }
        // A non-zero exit is a failed tool call: reporting it as success is
        // what lets a model narrate work that never happened.
        if output.status.success() {
            Ok(text)
        } else {
            Err(ToolError::Failed(text))
        }
    }

    async fn spawn_background(&self, command: &str, cwd: &PathBuf) -> ToolOutcome {
        let mut child = tokio::process::Command::new("sh");
        child
            .arg("-lc")
            .arg(command)
            .current_dir(cwd)
            .kill_on_drop(true)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .stdin(Stdio::piped());

        let mut spawned = child.spawn()?;
        let pid = spawned.id().unwrap_or(0);
        let id = format!(
            "proc_{:08x}",
            self.counter.fetch_add(1, Ordering::Relaxed) ^ (pid as u64) << 8
        );

        let log: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let exited: Arc<Mutex<Option<i32>>> = Arc::new(Mutex::new(None));

        for stream in [
            spawned
                .stdout
                .take()
                .map(|out| Box::new(out) as Box<dyn tokio::io::AsyncRead + Unpin + Send>),
            spawned
                .stderr
                .take()
                .map(|err| Box::new(err) as Box<dyn tokio::io::AsyncRead + Unpin + Send>),
        ]
        .into_iter()
        .flatten()
        {
            let log = Arc::clone(&log);
            tokio::spawn(async move {
                let mut lines = tokio::io::BufReader::new(stream).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let mut buffer = log.lock().await;
                    if buffer.len() >= MAX_BACKGROUND_LOG_LINES {
                        buffer.remove(0);
                    }
                    buffer.push(line);
                }
            });
        }

        self.processes.lock().await.insert(
            id.clone(),
            BackgroundProcess {
                id: id.clone(),
                command: command.to_string(),
                child: spawned,
                log,
                exited,
            },
        );

        Ok(format!(
            "started {id} (pid {pid}) in {}\nuse process_manage action=poll session_id={id} to read its output",
            cwd.display()
        ))
    }

    pub(super) async fn process_manage(&self, args: &Value) -> ToolOutcome {
        let action = require_str(args, "action")?;
        match action {
            "list" => {
                let processes = self.processes.lock().await;
                if processes.is_empty() {
                    return Ok("no background processes".into());
                }
                let mut lines = Vec::new();
                for process in processes.values() {
                    let status = match *process.exited.lock().await {
                        Some(code) => format!("exited({code})"),
                        None => "running".to_string(),
                    };
                    lines.push(format!("{} [{status}] {}", process.id, process.command));
                }
                Ok(lines.join("\n"))
            }
            "poll" | "wait" => {
                let id = self.resolve_process_id(arg_str(args, "session_id")).await?;
                let timeout =
                    arg_usize(args, "timeout").unwrap_or(if action == "wait" { 60 } else { 0 });
                let limit = arg_usize(args, "limit")
                    .unwrap_or(200)
                    .min(MAX_BACKGROUND_LOG_LINES);
                let offset = arg_usize(args, "offset").unwrap_or(0);
                let deadline = tokio::time::Instant::now() + Duration::from_secs(timeout as u64);
                loop {
                    {
                        let mut processes = self.processes.lock().await;
                        let process = processes
                            .get_mut(&id)
                            .ok_or_else(|| ToolError::Failed(format!("no process {id}")))?;
                        if process.exited.lock().await.is_none() {
                            if let Ok(Some(status)) = process.child.try_wait() {
                                *process.exited.lock().await = Some(status.code().unwrap_or(-1));
                            }
                        }
                        if process.exited.lock().await.is_some() || timeout == 0 {
                            let log = process.log.lock().await;
                            let status = match *process.exited.lock().await {
                                Some(code) => format!("exited with {code}"),
                                None => "running".to_string(),
                            };
                            let start = if offset == 0 {
                                log.len().saturating_sub(limit)
                            } else {
                                offset.min(log.len())
                            };
                            let body = log[start..].join("\n");
                            return Ok(format!(
                                "{} [{status}] {} lines total\n{body}",
                                process.id,
                                log.len()
                            ));
                        }
                    }
                    if tokio::time::Instant::now() >= deadline {
                        return Ok(format!("{id} still running after {timeout}s"));
                    }
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            }
            "write" | "submit" => {
                let id = self.resolve_process_id(arg_str(args, "session_id")).await?;
                let data = args.get("data").and_then(Value::as_str).unwrap_or("");
                let mut processes = self.processes.lock().await;
                let process = processes
                    .get_mut(&id)
                    .ok_or_else(|| ToolError::Failed(format!("no process {id}")))?;
                let stdin = process.child.stdin.as_mut().ok_or_else(|| {
                    ToolError::Failed(format!(
                        "{id} has no open stdin (it was started without a pipe)"
                    ))
                })?;
                use tokio::io::AsyncWriteExt;
                stdin.write_all(data.as_bytes()).await?;
                if action == "submit" {
                    stdin.write_all(b"\n").await?;
                }
                stdin.flush().await?;
                Ok(format!("{} {} bytes to {id}", action, data.len()))
            }
            "kill" => {
                let id = self.resolve_process_id(arg_str(args, "session_id")).await?;
                let mut processes = self.processes.lock().await;
                let process = processes
                    .get_mut(&id)
                    .ok_or_else(|| ToolError::Failed(format!("no process {id}")))?;
                process.child.start_kill()?;
                *process.exited.lock().await = Some(-1);
                Ok(format!("killed {id}"))
            }
            other => Err(ToolError::BadArguments(format!(
                "action must be list, poll, wait, write, submit or kill (got '{other}')"
            ))),
        }
    }

    /// Accepts a full id or any unique prefix of one, as the schema promises.
    async fn resolve_process_id(&self, requested: Option<&str>) -> Result<String, ToolError> {
        let requested =
            requested.ok_or_else(|| ToolError::BadArguments("session_id is required".into()))?;
        let processes = self.processes.lock().await;
        if processes.contains_key(requested) {
            return Ok(requested.to_string());
        }
        let matches: Vec<&String> = processes
            .keys()
            .filter(|id| id.contains(requested))
            .collect();
        match matches.as_slice() {
            [only] => Ok((*only).clone()),
            [] => Err(ToolError::Failed(format!(
                "no process matches '{requested}'"
            ))),
            _ => Err(ToolError::Failed(format!(
                "'{requested}' matches {} processes; be more specific",
                matches.len()
            ))),
        }
    }
}

fn timed_out(seconds: u64) -> ToolError {
    ToolError::Failed(format!(
        "timed out after {seconds}s; use background=true for long commands"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn executor(tag: &str) -> (ToolExecutor, PathBuf) {
        let dir = std::env::temp_dir().join(format!("axo-sh-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        (ToolExecutor::with_home(&dir, dir.join(".axo")), dir)
    }

    #[tokio::test]
    async fn background_output_is_pollable() {
        let (executor, dir) = executor("bg");
        let started = executor
            .execute(
                "terminal",
                r#"{"command":"echo one; echo two","background":true}"#,
            )
            .await;
        assert!(started.ok, "{}", started.content);
        let id = started
            .content
            .split_whitespace()
            .nth(1)
            .expect("process id")
            .to_string();

        let mut body = String::new();
        for _ in 0..50 {
            let poll = executor
                .execute(
                    "process_manage",
                    &format!(r#"{{"action":"wait","session_id":"{id}","timeout":1}}"#),
                )
                .await;
            body = poll.content;
            if body.contains("one") && body.contains("two") {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(body.contains("one"), "{body}");
        assert!(body.contains("two"), "{body}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn process_manage_lists_and_kills() {
        let (executor, dir) = executor("kill");
        let started = executor
            .execute("terminal", r#"{"command":"sleep 30","background":true}"#)
            .await;
        let id = started
            .content
            .split_whitespace()
            .nth(1)
            .unwrap()
            .to_string();
        let list = executor
            .execute("process_manage", r#"{"action":"list"}"#)
            .await;
        assert!(list.content.contains(&id));
        let killed = executor
            .execute(
                "process_manage",
                &format!(r#"{{"action":"kill","session_id":"{id}"}}"#),
            )
            .await;
        assert!(killed.ok, "{}", killed.content);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn pty_is_refused_with_an_explanation() {
        let (executor, dir) = executor("pty");
        let result = executor
            .execute("terminal", r#"{"command":"echo hi","pty":true}"#)
            .await;
        assert!(!result.ok);
        assert!(result.content.contains("pty"));
        std::fs::remove_dir_all(&dir).ok();
    }
}
