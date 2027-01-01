//! The `memory` tool: the writer for Hermes' two persistent files.
//!
//! Entries are markdown bullets. `add` appends, `patch` replaces one span inside
//! one entry, `remove` deletes the entry that contains a span. Every operation
//! in a call is applied atomically against the *final* character budget, so a
//! batch that would overflow `MEMORY.md` changes nothing and says why.

use serde_json::Value;

use crate::memory::{MemoryFiles, MEMORY_BUDGET_CHARS, USER_PROFILE_BUDGET_CHARS};

use super::{arg_str, ToolError, ToolExecutor, ToolOutcome};

impl ToolExecutor {
    pub(super) async fn memory(&self, args: &Value) -> ToolOutcome {
        let target = arg_str(args, "target").unwrap_or("memory");
        let (budget, file) = match target {
            "memory" => (MEMORY_BUDGET_CHARS, self.memory_files().memory_path()),
            "user" => (USER_PROFILE_BUDGET_CHARS, self.memory_files().user_path()),
            other => {
                return Err(ToolError::BadArguments(format!(
                    "target must be 'memory' or 'user' (got '{other}')"
                )))
            }
        };
        let operations = args
            .get("operations")
            .and_then(Value::as_array)
            .ok_or_else(|| ToolError::BadArguments("operations must be a list".into()))?;
        if operations.is_empty() {
            return Err(ToolError::BadArguments("operations is empty".into()));
        }

        let current = std::fs::read_to_string(&file).unwrap_or_default();
        let mut entries = split_entries(&current);
        let mut applied = Vec::new();

        for (index, operation) in operations.iter().enumerate() {
            let action = operation
                .get("action")
                .and_then(Value::as_str)
                .unwrap_or("");
            let content = operation.get("content").and_then(Value::as_str);
            let old_text = operation.get("old_text").and_then(Value::as_str);
            match action {
                "add" => {
                    let content = content.filter(|c| !c.trim().is_empty()).ok_or_else(|| {
                        ToolError::BadArguments(format!(
                            "operation {}: content is required for add",
                            index + 1
                        ))
                    })?;
                    entries.push(content.trim().to_string());
                    applied.push(format!("added {} chars", content.trim().chars().count()));
                }
                "patch" => {
                    let (needle, replacement) = match (old_text, content) {
                        (Some(needle), Some(replacement)) if !needle.trim().is_empty() => {
                            (needle, replacement)
                        }
                        _ => {
                            return Err(ToolError::BadArguments(format!(
                                "operation {}: patch needs old_text and content",
                                index + 1
                            )))
                        }
                    };
                    let hits = entries
                        .iter()
                        .filter(|entry| entry.contains(needle))
                        .count();
                    if hits != 1 {
                        return Err(ToolError::Failed(format!(
                            "operation {}: old_text occurs {hits} times in {target}; it must occur exactly once",
                            index + 1
                        )));
                    }
                    for entry in entries.iter_mut() {
                        if entry.contains(needle) {
                            *entry = entry.replacen(needle, replacement, 1);
                        }
                    }
                    applied.push(format!("patched '{}'", shorten(needle, 40)));
                }
                "remove" => {
                    let needle = old_text.filter(|t| !t.trim().is_empty()).ok_or_else(|| {
                        ToolError::BadArguments(format!(
                            "operation {}: old_text is required for remove",
                            index + 1
                        ))
                    })?;
                    let hits = entries
                        .iter()
                        .filter(|entry| entry.contains(needle))
                        .count();
                    if hits != 1 {
                        return Err(ToolError::Failed(format!(
                            "operation {}: old_text occurs {hits} times in {target}; it must occur exactly once",
                            index + 1
                        )));
                    }
                    let before = entries.len();
                    entries.retain(|entry| !entry.contains(needle));
                    if entries.len() == before {
                        return Err(ToolError::Failed(format!(
                            "operation {}: nothing removed",
                            index + 1
                        )));
                    }
                    applied.push(format!("removed entry matching '{}'", shorten(needle, 40)));
                }
                other => {
                    return Err(ToolError::BadArguments(format!(
                        "operation {}: action must be add, patch or remove (got '{other}')",
                        index + 1
                    )))
                }
            }
        }

        let rendered = entries
            .iter()
            .map(|entry| format!("- {}", entry.trim()))
            .collect::<Vec<_>>()
            .join("\n");
        let size = rendered.chars().count();
        if size > budget {
            return Err(ToolError::Failed(format!(
                "{target} would be {size} chars, over the {budget} char budget; remove or shorten an entry first"
            )));
        }

        let files = self.memory_files();
        match target {
            "user" => files.write_user(&format!("{rendered}\n"))?,
            _ => files.write_memory(&format!("{rendered}\n"))?,
        }

        Ok(format!(
            "{target} updated ({size}/{budget} chars, {} entries)\n{}\n\nCurrent {target}:\n{rendered}",
            entries.len(),
            applied.join("; ")
        ))
    }

    fn memory_files(&self) -> MemoryFiles {
        MemoryFiles::new(&self.home)
    }
}

/// Splits `MEMORY.md` into entries. A line starting with `- ` starts an entry;
/// an indented line continues it.
fn split_entries(text: &str) -> Vec<String> {
    let mut entries: Vec<String> = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim_end();
        if trimmed.trim().is_empty() {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("- ") {
            entries.push(rest.trim().to_string());
        } else if let Some(last) = entries.last_mut() {
            last.push('\n');
            last.push_str(trimmed.trim());
        } else {
            entries.push(trimmed.trim().to_string());
        }
    }
    entries
}

fn shorten(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        format!("{}…", text.chars().take(max).collect::<String>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::MemoryFiles;

    fn executor(tag: &str) -> (ToolExecutor, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("axo-mem-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        (ToolExecutor::with_home(&dir, dir.join(".axo")), dir)
    }

    #[tokio::test]
    async fn add_patch_and_remove_reach_the_file() {
        let (executor, dir) = executor("crud");
        let files = MemoryFiles::new(dir.join(".axo"));

        let added = executor
            .execute(
                "memory",
                r#"{"target":"memory","operations":[{"action":"add","content":"Repo uses Rust 2021."},{"action":"add","content":"Tests run with cargo test."}]}"#,
            )
            .await;
        assert!(added.ok, "{}", added.content);
        let text = files.memory().unwrap().unwrap();
        assert!(text.contains("Repo uses Rust 2021."));
        assert!(text.contains("Tests run with cargo test."));

        let patched = executor
            .execute(
                "memory",
                r#"{"target":"memory","operations":[{"action":"patch","old_text":"Rust 2021","content":"Rust 2021 edition"}]}"#,
            )
            .await;
        assert!(patched.ok, "{}", patched.content);
        assert!(files
            .memory()
            .unwrap()
            .unwrap()
            .contains("Rust 2021 edition."));

        let removed = executor
            .execute(
                "memory",
                r#"{"target":"memory","operations":[{"action":"remove","old_text":"cargo test"}]}"#,
            )
            .await;
        assert!(removed.ok, "{}", removed.content);
        assert!(!files.memory().unwrap().unwrap().contains("cargo test"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn the_user_profile_has_its_own_budget() {
        let (executor, dir) = executor("budget");
        let big = "x".repeat(5_000);
        let result = executor
            .execute(
                "memory",
                &format!(
                    r#"{{"target":"user","operations":[{{"action":"add","content":"{big}"}}]}}"#
                ),
            )
            .await;
        assert!(!result.ok);
        assert!(result.content.contains("over the 4000 char budget"));
        assert!(
            !dir.join(".axo/USER.md").exists(),
            "a rejected batch writes nothing"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn ambiguous_old_text_is_refused() {
        let (executor, dir) = executor("ambiguous");
        let files = MemoryFiles::new(dir.join(".axo"));
        files.write_memory("- dup here\n- dup again\n").unwrap();
        let result = executor
            .execute(
                "memory",
                r#"{"target":"memory","operations":[{"action":"remove","old_text":"dup"}]}"#,
            )
            .await;
        assert!(!result.ok);
        assert!(result.content.contains("occurs 2 times"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn entries_keep_indented_continuations() {
        let entries = split_entries("- first\n  continued here\n- second\n");
        assert_eq!(entries.len(), 2);
        assert!(entries[0].contains("continued here"));
    }
}
