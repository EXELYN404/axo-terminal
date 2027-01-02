"""Dump the module-level string constants Hermes uses for its system prompt."""
import ast
import json
import sys
from pathlib import Path

WANTED = [
    "DEFAULT_AGENT_IDENTITY",
    "SESSION_SEARCH_GUIDANCE",
    "SKILLS_GUIDANCE",
    "TASK_COMPLETION_GUIDANCE",
    "PARALLEL_TOOL_CALL_GUIDANCE",
    "FOLLOW_THROUGH_GUIDANCE",
    "UNATTENDED_FOLLOW_THROUGH_GUIDANCE",
    "STEER_CHANNEL_NOTE",
    "GPT_REPLY_GUIDANCE",
    "CRON_PROACTIVE_GUIDANCE",
    "KANBAN_GUIDANCE",
]

root = Path(sys.argv[1])
out = {}
for rel in ["agent/prompt_builder.py", "agent/system_prompt.py", "agent/model_guidance/follow_through.py"]:
    tree = ast.parse((root / rel).read_text(encoding="utf-8"))
    consts = {}
    for stmt in tree.body:
        target = None
        value = None
        if isinstance(stmt, ast.Assign) and len(stmt.targets) == 1 and isinstance(stmt.targets[0], ast.Name):
            target, value = stmt.targets[0].id, stmt.value
        elif isinstance(stmt, ast.AnnAssign) and isinstance(stmt.target, ast.Name):
            target, value = stmt.target.id, stmt.value
        if target is None or value is None:
            continue
        try:
            consts[target] = ast.literal_eval(value)
        except Exception:
            pass
    # PLATFORM_HINTS is a dict literal of strings.
    for stmt in tree.body:
        if isinstance(stmt, ast.Assign) and getattr(stmt.targets[0], "id", None) == "PLATFORM_HINTS":
            try:
                out["PLATFORM_HINTS"] = ast.literal_eval(stmt.value)
            except Exception as exc:
                print("platform hints failed:", exc, file=sys.stderr)
    for name in WANTED:
        if isinstance(consts.get(name), str):
            out[name] = consts[name]

Path(sys.argv[2]).write_text(json.dumps(out, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
for name, value in out.items():
    if isinstance(value, str):
        print(f"{name:36s} {len(value):5d} chars")
    else:
        print(f"{name:36s} dict keys: {sorted(value)}")
