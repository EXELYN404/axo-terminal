//! The `todo_list` tool: the plan the agent keeps for itself.
//!
//! Stored as JSON in `~/.axo/todos.json` so the plan survives a restart and can
//! be shown by the web UI. `merge: false` replaces the plan, `merge: true`
//! updates items by id and appends the new ones.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{arg_bool, ToolError, ToolExecutor, ToolOutcome};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Todo {
    pub id: String,
    pub content: String,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
}

impl ToolExecutor {
    pub fn todo_path(&self) -> std::path::PathBuf {
        self.home.join("todos.json")
    }

    pub fn read_todos(&self) -> Vec<Todo> {
        std::fs::read_to_string(self.todo_path())
            .ok()
            .and_then(|text| serde_json::from_str::<Vec<Todo>>(&text).ok())
            .unwrap_or_default()
    }

    pub(super) async fn todo_list(&self, args: &Value) -> ToolOutcome {
        let replace = !arg_bool(args, "merge").unwrap_or(false);
        let incoming = args.get("todos").and_then(Value::as_array).cloned();

        let todos = match incoming {
            None => self.read_todos(),
            Some(items) => {
                let parsed = parse_todos(&items)?;
                let merged = if replace {
                    parsed
                } else {
                    merge(self.read_todos(), parsed)
                };
                std::fs::create_dir_all(&self.home)?;
                std::fs::write(self.todo_path(), serde_json::to_string_pretty(&merged)?)?;
                merged
            }
        };

        if todos.is_empty() {
            return Ok("plan is empty".into());
        }
        let done = todos
            .iter()
            .filter(|todo| todo.status == "completed")
            .count();
        let mut out = format!("plan: {done}/{} completed\n", todos.len());
        for todo in &todos {
            let mark = match todo.status.as_str() {
                "completed" => "x",
                "in_progress" => ">",
                "cancelled" => "-",
                _ => " ",
            };
            let indent = if todo.parent.is_some() { "  " } else { "" };
            out.push_str(&format!("{indent}[{mark}] {} {}\n", todo.id, todo.content));
        }
        Ok(out)
    }
}

fn parse_todos(items: &[Value]) -> Result<Vec<Todo>, ToolError> {
    let mut todos = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let id = item.get("id").and_then(Value::as_str).unwrap_or("").trim();
        let content = item
            .get("content")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let status = item
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("pending");
        if id.is_empty() || content.is_empty() {
            return Err(ToolError::BadArguments(format!(
                "todo {} needs an id and content",
                index + 1
            )));
        }
        if !matches!(
            status,
            "pending" | "in_progress" | "completed" | "cancelled"
        ) {
            return Err(ToolError::BadArguments(format!(
                "todo {id} has invalid status '{status}'"
            )));
        }
        todos.push(Todo {
            id: id.to_string(),
            content: content.to_string(),
            status: status.to_string(),
            parent: item
                .get("parent")
                .and_then(Value::as_str)
                .map(str::to_string),
        });
    }
    Ok(todos)
}

fn merge(mut existing: Vec<Todo>, incoming: Vec<Todo>) -> Vec<Todo> {
    for todo in incoming {
        match existing.iter_mut().find(|item| item.id == todo.id) {
            Some(slot) => *slot = todo,
            None => existing.push(todo),
        }
    }
    existing
}

#[cfg(test)]
mod tests {
    use super::*;

    fn executor(tag: &str) -> (ToolExecutor, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("axo-todo-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        (ToolExecutor::with_home(&dir, dir.join(".axo")), dir)
    }

    #[tokio::test]
    async fn replace_then_merge_keeps_ids() {
        let (executor, dir) = executor("merge");
        let first = executor
            .execute(
                "todo_list",
                r#"{"todos":[{"id":"1","content":"read contract","status":"pending"},{"id":"2","content":"write tools","status":"pending"}]}"#,
            )
            .await;
        assert!(first.ok, "{}", first.content);
        assert!(first.content.contains("0/2 completed"));

        let merged = executor
            .execute(
                "todo_list",
                r#"{"merge":true,"todos":[{"id":"1","content":"read contract","status":"completed"},{"id":"3","content":"test","status":"in_progress"}]}"#,
            )
            .await;
        assert!(merged.content.contains("1/3 completed"));
        assert!(merged.content.contains("[>] 3 test"));

        let stored = executor.read_todos();
        assert_eq!(stored.len(), 3);
        assert_eq!(stored[0].status, "completed");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn reading_without_arguments_returns_the_plan() {
        let (executor, dir) = executor("read");
        executor
            .execute(
                "todo_list",
                r#"{"todos":[{"id":"a","content":"ship","status":"pending"}]}"#,
            )
            .await;
        let plan = executor.execute("todo_list", "{}").await;
        assert!(plan.content.contains("[ ] a ship"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn invalid_status_is_refused() {
        let (executor, dir) = executor("invalid");
        let result = executor
            .execute(
                "todo_list",
                r#"{"todos":[{"id":"a","content":"x","status":"maybe"}]}"#,
            )
            .await;
        assert!(!result.ok);
        assert!(result.content.contains("invalid status"));
        std::fs::remove_dir_all(&dir).ok();
    }
}
