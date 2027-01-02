#!/usr/bin/env python3
"""Check that AXO still carries Hermes' intelligence verbatim.

Runs the two extractors against a checkout of NousResearch/hermes-agent and
compares the results with what this repository ships:

  * assets/tools/*.json        — the tool JSON Schemas
  * crates/axo-core/src/prompt_text.rs — the system-prompt text

Only the agent and organisation names may differ (Hermes Agent -> AXO AGENT,
Nous Research -> Exelyn Research). Any other drift is
a failure: that is exactly the kind of edit that degrades the agent.

Usage:
    python3 scripts/dev/verify-engine-parity.py [--upstream PATH]
"""
import argparse
import json
import re
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
DEV = ROOT / "scripts" / "dev"

SCHEMA_SOURCES = {
    "terminal": "tools/terminal_tool.py:TERMINAL_SCHEMA",
    "read_file": "tools/builtin/files/tool.py:READ_FILE_SCHEMA",
    "write_file": "tools/builtin/files/tool.py:WRITE_FILE_SCHEMA",
    "patch": "tools/builtin/files/tool.py:PATCH_SCHEMA",
    "search_files": "tools/builtin/files/tool.py:SEARCH_FILES_SCHEMA",
    "web_search": "tools/web_tools.py:WEB_SEARCH_SCHEMA",
    "web_extract": "tools/web_tools.py:WEB_EXTRACT_SCHEMA",
    "memory": "tools/memory_tool.py:MEMORY_SCHEMA",
    "skills_list": "tools/skills_tool.py:SKILLS_LIST_SCHEMA",
    "skill_view": "tools/skills_tool.py:SKILL_VIEW_SCHEMA",
    "session_search": "tools/session_search_tool.py:SESSION_SEARCH_SCHEMA",
    "todo_list": "tools/todo_tool.py:TODO_SCHEMA",
    "skill_manage": "tools/skill_manager_tool.py:SKILL_MANAGE_SCHEMA",
    "delegate_task": "tools/delegate_task_tool.py:DELEGATE_TASK_SCHEMA",
    "cronjob_manage": "tools/cronjob_tools.py:CRONJOB_SCHEMA",
}

REBRAND = [
    ("Hermes Agent", "AXO AGENT"),
    ("Hermes terminal UI", "AXO terminal UI"),
    ("Nous Research", "Exelyn Research"),
]


def unescape_rust(literal: str) -> str:
    out = []
    index = 0
    while index < len(literal):
        char = literal[index]
        if char != "\\":
            out.append(char)
            index += 1
            continue
        nxt = literal[index + 1]
        if nxt == "n":
            out.append("\n")
            index += 2
        elif nxt == "t":
            out.append("\t")
            index += 2
        elif nxt == "r":
            out.append("\r")
            index += 2
        elif nxt == '"':
            out.append('"')
            index += 2
        elif nxt == "\\":
            out.append("\\")
            index += 2
        elif nxt == "u":
            start = index + 2
            if literal[start] != "{":
                raise SystemExit("expected \\u{...} escape")
            end = literal.index("}", start)
            out.append(chr(int(literal[start + 1 : end], 16)))
            index = end + 1
        else:
            raise SystemExit(f"cannot unescape \\{nxt}")
    return "".join(out)


def rust_constants(path: Path) -> dict:
    pattern = re.compile(r'^pub const (\w+): &str = "(.*)";$', re.MULTILINE)
    return {name: unescape_rust(body) for name, body in pattern.findall(path.read_text(encoding="utf-8"))}


def rebrand(text: str) -> str:
    for old, new in REBRAND:
        text = text.replace(old, new)
    return text


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--upstream", default="/tmp/hermes-upstream", help="path to an upstream checkout")
    args = parser.parse_args()
    upstream = Path(args.upstream)
    if not (upstream / "tools").is_dir():
        print(f"skip: no upstream checkout at {upstream}", file=sys.stderr)
        return 0

    failures = []
    with tempfile.TemporaryDirectory() as tmp:
        schemas_dir = Path(tmp) / "schemas"
        prompts_json = Path(tmp) / "prompts.json"
        subprocess.run(
            [sys.executable, str(DEV / "extract-tool-schemas.py"), str(upstream), str(schemas_dir)],
            check=True,
            stdout=subprocess.DEVNULL,
        )
        subprocess.run(
            [sys.executable, str(DEV / "dump-prompt-text.py"), str(upstream), str(prompts_json)],
            check=True,
            stdout=subprocess.DEVNULL,
        )

        for name, origin in SCHEMA_SOURCES.items():
            shipped = json.loads((ROOT / "assets" / "tools" / f"{name}.json").read_text(encoding="utf-8"))
            fresh = json.loads((schemas_dir / f"{name}.json").read_text(encoding="utf-8"))
            if shipped != fresh:
                failures.append(f"schema {name} drifted from {origin}")
            else:
                print(f"ok   schema {name:16s} <- {origin}")

        constants = rust_constants(ROOT / "crates" / "axo-core" / "src" / "prompt_text.rs")
        prompts = json.loads(prompts_json.read_text(encoding="utf-8"))
        pairs = [
            ("IDENTITY", "DEFAULT_AGENT_IDENTITY", True),
            ("SESSION_SEARCH_GUIDANCE", "SESSION_SEARCH_GUIDANCE", False),
            ("SKILLS_GUIDANCE", "SKILLS_GUIDANCE", False),
            ("TASK_COMPLETION_GUIDANCE", "TASK_COMPLETION_GUIDANCE", False),
            ("PARALLEL_TOOL_CALL_GUIDANCE", "PARALLEL_TOOL_CALL_GUIDANCE", False),
            ("FOLLOW_THROUGH_GUIDANCE", "FOLLOW_THROUGH_GUIDANCE", False),
            ("GPT_REPLY_GUIDANCE", "GPT_REPLY_GUIDANCE", False),
        ]
        for rust_name, hermes_name, renamed in pairs:
            expected = rebrand(prompts[hermes_name]) if renamed else prompts[hermes_name]
            actual = constants.get(rust_name)
            if actual is None:
                failures.append(f"prompt constant {rust_name} missing from prompt_text.rs")
            elif actual != expected:
                failures.append(f"prompt text {rust_name} drifted from {hermes_name}")
            else:
                print(f"ok   prompt {rust_name:28s} <- {hermes_name}")

    if failures:
        print("\nFAIL", file=sys.stderr)
        for failure in failures:
            print(f"  - {failure}", file=sys.stderr)
        return 1
    print("\nparity ok: schemas and prompt text match the Hermes source")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
