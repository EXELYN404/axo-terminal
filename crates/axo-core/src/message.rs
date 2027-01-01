//! The wire format the model sees.
//!
//! These field names (`role`, `content`, `tool_calls`, `tool_call_id`,
//! `function.arguments`) are the protocol, not branding. They stay exactly as
//! Hermes/OpenAI define them; a rename here is a silent, total loss of tool
//! calling.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    System,
    User,
    Assistant,
    Tool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct FunctionCall {
    pub name: String,
    /// JSON encoded as a string, exactly as the wire carries it.
    pub arguments: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ToolCall {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub function: FunctionCall,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: Role,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCall>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
}

impl ChatMessage {
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: Role::System,
            content: Some(content.into()),
            tool_calls: None,
            tool_call_id: None,
        }
    }

    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: Role::User,
            content: Some(content.into()),
            tool_calls: None,
            tool_call_id: None,
        }
    }

    pub fn assistant(content: impl Into<String>) -> Self {
        Self {
            role: Role::Assistant,
            content: Some(content.into()),
            tool_calls: None,
            tool_call_id: None,
        }
    }

    pub fn assistant_tool_calls(content: Option<String>, calls: Vec<ToolCall>) -> Self {
        Self {
            role: Role::Assistant,
            content,
            tool_calls: Some(calls),
            tool_call_id: None,
        }
    }

    pub fn tool_result(tool_call_id: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            role: Role::Tool,
            content: Some(content.into()),
            tool_calls: None,
            tool_call_id: Some(tool_call_id.into()),
        }
    }
}

/// One parsed chunk of an SSE stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamDelta {
    /// Assistant text, appended in order.
    Content(String),
    /// A tool call being assembled: `index` groups the fragments, `id` and
    /// `name` arrive once, `arguments` streams in pieces.
    ToolCall {
        index: usize,
        id: Option<String>,
        name: Option<String>,
        arguments: Option<String>,
    },
    /// Reasoning text some providers stream separately.
    Reasoning(String),
    /// `finish_reason` for the chunk that ends the choice.
    Finish(String),
}

/// Accumulates streamed tool-call fragments into complete calls.
#[derive(Default)]
pub struct ToolCallBuilder {
    slots: Vec<(String, String, String)>,
}

impl ToolCallBuilder {
    pub fn apply(
        &mut self,
        index: usize,
        id: Option<&str>,
        name: Option<&str>,
        arguments: Option<&str>,
    ) {
        if self.slots.len() <= index {
            self.slots.resize(index + 1, Default::default());
        }
        let slot = &mut self.slots[index];
        if let Some(id) = id {
            slot.0.push_str(id);
        }
        if let Some(name) = name {
            slot.1.push_str(name);
        }
        if let Some(args) = arguments {
            slot.2.push_str(args);
        }
    }

    pub fn finish(self) -> Vec<ToolCall> {
        self.slots
            .into_iter()
            .filter(|(_, name, _)| !name.is_empty())
            .map(|(id, name, arguments)| ToolCall {
                id,
                kind: "function".to_string(),
                function: FunctionCall { name, arguments },
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_result_keeps_protocol_field_names() {
        let msg = ChatMessage::tool_result("call_1", "ok");
        let wire = serde_json::to_value(&msg).unwrap();
        assert_eq!(wire["role"], "tool");
        assert_eq!(wire["tool_call_id"], "call_1");
        assert!(wire.get("content").is_some());
    }

    #[test]
    fn assistant_tool_calls_follow_the_openai_shape() {
        let call = ToolCall {
            id: "call_1".into(),
            kind: "function".into(),
            function: FunctionCall {
                name: "terminal".into(),
                arguments: r#"{"command":"ls"}"#.into(),
            },
        };
        let msg = ChatMessage::assistant_tool_calls(Some(String::new()), vec![call]);
        let wire = serde_json::to_value(&msg).unwrap();
        assert_eq!(wire["role"], "assistant");
        assert_eq!(wire["tool_calls"][0]["type"], "function");
        assert_eq!(wire["tool_calls"][0]["function"]["name"], "terminal");
        assert_eq!(wire["tool_calls"][0]["id"], "call_1");
    }

    #[test]
    fn streamed_fragments_reassemble_into_one_call() {
        let mut builder = ToolCallBuilder::default();
        builder.apply(0, Some("call_1"), Some("term"), Some(r#"{"comm"#));
        builder.apply(0, None, Some("inal"), Some(r#"and":"ls"}"#));
        let calls = builder.finish();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].function.name, "terminal");
        assert_eq!(calls[0].function.arguments, r#"{"command":"ls"}"#);
    }

    #[test]
    fn parallel_calls_stay_separate() {
        let mut builder = ToolCallBuilder::default();
        builder.apply(0, Some("a"), Some("read_file"), Some("{}"));
        builder.apply(1, Some("b"), Some("web_search"), Some("{}"));
        let calls = builder.finish();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[1].function.name, "web_search");
    }
}
