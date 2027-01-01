//! The kanban tools: a durable task board for delegated work.
//!
//! Fifteen contract tools share one SQLite file (`~/.axo/kanban.db`): tasks,
//! comments and attachments. The state machine is the upstream one — a task with
//! parents waits in `todo` and is promoted to `ready` when every parent is
//! `done`; `block`, `schedule`, `request_review` and `request_changes` move it
//! between `blocked`, `scheduled`, `review` and `in_progress`.

use rusqlite::{params, Connection};
use serde_json::{json, Value};

use super::{arg_str, arg_usize, require_str, ToolError, ToolExecutor, ToolOutcome};

pub const STATUSES: &[&str] = &[
    "todo",
    "ready",
    "in_progress",
    "blocked",
    "review",
    "done",
    "scheduled",
    "cancelled",
];

impl ToolExecutor {
    pub fn kanban_db(&self) -> std::path::PathBuf {
        self.home.join("kanban.db")
    }

    fn board(&self) -> Result<Connection, ToolError> {
        std::fs::create_dir_all(&self.home)?;
        let conn = Connection::open(self.kanban_db())
            .map_err(|err| ToolError::Failed(format!("sqlite: {err}")))?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE IF NOT EXISTS tasks (
                 id TEXT PRIMARY KEY, title TEXT NOT NULL, assignee TEXT NOT NULL DEFAULT '',
                 status TEXT NOT NULL, body TEXT NOT NULL DEFAULT '', parents TEXT NOT NULL DEFAULT '[]',
                 tenant TEXT, priority TEXT, project TEXT, result TEXT, metadata TEXT, review TEXT,
                 created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, archived INTEGER NOT NULL DEFAULT 0
             );
             CREATE TABLE IF NOT EXISTS comments (
                 id INTEGER PRIMARY KEY AUTOINCREMENT, task_id TEXT NOT NULL, author TEXT,
                 body TEXT NOT NULL, created_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS attachments (
                 id INTEGER PRIMARY KEY AUTOINCREMENT, task_id TEXT NOT NULL, filename TEXT NOT NULL,
                 content_type TEXT, path TEXT NOT NULL, created_at INTEGER NOT NULL
             );
             CREATE INDEX IF NOT EXISTS tasks_by_status ON tasks(status);",
        )
        .map_err(|err| ToolError::Failed(format!("sqlite: {err}")))?;
        Ok(conn)
    }

    pub(super) async fn kanban(&self, name: &str, args: &Value) -> ToolOutcome {
        // The two attachment tools await the network before they touch SQLite:
        // a `Connection` is not `Sync`, so it must not live across an await.
        if name == "kanban_attach" {
            return attach(self, args, unix_now()).await;
        }
        if name == "kanban_attach_url" {
            return attach_url(self, args, unix_now()).await;
        }
        let conn = self.board()?;
        let now = unix_now();
        match name {
            "kanban_create" => create(&conn, args, now),
            "kanban_show" => show(&conn, args),
            "kanban_list" => list(&conn, args),
            "kanban_comment" => comment(&conn, args, now),
            "kanban_complete" => complete(&conn, args, now),
            "kanban_block" => set_status(&conn, args, now, "blocked"),
            "kanban_unblock" => unblock(&conn, args, now),
            "kanban_schedule" => set_status(&conn, args, now, "scheduled"),
            "kanban_link" => link(&conn, args, now),
            "kanban_heartbeat" => heartbeat(&conn, args, now),
            "kanban_request_review" => request_review(&conn, args, now),
            "kanban_request_changes" => request_changes(&conn, args, now),
            "kanban_attachments" => attachments(&conn, args),
            other => Err(ToolError::UnknownTool(other.to_string())),
        }
    }
}

fn create(conn: &Connection, args: &Value, now: i64) -> ToolOutcome {
    let title = require_str(args, "title")?;
    let assignee = arg_str(args, "assignee").unwrap_or("");
    let parents: Vec<String> = args
        .get("parents")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let serial = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let id = format!("t-{:x}{:03x}", now.max(0) as u64 & 0xfffff, serial & 0xfff);
    let status = if parents.is_empty() { "ready" } else { "todo" };
    conn.execute(
        "INSERT INTO tasks (id, title, assignee, status, body, parents, tenant, priority, project, metadata, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?11)",
        params![
            id,
            title,
            assignee,
            status,
            arg_str(args, "body").unwrap_or(""),
            serde_json::to_string(&parents).unwrap_or_else(|_| "[]".into()),
            arg_str(args, "tenant"),
            arg_str(args, "priority"),
            arg_str(args, "project"),
            args.get("metadata").map(|m| m.to_string()),
            now
        ],
    )
    .map_err(|err| ToolError::Failed(format!("sqlite: {err}")))?;
    Ok(format!(
        "created {id} [{status}] {title}{}",
        if parents.is_empty() {
            String::new()
        } else {
            format!(" (waits on {})", parents.join(", "))
        }
    ))
}

fn show(conn: &Connection, args: &Value) -> ToolOutcome {
    let id = require_str(args, "task_id")?;
    let mut stmt = conn
        .prepare("SELECT title, assignee, status, body, parents, priority, result, metadata, review FROM tasks WHERE id = ?1")
        .map_err(|err| ToolError::Failed(format!("sqlite: {err}")))?;
    let row = stmt
        .query_row(params![id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, Option<String>>(6)?,
                row.get::<_, Option<String>>(7)?,
                row.get::<_, Option<String>>(8)?,
            ))
        })
        .map_err(|_| ToolError::Failed(format!("no task {id}")))?;
    let mut out = format!(
        "# {id} · {}\nstatus: {}\nassignee: {}\nparents: {}\n",
        row.0,
        row.2,
        if row.1.is_empty() {
            "(unassigned)"
        } else {
            &row.1
        },
        row.4
    );
    if let Some(priority) = row.5 {
        out.push_str(&format!("priority: {priority}\n"));
    }
    if !row.3.is_empty() {
        out.push_str(&format!("\n{}\n", row.3));
    }
    if let Some(result) = row.6 {
        out.push_str(&format!("\nresult: {result}\n"));
    }
    if let Some(review) = row.8 {
        out.push_str(&format!("review: {review}\n"));
    }
    if let Some(metadata) = row.7 {
        out.push_str(&format!("metadata: {metadata}\n"));
    }
    let mut comments = conn
        .prepare("SELECT author, body FROM comments WHERE task_id = ?1 ORDER BY id ASC")
        .map_err(|err| ToolError::Failed(format!("sqlite: {err}")))?;
    let rows = comments
        .query_map(params![id], |row| {
            Ok((row.get::<_, Option<String>>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|err| ToolError::Failed(format!("sqlite: {err}")))?;
    let mut any = false;
    for row in rows.flatten() {
        if !any {
            out.push_str("\ncomments:\n");
            any = true;
        }
        out.push_str(&format!(
            "- {}: {}\n",
            row.0.unwrap_or_else(|| "agent".into()),
            row.1
        ));
    }
    Ok(out.trim_end().to_string())
}

fn list(conn: &Connection, args: &Value) -> ToolOutcome {
    let limit = arg_usize(args, "limit").unwrap_or(50).clamp(1, 200);
    let include_archived = args
        .get("include_archived")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let mut sql = String::from("SELECT id, title, status, assignee FROM tasks WHERE 1=1");
    let mut values: Vec<String> = Vec::new();
    if let Some(status) = arg_str(args, "status") {
        sql.push_str(&format!(" AND status = ?{}", values.len() + 1));
        values.push(status.to_string());
    }
    if let Some(assignee) = arg_str(args, "assignee") {
        sql.push_str(&format!(" AND assignee = ?{}", values.len() + 1));
        values.push(assignee.to_string());
    }
    if let Some(tenant) = arg_str(args, "tenant") {
        sql.push_str(&format!(" AND tenant = ?{}", values.len() + 1));
        values.push(tenant.to_string());
    }
    if !include_archived {
        sql.push_str(" AND archived = 0");
    }
    sql.push_str(&format!(" ORDER BY updated_at DESC LIMIT {limit}"));

    let mut stmt = conn
        .prepare(&sql)
        .map_err(|err| ToolError::Failed(format!("sqlite: {err}")))?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(values.iter()), |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        })
        .map_err(|err| ToolError::Failed(format!("sqlite: {err}")))?;
    let mut out = String::new();
    let mut count = 0;
    for row in rows.flatten() {
        count += 1;
        out.push_str(&format!(
            "- {} [{}] {}{}\n",
            row.0,
            row.2,
            row.1,
            if row.3.is_empty() {
                String::new()
            } else {
                format!(" · {}", row.3)
            }
        ));
    }
    if count == 0 {
        return Ok("board is empty".into());
    }
    Ok(out.trim_end().to_string())
}

fn comment(conn: &Connection, args: &Value, now: i64) -> ToolOutcome {
    let id = require_str(args, "task_id")?;
    let body = require_str(args, "body")?;
    conn.execute(
        "INSERT INTO comments (task_id, author, body, created_at) VALUES (?1, NULL, ?2, ?3)",
        params![id, body, now],
    )
    .map_err(|err| ToolError::Failed(format!("sqlite: {err}")))?;
    touch(conn, id, now)?;
    Ok(format!("commented on {id}"))
}

fn complete(conn: &Connection, args: &Value, now: i64) -> ToolOutcome {
    let id = require_str(args, "task_id")?;
    let summary = arg_str(args, "summary").unwrap_or("done");
    let result = args
        .get("result")
        .map(|r| r.to_string())
        .unwrap_or_else(|| summary.to_string());
    conn.execute(
        "UPDATE tasks SET status = 'done', result = ?2, metadata = COALESCE(?3, metadata), updated_at = ?4 WHERE id = ?1",
        params![id, result, args.get("metadata").map(|m| m.to_string()), now],
    )
    .map_err(|err| ToolError::Failed(format!("sqlite: {err}")))?;
    let promoted = promote_children(conn, now)?;
    Ok(format!(
        "completed {id}: {summary}{}",
        if promoted.is_empty() {
            String::new()
        } else {
            format!("\npromoted to ready: {}", promoted.join(", "))
        }
    ))
}

/// A child becomes `ready` once every parent is `done`.
fn promote_children(conn: &Connection, now: i64) -> Result<Vec<String>, ToolError> {
    let mut stmt = conn
        .prepare("SELECT id, parents FROM tasks WHERE status = 'todo' AND archived = 0")
        .map_err(|err| ToolError::Failed(format!("sqlite: {err}")))?;
    let rows = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|err| ToolError::Failed(format!("sqlite: {err}")))?;
    let mut promoted = Vec::new();
    for row in rows.flatten() {
        let (child, parents) = row;
        let parents: Vec<String> = serde_json::from_str(&parents).unwrap_or_default();
        if parents.is_empty() {
            continue;
        }
        let mut all_done = true;
        for parent in &parents {
            let status: Option<String> = conn
                .query_row(
                    "SELECT status FROM tasks WHERE id = ?1",
                    params![parent],
                    |row| row.get(0),
                )
                .ok();
            if status.as_deref() != Some("done") {
                all_done = false;
                break;
            }
        }
        if all_done {
            conn.execute(
                "UPDATE tasks SET status = 'ready', updated_at = ?2 WHERE id = ?1",
                params![child, now],
            )
            .map_err(|err| ToolError::Failed(format!("sqlite: {err}")))?;
            promoted.push(child);
        }
    }
    Ok(promoted)
}

fn set_status(conn: &Connection, args: &Value, now: i64, status: &str) -> ToolOutcome {
    let id = require_str(args, "task_id")?;
    let reason = arg_str(args, "reason").unwrap_or("");
    let kind = arg_str(args, "kind").unwrap_or(status);
    conn.execute(
        "UPDATE tasks SET status = ?2, metadata = ?3, updated_at = ?4 WHERE id = ?1",
        params![
            id,
            status,
            json!({ "status_reason": reason, "kind": kind }).to_string(),
            now
        ],
    )
    .map_err(|err| ToolError::Failed(format!("sqlite: {err}")))?;
    Ok(format!(
        "{id} → {status}{}",
        if reason.is_empty() {
            String::new()
        } else {
            format!(" ({reason})")
        }
    ))
}

fn unblock(conn: &Connection, args: &Value, now: i64) -> ToolOutcome {
    let id = require_str(args, "task_id")?;
    conn.execute(
        "UPDATE tasks SET status = 'ready', updated_at = ?2 WHERE id = ?1",
        params![id, now],
    )
    .map_err(|err| ToolError::Failed(format!("sqlite: {err}")))?;
    Ok(format!("{id} → ready"))
}

fn link(conn: &Connection, args: &Value, now: i64) -> ToolOutcome {
    let parent = require_str(args, "parent_id")?;
    let child = require_str(args, "child_id")?;
    let existing: Option<String> = conn
        .query_row(
            "SELECT parents FROM tasks WHERE id = ?1",
            params![child],
            |row| row.get(0),
        )
        .map_err(|_| ToolError::Failed(format!("no task {child}")))?;
    let mut parents: Vec<String> =
        serde_json::from_str(&existing.unwrap_or_else(|| "[]".into())).unwrap_or_default();
    if !parents.iter().any(|p| p == parent) {
        parents.push(parent.to_string());
    }
    conn.execute(
        "UPDATE tasks SET parents = ?2, updated_at = ?3 WHERE id = ?1",
        params![
            child,
            serde_json::to_string(&parents).unwrap_or_else(|_| "[]".into()),
            now
        ],
    )
    .map_err(|err| ToolError::Failed(format!("sqlite: {err}")))?;
    Ok(format!("linked {parent} → {child}"))
}

fn heartbeat(conn: &Connection, args: &Value, now: i64) -> ToolOutcome {
    let id = require_str(args, "task_id")?;
    let note = arg_str(args, "note").unwrap_or("heartbeat");
    if !note.is_empty() {
        conn.execute(
            "INSERT INTO comments (task_id, author, body, created_at) VALUES (?1, NULL, ?2, ?3)",
            params![id, format!("heartbeat: {note}"), now],
        )
        .map_err(|err| ToolError::Failed(format!("sqlite: {err}")))?;
    }
    touch(conn, id, now)?;
    Ok(format!("heartbeat recorded for {id}"))
}

fn request_review(conn: &Connection, args: &Value, now: i64) -> ToolOutcome {
    let id = require_str(args, "task_id")?;
    let reviewer = arg_str(args, "reviewer").unwrap_or("reviewer");
    conn.execute(
        "UPDATE tasks SET status = 'review', review = ?2, updated_at = ?3 WHERE id = ?1",
        params![
            id,
            arg_str(args, "summary").unwrap_or("ready for review"),
            now
        ],
    )
    .map_err(|err| ToolError::Failed(format!("sqlite: {err}")))?;
    Ok(format!("{id} → review (reviewer: {reviewer})"))
}

fn request_changes(conn: &Connection, args: &Value, now: i64) -> ToolOutcome {
    let id = require_str(args, "task_id")?;
    let reason = arg_str(args, "reason").unwrap_or("changes requested");
    conn.execute(
        "UPDATE tasks SET status = 'in_progress', review = ?2, updated_at = ?3 WHERE id = ?1",
        params![id, reason, now],
    )
    .map_err(|err| ToolError::Failed(format!("sqlite: {err}")))?;
    conn.execute(
        "INSERT INTO comments (task_id, author, body, created_at) VALUES (?1, 'reviewer', ?2, ?3)",
        params![id, reason, now],
    )
    .map_err(|err| ToolError::Failed(format!("sqlite: {err}")))?;
    Ok(format!("{id} → in_progress ({reason})"))
}

async fn attach(executor: &ToolExecutor, args: &Value, now: i64) -> ToolOutcome {
    use base64::Engine;
    let id = require_str(args, "task_id")?;
    let filename = require_str(args, "filename")?;
    let encoded = require_str(args, "content_base64")?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded.as_bytes())
        .map_err(|err| ToolError::Failed(format!("content_base64 is not valid base64: {err}")))?;
    let dir = executor.home.join("attachments").join(id);
    std::fs::create_dir_all(&dir)?;
    let safe = filename.replace(['/', '\\'], "_");
    let path = dir.join(&safe);
    std::fs::write(&path, &bytes)?;
    let conn = executor.board()?;
    conn.execute(
        "INSERT INTO attachments (task_id, filename, content_type, path, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id, safe, arg_str(args, "content_type"), path.display().to_string(), now],
    )
    .map_err(|err| ToolError::Failed(format!("sqlite: {err}")))?;
    Ok(format!("attached {} ({} bytes) to {id}", safe, bytes.len()))
}

async fn attach_url(executor: &ToolExecutor, args: &Value, now: i64) -> ToolOutcome {
    let id = require_str(args, "task_id")?;
    let url = require_str(args, "url")?;
    let response = executor
        .http
        .get(url)
        .send()
        .await
        .map_err(|err| ToolError::Failed(format!("download failed: {err}")))?;
    if !response.status().is_success() {
        return Err(ToolError::Failed(format!(
            "download returned {}",
            response.status()
        )));
    }
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let bytes = response
        .bytes()
        .await
        .map_err(|err| ToolError::Failed(format!("download failed: {err}")))?;
    let filename = arg_str(args, "filename")
        .map(str::to_string)
        .unwrap_or_else(|| url.rsplit('/').next().unwrap_or("download.bin").to_string())
        .replace(['/', '\\'], "_");
    let dir = executor.home.join("attachments").join(id);
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(&filename);
    std::fs::write(&path, &bytes)?;
    let conn = executor.board()?;
    conn.execute(
        "INSERT INTO attachments (task_id, filename, content_type, path, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id, filename, content_type, path.display().to_string(), now],
    )
    .map_err(|err| ToolError::Failed(format!("sqlite: {err}")))?;
    Ok(format!(
        "attached {filename} ({} bytes) to {id}",
        bytes.len()
    ))
}

fn attachments(conn: &Connection, args: &Value) -> ToolOutcome {
    let id = require_str(args, "task_id")?;
    let mut stmt = conn
        .prepare("SELECT filename, COALESCE(content_type, ''), path FROM attachments WHERE task_id = ?1 ORDER BY id ASC")
        .map_err(|err| ToolError::Failed(format!("sqlite: {err}")))?;
    let rows = stmt
        .query_map(params![id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .map_err(|err| ToolError::Failed(format!("sqlite: {err}")))?;
    let mut out = String::new();
    for row in rows.flatten() {
        out.push_str(&format!("- {} [{}] {}\n", row.0, row.1, row.2));
    }
    if out.is_empty() {
        return Ok(format!("{id} has no attachments"));
    }
    Ok(out.trim_end().to_string())
}

fn touch(conn: &Connection, id: &str, now: i64) -> Result<(), ToolError> {
    conn.execute(
        "UPDATE tasks SET updated_at = ?2 WHERE id = ?1",
        params![id, now],
    )
    .map_err(|err| ToolError::Failed(format!("sqlite: {err}")))?;
    Ok(())
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;

    fn executor(tag: &str) -> (ToolExecutor, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("axo-kanban-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        (ToolExecutor::with_home(&dir, dir.join(".axo")), dir)
    }

    fn task_id(output: &str) -> String {
        output.split_whitespace().nth(1).unwrap().to_string()
    }

    #[tokio::test]
    async fn create_comment_complete_and_show() {
        let (executor, dir) = executor("lifecycle");
        let created = executor
            .execute(
                "kanban_create",
                r#"{"title":"research fonts","assignee":"researcher","body":"look at CID subsets"}"#,
            )
            .await;
        assert!(created.ok, "{}", created.content);
        let id = task_id(&created.content);

        let commented = executor
            .execute(
                "kanban_comment",
                &format!(r#"{{"task_id":"{id}","body":"found the glyph table"}}"#),
            )
            .await;
        assert!(commented.ok, "{}", commented.content);

        let completed = executor
            .execute(
                "kanban_complete",
                &format!(r#"{{"task_id":"{id}","summary":"glyph map done"}}"#),
            )
            .await;
        assert!(completed.ok, "{}", completed.content);

        let shown = executor
            .execute("kanban_show", &format!(r#"{{"task_id":"{id}"}}"#))
            .await;
        assert!(shown.content.contains("status: done"));
        assert!(shown.content.contains("glyph map done"));
        assert!(shown.content.contains("found the glyph table"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn children_are_promoted_when_parents_finish() {
        let (executor, dir) = executor("promote");
        let parent = task_id(
            &executor
                .execute("kanban_create", r#"{"title":"parent","assignee":"a"}"#)
                .await
                .content,
        );
        let child = task_id(
            &executor
                .execute(
                    "kanban_create",
                    &format!(r#"{{"title":"child","assignee":"b","parents":["{parent}"]}}"#),
                )
                .await
                .content,
        );
        let todo = executor
            .execute("kanban_show", &format!(r#"{{"task_id":"{child}"}}"#))
            .await;
        assert!(todo.content.contains("status: todo"), "{}", todo.content);

        let completed = executor
            .execute(
                "kanban_complete",
                &format!(r#"{{"task_id":"{parent}","summary":"done"}}"#),
            )
            .await;
        assert!(completed.content.contains("promoted to ready"));
        let ready = executor
            .execute("kanban_show", &format!(r#"{{"task_id":"{child}"}}"#))
            .await;
        assert!(ready.content.contains("status: ready"), "{}", ready.content);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn board_moves_through_block_review_and_attachments() {
        let (executor, dir) = executor("board");
        let id = task_id(
            &executor
                .execute(
                    "kanban_create",
                    r#"{"title":"ship it","assignee":"writer"}"#,
                )
                .await
                .content,
        );
        let blocked = executor
            .execute(
                "kanban_block",
                &format!(r#"{{"task_id":"{id}","reason":"waiting on key"}}"#),
            )
            .await;
        assert!(blocked.content.contains("blocked"));
        let unblocked = executor
            .execute("kanban_unblock", &format!(r#"{{"task_id":"{id}"}}"#))
            .await;
        assert!(unblocked.content.contains("ready"));
        let review = executor
            .execute(
                "kanban_request_review",
                &format!(r#"{{"task_id":"{id}","summary":"please look"}}"#),
            )
            .await;
        assert!(review.content.contains("review"));
        let changes = executor
            .execute(
                "kanban_request_changes",
                &format!(r#"{{"task_id":"{id}","reason":"tighten wording"}}"#),
            )
            .await;
        assert!(changes.content.contains("in_progress"));

        let payload = base64::engine::general_purpose::STANDARD.encode(b"hello");
        let attached = executor
            .execute(
                "kanban_attach",
                &format!(
                    r#"{{"task_id":"{id}","filename":"note.txt","content_base64":"{payload}"}}"#
                ),
            )
            .await;
        assert!(attached.ok, "{}", attached.content);
        let listed = executor
            .execute("kanban_attachments", &format!(r#"{{"task_id":"{id}"}}"#))
            .await;
        assert!(listed.content.contains("note.txt"));

        let board = executor
            .execute("kanban_list", r#"{"status":"in_progress"}"#)
            .await;
        assert!(board.content.contains(&id));
        std::fs::remove_dir_all(&dir).ok();
    }
}
