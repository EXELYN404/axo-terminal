//! The tool contract, embedded at compile time.
//!
//! `spec/axo-contract.json` is a frozen fixture extracted from the upstream
//! Hermes Agent registry by `scripts/upstream/extract_contract.py`, so the
//! schemas below are the exact bytes the model was tuned against. Nothing here
//! may be hand-edited: regenerate the JSON and diff it instead.
//!
//! Upstream brand names are rewritten at load time by [`rebrand`], so the
//! fixture stays byte-identical to what the extractor produced while the model
//! and the screen only ever see AXO.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

const CONTRACT_JSON: &str = include_str!("../../../spec/axo-contract.json");

/// Upstream names a user or the model could otherwise read, longest first so
/// "Hermes Agent" never degrades into "AXO Agent".
const RENAMES: &[(&str, &str)] = &[
    ("hermes-agent", "axo-terminal"),
    ("hermes_tools", "axo_tools"),
    ("~/.hermes", "~/.axo"),
    ("HERMES_", "AXO_"),
    ("Hermes's", "AXO's"),
    ("Hermes Agent", "AXO AGENT"),
    ("Hermes", "AXO"),
    ("hermes", "axo"),
    ("built by Nous Research.", "a terminal agent."),
];

/// Rewrites every upstream name in one string. Idempotent.
pub fn rebrand(text: &str) -> String {
    let mut out = text.to_string();
    for (from, to) in RENAMES {
        if out.contains(from) {
            out = out.replace(from, to);
        }
    }
    out
}

fn rebrand_value(value: &mut Value) {
    match value {
        Value::String(text) => *text = rebrand(text),
        Value::Array(items) => items.iter_mut().for_each(rebrand_value),
        Value::Object(map) => map.values_mut().for_each(rebrand_value),
        _ => {}
    }
}

/// Replaces the upstream help block, which describes settings and panes this
/// build does not have.
const HELP_GUIDANCE: &str = "When the user asks what you can do, answer from what this build actually supports: the tools listed above, saved conversations, the memory files and the skills index. Do not describe settings, panes or screens you cannot see.";

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Upstream {
    pub repo: String,
    pub commit: Option<String>,
    pub license: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ToolContract {
    pub name: String,
    pub toolset: String,
    #[serde(default)]
    pub emoji: Option<String>,
    #[serde(default)]
    pub max_result_size_chars: Option<u64>,
    #[serde(default)]
    pub description: String,
    /// The `parameters` JSON Schema, byte-identical to upstream.
    pub parameters: Value,
    #[serde(default)]
    pub schema_extra: Map<String, Value>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Contract {
    pub upstream: Upstream,
    pub toolsets: Vec<String>,
    pub tool_count: usize,
    pub tools: Vec<ToolContract>,
    pub prompts: BTreeMap<String, String>,
}

static CONTRACT: OnceLock<Contract> = OnceLock::new();

/// The parsed contract. Panics only if the embedded JSON is malformed, which a
/// unit test catches long before a release build.
pub fn contract() -> &'static Contract {
    CONTRACT.get_or_init(|| {
        let mut parsed: Contract =
            serde_json::from_str(CONTRACT_JSON).expect("embedded axo-contract.json is valid");
        for tool in &mut parsed.tools {
            tool.description = rebrand(&tool.description);
            rebrand_value(&mut tool.parameters);
            let mut extra = Value::Object(std::mem::take(&mut tool.schema_extra));
            rebrand_value(&mut extra);
            tool.schema_extra = extra.as_object().cloned().unwrap_or_default();
        }
        parsed.prompts = std::mem::take(&mut parsed.prompts)
            .into_iter()
            .map(|(key, value)| (rebrand(&key), rebrand(&value)))
            .collect();
        parsed
            .prompts
            .insert("AXO_AGENT_HELP_GUIDANCE".into(), HELP_GUIDANCE.into());
        parsed
    })
}

pub fn tools() -> &'static [ToolContract] {
    &contract().tools
}

pub fn tool(name: &str) -> Option<&'static ToolContract> {
    tools().iter().find(|t| t.name == name)
}

pub fn prompt(name: &str) -> Option<&'static str> {
    contract().prompts.get(name).map(String::as_str)
}

/// The `tools` payload for a chat-completions request: exactly upstream's shape,
/// `{"type": "function", "function": {"name", "description", "parameters"}}`.
pub fn tools_payload(names: &[&str]) -> Vec<Value> {
    tools()
        .iter()
        .filter(|t| names.is_empty() || names.contains(&t.name.as_str()))
        .map(|t| {
            let mut function = Map::new();
            function.insert("name".into(), json!(t.name));
            function.insert("description".into(), json!(t.description));
            function.insert("parameters".into(), t.parameters.clone());
            for (k, v) in &t.schema_extra {
                function.insert(k.clone(), v.clone());
            }
            json!({ "type": "function", "function": function })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carries_every_upstream_tool() {
        assert_eq!(contract().tool_count, tools().len());
        assert_eq!(tools().len(), 60, "upstream registers 60 builtin tools");
    }

    #[test]
    fn tool_schemas_are_object_schemas() {
        for t in tools() {
            assert_eq!(
                t.parameters.get("type").and_then(Value::as_str),
                Some("object"),
                "{} must describe an object",
                t.name
            );
            assert!(!t.description.is_empty(), "{} has no description", t.name);
        }
    }

    #[test]
    fn terminal_contract_is_untouched() {
        let terminal = tool("terminal").expect("terminal tool");
        assert_eq!(terminal.toolset, "terminal");
        assert_eq!(
            terminal.parameters.get("required"),
            Some(&json!(["command"]))
        );
        let props = terminal.parameters["properties"].as_object().unwrap();
        for key in [
            "command",
            "background",
            "timeout",
            "workdir",
            "pty",
            "notify",
            "heartbeat",
            "persist_on_release",
        ] {
            assert!(props.contains_key(key), "terminal lost its {key} parameter");
        }
    }

    #[test]
    fn core_toolsets_are_present() {
        for name in [
            "terminal",
            "read_file",
            "write_file",
            "patch",
            "search_files",
            "web_search",
            "memory",
            "skills_list",
        ] {
            assert!(tool(name).is_some(), "missing core tool {name}");
        }
    }

    #[test]
    fn prompts_keep_the_reasoning_text() {
        let identity = prompt("DEFAULT_AGENT_IDENTITY").expect("identity prompt");
        // Only the agent's name is rebranded; the behavioural spec stays.
        assert!(identity.contains("Depth is earned"));
        assert!(identity.contains("no narrating tool calls the user can see"));
        let memory = prompt("MEMORY_GUIDANCE").expect("memory guidance");
        assert!(memory.contains("Memory is the narrow exception"));
        assert!(prompt("SKILLS_GUIDANCE").unwrap().contains("skill_manage"));
    }

    #[test]
    fn no_upstream_brand_reaches_the_model() {
        for t in tools() {
            let blob = json!({
                "description": t.description,
                "parameters": t.parameters,
                "extra": t.schema_extra,
            })
            .to_string()
            .to_lowercase();
            assert!(!blob.contains("hermes"), "{} still leaks upstream", t.name);
        }
        for (key, value) in &contract().prompts {
            assert!(!key.to_lowercase().contains("hermes"), "prompt key {key}");
            assert!(!value.to_lowercase().contains("hermes"), "prompt {key}");
            assert!(
                !value.contains("Nous Research"),
                "prompt {key} still credits upstream"
            );
        }
    }

    #[test]
    fn rebrand_is_idempotent() {
        let once = rebrand("Hermes Agent runs ~/.hermes with HERMES_KANBAN_DB.");
        assert_eq!(once, "AXO AGENT runs ~/.axo with AXO_KANBAN_DB.");
        assert_eq!(rebrand(&once), once);
    }

    #[test]
    fn payload_matches_openai_shape() {
        let payload = tools_payload(&["terminal"]);
        assert_eq!(payload.len(), 1);
        assert_eq!(payload[0]["type"], json!("function"));
        assert_eq!(payload[0]["function"]["name"], json!("terminal"));
        assert!(payload[0]["function"]["parameters"]["properties"]["command"].is_object());
    }
}
