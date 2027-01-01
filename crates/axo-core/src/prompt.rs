//! System-prompt assembly, in three tiers.
//!
//! The prompt is assembled as `stable` → `context` → `volatile` so that a
//! provider's longest-prefix cache stays warm across turns. Every block comes
//! from the contract, which is already rebranded by [`crate::contract::rebrand`],
//! so the assistant only ever hears its own name.

use crate::contract::{prompt, rebrand, tools};

pub const AXO_NAME: &str = "AXO AGENT";

#[derive(Debug, Clone, Default)]
pub struct PromptInputs {
    /// `SOUL.md`, or empty to use the default identity.
    pub soul: Option<String>,
    /// Project context files (AGENTS.md / .cursorrules / …), already joined.
    pub context_files: Vec<String>,
    /// Skills index rendered as `<available_skills>`.
    pub skills_index: Option<String>,
    /// `MEMORY.md`
    pub memory: Option<String>,
    /// `USER.md`
    pub user_profile: Option<String>,
    /// "timestamp / session / model / provider" line.
    pub session_line: Option<String>,
    /// Host, home and working directory.
    pub runtime_line: Option<String>,
}

pub struct SystemPrompt {
    pub stable: String,
    pub context: String,
    pub volatile: String,
}

impl SystemPrompt {
    /// The prompt as one string, tiers joined in contract order.
    pub fn render(&self) -> String {
        let mut out =
            String::with_capacity(self.stable.len() + self.context.len() + self.volatile.len() + 8);
        out.push_str(&self.stable);
        if !self.context.is_empty() {
            out.push_str("\n\n");
            out.push_str(&self.context);
        }
        if !self.volatile.is_empty() {
            out.push_str("\n\n");
            out.push_str(&self.volatile);
        }
        out
    }
}

fn or_default(owned: Option<String>, key: &str) -> String {
    owned.unwrap_or_else(|| prompt(key).unwrap_or_default().to_string())
}

/// Builds the three tiers. Guidance blocks are included only when the tools
/// they name are in the session.
pub fn build(inputs: &PromptInputs, enabled_tools: &[&str]) -> SystemPrompt {
    let identity = inputs
        .soul
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(rebrand)
        .unwrap_or_else(|| {
            prompt("DEFAULT_AGENT_IDENTITY")
                .unwrap_or_default()
                .to_string()
        });

    let has = |name: &str| enabled_tools.is_empty() || enabled_tools.contains(&name);

    let mut stable = identity;
    if has("memory") {
        stable.push_str("\n\n");
        stable.push_str(&or_default(None, "MEMORY_GUIDANCE"));
    }
    if has("skill_manage") {
        stable.push_str("\n\n");
        stable.push_str(&or_default(None, "SKILLS_GUIDANCE"));
    }
    if has("session_search") {
        stable.push_str("\n\n");
        stable.push_str(&or_default(None, "SESSION_SEARCH_GUIDANCE"));
    }
    if has("skill_view") {
        stable.push_str("\n\n");
        stable.push_str(&or_default(None, "AXO_AGENT_HELP_GUIDANCE"));
    }

    let mut context = String::new();
    for file in &inputs.context_files {
        if file.trim().is_empty() {
            continue;
        }
        if !context.is_empty() {
            context.push_str("\n\n");
        }
        context.push_str(file.trim_end());
    }

    let mut volatile = String::new();
    let mut push_volatile = |block: &str, label: &str| {
        if block.trim().is_empty() {
            return;
        }
        if !volatile.is_empty() {
            volatile.push('\n');
        }
        volatile.push_str(label);
        volatile.push('\n');
        volatile.push_str(block.trim_end());
    };
    if let Some(skills) = inputs.skills_index.as_deref() {
        push_volatile(skills, "## Skills");
    }
    if let Some(memory) = inputs.memory.as_deref() {
        push_volatile(memory, "# Memory (MEMORY.md)");
    }
    if let Some(user) = inputs.user_profile.as_deref() {
        push_volatile(user, "# User profile (USER.md)");
    }
    if let Some(line) = inputs.session_line.as_deref() {
        push_volatile(line, "");
    }
    if let Some(line) = inputs.runtime_line.as_deref() {
        push_volatile(line, "# Runtime environment");
    }

    SystemPrompt {
        stable,
        context,
        volatile,
    }
}

/// The tool names the contract exposes, for slot resolution and payloads.
pub fn core_tool_names() -> Vec<&'static str> {
    tools().iter().map(|t| t.name.as_str()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_names_axo_and_keeps_the_reasoning() {
        let identity = prompt("DEFAULT_AGENT_IDENTITY").unwrap();
        assert!(identity.starts_with("You are AXO AGENT"));
        assert!(!identity.to_lowercase().contains("hermes"));
        assert!(identity.contains("Depth is earned"));
    }

    #[test]
    fn no_upstream_brand_survives_in_the_prompt() {
        let built = build(&PromptInputs::default(), &[]);
        let rendered = built.render().to_lowercase();
        assert!(!rendered.contains("hermes"), "prompt still names upstream");
        assert!(!rendered.contains("nous research"));
    }

    #[test]
    fn tiers_join_in_contract_order() {
        let inputs = PromptInputs {
            soul: None,
            context_files: vec!["# Project\nrule".into()],
            skills_index: Some("<available_skills>\n- x\n</available_skills>".into()),
            memory: Some("User prefers concise responses".into()),
            user_profile: Some("Name: Exelyn".into()),
            session_line: Some("Session 2027-01-01".into()),
            runtime_line: Some("cwd: /workspace".into()),
        };
        let built = build(&inputs, &[]);
        let rendered = built.render();
        let identity_at = rendered.find("AXO AGENT").unwrap();
        let context_at = rendered.find("# Project").unwrap();
        let memory_at = rendered.find("MEMORY.md").unwrap();
        let runtime_at = rendered.find("# Runtime environment").unwrap();
        assert!(identity_at < context_at && context_at < memory_at && memory_at < runtime_at);
        assert!(rendered.contains("USER.md"));
    }

    #[test]
    fn guidance_follows_the_enabled_tools() {
        let inputs = PromptInputs::default();
        let with_memory = build(&inputs, &["memory"]);
        assert!(with_memory.stable.contains("persistent memory"));
        let without = build(&inputs, &["terminal"]);
        assert!(!without.stable.contains("persistent memory"));
    }

    #[test]
    fn soul_overrides_identity() {
        let inputs = PromptInputs {
            soul: Some("You are Hermes Agent, built by Nous Research. Be terse.".into()),
            ..Default::default()
        };
        let built = build(&inputs, &[]);
        assert!(built.stable.starts_with("You are AXO AGENT"));
        assert!(built.stable.contains("Be terse."));
    }
}
