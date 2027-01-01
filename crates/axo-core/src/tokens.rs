//! Token accounting and the input budget.
//!
//! A 24-hour session on a 2 GB device must never hand the provider a prompt it
//! will reject, and must never keep a transcript it cannot send. The budget is
//! enforced per request: the system prompt and the newest messages are kept,
//! the oldest are left on disk (they are still searchable through
//! `session_search`) and the window is compacted afterwards.
//!
//! The estimate is deliberately cheap — four characters per token, the usual
//! English/Indonesian ratio — because a real tokenizer would add a dependency
//! and an allocation per turn for a number that only needs to be conservative.

use crate::message::ChatMessage;

/// Context window assumed when the model does not declare one.
pub const DEFAULT_CONTEXT_WINDOW: usize = 128_000;
/// Room left for the answer, so the reply is never cut mid-sentence.
pub const RESERVE_OUTPUT_TOKENS: usize = 8_192;
/// Fallback cost of the advertised tool schemas. The real catalogue is ~30k
/// tokens, so `Agent` measures it and overwrites this; the constant only keeps
/// `Budget::default()` usable on its own.
pub const TOOL_SCHEMA_TOKENS: usize = 1_500;
/// Per-message framing overhead (role, separators).
const MESSAGE_OVERHEAD_TOKENS: usize = 4;

pub fn estimate_text(text: &str) -> usize {
    let chars = text.chars().count();
    if chars == 0 {
        return 0;
    }
    chars.div_ceil(4)
}

pub fn estimate_message(message: &ChatMessage) -> usize {
    let mut tokens = MESSAGE_OVERHEAD_TOKENS;
    if let Some(content) = message.content.as_deref() {
        tokens += estimate_text(content);
    }
    if let Some(calls) = message.tool_calls.as_deref() {
        for call in calls {
            tokens +=
                estimate_text(&call.function.name) + estimate_text(&call.function.arguments) + 8;
        }
    }
    tokens
}

pub fn estimate_messages(messages: &[ChatMessage]) -> usize {
    messages.iter().map(estimate_message).sum()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    pub context_window: usize,
    pub reserve_output: usize,
    /// Cost of the tool schemas sent with every request. Counted, not assumed:
    /// guessing low here lets the provider reject a prompt the agent believed
    /// was inside the window.
    pub tool_schema_tokens: usize,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            context_window: DEFAULT_CONTEXT_WINDOW,
            reserve_output: RESERVE_OUTPUT_TOKENS,
            tool_schema_tokens: TOOL_SCHEMA_TOKENS,
        }
    }
}

impl Budget {
    pub fn new(context_window: usize, reserve_output: usize) -> Self {
        Self {
            context_window,
            reserve_output,
            tool_schema_tokens: TOOL_SCHEMA_TOKENS,
        }
    }

    /// Replaces the assumed schema cost with the measured one.
    pub fn with_tool_schemas(mut self, tokens: usize) -> Self {
        self.tool_schema_tokens = tokens;
        self
    }

    /// Tokens available for system prompt + transcript + tool schemas + reply.
    pub fn input_limit(&self) -> usize {
        self.context_window.saturating_sub(self.reserve_output)
    }

    /// What the transcript itself may occupy once the system prompt and the
    /// schemas are paid for.
    pub fn transcript_limit(&self, system: &ChatMessage) -> usize {
        self.input_limit()
            .saturating_sub(estimate_message(system))
            .saturating_sub(self.tool_schema_tokens)
    }

    /// Keeps the newest messages that fit, dropping whole tool exchanges only:
    /// a `tool` result is never separated from the assistant call that asked
    /// for it, because providers reject that pairing.
    pub fn trim(&self, system: &ChatMessage, window: &[ChatMessage]) -> Trimmed {
        let limit = self.transcript_limit(system);
        let mut kept: Vec<ChatMessage> = Vec::new();
        let mut tokens = 0usize;
        for message in window.iter().rev() {
            let cost = estimate_message(message);
            if tokens + cost > limit && !kept.is_empty() {
                break;
            }
            tokens += cost;
            kept.push(message.clone());
        }
        kept.reverse();

        // Never start the transcript with orphaned tool results.
        while kept
            .first()
            .map(|m| m.role == crate::message::Role::Tool)
            .unwrap_or(false)
        {
            kept.remove(0);
        }
        // Never end with an assistant turn that is waiting for its tool result.
        while kept
            .last()
            .map(|m| m.role == crate::message::Role::Assistant && m.tool_calls.is_some())
            .unwrap_or(false)
        {
            kept.pop();
        }

        let dropped = window.len() - kept.len();
        Trimmed {
            messages: kept,
            dropped,
            tokens: tokens + estimate_message(system) + self.tool_schema_tokens,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Trimmed {
    pub messages: Vec<ChatMessage>,
    /// How many messages were left on disk for this request.
    pub dropped: usize,
    /// Estimated input size of the request that will actually be sent.
    pub tokens: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measured_schemas_shrink_the_transcript_limit() {
        let system = ChatMessage::system("instruksi");
        let guessed = Budget::new(60_000, 8_192).with_tool_schemas(1_500);
        let measured = Budget::new(60_000, 8_192).with_tool_schemas(29_000);
        assert_eq!(
            guessed.transcript_limit(&system) - measured.transcript_limit(&system),
            27_500
        );
        // A 32k window cannot hold the real catalogue at all.
        let narrow = Budget::new(32_768, 8_192).with_tool_schemas(29_000);
        assert_eq!(narrow.transcript_limit(&system), 0);
    }

    #[test]
    fn the_request_never_exceeds_the_window() {
        let system = ChatMessage::system("s".repeat(4_000));
        let budget = Budget::new(12_000, 2_000).with_tool_schemas(5_000);
        let window: Vec<ChatMessage> = (0..100)
            .map(|i| ChatMessage::user(format!("{i}{}", "k".repeat(396))))
            .collect();
        let trimmed = budget.trim(&system, &window);
        assert!(trimmed.dropped > 0, "the window should have been trimmed");
        assert!(
            trimmed.tokens <= budget.input_limit(),
            "sent {} tokens against a limit of {}",
            trimmed.tokens,
            budget.input_limit()
        );
        assert!(
            !trimmed.messages.is_empty(),
            "trimming must keep the newest messages"
        );
    }

    #[test]
    fn estimate_is_four_chars_per_token() {
        assert_eq!(estimate_text(""), 0);
        assert_eq!(estimate_text("abcd"), 1);
        assert_eq!(estimate_text("abcde"), 2);
    }

    #[test]
    fn default_budget_leaves_room_for_the_answer() {
        let budget = Budget::default();
        assert_eq!(
            budget.input_limit(),
            DEFAULT_CONTEXT_WINDOW - RESERVE_OUTPUT_TOKENS
        );
        assert!(budget.transcript_limit(&ChatMessage::system("prompt")) > 100_000);
    }

    #[test]
    fn small_window_keeps_the_newest_messages() {
        let budget = Budget::new(4_000, 200);
        let system = ChatMessage::system("system");
        let window: Vec<ChatMessage> = (0..400)
            .map(|i| ChatMessage::user(format!("message {i} {}", "filler ".repeat(40))))
            .collect();
        let trimmed = budget.trim(&system, &window);
        assert!(!trimmed.messages.is_empty());
        assert!(trimmed.dropped > 0, "an old message must be left behind");
        let last = trimmed.messages.last().unwrap();
        assert!(last.content.as_deref().unwrap().starts_with("message 399"));
        assert!(trimmed.tokens <= budget.input_limit());
    }

    #[test]
    fn an_orphan_tool_result_is_dropped_with_its_call() {
        use crate::message::{FunctionCall, ToolCall};
        let budget = Budget::new(400, 100);
        let system = ChatMessage::system("s");
        let call = ToolCall {
            id: "call_1".into(),
            kind: "function".into(),
            function: FunctionCall {
                name: "terminal".into(),
                arguments: "{\"command\":\"echo hi\"}".into(),
            },
        };
        let window = vec![
            ChatMessage::assistant_tool_calls(None, vec![call]),
            ChatMessage::tool_result("call_1", "hi"),
        ];
        let trimmed = budget.trim(&system, &window);
        assert!(trimmed
            .messages
            .iter()
            .all(|m| m.role != crate::message::Role::Tool));
    }

    #[test]
    fn a_trailing_pending_tool_call_is_dropped() {
        use crate::message::{FunctionCall, ToolCall};
        let budget = Budget::default();
        let call = ToolCall {
            id: "call_1".into(),
            kind: "function".into(),
            function: FunctionCall {
                name: "terminal".into(),
                arguments: "{}".into(),
            },
        };
        let trimmed = budget.trim(
            &ChatMessage::system("s"),
            &[ChatMessage::assistant_tool_calls(None, vec![call])],
        );
        assert!(trimmed.messages.is_empty());
    }
}
