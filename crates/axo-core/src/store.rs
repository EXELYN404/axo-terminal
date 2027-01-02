//! SQLite session and message store.
//!
//! The in-memory window is bounded: a turn only ever sees the last
//! `WINDOW` messages plus the compaction summary. Everything older stays on
//! disk and is loaded on demand, which is what keeps a 24/7 process flat.

use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::llm::Message;

pub const WINDOW: usize = 40;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionRow {
    pub id: String,
    pub title: String,
    pub updated_at: i64,
    pub messages: i64,
}

pub struct Store {
    connection: Connection,
}

impl Store {
    pub fn open(path: &std::path::Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).ok();
        }
        let connection = Connection::open(path).with_context(|| format!("open {}", path.display()))?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "synchronous", "NORMAL")?;
        connection.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS sessions (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL DEFAULT '',
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS messages (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                session_id TEXT NOT NULL,
                seq INTEGER NOT NULL,
                role TEXT NOT NULL,
                payload TEXT NOT NULL,
                created_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS messages_session ON messages(session_id, seq);
            CREATE TABLE IF NOT EXISTS kv (key TEXT PRIMARY KEY, value TEXT NOT NULL);
            "#,
        )?;
        Ok(Self { connection })
    }

    pub fn open_in_memory() -> Result<Self> {
        let connection = Connection::open_in_memory()?;
        connection.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS sessions (id TEXT PRIMARY KEY, title TEXT NOT NULL DEFAULT '', created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
            CREATE TABLE IF NOT EXISTS messages (id INTEGER PRIMARY KEY AUTOINCREMENT, session_id TEXT NOT NULL, seq INTEGER NOT NULL, role TEXT NOT NULL, payload TEXT NOT NULL, created_at INTEGER NOT NULL);
            CREATE INDEX IF NOT EXISTS messages_session ON messages(session_id, seq);
            CREATE TABLE IF NOT EXISTS kv (key TEXT PRIMARY KEY, value TEXT NOT NULL);
            "#,
        )?;
        Ok(Self { connection })
    }

    pub fn ensure_session(&self, id: &str) -> Result<()> {
        let now = crate::store::now();
        self.connection.execute(
            "INSERT INTO sessions (id, title, created_at, updated_at) VALUES (?1, '', ?2, ?2) ON CONFLICT(id) DO NOTHING",
            params![id, now],
        )?;
        Ok(())
    }

    pub fn set_title(&self, id: &str, title: &str) -> Result<()> {
        self.connection.execute("UPDATE sessions SET title = ?2 WHERE id = ?1", params![id, title])?;
        Ok(())
    }

    pub fn append(&self, session_id: &str, message: &Message) -> Result<i64> {
        let seq: i64 = self
            .connection
            .query_row("SELECT COALESCE(MAX(seq), 0) + 1 FROM messages WHERE session_id = ?1", params![session_id], |row| row.get(0))?;
        let payload = serde_json::to_string(message)?;
        let now = crate::store::now();
        self.connection.execute(
            "INSERT INTO messages (session_id, seq, role, payload, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![session_id, seq, message.role, payload, now],
        )?;
        self.connection.execute("UPDATE sessions SET updated_at = ?2 WHERE id = ?1", params![session_id, now])?;
        Ok(seq)
    }

    /// The tail of a session, oldest first — the agent's working window.
    pub fn window(&self, session_id: &str, limit: usize) -> Result<Vec<Message>> {
        let mut statement = self.connection.prepare(
            "SELECT payload FROM messages WHERE session_id = ?1 ORDER BY seq DESC LIMIT ?2",
        )?;
        let rows = statement.query_map(params![session_id, limit as i64], |row| row.get::<_, String>(0))?;
        let mut messages: Vec<Message> = Vec::new();
        for row in rows {
            let payload: String = row?;
            if let Ok(message) = serde_json::from_str::<Message>(&payload) {
                messages.push(message);
            }
        }
        messages.reverse();
        Ok(messages)
    }

    /// Lazy load: everything older than the newest `keep` messages.
    pub fn older(&self, session_id: &str, keep: usize, limit: usize) -> Result<Vec<Message>> {
        let mut statement = self.connection.prepare(
            "SELECT payload FROM messages WHERE session_id = ?1 ORDER BY seq DESC LIMIT ?2 OFFSET ?3",
        )?;
        let rows = statement.query_map(params![session_id, limit as i64, keep as i64], |row| row.get::<_, String>(0))?;
        let mut messages: Vec<Message> = Vec::new();
        for row in rows {
            let payload: String = row?;
            if let Ok(message) = serde_json::from_str::<Message>(&payload) {
                messages.push(message);
            }
        }
        messages.reverse();
        Ok(messages)
    }

    pub fn count(&self, session_id: &str) -> Result<i64> {
        let count = self.connection.query_row(
            "SELECT COUNT(*) FROM messages WHERE session_id = ?1",
            params![session_id],
            |row| row.get(0),
        )?;
        Ok(count)
    }

    pub fn sessions(&self) -> Result<Vec<SessionRow>> {
        let mut statement = self.connection.prepare(
            "SELECT s.id, s.title, s.updated_at,
                    (SELECT COUNT(*) FROM messages m WHERE m.session_id = s.id)
             FROM sessions s ORDER BY s.updated_at DESC LIMIT 100",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(SessionRow { id: row.get(0)?, title: row.get(1)?, updated_at: row.get(2)?, messages: row.get(3)? })
        })?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn delete_session(&self, id: &str) -> Result<()> {
        self.connection.execute("DELETE FROM messages WHERE session_id = ?1", params![id])?;
        self.connection.execute("DELETE FROM sessions WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// Full-text-ish recall across every session, used by the `session_search` tool.
    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<(String, String, String)>> {
        let needle = format!("%{}%", query.trim());
        let mut statement = self.connection.prepare(
            "SELECT m.session_id, m.role, m.payload FROM messages m
             WHERE m.payload LIKE ?1 ORDER BY m.created_at DESC LIMIT ?2",
        )?;
        let rows = statement.query_map(params![needle, limit as i64], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?))
        })?;
        let mut hits = Vec::new();
        for row in rows {
            let (session_id, role, payload) = row?;
            let message: Message = serde_json::from_str(&payload).unwrap_or_default();
            let text = message.content.unwrap_or_default();
            hits.push((session_id, role, crate::llm::snippet(&text, 600)));
        }
        Ok(hits)
    }

    pub fn kv_get(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .connection
            .query_row("SELECT value FROM kv WHERE key = ?1", params![key], |row| row.get(0))
            .optional()?)
    }

    pub fn kv_set(&self, key: &str, value: &str) -> Result<()> {
        self.connection.execute(
            "INSERT INTO kv (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }
}

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_keeps_only_the_tail_and_older_reads_the_rest() {
        let store = Store::open_in_memory_for_test();
        store.ensure_session("s1").unwrap();
        for index in 0..10 {
            store.append("s1", &Message::user(format!("msg {index}"))).unwrap();
        }
        let window = store.window("s1", 4).unwrap();
        assert_eq!(window.len(), 4);
        assert_eq!(window[3].content.as_deref(), Some("msg 9"));
        let older = store.older("s1", 4, 100).unwrap();
        assert_eq!(older.len(), 6);
        assert_eq!(older[0].content.as_deref(), Some("msg 0"));
    }

    #[test]
    fn search_finds_a_past_message() {
        let store = Store::open_in_memory_for_test();
        store.ensure_session("s1").unwrap();
        store.append("s1", &Message::user("deploy pakai fly.io")).unwrap();
        let hits = store.search("fly.io", 5).unwrap();
        assert_eq!(hits.len(), 1);
        assert!(hits[0].2.contains("fly.io"));
    }

    impl Store {
        fn open_in_memory_for_test() -> Self {
            Store::open_in_memory().unwrap()
        }
    }
}
