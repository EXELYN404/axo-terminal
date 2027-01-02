//! System-prompt assembly.
//!
//! Mirrors Hermes' three-tier build (see agent/system_prompt.py):
//! `stable` (identity, tool-aware guidance, model guidance) → `context`
//! (project context files, platform hint) → `volatile` (skills index, memory
//! snapshots, session line, runtime environment). The runtime environment
//! block always ends the prompt, so a cached prefix stays valid for the day.

use crate::config::Config;
use crate::memory::{MemoryStore, Target};
use crate::prompt_text as text;

pub struct PromptInputs<'a> {
    pub config: &'a Config,
    pub memory: &'a MemoryStore,
    pub tool_names: Vec<String>,
    pub model: &'a str,
    pub provider: &'a str,
    pub session_id: &'a str,
    pub platform: Platform,
    pub skills: Vec<SkillRow>,
    pub summary: Option<&'a str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Cli,
    Tui,
    Web,
}

impl Platform {
    pub fn key(self) -> &'static str {
        match self {
            Platform::Cli => "cli",
            Platform::Tui => "tui",
            Platform::Web => "web",
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Platform::Cli => text::PLATFORM_HINT_CLI,
            Platform::Tui => text::PLATFORM_HINT_TUI,
            Platform::Web => text::PLATFORM_HINT_WEB,
        }
    }
}

#[derive(Clone, Debug)]
#[derive(serde::Serialize)]
pub struct SkillRow {
    pub name: String,
    pub description: String,
    pub category: Option<String>,
}

pub fn build(inputs: &PromptInputs<'_>) -> String {
    let has = |name: &str| inputs.tool_names.iter().any(|tool| tool == name);
    let mut stable: Vec<String> = Vec::new();
    let mut context: Vec<String> = Vec::new();
    let mut volatile: Vec<String> = Vec::new();

    // --- stable tier -------------------------------------------------------
    stable.push(identity(inputs.config));
    if let Some(guidance) = tool_guidance(inputs, has) {
        stable.push(guidance);
    }
    if !inputs.tool_names.is_empty() {
        stable.push(text::TASK_COMPLETION_GUIDANCE.to_string());
        stable.push(text::PARALLEL_TOOL_CALL_GUIDANCE.to_string());
    }
    stable.push(text::FOLLOW_THROUGH_GUIDANCE.to_string());
    if is_gpt_family(inputs.model) {
        stable.push(text::GPT_REPLY_GUIDANCE.to_string());
    }
    stable.push(inputs.platform.hint().to_string());

    // --- context tier ------------------------------------------------------
    if let Some(project) = project_context(inputs.config) {
        context.push(project);
    }

    // --- volatile tier -----------------------------------------------------
    if let Some(index) = skills_index(&inputs.skills, has("skill_manage")) {
        volatile.push(index);
    }
    if let Some(snapshot) = inputs.memory.snapshot(Target::Memory) {
        volatile.push(snapshot);
    }
    if let Some(snapshot) = inputs.memory.snapshot(Target::User) {
        volatile.push(snapshot);
    }
    if let Some(summary) = inputs.summary.filter(|s| !s.trim().is_empty()) {
        volatile.push(format!(
            "# Compacted history\nEarlier turns of this session were summarized to stay inside the context window. Treat this as established context:\n\n{}",
            summary.trim()
        ));
    }
    volatile.push(session_line(inputs));
    volatile.push(runtime_block(inputs.config, inputs.model, inputs.provider));

    let mut prompt = Vec::new();
    prompt.extend(stable);
    prompt.extend(context);
    prompt.extend(volatile);
    prompt.join("\n\n")
}

fn identity(config: &Config) -> String {
    let soul = config.home.join("SOUL.md");
    match std::fs::read_to_string(&soul) {
        Ok(content) if !content.trim().is_empty() => content.trim().to_string(),
        _ => text::IDENTITY.to_string(),
    }
}

fn tool_guidance(inputs: &PromptInputs<'_>, has: impl Fn(&str) -> bool) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    if has("memory") {
        parts.push(text::memory_guidance(has("skill_manage")));
    }
    if has("session_search") {
        parts.push(text::SESSION_SEARCH_GUIDANCE.to_string());
    }
    if has("skill_manage") {
        parts.push(text::SKILLS_GUIDANCE.to_string());
    }
    let _ = inputs;
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" "))
    }
}

fn is_gpt_family(model: &str) -> bool {
    let model = model.to_ascii_lowercase();
    model.contains("gpt") || model.contains("codex")
}

/// First matching project context file wins, exactly like Hermes.
fn project_context(config: &Config) -> Option<String> {
    let workspace = &config.workspace;
    let candidates = [".axo.md", "AXO.md", "AGENTS.md", "CLAUDE.md", ".cursorrules"];
    for name in candidates {
        let path = workspace.join(name);
        if let Ok(content) = std::fs::read_to_string(&path) {
            let trimmed = content.trim();
            if trimmed.is_empty() {
                continue;
            }
            return Some(format!(
                "# Project Context\n\nThe following project context files have been loaded and should be followed:\n\n## {name}\n{trimmed}"
            ));
        }
    }
    None
}

fn skills_index(skills: &[SkillRow], skill_manage_available: bool) -> Option<String> {
    if skills.is_empty() {
        return None;
    }
    let mut lines: Vec<String> = Vec::new();
    let mut current: Option<String> = None;
    for skill in skills {
        let category = skill.category.clone().unwrap_or_else(|| "general".to_string());
        if current.as_deref() != Some(category.as_str()) {
            lines.push(format!("  {category}:"));
            current = Some(category);
        }
        lines.push(format!("    - {}: {}", skill.name, skill.description));
    }
    let repair = if skill_manage_available {
        "If a skill has issues, fix it with skill_manage(action='patch').\n"
    } else {
        ""
    };
    Some(format!(
        "## Skills\nBefore replying, scan the skills below. If a skill matches or is even partially relevant to your \
task, you MUST load it with skill_view(name) and follow its instructions. Err on the side of loading — it is always \
better to have context you don't need than to miss critical steps, pitfalls, or established workflows. Skills \
contain specialized knowledge — API endpoints, tool-specific commands, and proven workflows that outperform \
general-purpose approaches. Load the skill even if you think you could handle the task with basic tools like \
terminal, read_file. Skills also encode the user's preferred approach, conventions, and quality standards for \
tasks like code review, planning, and testing — load them even for tasks you already know how to do, because the \
skill defines how it should be done here.\n{repair}After difficult/iterative tasks, offer to save as a skill. If a \
skill you loaded was missing steps, had wrong commands, or needed pitfalls you discovered, update it before \
finishing.\n\n<available_skills>\n{}\n</available_skills>\n\nOnly proceed without loading a skill if genuinely none \
are relevant to the task.",
        lines.join("\n")
    ))
}

fn session_line(inputs: &PromptInputs<'_>) -> String {
    let now = chrono::Local::now();
    let offset = now.format("%z").to_string();
    let zone = if offset.len() == 5 {
        format!("{}, UTC{}:{}", now.format("%Z"), &offset[..3], &offset[3..])
    } else {
        now.format("%Z").to_string()
    };
    format!(
        "Conversation started: {}{}\nSession ID: {}\nModel: {}\nProvider: {}\nPlatform: {}",
        now.format("%A, %B %d, %Y"),
        if zone.is_empty() { String::new() } else { format!(" ({zone})") },
        inputs.session_id,
        inputs.model,
        inputs.provider,
        inputs.platform.key()
    )
}

fn runtime_block(config: &Config, model: &str, provider: &str) -> String {
    format!(
        "# AXO runtime environment\nHost: {}\nHome: {}\nCurrent working directory: {}\nModel: {}\nProvider: {}",
        host_name(),
        config.home_display(),
        config.workspace_display(),
        model,
        provider
    )
}

fn host_name() -> String {
    std::fs::read_to_string("/proc/sys/kernel/hostname")
        .map(|value| value.trim().to_string())
        .unwrap_or_else(|_| "unknown".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs<'a>(config: &'a Config, memory: &'a MemoryStore, tools: Vec<String>) -> PromptInputs<'a> {
        PromptInputs {
            config,
            memory,
            tool_names: tools,
            model: "gpt-oss-120b",
            provider: "axollm",
            session_id: "test-session",
            platform: Platform::Web,
            skills: Vec::new(),
            summary: None,
        }
    }

    #[test]
    fn prompt_starts_with_the_hermes_identity_and_ends_with_the_runtime_block() {
        let config = Config::default();
        let memory = MemoryStore::new("/nonexistent/MEMORY.md", "/nonexistent/USER.md");
        let tools = vec!["terminal".to_string(), "memory".to_string(), "session_search".to_string()];
        let prompt = build(&inputs(&config, &memory, tools));
        assert!(prompt.starts_with(text::IDENTITY));
        assert!(prompt.trim_end().ends_with(&format!("Provider: axollm")));
        assert!(prompt.contains(text::SESSION_SEARCH_GUIDANCE));
        assert!(prompt.contains("Current working directory:"));
        assert!(prompt.contains("Platform: web"));
    }

    #[test]
    fn guidance_blocks_are_gated_on_their_tools() {
        let config = Config::default();
        let memory = MemoryStore::new("/nonexistent/MEMORY.md", "/nonexistent/USER.md");
        let without = build(&inputs(&config, &memory, vec!["terminal".to_string()]));
        assert!(!without.contains(text::SESSION_SEARCH_GUIDANCE));
        assert!(!without.contains("You have persistent memory"));
        let with = build(&inputs(&config, &memory, vec!["memory".to_string(), "session_search".to_string()]));
        assert!(with.contains("You have persistent memory"));
        assert!(with.contains(text::SESSION_SEARCH_GUIDANCE));
    }

    #[test]
    fn skills_index_lists_skills_under_their_category() {
        let config = Config::default();
        let memory = MemoryStore::new("/nonexistent/MEMORY.md", "/nonexistent/USER.md");
        let mut base = inputs(&config, &memory, vec!["skill_view".to_string()]);
        base.skills = vec![SkillRow {
            name: "code-review".into(),
            description: "Structured review".into(),
            category: Some("software-development".into()),
        }];
        let prompt = build(&base);
        assert!(prompt.contains("<available_skills>\n  software-development:\n    - code-review: Structured review"));
    }
}
