//! File tools: `read_file`, `write_file`, `patch`, `search_files`.
//!
//! The argument names and semantics are the contract's: `read_file` pages by
//! line (`offset`, `limit`), `patch` requires a unique match unless
//! `replace_all`, and `search_files` has two targets — `content` (regex over
//! files, with context and three output modes) and `files` (glob over names).

use std::path::{Path, PathBuf};

use regex::Regex;
use serde_json::Value;

use super::{arg_bool, arg_str, arg_usize, require_str, ToolError, ToolExecutor, ToolOutcome};

/// Files bigger than this are never read whole: the tail would be truncated
/// anyway, and a 2 GB device must not allocate a 200 MB string.
pub const MAX_READ_BYTES: u64 = 8 * 1024 * 1024;
const MAX_SEARCH_RESULTS: usize = 500;

impl ToolExecutor {
    pub(super) fn resolve(&self, path: &str) -> PathBuf {
        let candidate = Path::new(path);
        if candidate.is_absolute() {
            candidate.to_path_buf()
        } else {
            self.workdir.join(candidate)
        }
    }

    pub(super) async fn read_file(&self, args: &Value) -> ToolOutcome {
        let path = require_str(args, "path")?;
        let target = self.resolve(path);
        let meta = tokio::fs::metadata(&target).await?;
        if meta.len() > MAX_READ_BYTES {
            return Err(ToolError::Failed(format!(
                "{} is {} bytes; read it with `terminal` (head/sed) instead of loading it whole",
                target.display(),
                meta.len()
            )));
        }
        let text = tokio::fs::read_to_string(&target).await?;
        let offset = arg_usize(args, "offset").unwrap_or(1).max(1);
        let lines: Vec<&str> = text.lines().collect();
        let total = lines.len();
        let limit = arg_usize(args, "limit").unwrap_or(total.max(1));
        if offset > total {
            return Ok(format!(
                "{path} has {total} lines; offset {offset} is past the end"
            ));
        }
        let slice: Vec<String> = lines[offset - 1..total.min(offset - 1 + limit)]
            .iter()
            .enumerate()
            .map(|(i, line)| format!("{:>6}\t{line}", offset + i))
            .collect();
        let mut out = slice.join("\n");
        if offset - 1 + limit < total {
            out.push_str(&format!(
                "\n…[{} of {total} lines shown]",
                offset - 1 + slice.len()
            ));
        }
        Ok(out)
    }

    pub(super) async fn write_file(&self, args: &Value) -> ToolOutcome {
        let path = require_str(args, "path")?;
        let content = args
            .get("content")
            .and_then(Value::as_str)
            .ok_or_else(|| ToolError::BadArguments("content is required".into()))?;
        let target = self.resolve(path);
        if let Some(parent) = target.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        tokio::fs::write(&target, content).await?;
        Ok(format!(
            "wrote {} bytes to {}",
            content.len(),
            target.display()
        ))
    }

    pub(super) async fn patch(&self, args: &Value) -> ToolOutcome {
        let path = require_str(args, "path")?;
        let old = args
            .get("old_string")
            .and_then(Value::as_str)
            .ok_or_else(|| ToolError::BadArguments("old_string is required".into()))?;
        let new = args
            .get("new_string")
            .and_then(Value::as_str)
            .ok_or_else(|| ToolError::BadArguments("new_string is required".into()))?;
        if old.is_empty() {
            return Err(ToolError::BadArguments(
                "old_string must not be empty".into(),
            ));
        }
        if old == new {
            return Err(ToolError::BadArguments(
                "new_string is identical to old_string: nothing to change".into(),
            ));
        }
        let replace_all = arg_bool(args, "replace_all").unwrap_or(false);
        let target = self.resolve(path);
        let text = tokio::fs::read_to_string(&target).await?;
        let hits = text.matches(old).count();
        match hits {
            0 => {
                return Err(ToolError::Failed(format!(
                    "old_string not found in {path}; read the file again before patching"
                )))
            }
            1 => {}
            n if replace_all => {
                let _ = n;
            }
            n => {
                return Err(ToolError::Failed(format!(
                    "old_string occurs {n} times in {path}; add surrounding context or pass replace_all=true"
                )))
            }
        }
        let updated = if replace_all {
            text.replace(old, new)
        } else {
            text.replacen(old, new, 1)
        };
        tokio::fs::write(&target, &updated).await?;
        Ok(format!(
            "patched {path}: {} occurrence(s), {} → {} bytes",
            hits,
            text.len(),
            updated.len()
        ))
    }

    pub(super) async fn search_files(&self, args: &Value) -> ToolOutcome {
        let pattern = require_str(args, "pattern")?;
        let target = arg_str(args, "target").unwrap_or("content");
        let root = arg_str(args, "path")
            .map(|p| self.resolve(p))
            .unwrap_or_else(|| self.workdir.clone());
        let limit = arg_usize(args, "limit")
            .unwrap_or(50)
            .min(MAX_SEARCH_RESULTS);
        let offset = arg_usize(args, "offset").unwrap_or(0);

        if target == "files" {
            let mut hits: Vec<(PathBuf, Option<std::time::SystemTime>)> = Vec::new();
            walk_files(&root, &mut |path| {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                let rel = path.to_string_lossy().to_string();
                if glob_match(pattern, &name) || glob_match(pattern, &rel) {
                    hits.push((
                        path.to_path_buf(),
                        std::fs::metadata(path).ok().and_then(|m| m.modified().ok()),
                    ));
                }
                hits.len() < limit + offset + 1
            });
            if target == "files" && arg_str(args, "order") == Some("modified") {
                hits.sort_by_key(|hit| std::cmp::Reverse(hit.1));
            }
            if hits.is_empty() {
                return Ok(format!(
                    "no files matching '{pattern}' under {}",
                    root.display()
                ));
            }
            let listing: Vec<String> = hits
                .into_iter()
                .skip(offset)
                .take(limit)
                .map(|(path, _)| relative(&root, &path))
                .collect();
            return Ok(listing.join("\n"));
        }

        let regex = Regex::new(pattern)
            .map_err(|err| ToolError::BadArguments(format!("invalid regex: {err}")))?;
        let file_glob = arg_str(args, "file_glob").map(str::to_string);
        let output_mode = arg_str(args, "output_mode").unwrap_or("content");
        let context = arg_usize(args, "context").unwrap_or(0).min(10);

        let mut matches: Vec<(String, usize, String)> = Vec::new();
        let mut counts: Vec<(String, usize)> = Vec::new();
        walk_files(&root, &mut |path| {
            if let Some(glob) = &file_glob {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                if !glob_match(glob, &name) {
                    return true;
                }
            }
            let Ok(text) = std::fs::read_to_string(path) else {
                return true;
            };
            let mut file_hits = 0;
            let lines: Vec<&str> = text.lines().collect();
            for (index, line) in lines.iter().enumerate() {
                if regex.is_match(line) {
                    file_hits += 1;
                    if output_mode == "content" {
                        let start = index.saturating_sub(context);
                        let end = (index + context + 1).min(lines.len());
                        let block: Vec<String> = (start..end)
                            .map(|i| {
                                let marker = if i == index { ':' } else { '-' };
                                format!("{}{}\t{}", relative(&root, path), marker, lines[i])
                            })
                            .collect();
                        matches.push((relative(&root, path), index + 1, block.join("\n")));
                    }
                }
            }
            if file_hits > 0 {
                counts.push((relative(&root, path), file_hits));
            }
            matches.len() < limit + offset + 1
        });

        if counts.is_empty() {
            return Ok(format!(
                "no matches for '{pattern}' under {}",
                root.display()
            ));
        }
        match output_mode {
            "files_only" => Ok(counts
                .iter()
                .skip(offset)
                .take(limit)
                .map(|(path, _)| path.clone())
                .collect::<Vec<_>>()
                .join("\n")),
            "count" => {
                let mut total = 0;
                let mut lines: Vec<String> = counts
                    .iter()
                    .map(|(path, n)| {
                        total += n;
                        format!("{path}: {n}")
                    })
                    .collect();
                lines.push(format!("{total} matches"));
                Ok(lines.join("\n"))
            }
            _ => Ok(matches
                .iter()
                .skip(offset)
                .take(limit)
                .map(|(_, line, block)| format!("{block}\n(line {line})"))
                .collect::<Vec<_>>()
                .join("\n\n")),
        }
    }
}

/// Depth-first walk that stops as soon as the visitor says so, skipping the
/// heavy directories nobody wants searched.
fn walk_files(dir: &Path, visit: &mut dyn FnMut(&Path) -> bool) -> bool {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return true,
    };
    let mut keep_going = true;
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if path.is_dir() {
            if matches!(
                name.as_str(),
                "target" | "node_modules" | ".git" | ".axo" | ".next" | "dist"
            ) {
                continue;
            }
            keep_going = walk_files(&path, visit);
        } else {
            keep_going = visit(&path);
        }
        if !keep_going {
            break;
        }
    }
    keep_going
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
}

/// `*` and `?` glob matching, enough for `*.py` and `*config*`.
pub fn glob_match(pattern: &str, text: &str) -> bool {
    fn inner(p: &[char], t: &[char]) -> bool {
        match p.first() {
            None => t.is_empty(),
            Some('*') => {
                if inner(&p[1..], t) {
                    return true;
                }
                !t.is_empty() && inner(p, &t[1..])
            }
            Some('?') => !t.is_empty() && inner(&p[1..], &t[1..]),
            Some(c) => t.first() == Some(c) && inner(&p[1..], &t[1..]),
        }
    }
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    inner(&p, &t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn executor(tag: &str) -> (ToolExecutor, PathBuf) {
        let dir = std::env::temp_dir().join(format!("axo-fs-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        (ToolExecutor::with_home(&dir, dir.join(".axo")), dir)
    }

    #[tokio::test]
    async fn patch_requires_a_unique_match() {
        let (executor, dir) = executor("patch");
        std::fs::write(dir.join("a.txt"), "alpha\nbeta\nalpha\n").unwrap();
        let ambiguous = executor
            .execute(
                "patch",
                r#"{"path":"a.txt","old_string":"alpha","new_string":"gamma"}"#,
            )
            .await;
        assert!(!ambiguous.ok);
        assert!(ambiguous.content.contains("occurs 2 times"));

        let all = executor
            .execute(
                "patch",
                r#"{"path":"a.txt","old_string":"alpha","new_string":"gamma","replace_all":true}"#,
            )
            .await;
        assert!(all.ok, "{}", all.content);
        assert_eq!(
            std::fs::read_to_string(dir.join("a.txt")).unwrap(),
            "gamma\nbeta\ngamma\n"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn patch_reports_a_missing_anchor() {
        let (executor, dir) = executor("patch-miss");
        std::fs::write(dir.join("a.txt"), "alpha\n").unwrap();
        let result = executor
            .execute(
                "patch",
                r#"{"path":"a.txt","old_string":"nope","new_string":"x"}"#,
            )
            .await;
        assert!(!result.ok);
        assert!(result.content.contains("not found"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn read_file_pages_by_line() {
        let (executor, dir) = executor("read");
        let body: String = (1..=10).map(|i| format!("line{i}\n")).collect();
        std::fs::write(dir.join("n.txt"), body).unwrap();
        let result = executor
            .execute("read_file", r#"{"path":"n.txt","offset":3,"limit":2}"#)
            .await;
        assert!(result.ok, "{}", result.content);
        assert!(result.content.contains("line3"));
        assert!(result.content.contains("line4"));
        assert!(!result.content.contains("line5"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn search_files_finds_content_and_names() {
        let (executor, dir) = executor("search");
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(
            dir.join("src/main.rs"),
            "fn main() {\n    let token = 1;\n}\n",
        )
        .unwrap();
        std::fs::write(dir.join("src/lib.rs"), "pub fn token() {}\n").unwrap();

        let content = executor
            .execute("search_files", r#"{"pattern":"token","target":"content"}"#)
            .await;
        assert!(content.ok, "{}", content.content);
        assert!(content.content.contains("main.rs"));
        assert!(content.content.contains("lib.rs"));

        let files = executor
            .execute("search_files", r#"{"pattern":"*.rs","target":"files"}"#)
            .await;
        assert!(files.content.contains("main.rs"));
        assert!(files.content.contains("lib.rs"));

        let counts = executor
            .execute(
                "search_files",
                r#"{"pattern":"token","output_mode":"count"}"#,
            )
            .await;
        assert!(counts.content.contains("matches"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn glob_handles_star_and_question_mark() {
        assert!(glob_match("*.rs", "main.rs"));
        assert!(!glob_match("*.rs", "main.py"));
        assert!(glob_match("ma?n.rs", "main.rs"));
        assert!(glob_match("*config*", "app-config.json"));
    }
}
