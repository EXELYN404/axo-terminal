//! Tools that need a desktop session AXO does not have.
//!
//! Hermes ships with a desktop app: a browser it drives over CDP, panes it
//! focuses, previews it annotates, a beats onboarding, a connector catalogue.
//! None of that exists in a single terminal binary on a phone, so the honest
//! answer is a precise refusal: which capability is missing and what to install
//! or set to get it. Pretending to succeed would poison the transcript with
//! results the model would trust.

use serde_json::Value;

use super::{arg_str, ToolError, ToolOutcome};

/// Contract tools this runtime cannot serve; everything else is implemented.
pub const DESKTOP_ONLY: &[&str] = &[
    "annotate_preview",
    "browser_cdp",
    "browser_dialog",
    "browser_exec",
    "browser_vault",
    "close_terminal",
    "computer_use",
    "desktop_preview",
    "desktop_project",
    "drive_preview",
    "focus_pane",
    "gui_tour",
    "manage_catalog",
    "manage_connections",
    "react_to_message",
    "read_terminal",
    "read_window_below",
    "set_theme",
    "setup_beat",
    "show_tip",
];

pub fn is_desktop_only(name: &str) -> bool {
    DESKTOP_ONLY.contains(&name)
}

fn reason(name: &str) -> &'static str {
    match name {
        "browser_vault" | "browser_cdp" | "browser_dialog" | "browser_exec" => {
            "needs a Chrome DevTools endpoint; start Chrome with --remote-debugging-port=9222 and drive it with `terminal` + curl"
        }
        "computer_use" => "needs a GUI session with accessibility APIs (macOS/Windows desktop); not available on Android or a headless Linux box",
        "annotate_preview" | "desktop_preview" | "drive_preview" | "focus_pane" | "gui_tour"
        | "read_window_below" | "show_tip" | "set_theme" | "react_to_message" => {
            "controls the Hermes desktop preview window; this build has no window to control"
        }
        "close_terminal" | "read_terminal" => {
            "reads the Hermes desktop terminal pane; use the `terminal` and `process_manage` tools instead"
        }
        "desktop_project" => "opens projects in the Hermes desktop app; use `terminal` with a workdir instead",
        "manage_catalog" => "edits the Hermes desktop model catalogue; set AXO_MODEL / AXO_BASE_URL instead",
        "manage_connections" => {
            "manages desktop connector accounts; pass credentials as environment variables instead"
        }
        "setup_beat" => "part of the desktop onboarding tour, which this build does not run",
        _ => "requires the Hermes desktop session",
    }
}

pub(super) fn capability(name: &str, args: &Value) -> ToolOutcome {
    if name == "clarify" {
        // Headless: there is nobody to ask mid-turn. Hermes falls back to the
        // model's own judgement in that case, and so do we.
        let questions = args
            .get("questions")
            .and_then(Value::as_array)
            .map(|items| items.len())
            .unwrap_or(0);
        return Ok(format!(
            "No interactive user is attached to this session, so {questions} question(s) could not be asked. \
             Proceed with the most reasonable interpretation, state the assumption you made in your answer, and \
             continue the task."
        ));
    }
    if let Some(hint) = arg_str(args, "url").or_else(|| arg_str(args, "target")) {
        return Err(ToolError::Unavailable(format!(
            "{name}: {} (requested target: {hint})",
            reason(name)
        )));
    }
    Err(ToolError::Unavailable(format!("{name}: {}", reason(name))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract;

    #[test]
    fn every_desktop_only_name_is_a_real_contract_tool() {
        for name in DESKTOP_ONLY {
            assert!(
                contract::tool(name).is_some(),
                "{name} is not in the contract"
            );
        }
    }

    #[test]
    fn clarify_keeps_the_loop_moving() {
        let result = capability(
            "clarify",
            &serde_json::json!({ "questions": [{"question": "which file?"}] }),
        );
        let text = result.expect("clarify must not fail");
        assert!(text.contains("No interactive user"));
        assert!(text.contains("assumption"));
    }

    #[test]
    fn a_desktop_tool_names_what_is_missing() {
        let error = capability("computer_use", &serde_json::json!({})).unwrap_err();
        assert!(error.to_string().contains("accessibility"));
    }
}
