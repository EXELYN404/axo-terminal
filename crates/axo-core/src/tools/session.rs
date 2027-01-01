//! `session_search`: reading past conversations back out of SQLite.
//!
//! Three shapes, matching the contract: discovery (a query, ranked), browse (no
//! query, newest sessions first) and scroll (a session id, optionally centred on
//! a message). Nothing is loaded whole: each shape pages its own results.

use rusqlite::{params, Connection};
use serde_json::Value;

use crate::message::ChatMessage;

use super::{arg_str, arg_usize, ToolError, ToolExecutor, ToolOutcome};

const DEFAULT_DISCOVERY_LIMIT: usize = 3;
const DEFAULT_BROWSE_LIMIT: usize = 10;
const SNIPPET_CHARS: usize = 240;

impl ToolExecutor {
    pub fn sessions_db(&self) -> std::path::PathBuf {
        self.home.join("sessions.db")
    }

    fn open_sessions(&self) -> Result<Connection, ToolError> {
        let path = self.sessions_db();
        if !path.exists() {
            return Err(ToolError::Failed("no session history yet".into()));
        }
        Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|err| ToolError::Failed(format!("sqlite: {err}")))
    }

    pub(super) async fn session_search(&self, args: &Value) -> ToolOutcome {
        let conn = self.open_sessions()?;
        if let Some(session_id) = arg_str(args, "session_id") {
            return self.scroll(&conn, session_id, args);
        }
        match arg_str(args, "query") {
            Some(query) => self.discover(&conn, query, args),
            None => self.browse(&conn, args),
        }
    }

    fn discover(&self, conn: &Connection, query: &str, args: &Value) -> ToolOutcome {
        let limit = arg_usize(args, "limit")
            .unwrap_or(DEFAULT_DISCOVERY_LIMIT)
            .clamp(1, 20);
        let roles: Vec<String> = arg_str(args, "role_filter")
            .map(|value| {
                value
                    .split(',')
                    .map(|r| r.trim().to_ascii_lowercase())
                    .collect()
            })
            .unwrap_or_else(|| vec!["user".into(), "assistant".into()]);

        let like = format!("%{query}%");
        let mut stmt = conn
            .prepare(
                "SELECT session_id, id, payload FROM messages
                 WHERE payload LIKE ?1
                 ORDER BY id DESC
                 LIMIT ?2",
            )
            .map_err(|err| ToolError::Failed(format!("sqlite: {err}")))?;
        let rows = stmt
            .query_map(params![like, (limit * 40) as i64], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .map_err(|err| ToolError::Failed(format!("sqlite: {err}")))?;

        let mut hits: Vec<(String, i64, String)> = Vec::new();
        for row in rows.flatten() {
            let (session_id, message_id, payload) = row;
            let Ok(message) = serde_json::from_str::<ChatMessage>(&payload) else {
                continue;
            };
            let role = format!("{:?}", message.role).to_ascii_lowercase();
            if !roles.contains(&role) {
                continue;
            }
            let text = message.content.unwrap_or_default();
            if !text
                .to_ascii_lowercase()
                .contains(&query.to_ascii_lowercase())
            {
                continue;
            }
            hits.push((session_id, message_id, snippet(&text)));
            if hits.len() > limit * 20 {
                break;
            }
        }
        if hits.is_empty() {
            return Ok(format!("no past messages match '{query}'"));
        }
        hits.truncate(limit);
        let mut out = format!("{} match(es) for '{query}':\n", hits.len());
        for (session_id, message_id, snippet) in hits {
            out.push_str(&format!(
                "- session {session_id} · message {message_id}\n  {snippet}\n"
            ));
        }
        Ok(out)
    }

    fn browse(&self, conn: &Connection, args: &Value) -> ToolOutcome {
        let limit = arg_usize(args, "limit")
            .unwrap_or(DEFAULT_BROWSE_LIMIT)
            .clamp(1, 50);
        let mut stmt = conn
            .prepare(
                "SELECT s.id, COALESCE(s.title, ''), s.updated_at, COUNT(m.id)
                 FROM sessions s LEFT JOIN messages m ON m.session_id = s.id
                 GROUP BY s.id ORDER BY s.updated_at DESC LIMIT ?1",
            )
            .map_err(|err| ToolError::Failed(format!("sqlite: {err}")))?;
        let rows = stmt
            .query_map(params![limit as i64], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, i64>(3)?,
                ))
            })
            .map_err(|err| ToolError::Failed(format!("sqlite: {err}")))?;
        let mut out = String::from("recent sessions:\n");
        let mut any = false;
        for row in rows.flatten() {
            any = true;
            out.push_str(&format!(
                "- {} · {} messages · updated {}\n",
                row.0, row.3, row.2
            ));
        }
        if !any {
            return Ok("no sessions recorded yet".into());
        }
        Ok(out.trim_end().to_string())
    }

    fn scroll(&self, conn: &Connection, session_id: &str, args: &Value) -> ToolOutcome {
        let window = arg_usize(args, "window").unwrap_or(6).clamp(1, 40) as i64;
        let anchor = args.get("around_message_id").and_then(Value::as_i64);
        let mut stmt = conn
            .prepare(
                "SELECT id, payload FROM messages WHERE session_id = ?1
                 AND (?2 IS NULL OR id BETWEEN ?2 - ?3 AND ?2 + ?3)
                 ORDER BY id ASC LIMIT ?4",
            )
            .map_err(|err| ToolError::Failed(format!("sqlite: {err}")))?;
        let rows = stmt
            .query_map(
                params![session_id, anchor, window, (window * 2 + 1) * 2],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)),
            )
            .map_err(|err| ToolError::Failed(format!("sqlite: {err}")))?;
        let mut out = format!("session {session_id}:\n");
        let mut any = false;
        for row in rows.flatten() {
            any = true;
            let Ok(message) = serde_json::from_str::<ChatMessage>(&row.1) else {
                continue;
            };
            let mut text = message.content.unwrap_or_default();
            if let Some(calls) = message.tool_calls.as_deref() {
                for call in calls {
                    text.push_str(&format!(" [call {}]", call.function.name));
                }
            }
            out.push_str(&format!(
                "#{} {:?}: {}\n",
                row.0,
                message.role,
                snippet(&text)
            ));
        }
        if !any {
            return Ok(format!(
                "session {session_id} has no messages in that window"
            ));
        }
        Ok(out.trim_end().to_string())
    }
}

fn snippet(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= SNIPPET_CHARS {
        flat
    } else {
        format!("{}…", flat.chars().take(SNIPPET_CHARS).collect::<String>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::Store;

    fn executor(tag: &str) -> (ToolExecutor, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("axo-session-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let home = dir.join(".axo");
        std::fs::create_dir_all(&home).unwrap();
        let store = Store::open(home.join("sessions.db")).unwrap();
        store.create_session("s1", "first", 10).unwrap();
        store
            .append("s1", &ChatMessage::user("how do I patch the pdf font"), 10)
            .unwrap();
        store
            .append("s1", &ChatMessage::assistant("swap the CID bytes"), 11)
            .unwrap();
        (ToolExecutor::with_home(&dir, home), dir)
    }

    #[tokio::test]
    async fn discovery_finds_a_past_message() {
        let (executor, dir) = executor("discover");
        let found = executor
            .execute("session_search", r#"{"query":"patch the pdf"}"#)
            .await;
        assert!(found.ok, "{}", found.content);
        assert!(found.content.contains("session s1"));
        assert!(found.content.contains("pdf"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn browsing_lists_sessions_and_scrolling_reads_one() {
        let (executor, dir) = executor("browse");
        let browse = executor.execute("session_search", "{}").await;
        assert!(browse.content.contains("s1"));
        assert!(browse.content.contains("2 messages"));

        let scroll = executor
            .execute("session_search", r#"{"session_id":"s1"}"#)
            .await;
        assert!(scroll.content.contains("swap the CID bytes"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn a_missing_history_is_reported_not_crashed() {
        let dir = std::env::temp_dir().join(format!("axo-session-empty-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let executor = ToolExecutor::with_home(&dir, dir.join(".axo"));
        let result = executor.execute("session_search", r#"{"query":"x"}"#).await;
        assert!(!result.ok);
        assert!(result.content.contains("no session history"));
        std::fs::remove_dir_all(&dir).ok();
    }
}
