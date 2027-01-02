//! Context compaction.
//!
//! Hermes compacts by summarizing the older part of the transcript and keeping
//! the recent tail verbatim (agent/compaction/). Same contract here: the tail
//! stays byte-identical, the summary is carried into the prompt as
//! "Compacted history", and the full transcript stays on disk for
//! `session_search`.

use anyhow::Result;

use crate::axollm::AxoLlm;
use crate::llm::Message;

const INSTRUCTION: &str = "You compress the older part of an agent conversation into a dense briefing for the \
same agent, which will continue the work with only this briefing plus the most recent messages. Keep every fact \
that changes future actions: the user's goal and constraints, decisions taken and why, file paths, commands that \
worked, errors and their fixes, open questions, and what is left to do. Drop pleasantries, restatements, and tool \
output that no longer matters. Write plain prose in short paragraphs, no headings, no bullet nesting, at most 250 \
words. Do not invent anything that is not in the transcript.";

pub async fn summarize(llm: &AxoLlm, older: &[Message], previous: Option<&str>) -> Result<String> {
    let mut transcript = String::new();
    if let Some(previous) = previous.filter(|text| !text.trim().is_empty()) {
        transcript.push_str("Summary of even earlier turns:\n");
        transcript.push_str(previous.trim());
        transcript.push_str("\n\n");
    }
    for message in older {
        let role = match message.role.as_str() {
            "assistant" => "assistant",
            "tool" => "tool result",
            _ => "user",
        };
        let body = message.content.clone().unwrap_or_default();
        if body.trim().is_empty() {
            continue;
        }
        transcript.push_str(&format!("[{role}] {}\n", crate::llm::snippet(&body, 1500)));
    }
    let messages = vec![Message::user(transcript)];
    let summary = llm.summarize(messages, INSTRUCTION).await?;
    Ok(summary.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instruction_asks_for_facts_not_prose_style() {
        assert!(INSTRUCTION.contains("file paths"));
        assert!(INSTRUCTION.contains("at most 250 words"));
    }
}
