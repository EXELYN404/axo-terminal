//! Session history and persistent memory.
//!
//! Two stores, both required for Hermes-level intelligence:
//!
//! * the session transcript in SQLite, read back **lazily**: only a window of
//!   recent turns is ever resident, older turns are fetched on demand, so a
//!   conversation that runs for 24 hours does not grow the process;
//! * the memory files (`MEMORY.md`, `USER.md`) that Hermes injects into the
//!   volatile prompt tier on every turn. They are plain text on disk, the same
//!   files the `memory` tool writes, so they stay portable with Hermes.

use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension};

use crate::message::ChatMessage;

/// How many messages stay resident. Older ones come back from SQLite in pages.
pub const IN_MEMORY_BUFFER_MESSAGES: usize = 96;
/// Page size when the loop walks back through history.
pub const HISTORY_PAGE: usize = 32;
/// Character budgets mirroring Hermes' memory tool contract.
pub const MEMORY_BUDGET_CHARS: usize = 8_000;
pub const USER_PROFILE_BUDGET_CHARS: usize = 4_000;

#[derive(Debug, thiserror::Error)]
pub enum MemoryError {
    #[error("sqlite: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
}

pub struct Store {
    conn: Connection,
}

impl Store {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, MemoryError> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        // The server opens this file from several request handlers; wait
        // instead of failing when another writer holds the lock.
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        let store = Self { conn };
        store.migrate()?;
        Ok(store)
    }

    pub fn open_in_memory() -> Result<Self, MemoryError> {
        let store = Self {
            conn: Connection::open_in_memory()?,
        };
        store.migrate()?;
        Ok(store)
    }

    fn migrate(&self) -> Result<(), MemoryError> {
        self.conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;
             CREATE TABLE IF NOT EXISTS sessions (
                 id         TEXT PRIMARY KEY,
                 title      TEXT,
                 created_at INTEGER NOT NULL,
                 updated_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS messages (
                 id         INTEGER PRIMARY KEY AUTOINCREMENT,
                 session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
                 seq        INTEGER NOT NULL,
                 payload    TEXT NOT NULL,
                 created_at INTEGER NOT NULL,
                 UNIQUE(session_id, seq)
             );
             CREATE INDEX IF NOT EXISTS messages_by_session ON messages(session_id, seq);
             CREATE TABLE IF NOT EXISTS kv (
                 key   TEXT PRIMARY KEY,
                 value TEXT NOT NULL
             );",
        )?;
        Ok(())
    }

    /// Makes sure the row exists without touching an existing title.
    pub fn ensure_session(&self, id: &str, placeholder: &str, now: i64) -> Result<(), MemoryError> {
        self.conn.execute(
            "INSERT INTO sessions (id, title, created_at, updated_at) VALUES (?1, ?2, ?3, ?3)
             ON CONFLICT(id) DO NOTHING",
            params![id, placeholder, now],
        )?;
        Ok(())
    }

    pub fn create_session(&self, id: &str, title: &str, now: i64) -> Result<(), MemoryError> {
        self.conn.execute(
            "INSERT INTO sessions (id, title, created_at, updated_at) VALUES (?1, ?2, ?3, ?3)
             ON CONFLICT(id) DO UPDATE SET title = excluded.title, updated_at = excluded.updated_at",
            params![id, title, now],
        )?;
        Ok(())
    }

    pub fn append(
        &self,
        session_id: &str,
        message: &ChatMessage,
        now: i64,
    ) -> Result<i64, MemoryError> {
        let seq: i64 = self.conn.query_row(
            "SELECT COALESCE(MAX(seq), 0) + 1 FROM messages WHERE session_id = ?1",
            params![session_id],
            |row| row.get(0),
        )?;
        self.conn.execute(
            "INSERT INTO messages (session_id, seq, payload, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![session_id, seq, serde_json::to_string(message)?, now],
        )?;
        self.conn.execute(
            "UPDATE sessions SET updated_at = ?2 WHERE id = ?1",
            params![session_id, now],
        )?;
        Ok(seq)
    }

    /// The newest `limit` messages, oldest first — the only history the loop
    /// holds for a normal turn.
    pub fn recent(&self, session_id: &str, limit: usize) -> Result<Vec<ChatMessage>, MemoryError> {
        let mut stmt = self.conn.prepare(
            "SELECT payload FROM (
                 SELECT seq, payload FROM messages WHERE session_id = ?1 ORDER BY seq DESC LIMIT ?2
             ) ORDER BY seq ASC",
        )?;
        let rows = stmt.query_map(params![session_id, limit as i64], |row| {
            row.get::<_, String>(0)
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(serde_json::from_str(&row?)?);
        }
        Ok(out)
    }

    /// One page of older history, walking backwards from `before_seq`.
    pub fn page_before(
        &self,
        session_id: &str,
        before_seq: i64,
        limit: usize,
    ) -> Result<Vec<(i64, ChatMessage)>, MemoryError> {
        let mut stmt = self.conn.prepare(
            "SELECT seq, payload FROM (
                 SELECT seq, payload FROM messages
                 WHERE session_id = ?1 AND seq < ?2 ORDER BY seq DESC LIMIT ?3
             ) ORDER BY seq ASC",
        )?;
        let rows = stmt.query_map(params![session_id, before_seq, limit as i64], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (seq, payload) = row?;
            out.push((seq, serde_json::from_str(&payload)?));
        }
        Ok(out)
    }

    pub fn count(&self, session_id: &str) -> Result<usize, MemoryError> {
        let n: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM messages WHERE session_id = ?1",
            params![session_id],
            |row| row.get(0),
        )?;
        Ok(n as usize)
    }

    /// Replaces the whole transcript with a summary plus the kept tail: what
    /// context compaction does to the store.
    pub fn replace_with_summary(
        &self,
        session_id: &str,
        summary: &ChatMessage,
        tail: &[ChatMessage],
        now: i64,
    ) -> Result<(), MemoryError> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM messages WHERE session_id = ?1",
            params![session_id],
        )?;
        for (seq, msg) in (1i64..).zip(std::iter::once(summary).chain(tail.iter())) {
            tx.execute(
                "INSERT INTO messages (session_id, seq, payload, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![session_id, seq, serde_json::to_string(msg)?, now],
            )?;
        }
        tx.execute(
            "UPDATE sessions SET updated_at = ?2 WHERE id = ?1",
            params![session_id, now],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Every session with its message count, newest first — what the web UI
    /// shows as the conversation list.
    pub fn list_sessions(
        &self,
        limit: usize,
    ) -> Result<Vec<(String, String, i64, usize)>, MemoryError> {
        let mut stmt = self.conn.prepare(
            "SELECT s.id, COALESCE(s.title, ''), s.updated_at, COUNT(m.id)
             FROM sessions s LEFT JOIN messages m ON m.session_id = s.id
             GROUP BY s.id ORDER BY s.updated_at DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)? as usize,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Removes a conversation and its transcript in one transaction.
    pub fn delete_session(&self, id: &str) -> Result<(), MemoryError> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM messages WHERE session_id = ?1", params![id])?;
        tx.execute("DELETE FROM sessions WHERE id = ?1", params![id])?;
        tx.commit()?;
        Ok(())
    }

    /// Names a conversation after its first message, unless it already has a
    /// title of its own.
    pub fn title_from_first_message(
        &self,
        id: &str,
        title: &str,
        placeholder: &str,
    ) -> Result<(), MemoryError> {
        self.conn.execute(
            "UPDATE sessions SET title = ?2
             WHERE id = ?1 AND (title IS NULL OR title = '' OR title = ?3)",
            params![id, title, placeholder],
        )?;
        Ok(())
    }

    pub fn kv_get(&self, key: &str) -> Result<Option<String>, MemoryError> {
        Ok(self
            .conn
            .query_row("SELECT value FROM kv WHERE key = ?1", params![key], |row| {
                row.get(0)
            })
            .optional()?)
    }

    pub fn kv_set(&self, key: &str, value: &str) -> Result<(), MemoryError> {
        self.conn.execute(
            "INSERT INTO kv (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }
}

/// The resident window of a running conversation.
#[derive(Debug, Default)]
pub struct MessageWindow {
    messages: Vec<ChatMessage>,
    /// Messages evicted from the window; when this grows, compaction runs.
    evicted: usize,
}

impl MessageWindow {
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            messages: Vec::with_capacity(capacity.min(IN_MEMORY_BUFFER_MESSAGES)),
            evicted: 0,
        }
    }

    pub fn push(&mut self, message: ChatMessage) {
        self.messages.push(message);
        while self.messages.len() > IN_MEMORY_BUFFER_MESSAGES {
            self.messages.remove(0);
            self.evicted += 1;
        }
    }

    pub fn extend<I: IntoIterator<Item = ChatMessage>>(&mut self, messages: I) {
        for message in messages {
            self.push(message);
        }
    }

    /// Drops the in-memory transcript (used when switching conversations) while
    /// keeping the allocated ring buffer.
    pub fn clear(&mut self) {
        self.messages.clear();
        self.evicted = 0;
    }

    pub fn messages(&self) -> &[ChatMessage] {
        &self.messages
    }

    pub fn evicted(&self) -> usize {
        self.evicted
    }

    pub fn len(&self) -> usize {
        self.messages.len()
    }

    pub fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }
}

/// `MEMORY.md` and `USER.md`: Hermes' two persistent files.
#[derive(Debug, Clone)]
pub struct MemoryFiles {
    pub dir: PathBuf,
}

impl MemoryFiles {
    pub fn new(home: impl AsRef<Path>) -> Self {
        Self {
            dir: home.as_ref().to_path_buf(),
        }
    }

    pub fn memory_path(&self) -> PathBuf {
        self.dir.join("MEMORY.md")
    }

    pub fn user_path(&self) -> PathBuf {
        self.dir.join("USER.md")
    }

    fn read(path: &Path, budget: usize) -> std::io::Result<Option<String>> {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    return Ok(None);
                }
                let mut out: String = trimmed.chars().take(budget).collect();
                if out.len() < trimmed.len() {
                    out.push_str("\n…[truncated to budget]");
                }
                Ok(Some(out))
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(err),
        }
    }

    pub fn memory(&self) -> std::io::Result<Option<String>> {
        Self::read(&self.memory_path(), MEMORY_BUDGET_CHARS)
    }

    pub fn user(&self) -> std::io::Result<Option<String>> {
        Self::read(&self.user_path(), USER_PROFILE_BUDGET_CHARS)
    }

    pub fn write_memory(&self, text: &str) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        write_atomic(&self.memory_path(), text)
    }

    pub fn write_user(&self, text: &str) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        write_atomic(&self.user_path(), text)
    }
}

fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::{ChatMessage, FunctionCall, ToolCall};

    #[test]
    fn transcript_roundtrips_tool_calls() {
        let store = Store::open_in_memory().unwrap();
        store.create_session("s1", "demo", 1).unwrap();
        store.append("s1", &ChatMessage::user("hi"), 1).unwrap();
        let call = ToolCall {
            id: "call_1".into(),
            kind: "function".into(),
            function: FunctionCall {
                name: "terminal".into(),
                arguments: r#"{"command":"ls"}"#.into(),
            },
        };
        store
            .append(
                "s1",
                &ChatMessage::assistant_tool_calls(None, vec![call.clone()]),
                2,
            )
            .unwrap();
        store
            .append("s1", &ChatMessage::tool_result("call_1", "file.txt"), 3)
            .unwrap();

        let recent = store.recent("s1", 10).unwrap();
        assert_eq!(recent.len(), 3);
        assert_eq!(
            recent[1].tool_calls.as_ref().unwrap()[0].function.name,
            "terminal"
        );
        assert_eq!(recent[2].tool_call_id.as_deref(), Some("call_1"));
    }

    #[test]
    fn history_loads_lazily_in_pages() {
        let store = Store::open_in_memory().unwrap();
        store.create_session("s1", "demo", 1).unwrap();
        for i in 0..50 {
            store
                .append("s1", &ChatMessage::user(format!("m{i}")), i)
                .unwrap();
        }
        assert_eq!(store.count("s1").unwrap(), 50);
        // seq < 21 leaves 20 older messages: the page never exceeds what exists.
        let page = store.page_before("s1", 21, HISTORY_PAGE).unwrap();
        assert_eq!(page.len(), 20);
        assert_eq!(page.last().unwrap().0, 20);
        let first_page = store.page_before("s1", 100, HISTORY_PAGE).unwrap();
        assert_eq!(first_page.len(), HISTORY_PAGE);
    }

    #[test]
    fn window_is_bounded() {
        let mut window = MessageWindow::default();
        for i in 0..(IN_MEMORY_BUFFER_MESSAGES * 3) {
            window.push(ChatMessage::user(format!("m{i}")));
        }
        assert_eq!(window.len(), IN_MEMORY_BUFFER_MESSAGES);
        assert_eq!(window.evicted(), IN_MEMORY_BUFFER_MESSAGES * 2);
    }

    #[test]
    fn compaction_keeps_summary_and_tail() {
        let store = Store::open_in_memory().unwrap();
        store.create_session("s1", "demo", 1).unwrap();
        for i in 0..10 {
            store
                .append("s1", &ChatMessage::user(format!("m{i}")), i)
                .unwrap();
        }
        store
            .replace_with_summary(
                "s1",
                &ChatMessage::system("summary"),
                &[ChatMessage::user("tail")],
                99,
            )
            .unwrap();
        let recent = store.recent("s1", 10).unwrap();
        assert_eq!(recent.len(), 2);
        assert_eq!(recent[0].content.as_deref(), Some("summary"));
    }

    #[test]
    fn memory_files_are_plain_text() {
        let dir = std::env::temp_dir().join(format!("axo-memory-{}", std::process::id()));
        let files = MemoryFiles::new(&dir);
        files
            .write_memory("User prefers concise responses")
            .unwrap();
        assert_eq!(
            files.memory().unwrap().as_deref(),
            Some("User prefers concise responses")
        );
        assert!(files.user().unwrap().is_none());
        std::fs::remove_dir_all(&dir).ok();
    }
}
