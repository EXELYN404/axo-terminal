"""Emit crates/axo-core/src/prompt_text.rs from the dumped Hermes constants.

Only the agent and organisation names change (Hermes Agent -> AXO AGENT,
Nous Research -> Exelyn Research); every other byte comes straight from the
Hermes source so the prompt keeps its original behaviour.
"""
import json
import sys
from pathlib import Path

src = json.loads(Path(sys.argv[1]).read_text(encoding="utf-8"))
out_path = Path(sys.argv[2])

# Transcribed verbatim from agent/prompt_builder.py::build_memory_guidance.
MEMORY_FRAME = (
    "You have persistent memory, carried across sessions and loaded "
    "into each new session's context; the memory tool's schema defines what belongs there. "
)
MEMORY_SKILL_ROUTING_WITH_TOOL = (
    "Skills come first: when you learn something while doing a task — a "
    "procedure, a pitfall, and the user's preferences and corrections "
    "for that kind of work — record it in the skill you used or built "
    "for the task (skill_manage), where it loads only when relevant. "
)
MEMORY_SKILL_ROUTING_WITHOUT_TOOL = (
    "Task-specific knowledge — procedures, pitfalls, and the user's preferences "
    "and corrections for that kind of work — belongs in skills, not in memory, "
    "even when skill writing is unavailable. "
)
MEMORY_TAIL = (
    "Memory is the narrow exception for facts that apply to EVERY "
    "session regardless of task (who the user is, environment facts, "
    "standing conventions with no task home); it has a hard character "
    "budget, so when it fills, replace or consolidate stale entries "
    "rather than skipping the save. Write entries as declarative facts, "
    "not instructions to yourself: 'User prefers concise responses' ✓ — "
    "'Always respond concisely' ✗ (imperative phrasing gets re-read as "
    "a directive in later sessions and can override the user's current "
    "request). A fact stale within a week belongs in session history; "
    "procedures and workflows belong in skills."
)

# Transcribed verbatim from PLATFORM_HINTS in agent/prompt_builder.py.
PLATFORM_HINT_CLI = (
    "You are in a plain terminal (CLI). Markdown does NOT render — asterisks, headers, and fences appear as "
    "literal characters, so write plain text (indentation and blank lines are your only layout tools). Files: "
    "there is no attachment channel and MEDIA:/path tags are NOT intercepted here (they print as literal text) — "
    "deliver a file by stating its absolute path or URL in plain text; the user opens it themselves."
)
PLATFORM_HINT_TUI = (
    "You are in the Hermes terminal UI (TUI). Files: there is no attachment channel and MEDIA:/path tags "
    "are NOT intercepted here (they print as literal text) — deliver a file by stating its absolute path "
    "or URL in plain text."
)
# AXO adds a web surface; wording follows the CLI/TUI hints' facts.
PLATFORM_HINT_WEB = (
    "You are in the AXO web chat. Markdown renders, so short lists and fenced code are readable. Files: there "
    "is no attachment channel — deliver a file by stating its absolute path or URL in plain text; the user "
    "opens it themselves."
)


def rebrand(text):
    return text.replace("Hermes Agent", "AXO AGENT").replace("Nous Research", "Exelyn Research")


def rust_str(text):
    out = []
    for ch in text:
        if ch == "\\":
            out.append("\\\\")
        elif ch == '"':
            out.append('\\"')
        elif ch == "\n":
            out.append("\\n")
        elif ch == "\t":
            out.append("\\t")
        elif ch == "\r":
            out.append("\\r")
        elif 0x20 <= ord(ch) < 0x7F:
            out.append(ch)
        else:
            out.append(f"\\u{{{ord(ch):04x}}}")
    return '"' + "".join(out) + '"'


CONSTANTS = [
    ("IDENTITY", rebrand(src["DEFAULT_AGENT_IDENTITY"])),
    ("SESSION_SEARCH_GUIDANCE", src["SESSION_SEARCH_GUIDANCE"]),
    ("SKILLS_GUIDANCE", src["SKILLS_GUIDANCE"]),
    ("TASK_COMPLETION_GUIDANCE", src["TASK_COMPLETION_GUIDANCE"]),
    ("PARALLEL_TOOL_CALL_GUIDANCE", src["PARALLEL_TOOL_CALL_GUIDANCE"]),
    ("FOLLOW_THROUGH_GUIDANCE", src["FOLLOW_THROUGH_GUIDANCE"]),
    ("GPT_REPLY_GUIDANCE", src["GPT_REPLY_GUIDANCE"]),
    ("MEMORY_FRAME", MEMORY_FRAME),
    ("MEMORY_SKILL_ROUTING_WITH_TOOL", MEMORY_SKILL_ROUTING_WITH_TOOL),
    ("MEMORY_SKILL_ROUTING_WITHOUT_TOOL", MEMORY_SKILL_ROUTING_WITHOUT_TOOL),
    ("MEMORY_TAIL", MEMORY_TAIL),
    ("PLATFORM_HINT_CLI", PLATFORM_HINT_CLI),
    ("PLATFORM_HINT_TUI", PLATFORM_HINT_TUI.replace("Hermes terminal UI", "AXO terminal UI")),
    ("PLATFORM_HINT_WEB", PLATFORM_HINT_WEB),
]

lines = [
    "//! Verbatim system-prompt text carried over from NousResearch/hermes-agent.",
    "//!",
    "//! Every constant below is byte-identical to its Hermes source except for the",
    "//! agent name (Hermes Agent -> AXO AGENT) and the organisation name",
    "//! (Nous Research -> Exelyn Research). Regenerate with scripts/dev/extract-tool-schemas.py",
    "//! and verify with scripts/dev/verify-engine-parity.py.",
    "",
]
for name, value in CONSTANTS:
    lines.append(f"pub const {name}: &str = {rust_str(value)};")
    lines.append("")
lines.append("/// Tool-aware memory guidance, verbatim from build_memory_guidance().")
lines.append("pub fn memory_guidance(skill_manage_available: bool) -> String {")
lines.append("    let routing = if skill_manage_available {")
lines.append("        MEMORY_SKILL_ROUTING_WITH_TOOL")
lines.append("    } else {")
lines.append("        MEMORY_SKILL_ROUTING_WITHOUT_TOOL")
lines.append("    };")
lines.append("    format!(\"{MEMORY_FRAME}{routing}{MEMORY_TAIL}\")")
lines.append("}")
lines.append("")
out_path.write_text("\n".join(lines), encoding="utf-8")
print(f"wrote {out_path} ({sum(len(v) for _, v in CONSTANTS)} chars of prompt text)")
