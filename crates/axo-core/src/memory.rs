//! Persistent memory: MEMORY.md (agent notes) and USER.md (user profile).
//!
//! Same two stores and the same entry shape Hermes uses (`- fact` lines under
//! a heading), so a memory file written by Hermes stays readable here. The
//! character budget is what keeps the snapshot cheap: memory is injected into
//! every turn.

use anyhow::Result;
use std::path::Path;

pub const DEFAULT_LIMIT: usize = 4000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Memory,
    User,
}

impl Target {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "memory" => Some(Target::Memory),
            "user" => Some(Target::User),
            _ => None,
        }
    }

    pub fn file_name(self) -> &'static str {
        match self {
            Target::Memory => "MEMORY.md",
            Target::User => "USER.md",
        }
    }

    pub fn heading(self) -> &'static str {
        match self {
            Target::Memory => "## Persistent Memory",
            Target::User => "## User Profile",
        }
    }
}

pub struct MemoryStore {
    pub memory_path: std::path::PathBuf,
    pub user_path: std::path::PathBuf,
    /// The budget can change while the process runs, so it is atomic rather
    /// than a plain field.
    pub limit: std::sync::atomic::AtomicUsize,
}

impl MemoryStore {
    pub fn new(memory_path: impl Into<std::path::PathBuf>, user_path: impl Into<std::path::PathBuf>) -> Self {
        let limit = std::env::var("AXO_MEMORY_LIMIT").ok().and_then(|v| v.parse().ok()).unwrap_or(DEFAULT_LIMIT);
        Self {
            memory_path: memory_path.into(),
            user_path: user_path.into(),
            limit: std::sync::atomic::AtomicUsize::new(limit),
        }
    }

    fn path(&self, target: Target) -> &Path {
        match target {
            Target::Memory => &self.memory_path,
            Target::User => &self.user_path,
        }
    }

    pub fn set_limit(&self, limit: usize) {
        self.limit.store(limit.max(200), std::sync::atomic::Ordering::Relaxed);
    }

    pub fn limit(&self) -> usize {
        self.limit.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn read(&self, target: Target) -> String {
        std::fs::read_to_string(self.path(target)).unwrap_or_default()
    }

    pub fn write(&self, target: Target, body: &str) -> Result<()> {
        let path = self.path(target);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, body)?;
        Ok(())
    }

    /// Snapshot for the system prompt, empty when nothing is stored.
    pub fn snapshot(&self, target: Target) -> Option<String> {
        let body = self.read(target);
        if entries(&body).is_empty() {
            return None;
        }
        Some(format!("{}\n{}", target.heading(), body.trim_end()))
    }

    pub fn add(&self, target: Target, content: &str) -> Result<String> {
        let mut body = self.read(target);
        let trimmed = content.trim();
        if trimmed.is_empty() {
            return Ok("Nothing to save: content was empty.".to_string());
        }
        if entries(&body).iter().any(|entry| entry == trimmed) {
            return Ok(format!("Already stored in {}: {}", target.file_name(), trimmed));
        }
        if !body.is_empty() && !body.ends_with('\n') {
            body.push('\n');
        }
        body.push_str("- ");
        body.push_str(trimmed);
        body.push('\n');
        let used = body.chars().count();
        if used > self.limit() {
            return Ok(format!(
                "Rejected: {} would reach {used} chars, over the {limit} char budget. Reissue as ONE batch that removes or shortens stale entries and adds this one together.",
                target.file_name(),
                limit = self.limit()
            ));
        }
        self.write(target, &body)?;
        Ok(format!(
            "Saved to {}. {used}/{} chars used.",
            target.file_name(),
            self.limit()
        ))
    }

    pub fn patch(&self, target: Target, old_text: &str, new_text: &str) -> Result<String> {
        let body = self.read(target);
        let occurrences = body.matches(old_text).count();
        if old_text.is_empty() || occurrences != 1 {
            return Ok(format!(
                "Rejected: old_text must occur exactly once in {} (found {occurrences}).",
                target.file_name()
            ));
        }
        let updated = body.replacen(old_text, new_text, 1);
        let used = updated.chars().count();
        if used > self.limit() {
            return Ok(format!("Rejected: patch would reach {used} chars, over the {} char budget.", self.limit()));
        }
        self.write(target, &updated)?;
        Ok(format!("Patched {}. {used}/{} chars used.", target.file_name(), self.limit()))
    }

    pub fn remove(&self, target: Target, old_text: &str) -> Result<String> {
        let body = self.read(target);
        let mut removed = false;
        let mut kept: Vec<String> = Vec::new();
        for entry in entries(&body) {
            if !removed && entry.contains(old_text) {
                removed = true;
                continue;
            }
            kept.push(entry);
        }
        if !removed {
            return Ok(format!("Nothing removed: no entry in {} contains that text.", target.file_name()));
        }
        let updated = if kept.is_empty() {
            String::new()
        } else {
            format!("{}\n", kept.iter().map(|entry| format!("- {entry}")).collect::<Vec<_>>().join("\n"))
        };
        self.write(target, &updated)?;
        Ok(format!("Removed from {}. {} entries left.", target.file_name(), kept.len()))
    }
}

/// Entry lines: `- fact`, the only shape the memory tool writes.
pub fn entries(body: &str) -> Vec<String> {
    body.lines()
        .map(|line| line.trim())
        .filter(|line| line.starts_with("- "))
        .map(|line| line[2..].trim().to_string())
        .filter(|line| !line.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store() -> (MemoryStore, tempdir::Dir) {
        let dir = tempdir::Dir::new();
        let store = MemoryStore::new(dir.path().join("MEMORY.md"), dir.path().join("USER.md"));
        (store, dir)
    }

    #[test]
    fn add_patch_remove_round_trip() {
        let (store, _dir) = temp_store();
        store.add(Target::Memory, "User works in WIB").unwrap();
        store.add(Target::Memory, "Deploys with fly.io").unwrap();
        assert_eq!(entries(&store.read(Target::Memory)).len(), 2);
        store.patch(Target::Memory, "WIB", "WIB (UTC+7)").unwrap();
        assert!(store.read(Target::Memory).contains("WIB (UTC+7)"));
        store.remove(Target::Memory, "fly.io").unwrap();
        assert_eq!(entries(&store.read(Target::Memory)), vec!["User works in WIB (UTC+7)"]);
    }

    #[test]
    fn duplicate_add_is_reported_not_stored_twice() {
        let (store, _dir) = temp_store();
        store.add(Target::User, "Name: Exelyn").unwrap();
        let message = store.add(Target::User, "Name: Exelyn").unwrap();
        assert!(message.starts_with("Already stored"));
        assert_eq!(entries(&store.read(Target::User)).len(), 1);
    }

    #[test]
    fn snapshot_is_empty_without_entries() {
        let (store, _dir) = temp_store();
        assert!(store.snapshot(Target::Memory).is_none());
        store.add(Target::Memory, "Uses Rust").unwrap();
        let snapshot = store.snapshot(Target::Memory).unwrap();
        assert!(snapshot.starts_with("## Persistent Memory"));
        assert!(snapshot.contains("- Uses Rust"));
    }

    mod tempdir {
        use std::path::{Path, PathBuf};

        pub struct Dir(PathBuf);

        impl Dir {
            pub fn new() -> Self {
                let base = std::env::temp_dir().join(format!(
                    "axo-memory-test-{}-{:?}",
                    std::process::id(),
                    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
                ));
                std::fs::create_dir_all(&base).unwrap();
                Self(base)
            }

            pub fn path(&self) -> &Path {
                &self.0
            }
        }

        impl Drop for Dir {
            fn drop(&mut self) {
                std::fs::remove_dir_all(&self.0).ok();
            }
        }
    }
}
