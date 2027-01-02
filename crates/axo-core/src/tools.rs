//! Tool catalogue: the Hermes JSON Schemas, unchanged, with AXO's executors.
//!
//! The schema files under `assets/tools/` are extracted verbatim from
//! NousResearch/hermes-agent (see scripts/dev/extract-hermes.py). Never edit
//! them by hand: the model's tool calling depends on the exact shapes, and
//! `cargo test` checks that each one is a valid function schema.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result};
use serde_json::Value;

use crate::config::Config;
use crate::memory::{MemoryStore, Target};
use crate::store::Store;

macro_rules! schema {
    ($name:literal) => {
        include_str!(concat!("../../../assets/tools/", $name, ".json"))
    };
}

/// `(name, schema json)` pairs, in the order they are advertised.
const SCHEMAS: &[(&str, &str)] = &[
    ("terminal", schema!("terminal")),
    ("read_file", schema!("read_file")),
    ("write_file", schema!("write_file")),
    ("patch", schema!("patch")),
    ("search_files", schema!("search_files")),
    ("web_search", schema!("web_search")),
    ("web_extract", schema!("web_extract")),
    ("memory", schema!("memory")),
    ("skills_list", schema!("skills_list")),
    ("skill_view", schema!("skill_view")),
    ("session_search", schema!("session_search")),
    ("todo_list", schema!("todo_list")),
    ("skill_manage", schema!("skill_manage")),
    ("delegate_task", schema!("delegate_task")),
    ("cronjob_manage", schema!("cronjob_manage")),
];

pub const MAX_RESULT_CHARS: usize = 100_000;

/// Children per delegate_task call. Hermes makes this a config value
/// (`delegation.max_concurrent_children`); AXO keeps one number so the phone
/// cannot be asked to run ten agent loops at once.
pub const MAX_CHILDREN: usize = 3;

/// A child that runs longer than this is reported as a failure instead of
/// holding the parent's turn open.
const CHILD_TIMEOUT: Duration = Duration::from_secs(900);

pub struct Shared {
    pub config: Arc<Config>,
    pub store: Arc<Mutex<Store>>,
    pub memory: Arc<MemoryStore>,
    pub http: reqwest::Client,
    pub session_id: String,
}

pub struct Registry {
    /// Wire shape: `{"type":"function","function": <verbatim Hermes schema>}`.
    /// The wrapping is the OpenAI protocol envelope; the inner object is the
    /// Hermes schema untouched.
    tools: Vec<Value>,
    names: Vec<String>,
}

impl Registry {
    /// Build the catalogue; `only` trims it (AXO_TOOLS / --tools).
    pub fn new(only: Option<&[String]>) -> Self {
        let mut tools = Vec::new();
        let mut names = Vec::new();
        for (name, raw) in SCHEMAS {
            if let Some(filter) = only {
                if !filter.iter().any(|item| item == name) {
                    continue;
                }
            }
            match serde_json::from_str::<Value>(raw) {
                Ok(value) => {
                    tools.push(serde_json::json!({"type": "function", "function": value}));
                    names.push((*name).to_string());
                }
                Err(error) => eprintln!("axo: skipping malformed schema {name}: {error}"),
            }
        }
        Self { tools, names }
    }

    /// The wire schemas, in catalogue order. The UI lists them verbatim.
    pub fn schemas(&self) -> &[Value] {
        &self.tools
    }

    pub fn names(&self) -> &[String] {
        &self.names
    }

    pub fn has(&self, name: &str) -> bool {
        self.names.iter().any(|item| item == name)
    }

    pub async fn execute(&self, name: &str, arguments: &Value, shared: &Shared) -> String {
        if !self.has(name) {
            return format!("Unknown tool '{name}'. Available: {}", self.names.join(", "));
        }
        let result = match name {
            "terminal" => terminal(arguments, shared).await,
            "read_file" => read_file(arguments, shared),
            "write_file" => write_file(arguments, shared),
            "patch" => patch(arguments, shared),
            "search_files" => search_files(arguments, shared),
            "web_search" => web_search(arguments, shared).await,
            "web_extract" => web_extract(arguments, shared).await,
            "memory" => memory(arguments, shared),
            "skills_list" => skills_list(arguments, shared),
            "skill_view" => skill_view(arguments, shared),
            "session_search" => session_search(arguments, shared),
            "todo_list" => todo_list(arguments, shared),
            "skill_manage" => skill_manage(arguments, shared),
            "delegate_task" => delegate_task(arguments, shared).await,
            "cronjob_manage" => cronjob_manage(arguments, shared),
            other => Ok(format!("Tool '{other}' has no executor in this build.")),
        };
        match result {
            Ok(text) => truncate(text),
            Err(error) => format!("Error: {error:#}"),
        }
    }
}

fn truncate(text: String) -> String {
    if text.chars().count() <= MAX_RESULT_CHARS {
        return text;
    }
    let mut out: String = text.chars().take(MAX_RESULT_CHARS).collect();
    out.push_str("\n…[truncated]");
    out
}

fn resolve(shared: &Shared, raw: &str) -> PathBuf {
    let path = PathBuf::from(raw);
    if path.is_absolute() {
        path
    } else {
        shared.config.workspace.join(path)
    }
}

async fn terminal(args: &Value, shared: &Shared) -> Result<String> {
    let command = args.get("command").and_then(|v| v.as_str()).unwrap_or_default();
    if command.trim().is_empty() {
        anyhow::bail!("terminal needs a 'command' string");
    }
    let workdir = args
        .get("workdir")
        .and_then(|v| v.as_str())
        .map(|raw| resolve(shared, raw))
        .unwrap_or_else(|| shared.config.workspace.clone());
    let background = args.get("background").and_then(|v| v.as_bool()).unwrap_or(false);
    let timeout = args
        .get("timeout")
        .and_then(|v| v.as_u64())
        .unwrap_or(180)
        .min(shared.config.tool_timeout_secs.max(1));

    let mut process = tokio::process::Command::new("sh");
    process.arg("-c").arg(command).current_dir(&workdir).kill_on_drop(true);

    if background {
        let child = process.spawn().context("spawn background command")?;
        let pid = child.id().unwrap_or(0);
        return Ok(format!(
            "Started in the background (pid {pid}) in {}. Output is not captured by this call; redirect it to a file if you need it.",
            workdir.display()
        ));
    }

    let started = std::time::Instant::now();
    let output = tokio::time::timeout(Duration::from_secs(timeout), process.output())
        .await
        .map_err(|_| anyhow::anyhow!("command timed out after {timeout}s: {command}"))?
        .context("run command")?;
    let elapsed = started.elapsed().as_millis();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let mut report = format!(
        "exit={} time={}ms cwd={}\n",
        output.status.code().map(|c| c.to_string()).unwrap_or_else(|| "signal".into()),
        elapsed,
        workdir.display()
    );
    if !stdout.trim().is_empty() {
        report.push_str("--- stdout ---\n");
        report.push_str(stdout.trim_end());
        report.push('\n');
    }
    if !stderr.trim().is_empty() {
        report.push_str("--- stderr ---\n");
        report.push_str(stderr.trim_end());
        report.push('\n');
    }
    Ok(report)
}

fn read_file(args: &Value, shared: &Shared) -> Result<String> {
    let raw = args.get("path").and_then(|v| v.as_str()).unwrap_or_default();
    if raw.is_empty() {
        anyhow::bail!("read_file needs a 'path'");
    }
    let path = resolve(shared, raw);
    let metadata = std::fs::metadata(&path).with_context(|| format!("stat {}", path.display()))?;
    if metadata.is_dir() {
        let mut entries: Vec<String> = Vec::new();
        for entry in std::fs::read_dir(&path).with_context(|| format!("list {}", path.display()))? {
            let entry = entry?;
            let kind = if entry.file_type()?.is_dir() { "dir " } else { "file" };
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            entries.push(format!("{kind} {:>9}  {}", size, entry.file_name().to_string_lossy()));
        }
        entries.sort();
        return Ok(format!("{}\n{}", path.display(), entries.join("\n")));
    }
    let body = std::fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
    let offset = args.get("offset").and_then(|v| v.as_u64()).unwrap_or(1).max(1) as usize;
    let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(2000).max(1) as usize;
    let lines: Vec<&str> = body.lines().collect();
    let total = lines.len();
    let start = (offset - 1).min(total);
    let end = (start + limit).min(total);
    let mut out = String::new();
    for (index, line) in lines[start..end].iter().enumerate() {
        out.push_str(&format!("{:>6}|{}\n", start + index + 1, line));
    }
    if end < total {
        out.push_str(&format!("…({} more lines, continue with offset={})\n", total - end, end + 1));
    }
    Ok(out)
}

fn write_file(args: &Value, shared: &Shared) -> Result<String> {
    let raw = args.get("path").and_then(|v| v.as_str()).unwrap_or_default();
    let content = args.get("content").and_then(|v| v.as_str()).unwrap_or_default();
    if raw.is_empty() {
        anyhow::bail!("write_file needs a 'path'");
    }
    let path = resolve(shared, raw);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
    }
    std::fs::write(&path, content).with_context(|| format!("write {}", path.display()))?;
    Ok(format!(
        "Wrote {} ({} bytes, {} lines)",
        path.display(),
        content.len(),
        content.lines().count()
    ))
}

fn patch(args: &Value, shared: &Shared) -> Result<String> {
    let raw = args.get("path").and_then(|v| v.as_str()).unwrap_or_default();
    let old = args.get("old_string").and_then(|v| v.as_str()).unwrap_or_default();
    let new = args.get("new_string").and_then(|v| v.as_str()).unwrap_or_default();
    let all = args.get("replace_all").and_then(|v| v.as_bool()).unwrap_or(false);
    if raw.is_empty() || old.is_empty() {
        anyhow::bail!("patch needs 'path' and a non-empty 'old_string'");
    }
    let path = resolve(shared, raw);
    let body = std::fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;

    // Exact match first, then a whitespace-insensitive match (the fuzzy
    // fallback Hermes gets from its matcher) so indentation drift still lands.
    let (updated, replaced) = if body.contains(old) {
        if all {
            let count = body.matches(old).count();
            (body.replace(old, new), count)
        } else {
            (body.replacen(old, new, 1), 1)
        }
    } else {
        match fuzzy_span(&body, old) {
            Some((start, end)) => {
                let mut updated = String::new();
                updated.push_str(&body[..start]);
                updated.push_str(new);
                updated.push_str(&body[end..]);
                (updated, 1)
            }
            None => anyhow::bail!("old_string not found in {}", path.display()),
        }
    };
    std::fs::write(&path, updated).with_context(|| format!("write {}", path.display()))?;
    Ok(format!("Patched {} ({replaced} replacement(s))", path.display()))
}

/// Find `needle` in `haystack` ignoring per-line leading/trailing whitespace.
fn fuzzy_span(haystack: &str, needle: &str) -> Option<(usize, usize)> {
    let trimmed_needle: Vec<&str> = needle.lines().map(|line| line.trim()).filter(|l| !l.is_empty()).collect();
    if trimmed_needle.is_empty() {
        return None;
    }
    let lines: Vec<&str> = haystack.split_inclusive('\n').collect();
    for start in 0..lines.len() {
        if start + trimmed_needle.len() > lines.len() {
            break;
        }
        let matches = (0..trimmed_needle.len()).all(|offset| lines[start + offset].trim() == trimmed_needle[offset]);
        if matches {
            let begin: usize = lines[..start].iter().map(|line| line.len()).sum();
            let end = begin + lines[start..start + trimmed_needle.len()].iter().map(|line| line.len()).sum::<usize>();
            return Some((begin, end));
        }
    }
    None
}

fn search_files(args: &Value, shared: &Shared) -> Result<String> {
    let pattern = args.get("pattern").and_then(|v| v.as_str()).unwrap_or_default();
    if pattern.is_empty() {
        anyhow::bail!("search_files needs a 'pattern'");
    }
    let target = args.get("target").and_then(|v| v.as_str()).unwrap_or("content");
    let root = args
        .get("path")
        .and_then(|v| v.as_str())
        .map(|raw| resolve(shared, raw))
        .unwrap_or_else(|| shared.config.workspace.clone());
    let glob = args.get("file_glob").and_then(|v| v.as_str());
    let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(100) as usize;
    let regex = regex::Regex::new(pattern).with_context(|| format!("invalid regex {pattern:?}"))?;

    let mut hits: Vec<String> = Vec::new();
    let mut stack = vec![root.clone()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if name == ".git" || name == "target" || name == "node_modules" {
                continue;
            }
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            if let Some(glob) = glob {
                let glob = glob.replace("*.", "");
                if !name.contains(&glob) {
                    continue;
                }
            }
            if target == "files" {
                if regex.is_match(&name) {
                    hits.push(path.display().to_string());
                }
            } else if let Ok(body) = std::fs::read_to_string(&path) {
                for (number, line) in body.lines().enumerate() {
                    if regex.is_match(line) {
                        hits.push(format!("{}:{}: {}", path.display(), number + 1, line.trim()));
                        if hits.len() >= limit {
                            break;
                        }
                    }
                }
            }
            if hits.len() >= limit {
                break;
            }
        }
        if hits.len() >= limit {
            break;
        }
    }
    if hits.is_empty() {
        return Ok(format!("No matches for {pattern:?} under {}", root.display()));
    }
    Ok(hits.join("\n"))
}

async fn web_search(args: &Value, shared: &Shared) -> Result<String> {
    let query = args.get("query").and_then(|v| v.as_str()).unwrap_or_default();
    if query.trim().is_empty() {
        anyhow::bail!("web_search needs a 'query'");
    }
    let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(8) as usize;
    let url = format!("https://lite.duckduckgo.com/lite/?q={}", urlencode(query));
    let body = shared
        .http
        .get(&url)
        .header("user-agent", "Mozilla/5.0 (compatible; axo-agent)")
        .timeout(Duration::from_secs(25))
        .send()
        .await
        .context("search request")?
        .text()
        .await
        .context("search body")?;
    let mut results: Vec<String> = Vec::new();
    let link = regex::Regex::new(r#"(?is)<a[^>]+class="result-link"[^>]*href="([^"]+)"[^>]*>(.*?)</a>"#).unwrap();
    let snippet = regex::Regex::new(r#"(?is)<td[^>]*class="result-snippet"[^>]*>(.*?)</td>"#).unwrap();
    let snippets: Vec<String> = snippet.captures_iter(&body).map(|cap| strip_html(&cap[1])).collect();
    for (index, cap) in link.captures_iter(&body).enumerate() {
        if results.len() >= limit {
            break;
        }
        let href = &cap[1];
        let title = strip_html(&cap[2]);
        let text = snippets.get(index).cloned().unwrap_or_default();
        results.push(format!("{}. {}\n   {}\n   {}", results.len() + 1, title, href, text));
    }
    if results.is_empty() {
        return Ok(format!("No results for {query:?} (search backend returned an unexpected page)."));
    }
    Ok(results.join("\n"))
}

async fn web_extract(args: &Value, shared: &Shared) -> Result<String> {
    let urls: Vec<String> = args
        .get("urls")
        .and_then(|v| v.as_array())
        .map(|items| items.iter().filter_map(|item| item.as_str().map(|s| s.to_string())).collect())
        .unwrap_or_default();
    if urls.is_empty() {
        anyhow::bail!("web_extract needs 'urls'");
    }
    let char_limit = args.get("char_limit").and_then(|v| v.as_u64()).unwrap_or(20_000) as usize;
    let mut out = String::new();
    for url in urls {
        let response = shared
            .http
            .get(&url)
            .header("user-agent", "Mozilla/5.0 (compatible; axo-agent)")
            .timeout(Duration::from_secs(30))
            .send()
            .await;
        match response {
            Ok(response) => {
                let status = response.status();
                let body = response.text().await.unwrap_or_default();
                let text = strip_html(&body);
                out.push_str(&format!("## {url} (HTTP {})\n{}\n\n", status.as_u16(), clamp(&text, char_limit)));
            }
            Err(error) => out.push_str(&format!("## {url}\nError: {error}\n\n")),
        }
    }
    Ok(out)
}

fn memory(args: &Value, shared: &Shared) -> Result<String> {
    let target = args
        .get("target")
        .and_then(|v| v.as_str())
        .and_then(Target::parse)
        .context("memory needs target 'memory' or 'user'")?;
    let operations = args.get("operations").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let mut reports: Vec<String> = Vec::new();
    for operation in operations {
        let action = operation.get("action").and_then(|v| v.as_str()).unwrap_or_default();
        let content = operation.get("content").and_then(|v| v.as_str()).unwrap_or_default();
        let old_text = operation.get("old_text").and_then(|v| v.as_str()).unwrap_or_default();
        let report = match action {
            "add" => shared.memory.add(target, content)?,
            "patch" => shared.memory.patch(target, old_text, content)?,
            "remove" => shared.memory.remove(target, old_text)?,
            other => format!("Unknown action '{other}' (use add, patch or remove)."),
        };
        reports.push(report);
    }
    let used = shared.memory.read(target).chars().count();
    reports.push(format!(
        "{}: {used}/{} chars, {} entries.",
        target.file_name(),
        shared.memory.limit(),
        crate::memory::entries(&shared.memory.read(target)).len()
    ));
    Ok(reports.join("\n"))
}

fn skills_list(args: &Value, shared: &Shared) -> Result<String> {
    let category = args.get("category").and_then(|v| v.as_str());
    let skills = crate::agent::load_skills(&shared.config.skills_dir());
    let filtered: Vec<_> = skills
        .into_iter()
        .filter(|skill| category.map(|want| skill.category.as_deref() == Some(want)).unwrap_or(true))
        .collect();
    if filtered.is_empty() {
        return Ok(format!(
            "No skills installed in {}. Skills are folders with a SKILL.md file.",
            shared.config.skills_dir().display()
        ));
    }
    let mut out = String::new();
    for skill in filtered {
        out.push_str(&format!(
            "{}{}\n  {}\n",
            skill.category.map(|c| format!("{c}/")).unwrap_or_default(),
            skill.name,
            skill.description
        ));
    }
    Ok(out)
}

fn skill_view(args: &Value, shared: &Shared) -> Result<String> {
    let name = args.get("name").and_then(|v| v.as_str()).unwrap_or_default();
    if name.is_empty() {
        anyhow::bail!("skill_view needs a 'name'");
    }
    let root = shared.config.skills_dir();
    let mut matches: Vec<PathBuf> = Vec::new();
    collect_skill_files(&root, &mut matches);
    let wanted = name.trim();
    for skill_file in matches {
        let body = std::fs::read_to_string(&skill_file).unwrap_or_default();
        let folder = skill_file.parent().map(|p| p.file_name().unwrap_or_default().to_string_lossy().to_string());
        let matches_name = body.contains(&format!("name: {wanted}"))
            || folder.as_deref() == Some(wanted)
            || skill_file.to_string_lossy().contains(wanted);
        if matches_name {
            if let Some(file_path) = args.get("file_path").and_then(|v| v.as_str()) {
                let sibling = skill_file.parent().unwrap_or(Path::new(".")).join(file_path);
                return Ok(std::fs::read_to_string(&sibling)
                    .with_context(|| format!("read {}", sibling.display()))?);
            }
            return Ok(body);
        }
    }
    Ok(format!("Skill '{wanted}' not found under {}. Use skills_list to see what is installed.", root.display()))
}

fn collect_skill_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_skill_files(&path, out);
        } else if path.file_name().map(|n| n == "SKILL.md").unwrap_or(false) {
            out.push(path);
        }
    }
}

/// Hermes restricts a child to a subset of the parent's tools: it cannot
/// delegate again, and it cannot touch the parent's memory or todo list.
pub const CHILD_BLOCKED_TOOLS: &[&str] = &["delegate_task", "memory", "todo_list"];

const SKILL_NAME_MAX: usize = 64;

fn valid_skill_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= SKILL_NAME_MAX
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_' || c == '.')
}

/// The directory that holds a skill's SKILL.md, matched by frontmatter name or folder.
fn find_skill(root: &Path, name: &str) -> Option<PathBuf> {
    let mut files: Vec<PathBuf> = Vec::new();
    collect_skill_files(root, &mut files);
    for file in files {
        let body = std::fs::read_to_string(&file).unwrap_or_default();
        let folder = file.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string());
        if body.contains(&format!("name: {name}")) || folder.as_deref() == Some(name) {
            return file.parent().map(Path::to_path_buf);
        }
    }
    None
}

/// Every file an operation touches is recorded before the write, so one bad
/// operation in a batch can put the tree back the way it was.
#[derive(Default)]
struct SkillJournal {
    files: Vec<(PathBuf, Option<String>)>,
    dirs: Vec<PathBuf>,
}

impl SkillJournal {
    fn remember(&mut self, path: &Path) {
        if self.files.iter().any(|(known, _)| known == path) {
            return;
        }
        self.files.push((path.to_path_buf(), std::fs::read_to_string(path).ok()));
    }

    fn remember_dir(&mut self, path: &Path) {
        self.dirs.push(path.to_path_buf());
    }

    fn rollback(&self) {
        for (path, previous) in self.files.iter().rev() {
            match previous {
                Some(body) => {
                    let _ = std::fs::write(path, body);
                }
                None => {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
        for dir in self.dirs.iter().rev() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

fn skill_manage(args: &Value, shared: &Shared) -> Result<String> {
    let operations = args
        .get("operations")
        .and_then(|v| v.as_array())
        .cloned()
        .context("skill_manage needs an 'operations' array")?;
    if operations.is_empty() {
        anyhow::bail!("skill_manage needs at least one operation");
    }
    let root = shared.config.skills_dir();
    let deleting = operations
        .iter()
        .filter(|op| op.get("action").and_then(|v| v.as_str()) == Some("delete"))
        .count();
    if deleting > 0 && operations.len() > 1 {
        anyhow::bail!("delete must be the only operation in a skill_manage call");
    }

    let mut journal = SkillJournal::default();
    let mut reports: Vec<String> = Vec::new();
    let applied = (|| -> Result<()> {
        for (index, operation) in operations.iter().enumerate() {
            let name = operation.get("name").and_then(|v| v.as_str()).unwrap_or_default().trim();
            if !valid_skill_name(name) {
                anyhow::bail!(
                    "operation {}: '{name}' is not a valid skill name (lowercase letters, numbers, hyphens, dots, underscores, max {SKILL_NAME_MAX})",
                    index + 1
                );
            }
            let action = operation.get("action").and_then(|v| v.as_str()).unwrap_or_default();
            let existing = find_skill(&root, name);
            let report = match action {
                "create" => {
                    let content = operation.get("content").and_then(|v| v.as_str()).unwrap_or_default();
                    if content.trim().is_empty() {
                        anyhow::bail!("create for '{name}' needs 'content' (the full SKILL.md text)");
                    }
                    if existing.is_some() {
                        anyhow::bail!("skill '{name}' already exists; use patch or delete instead");
                    }
                    let category = operation.get("category").and_then(|v| v.as_str()).unwrap_or_default().trim();
                    let dir = if category.is_empty() { root.join(name) } else { root.join(category).join(name) };
                    if !dir.exists() {
                        journal.remember_dir(&dir);
                    }
                    std::fs::create_dir_all(&dir).with_context(|| format!("create {}", dir.display()))?;
                    let file = dir.join("SKILL.md");
                    journal.remember(&file);
                    std::fs::write(&file, content).with_context(|| format!("write {}", file.display()))?;
                    format!("created {}/SKILL.md", dir.strip_prefix(&root).unwrap_or(&dir).display())
                }
                "patch" => {
                    let dir = existing
                        .clone()
                        .with_context(|| format!("skill '{name}' not found under {}; create it first", root.display()))?;
                    let file = match operation.get("file_path").and_then(|v| v.as_str()) {
                        Some(relative) => dir.join(relative),
                        None => dir.join("SKILL.md"),
                    };
                    journal.remember(&file);
                    let current = std::fs::read_to_string(&file)
                        .with_context(|| format!("read {}", file.display()))?;
                    let next = match operation.get("content").and_then(|v| v.as_str()) {
                        Some(full) => full.to_string(),
                        None => {
                            let old = operation.get("old_string").and_then(|v| v.as_str()).unwrap_or_default();
                            let new = operation.get("new_string").and_then(|v| v.as_str()).unwrap_or_default();
                            if old.is_empty() {
                                anyhow::bail!("patch for '{name}' needs 'old_string' + 'new_string', or 'content'");
                            }
                            if !current.contains(old) {
                                anyhow::bail!("patch for '{name}': old_string does not appear in {}", file.display());
                            }
                            let replace_all =
                                operation.get("replace_all").and_then(|v| v.as_bool()).unwrap_or(false);
                            if replace_all {
                                current.replace(old, new)
                            } else {
                                current.replacen(old, new, 1)
                            }
                        }
                    };
                    std::fs::write(&file, next).with_context(|| format!("write {}", file.display()))?;
                    format!("patched {}", file.display())
                }
                "write_file" => {
                    let dir = existing
                        .clone()
                        .with_context(|| format!("skill '{name}' not found under {}", root.display()))?;
                    let relative = operation
                        .get("file_path")
                        .and_then(|v| v.as_str())
                        .context("write_file needs 'file_path'")?;
                    let body = operation
                        .get("file_content")
                        .and_then(|v| v.as_str())
                        .context("write_file needs 'file_content'")?;
                    let file = dir.join(relative);
                    if let Some(parent) = file.parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    journal.remember(&file);
                    std::fs::write(&file, body).with_context(|| format!("write {}", file.display()))?;
                    format!("wrote {}", file.display())
                }
                "remove_file" => {
                    let dir = existing
                        .clone()
                        .with_context(|| format!("skill '{name}' not found under {}", root.display()))?;
                    let relative = operation
                        .get("file_path")
                        .and_then(|v| v.as_str())
                        .context("remove_file needs 'file_path'")?;
                    let file = dir.join(relative);
                    journal.remember(&file);
                    std::fs::remove_file(&file).with_context(|| format!("remove {}", file.display()))?;
                    format!("removed {}", file.display())
                }
                "delete" => {
                    let dir = existing
                        .with_context(|| format!("skill '{name}' not found under {}", root.display()))?;
                    if let Some(absorbed) = operation.get("absorbed_into").and_then(|v| v.as_str()) {
                        if find_skill(&root, absorbed).is_none() {
                            anyhow::bail!("delete '{name}': absorbed_into '{absorbed}' does not exist");
                        }
                    }
                    std::fs::remove_dir_all(&dir).with_context(|| format!("delete {}", dir.display()))?;
                    format!("deleted {}", dir.display())
                }
                other => anyhow::bail!("unknown action '{other}' (create, patch, write_file, remove_file, delete)"),
            };
            reports.push(report);
        }
        Ok(())
    })();

    if let Err(error) = applied {
        if journal.files.is_empty() && journal.dirs.is_empty() {
            return Err(error);
        }
        journal.rollback();
        return Err(error.context("skill_manage rolled back; no skill was changed"));
    }
    reports.push(format!("{} skills now installed in {}", crate::agent::load_skills(&root).len(), root.display()));
    Ok(reports.join("\n"))
}

async fn delegate_task(args: &Value, shared: &Shared) -> Result<String> {
    let tasks = args
        .get("tasks")
        .and_then(|v| v.as_array())
        .cloned()
        .context("delegate_task needs a 'tasks' array")?;
    if tasks.is_empty() {
        anyhow::bail!("delegate_task needs at least one task");
    }
    if tasks.len() > MAX_CHILDREN {
        anyhow::bail!(
            "{} tasks requested but at most {MAX_CHILDREN} children run per call; split the batch",
            tasks.len()
        );
    }

    // Each child runs on its own blocking thread with a current-thread runtime:
    // the child loop awaits itself through the tool registry, so it is not a
    // Send future, and a thread keeps its SQLite handle off the caller's worker.
    let mut handles = Vec::new();
    for (index, task) in tasks.iter().enumerate() {
        let goal = task.get("goal").and_then(|v| v.as_str()).unwrap_or_default().trim().to_string();
        if goal.is_empty() {
            anyhow::bail!("task {} has no 'goal'", index + 1);
        }
        let context = task.get("context").and_then(|v| v.as_str()).unwrap_or_default().to_string();
        let config = Arc::clone(&shared.config);
        let parent = shared.session_id.clone();
        handles.push(tokio::task::spawn_blocking(move || {
            let prompt = if context.trim().is_empty() {
                goal
            } else {
                format!("{goal}\n\nContext from the parent agent:\n{context}")
            };
            let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(runtime) => runtime,
                Err(error) => return (index, Err(format!("start child runtime: {error}"))),
            };
            let session = format!("{parent}-sub{}", index + 1);
            runtime.block_on(async move {
                let mut child = match crate::agent::Agent::new_child(config, session, crate::prompt::Platform::Web)
                {
                    Ok(child) => child,
                    Err(error) => return (index, Err(format!("{error:#}"))),
                };
                let mut sink = |_event: crate::agent::AgentEvent| {};
                match tokio::time::timeout(CHILD_TIMEOUT, child.run_turn(&prompt, &mut sink)).await {
                    Ok(Ok(answer)) => (index, Ok(answer)),
                    Ok(Err(error)) => (index, Err(format!("{error:#}"))),
                    Err(_) => (index, Err(format!("child gave up after {}s", CHILD_TIMEOUT.as_secs()))),
                }
            })
        }));
    }

    let mut results: Vec<(usize, std::result::Result<String, String>)> = Vec::new();
    for handle in handles {
        match handle.await {
            Ok(item) => results.push(item),
            Err(error) => results.push((usize::MAX, Err(format!("child task failed to run: {error}")))),
        }
    }
    results.sort_by_key(|(index, _)| *index);

    let mut out = String::new();
    for (index, result) in results {
        let label = if index == usize::MAX { "?".to_string() } else { (index + 1).to_string() };
        match result {
            Ok(answer) => {
                out.push_str(&format!("## Subagent {label} — finished\n"));
                out.push_str(if answer.trim().is_empty() { "(no summary)" } else { answer.trim() });
                out.push_str("\n\n");
            }
            Err(error) => out.push_str(&format!("## Subagent {label} — failed\n{error}\n\n")),
        }
    }
    out.push_str("Children ran in isolated contexts; only their summaries appear above.");
    Ok(out)
}

/// Parameters Hermes' schema documents but AXO does not implement. Refusing
/// them by name is the only honest answer: silently ignoring `deliver` would
/// promise a message that never arrives.
const CRON_UNSUPPORTED: &[(&str, &str)] = &[
    ("deliver", "delivery targets"),
    ("failure_deliver", "separate failure targets"),
    ("monitor", "change monitors"),
    ("pinned", "pinned models"),
    ("repeat", "run counts"),
    ("skills", "per-job skills"),
    ("script", "job scripts"),
    ("no_agent", "script-only jobs"),
    ("enabled_toolsets", "per-job toolsets"),
    ("context_from", "job chaining"),
    ("continuity", "output continuity"),
    ("catch_up", "catch-up runs"),
    ("attach_to_session", "attaching to a session"),
    ("workdir", "a job workdir"),
    ("jitter_seconds", "jitter"),
    ("wrap_response", "response wrapping"),
    ("timezone", "a per-job timezone"),
    ("paused_reason", "paused reasons"),
];

fn reject_unsupported_cron_args(args: &Value) -> Result<()> {
    for (key, what) in CRON_UNSUPPORTED {
        let Some(value) = args.get(*key) else { continue };
        let used = match value {
            Value::Null => false,
            Value::Bool(flag) => *flag,
            Value::String(text) => !text.trim().is_empty(),
            Value::Array(items) => !items.is_empty(),
            Value::Object(map) => !map.is_empty(),
            Value::Number(number) => number.as_f64().map(|n| n != 0.0).unwrap_or(false),
        };
        if used {
            anyhow::bail!("{what} ('{key}') are not supported by AXO AGENT yet; omit the field and say so in your reply");
        }
    }
    Ok(())
}

fn cron_jobs(shared: &Shared) -> Result<Vec<crate::cron::Job>> {
    let store = shared.store.lock().map_err(|_| anyhow::anyhow!("store busy"))?;
    Ok(crate::cron::load(&store))
}

fn cron_save(shared: &Shared, jobs: &[crate::cron::Job]) -> Result<()> {
    let store = shared.store.lock().map_err(|_| anyhow::anyhow!("store busy"))?;
    crate::cron::save(&store, jobs)
}

fn cron_job_list(jobs: &[crate::cron::Job], now: u64) -> String {
    if jobs.is_empty() {
        return "No scheduled jobs yet.".to_string();
    }
    let mut out = format!("{} scheduled job(s):\n", jobs.len());
    for job in jobs {
        out.push_str(&format!("- {}\n  prompt: {}\n", crate::cron::describe(job, now), crate::llm::snippet(&job.prompt, 160)));
    }
    out
}

/// Fire one job now. The turn runs on its own thread with its own runtime so
/// the caller's answer is not held open for minutes, and the result lands in
/// the job's `last_status` where `list` can see it.
fn cron_spawn(config: Arc<Config>, job: crate::cron::Job) {
    std::thread::spawn(move || {
        let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
            Ok(runtime) => runtime,
            Err(_) => return,
        };
        let database = config.database_path();
        let outcome = runtime.block_on(async {
            let session = format!("cron-{}", job.id);
            let mut agent = match crate::agent::Agent::new(Arc::clone(&config), session, crate::prompt::Platform::Cli)
            {
                Ok(agent) => agent,
                Err(error) => return Err(format!("{error:#}")),
            };
            let mut sink = |_event: crate::agent::AgentEvent| {};
            match agent.run_turn(&job.prompt, &mut sink).await {
                Ok(text) => Ok(text),
                Err(error) => Err(format!("{error:#}")),
            }
        });
        crate::cron::fire(&database, &job.id, outcome);
    });
}

fn cronjob_manage(args: &Value, shared: &Shared) -> Result<String> {
    let action = args.get("action").and_then(|v| v.as_str()).unwrap_or_default().trim().to_ascii_lowercase();
    if action.is_empty() {
        anyhow::bail!("action is required: create, list, update, pause, resume, remove, run");
    }
    reject_unsupported_cron_args(args)?;
    let now = crate::cron::now_secs();

    match action.as_str() {
        "create" => {
            let prompt = args.get("prompt").and_then(|v| v.as_str()).unwrap_or_default().trim().to_string();
            if prompt.is_empty() {
                anyhow::bail!("create needs a 'prompt': the job runs in a fresh session with no chat context");
            }
            let raw_schedule = args.get("schedule").and_then(|v| v.as_str()).unwrap_or_default();
            let schedule = crate::cron::parse_schedule(raw_schedule, now).map_err(anyhow::Error::msg)?;
            let name = args.get("name").and_then(|v| v.as_str()).unwrap_or_default();
            let paused = args.get("paused").and_then(|v| v.as_bool()).unwrap_or(false);
            let job = crate::cron::build(name, &prompt, schedule, now, !paused);
            let mut jobs = cron_jobs(shared)?;
            jobs.push(job.clone());
            cron_save(shared, &jobs)?;
            Ok(format!(
                "Created {}: {}\nIt fires {}.\nJobs run in a fresh session, so the prompt must stand on its own.",
                job.id,
                job.name,
                if job.is_once() { crate::cron::stamp(job.next_run) } else { format!("every {} minutes", job.every_minutes) }
            ))
        }
        "list" => Ok(cron_job_list(&cron_jobs(shared)?, now)),
        "update" => {
            let id = args.get("job_id").and_then(|v| v.as_str()).unwrap_or_default().trim().to_string();
            if id.is_empty() {
                anyhow::bail!("update needs a 'job_id'; call action='list' first");
            }
            let mut jobs = cron_jobs(shared)?;
            let job = jobs
                .iter_mut()
                .find(|job| job.id == id)
                .with_context(|| format!("no job with id '{id}'; call action='list' first"))?;
            if let Some(prompt) = args.get("prompt").and_then(|v| v.as_str()).map(str::trim).filter(|v| !v.is_empty()) {
                job.prompt = prompt.to_string();
            }
            if let Some(name) = args.get("name").and_then(|v| v.as_str()).map(str::trim).filter(|v| !v.is_empty()) {
                job.name = name.to_string();
            }
            if let Some(raw) = args.get("schedule").and_then(|v| v.as_str()).map(str::trim).filter(|v| !v.is_empty()) {
                match crate::cron::parse_schedule(raw, now).map_err(anyhow::Error::msg)? {
                    crate::cron::Schedule::Every { minutes } => {
                        job.every_minutes = minutes;
                        job.once_at = None;
                        job.next_run = now + minutes * 60;
                    }
                    crate::cron::Schedule::Once { at } => {
                        job.every_minutes = 0;
                        job.once_at = Some(at);
                        job.next_run = at;
                        job.enabled = true;
                    }
                }
            }
            let updated = job.clone();
            cron_save(shared, &jobs)?;
            Ok(format!("Updated {}\n{}", updated.id, crate::cron::describe(&updated, now)))
        }
        "pause" | "resume" => {
            let id = args.get("job_id").and_then(|v| v.as_str()).unwrap_or_default().trim().to_string();
            if id.is_empty() {
                anyhow::bail!("{action} needs a 'job_id'; call action='list' first");
            }
            let mut jobs = cron_jobs(shared)?;
            let job = jobs
                .iter_mut()
                .find(|job| job.id == id)
                .with_context(|| format!("no job with id '{id}'; call action='list' first"))?;
            if action == "pause" {
                job.enabled = false;
            } else {
                if job.is_once() && job.next_run == u64::MAX {
                    anyhow::bail!("{} already ran and cannot be resumed; create a new job", job.id);
                }
                job.enabled = true;
                if !job.is_once() && job.next_run <= now {
                    job.next_run = now + job.every_minutes.max(1) * 60;
                }
            }
            let updated = job.clone();
            cron_save(shared, &jobs)?;
            Ok(format!(
                "{} {}\n{}",
                if action == "pause" { "Paused" } else { "Resumed" },
                updated.id,
                crate::cron::describe(&updated, now)
            ))
        }
        "remove" => {
            let id = args.get("job_id").and_then(|v| v.as_str()).unwrap_or_default().trim().to_string();
            if id.is_empty() {
                anyhow::bail!("remove needs a 'job_id'; call action='list' first");
            }
            let mut jobs = cron_jobs(shared)?;
            let before = jobs.len();
            jobs.retain(|job| job.id != id);
            if jobs.len() == before {
                anyhow::bail!("no job with id '{id}'; call action='list' first");
            }
            cron_save(shared, &jobs)?;
            Ok(format!("Removed {id}. {} job(s) left.", jobs.len()))
        }
        "run" => {
            let id = args.get("job_id").and_then(|v| v.as_str()).unwrap_or_default().trim().to_string();
            if id.is_empty() {
                anyhow::bail!("run needs a 'job_id'; call action='list' first");
            }
            let job = cron_jobs(shared)?
                .into_iter()
                .find(|job| job.id == id)
                .with_context(|| format!("no job with id '{id}'; call action='list' first"))?;
            cron_spawn(Arc::clone(&shared.config), job.clone());
            Ok(format!(
                "Started {} now in the background. It writes its result to the job's last run; do not wait or poll for it.",
                job.id
            ))
        }
        "cancel" => Ok("Nothing to cancel: AXO runs a job to completion and keeps no live handle to stop.".to_string()),
        other => anyhow::bail!("unknown action '{other}'; use create, list, update, pause, resume, remove or run"),
    }
}

fn session_search(args: &Value, shared: &Shared) -> Result<String> {
    let query = args.get("query").and_then(|v| v.as_str()).unwrap_or_default().trim().to_string();
    let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(5) as usize;
    if query.is_empty() {
        let store = shared.store.lock().map_err(|_| anyhow::anyhow!("store busy"))?;
        let sessions = store.sessions()?;
        if sessions.is_empty() {
            return Ok("No sessions stored yet.".to_string());
        }
        let mut out = String::new();
        for session in sessions.iter().take(limit) {
            out.push_str(&format!(
                "- {} | {} messages | title: {}\n",
                session.id, session.messages, if session.title.is_empty() { "(untitled)" } else { &session.title }
            ));
        }
        return Ok(out);
    }
    let store = shared.store.lock().map_err(|_| anyhow::anyhow!("store busy"))?;
    let hits = store.search(&query, limit)?;
    if hits.is_empty() {
        return Ok(format!("No stored message matches {query:?}."));
    }
    let mut out = String::new();
    for (session_id, role, text) in hits {
        out.push_str(&format!("[{session_id}] {role}: {text}\n"));
    }
    Ok(out)
}

fn todo_list(args: &Value, shared: &Shared) -> Result<String> {
    let todos = args.get("todos").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let merge = args.get("merge").and_then(|v| v.as_bool()).unwrap_or(false);
    let key = format!("todos:{}", shared.session_id);
    let store = shared.store.lock().map_err(|_| anyhow::anyhow!("store busy"))?;
    let existing: Vec<Value> = store
        .kv_get(&key)?
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();
    let list: Vec<Value> = if merge {
        let mut merged = existing;
        for todo in todos {
            let id = todo.get("id").cloned();
            match id.and_then(|id| merged.iter().position(|item| item.get("id") == Some(&id))) {
                Some(position) => merged[position] = todo,
                None => merged.push(todo),
            }
        }
        merged
    } else {
        todos
    };
    store.kv_set(&key, &serde_json::to_string(&list)?)?;
    if list.is_empty() {
        return Ok("Todo list cleared.".to_string());
    }
    let mut out = String::new();
    for todo in &list {
        let status = todo.get("status").and_then(|v| v.as_str()).unwrap_or("pending");
        let mark = match status {
            "completed" => "[x]",
            "in_progress" => "[~]",
            "cancelled" => "[-]",
            _ => "[ ]",
        };
        out.push_str(&format!("{mark} {}\n", todo.get("content").and_then(|v| v.as_str()).unwrap_or("")));
    }
    Ok(out)
}

fn strip_html(html: &str) -> String {
    let scripts = regex::Regex::new(r"(?is)<(script|style)[^>]*>.*?</(script|style)>").unwrap();
    let tags = regex::Regex::new(r"(?is)<[^>]+>").unwrap();
    let spaces = regex::Regex::new(r"[ \t\r\f\v]+").unwrap();
    let blank = regex::Regex::new(r"\n{3,}").unwrap();
    let text = scripts.replace_all(html, " ");
    let text = tags.replace_all(&text, " ");
    let text = text
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ");
    let text = spaces.replace_all(&text, " ");
    blank.replace_all(&text, "\n\n").trim().to_string()
}

fn clamp(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    text.chars().take(limit).collect::<String>() + "\n…[truncated]"
}

fn urlencode(raw: &str) -> String {
    let mut out = String::new();
    for byte in raw.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            b' ' => out.push('+'),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registry() -> Registry {
        Registry::new(None)
    }

    #[test]
    fn every_schema_is_a_valid_openai_function() {
        let registry = registry();
        assert_eq!(registry.names().len(), SCHEMAS.len());
        for (index, schema) in registry.schemas().iter().enumerate() {
            assert_eq!(schema.get("type").and_then(|v| v.as_str()), Some("function"));
            let function = schema.get("function").expect("function object");
            let name = function.get("name").and_then(|v| v.as_str()).expect("schema name");
            assert_eq!(name, registry.names()[index]);
            let parameters = function.get("parameters").expect("parameters");
            assert_eq!(parameters.get("type").and_then(|v| v.as_str()), Some("object"), "{name} parameters type");
            assert!(parameters.get("properties").map(|p| p.is_object()).unwrap_or(false), "{name} properties");
            assert!(function.get("description").and_then(|v| v.as_str()).is_some(), "{name} description");
        }
    }

    #[test]
    fn advertised_schema_is_the_hermes_file_verbatim() {
        let registry = registry();
        for (index, (name, raw)) in SCHEMAS.iter().enumerate() {
            let expected: Value = serde_json::from_str(raw).unwrap();
            assert_eq!(registry.schemas()[index]["function"], expected, "{name} drifted from assets/tools/{name}.json");
        }
    }

    #[test]
    fn tool_filter_keeps_only_the_named_tools() {
        let registry = Registry::new(Some(&["terminal".to_string(), "memory".to_string()]));
        assert_eq!(registry.names(), ["terminal", "memory"]);
    }

    #[test]
    fn patch_falls_back_to_whitespace_insensitive_matching() {
        let dir = std::env::temp_dir().join(format!("axo-patch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("sample.txt");
        std::fs::write(&file, "alpha\n    beta\n").unwrap();
        let config = Arc::new(Config { workspace: dir.clone(), ..Config::default() });
        let shared = Shared {
            config,
            store: Arc::new(Mutex::new(Store::open_in_memory().unwrap())),
            memory: Arc::new(MemoryStore::new(dir.join("MEMORY.md"), dir.join("USER.md"))),
            http: crate::llm::http_client().unwrap(),
            session_id: "test".into(),
        };
        let args = serde_json::json!({"path": "sample.txt", "old_string": "beta", "new_string": "gamma"});
        let result = patch(&args, &shared).unwrap();
        assert!(result.contains("1 replacement"));
        assert!(std::fs::read_to_string(&file).unwrap().contains("gamma"));
        std::fs::remove_dir_all(&dir).ok();
    }

    fn skill_shared(dir: &Path) -> Shared {
        Shared {
            config: Arc::new(Config {
                workspace: dir.to_path_buf(),
                home: dir.join("home"),
                ..Config::default()
            }),
            store: Arc::new(Mutex::new(Store::open_in_memory().unwrap())),
            memory: Arc::new(MemoryStore::new(dir.join("MEMORY.md"), dir.join("USER.md"))),
            http: crate::llm::http_client().unwrap(),
            session_id: "test".into(),
        }
    }

    #[test]
    fn skill_manage_creates_patches_and_deletes_a_skill() {
        let dir = std::env::temp_dir().join(format!("axo-skill-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(dir.join("home/skills")).unwrap();
        let shared = skill_shared(&dir);

        let create = serde_json::json!({"operations": [{
            "name": "wa-nota",
            "action": "create",
            "category": "devops",
            "content": "---\nname: wa-nota\ndescription: Use when sending a nota over WhatsApp.\n---\n\n# Nota\n"
        }]});
        let report = skill_manage(&create, &shared).unwrap();
        assert!(report.contains("created devops/wa-nota/SKILL.md"), "{report}");
        let file = dir.join("home/skills/devops/wa-nota/SKILL.md");
        assert!(file.exists());

        let patch = serde_json::json!({"operations": [{
            "name": "wa-nota", "action": "patch",
            "old_string": "# Nota", "new_string": "# Nota WhatsApp"
        }]});
        skill_manage(&patch, &shared).unwrap();
        assert!(std::fs::read_to_string(&file).unwrap().contains("# Nota WhatsApp"));

        let delete = serde_json::json!({"operations": [{"name": "wa-nota", "action": "delete"}]});
        skill_manage(&delete, &shared).unwrap();
        assert!(!file.exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn skill_manage_rolls_the_batch_back_when_one_operation_fails() {
        let dir = std::env::temp_dir().join(format!("axo-skill-rb-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(dir.join("home/skills")).unwrap();
        let shared = skill_shared(&dir);

        let batch = serde_json::json!({"operations": [
            {"name": "first", "action": "create", "content": "---\nname: first\n---\n"},
            {"name": "second", "action": "patch", "old_string": "x", "new_string": "y"}
        ]});
        let error = skill_manage(&batch, &shared).unwrap_err().to_string();
        assert!(error.contains("rolled back"), "{error}");
        assert!(!dir.join("home/skills/first").exists(), "the first create must be undone");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn skill_manage_rejects_names_hermes_would_reject() {
        let dir = std::env::temp_dir().join(format!("axo-skill-name-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(dir.join("home/skills")).unwrap();
        let shared = skill_shared(&dir);
        let bad = serde_json::json!({"operations": [{"name": "Bad Name", "action": "create", "content": "x"}]});
        let error = skill_manage(&bad, &shared).unwrap_err().to_string();
        assert!(error.contains("not a valid skill name"), "{error}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn children_lose_delegation_memory_and_todo() {
        let config = Arc::new(Config::default());
        let child = crate::agent::Agent::new_child(config, "parent-sub1", crate::prompt::Platform::Web).unwrap();
        let names = child.registry.names();
        for blocked in CHILD_BLOCKED_TOOLS {
            assert!(!names.iter().any(|name| name == blocked), "{blocked} must not reach a child");
        }
        assert!(names.iter().any(|name| name == "terminal"));
    }

    #[test]
    fn read_file_numbers_lines_and_paginates() {
        let dir = std::env::temp_dir().join(format!("axo-read-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("f.txt"), "one\ntwo\nthree\n").unwrap();
        let config = Arc::new(Config { workspace: dir.clone(), ..Config::default() });
        let shared = Shared {
            config,
            store: Arc::new(Mutex::new(Store::open_in_memory().unwrap())),
            memory: Arc::new(MemoryStore::new(dir.join("MEMORY.md"), dir.join("USER.md"))),
            http: crate::llm::http_client().unwrap(),
            session_id: "test".into(),
        };
        let out = read_file(&serde_json::json!({"path": "f.txt", "offset": 2, "limit": 1}), &shared).unwrap();
        assert!(out.contains("     2|two"));
        assert!(out.contains("more lines"));
        std::fs::remove_dir_all(&dir).ok();
    }

    fn cron_shared(dir: &Path) -> Shared {
        let home = dir.join("home");
        std::fs::create_dir_all(&home).unwrap();
        let config = Config { workspace: dir.to_path_buf(), home: home.clone(), ..Config::default() };
        let store = Store::open(&config.database_path()).unwrap();
        Shared {
            config: Arc::new(config),
            store: Arc::new(Mutex::new(store)),
            memory: Arc::new(MemoryStore::new(dir.join("MEMORY.md"), dir.join("USER.md"))),
            http: crate::llm::http_client().unwrap(),
            session_id: "test".into(),
        }
    }

    fn cron_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("axo-cron-{tag}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn cronjob_manage_creates_pauses_resumes_and_removes() {
        let dir = cron_dir("lifecycle");
        let shared = cron_shared(&dir);

        let created = cronjob_manage(
            &serde_json::json!({"action": "create", "schedule": "every 2h", "prompt": "ringkas agenda hari ini", "name": "Agenda"}),
            &shared,
        )
        .unwrap();
        assert!(created.contains("every 120 minutes"), "{created}");

        let jobs = crate::cron::load(&shared.store.lock().unwrap());
        assert_eq!(jobs.len(), 1);
        let id = jobs[0].id.clone();
        assert_eq!(jobs[0].every_minutes, 120);
        assert!(jobs[0].enabled);

        let listed = cronjob_manage(&serde_json::json!({"action": "list"}), &shared).unwrap();
        assert!(listed.contains(&id) && listed.contains("ringkas agenda"), "{listed}");

        let paused = cronjob_manage(&serde_json::json!({"action": "pause", "job_id": id}), &shared).unwrap();
        assert!(paused.starts_with("Paused"), "{paused}");
        assert!(!crate::cron::load(&shared.store.lock().unwrap())[0].enabled);

        let resumed = cronjob_manage(&serde_json::json!({"action": "resume", "job_id": id}), &shared).unwrap();
        assert!(resumed.starts_with("Resumed"), "{resumed}");
        assert!(crate::cron::load(&shared.store.lock().unwrap())[0].enabled);

        let removed = cronjob_manage(&serde_json::json!({"action": "remove", "job_id": id}), &shared).unwrap();
        assert!(removed.contains("Removed"), "{removed}");
        assert!(crate::cron::load(&shared.store.lock().unwrap()).is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn cronjob_manage_fires_a_job_and_records_what_happened() {
        let dir = cron_dir("fire");
        let shared = cron_shared(&dir);
        cronjob_manage(
            &serde_json::json!({"action": "create", "schedule": "in 30m", "prompt": "ingatkan minum air"}),
            &shared,
        )
        .unwrap();
        let job = crate::cron::load(&shared.store.lock().unwrap()).remove(0);
        assert!(job.is_once(), "an 'in 30m' job must be a one-shot");

        let started = cronjob_manage(&serde_json::json!({"action": "run", "job_id": job.id}), &shared).unwrap();
        assert!(started.contains("background"), "{started}");

        // The background thread calls this after its turn; exercise the same path.
        let fired = crate::cron::fire(&shared.config.database_path(), &job.id, Ok("selesai".to_string())).unwrap();
        assert_eq!(fired.last_status.as_deref(), Some("ok"));
        assert_eq!(fired.runs, 1);
        assert!(!fired.enabled, "a one-shot completes after it fires");
        assert_eq!(fired.last_output.as_deref(), Some("selesai"));

        let listed = cronjob_manage(&serde_json::json!({"action": "list"}), &shared).unwrap();
        assert!(listed.contains("last run ok"), "{listed}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn cronjob_manage_refuses_schedules_and_fields_it_cannot_honour() {
        let dir = cron_dir("refuse");
        let shared = cron_shared(&dir);

        let cron_syntax = cronjob_manage(
            &serde_json::json!({"action": "create", "schedule": "0 9 * * *", "prompt": "pagi"}),
            &shared,
        )
        .unwrap_err()
        .to_string();
        assert!(cron_syntax.contains("cron syntax"), "{cron_syntax}");
        assert!(cron_syntax.contains("'30m'"), "the error must name a working form: {cron_syntax}");

        let weekday = cronjob_manage(
            &serde_json::json!({"action": "create", "schedule": "every monday 9am", "prompt": "pagi"}),
            &shared,
        )
        .unwrap_err()
        .to_string();
        assert!(weekday.contains("not supported"), "{weekday}");

        let deliver = cronjob_manage(
            &serde_json::json!({"action": "create", "schedule": "30m", "prompt": "pagi", "deliver": "telegram:1:2"}),
            &shared,
        )
        .unwrap_err()
        .to_string();
        assert!(deliver.contains("delivery targets"), "{deliver}");

        let missing = cronjob_manage(&serde_json::json!({"action": "pause", "job_id": "job-nope"}), &shared)
            .unwrap_err()
            .to_string();
        assert!(missing.contains("call action='list' first"), "{missing}");
        assert!(crate::cron::load(&shared.store.lock().unwrap()).is_empty(), "a refused create must store nothing");
        std::fs::remove_dir_all(&dir).ok();
    }
}
