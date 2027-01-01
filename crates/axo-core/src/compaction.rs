//! Context compaction.
//!
//! Hermes never truncates a conversation: when the window has dropped enough
//! messages it asks the model for a dense handoff summary and keeps
//! `summary + recent tail`. The summary has to carry the things a fresh reader
//! needs to continue the work — the goal, the decisions already made, the exact
//! paths and commands touched, the results, and what is still open — so the
//! agent does not restart the task or repeat a failed command.
//!
//! This module owns the summariser prompt, the transcript rendering and the
//! deterministic fallback used when the model call fails.

use crate::message::{ChatMessage, Role};

/// Messages kept verbatim after a compaction.
pub const COMPACT_KEEP_MESSAGES: usize = 32;
/// The summary may not exceed this; it is a handoff note, not a transcript.
pub const SUMMARY_MAX_CHARS: usize = 12_000;
/// How much of the old transcript is shown to the summariser.
pub const TRANSCRIPT_BUDGET_CHARS: usize = 60_000;
/// First line of every summary message, so a resumed session can find it.
pub const SUMMARY_HEADER: &str = "## Earlier conversation (compacted)";

/// The instruction handed to the summariser. It is Hermes' compaction
/// behaviour — preserve the work, never invent — written for this runtime.
pub const SUMMARISER_INSTRUCTION: &str = "\
You are compacting the history of an autonomous coding agent so it can keep \
working with a smaller context window. You are the only thing standing between \
the agent and amnesia: anything you leave out is lost forever.\n\
\n\
Read the transcript and write a handoff note with these sections, omitting a \
section only when it is truly empty:\n\
\n\
1. Goal — what the user asked for, in their own words where possible.\n\
2. Decisions — choices already made and why (files, libraries, approaches, \
things explicitly rejected).\n\
3. Files and commands — exact paths, function names, commands run, and their \
outcome. Keep identifiers verbatim.\n\
4. Findings — facts discovered about the codebase, the environment, or the \
user (errors, limits, conventions, credentials locations by name only).\n\
5. Open questions — what is still unknown or ambiguous.\n\
6. Next step — the single next action the agent was about to take.\n\
\n\
Rules: no preamble, no praise, no invented details. Prefer bullet points over \
prose. Quote exact error messages and paths. If the transcript contains a \
previous summary, merge it into the new note instead of repeating it. Write in \
the language the user was using. Stay under 700 words.";

/// Renders the transcript for the summariser, budgeted by characters.
pub fn transcript(messages: &[ChatMessage]) -> String {
    let mut out = String::new();
    let mut used = 0usize;
    for message in messages {
        let role = match message.role {
            Role::System => "system",
            Role::User => "user",
            Role::Assistant => "assistant",
            Role::Tool => "tool",
        };
        let mut body = message.content.clone().unwrap_or_default();
        if let Some(calls) = message.tool_calls.as_deref() {
            for call in calls {
                if !body.is_empty() {
                    body.push(' ');
                }
                body.push_str(&format!(
                    "[call {} {}]",
                    call.function.name, call.function.arguments
                ));
            }
        }
        if let Some(id) = message.tool_call_id.as_deref() {
            body.push_str(&format!(" [result for {id}]"));
        }
        let body = body.trim();
        if body.is_empty() {
            continue;
        }
        let line = format!("{role}: {body}\n");
        let remaining = TRANSCRIPT_BUDGET_CHARS.saturating_sub(used);
        if remaining == 0 {
            out.push_str("…[earlier transcript trimmed]\n");
            break;
        }
        if line.chars().count() > remaining {
            let clipped: String = line.chars().take(remaining).collect();
            out.push_str(&clipped);
            out.push_str("…[trimmed]\n");
            break;
        }
        used += line.chars().count();
        out.push_str(&line);
    }
    out
}

/// The messages sent to the summariser: a system instruction, the previous
/// summary if one exists, and the transcript being folded.
pub fn summariser_messages(
    previous_summary: Option<&str>,
    folded: &[ChatMessage],
) -> Vec<ChatMessage> {
    let mut messages = vec![ChatMessage::system(SUMMARISER_INSTRUCTION)];
    if let Some(previous) = previous_summary.map(str::trim).filter(|s| !s.is_empty()) {
        messages.push(ChatMessage::user(format!(
            "Previous handoff note:\n{previous}"
        )));
    }
    messages.push(ChatMessage::user(format!(
        "Transcript to compact:\n\n{}",
        transcript(folded)
    )));
    messages
}

/// Wraps a handoff note as the system message that heads a compacted session.
pub fn summary_message(text: &str) -> ChatMessage {
    let trimmed: String = text.trim().chars().take(SUMMARY_MAX_CHARS).collect();
    ChatMessage::system(format!("{SUMMARY_HEADER}\n{trimmed}"))
}

pub fn parse_summary(message: &ChatMessage) -> Option<String> {
    let text = message.content.as_deref()?;
    if !text.starts_with(SUMMARY_HEADER) {
        return None;
    }
    Some(text[SUMMARY_HEADER.len()..].trim().to_string())
}

/// The fallback Hermes keeps when no model-written summary is available: a
/// deterministic digest of the roles and the start of each message.
pub fn deterministic_summary(folded: &[ChatMessage]) -> String {
    let mut lines = vec!["Deterministic digest (summariser unavailable):".to_string()];
    for message in folded {
        let role = match message.role {
            Role::System => "system",
            Role::User => "user",
            Role::Assistant => "assistant",
            Role::Tool => "tool",
        };
        let mut text = message.content.clone().unwrap_or_default();
        if let Some(calls) = message.tool_calls.as_deref() {
            for call in calls {
                text.push_str(&format!(" [call {}]", call.function.name));
            }
        }
        let text = text.trim().replace('\n', " ");
        if text.is_empty() {
            continue;
        }
        let snippet: String = text.chars().take(160).collect();
        lines.push(format!("- {role}: {snippet}"));
    }
    lines.join("\n")
}

/// Splits a window into the part being folded and the part kept verbatim.
pub fn split(window: &[ChatMessage], keep: usize) -> Option<(Vec<ChatMessage>, Vec<ChatMessage>)> {
    if window.len() <= keep {
        return None;
    }
    let split_at = window.len() - keep;
    Some((window[..split_at].to_vec(), window[split_at..].to_vec()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transcript_tags_every_role_and_tool_call() {
        use crate::message::{FunctionCall, ToolCall};
        let call = ToolCall {
            id: "call_9".into(),
            kind: "function".into(),
            function: FunctionCall {
                name: "terminal".into(),
                arguments: "{\"command\":\"ls\"}".into(),
            },
        };
        let messages = vec![
            ChatMessage::user("fix the build"),
            ChatMessage::assistant_tool_calls(None, vec![call]),
            ChatMessage::tool_result("call_9", "error: missing crate"),
        ];
        let text = transcript(&messages);
        assert!(text.contains("user: fix the build"));
        assert!(text.contains("[call terminal {\"command\":\"ls\"}]"));
        assert!(text.contains("[result for call_9]"));
        assert!(text.contains("error: missing crate"));
    }

    #[test]
    fn summariser_request_carries_the_previous_note() {
        let messages = summariser_messages(Some("Goal: ship it"), &[ChatMessage::user("next")]);
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[0].role, Role::System);
        assert!(messages[0]
            .content
            .as_deref()
            .unwrap()
            .contains("handoff note"));
        assert!(messages[1]
            .content
            .as_deref()
            .unwrap()
            .contains("Goal: ship it"));
        assert!(messages[2]
            .content
            .as_deref()
            .unwrap()
            .contains("user: next"));
    }

    #[test]
    fn summary_round_trips_through_the_header() {
        let message = summary_message("Goal: keep the tool schema");
        assert!(message
            .content
            .as_deref()
            .unwrap()
            .starts_with(SUMMARY_HEADER));
        assert_eq!(
            parse_summary(&message).as_deref(),
            Some("Goal: keep the tool schema")
        );
        assert!(parse_summary(&ChatMessage::user("hello")).is_none());
    }

    #[test]
    fn split_keeps_the_tail() {
        let window: Vec<ChatMessage> = (0..10)
            .map(|i| ChatMessage::user(format!("m{i}")))
            .collect();
        let (folded, kept) = split(&window, 4).unwrap();
        assert_eq!(folded.len(), 6);
        assert_eq!(kept.len(), 4);
        assert_eq!(kept.last().unwrap().content.as_deref(), Some("m9"));
        assert!(split(&window, 20).is_none());
    }

    #[test]
    fn deterministic_summary_never_drops_a_role() {
        let digest =
            deterministic_summary(&[ChatMessage::user("halo"), ChatMessage::assistant("hai")]);
        assert!(digest.contains("user: halo"));
        assert!(digest.contains("assistant: hai"));
    }
}
