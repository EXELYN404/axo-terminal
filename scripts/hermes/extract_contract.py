"""Dump Hermes Agent's tool contract and prompt constants to plain JSON.

The Rust port must reproduce these byte-for-byte: the JSON Schema of every
tool and the wording of every prompt constant. Reading them through Hermes'
own registry (instead of copying source text) keeps the dump exact even when a
description is built from an f-string or a module constant.

Usage:
    python3 scripts/hermes/extract_contract.py /tmp/hermes-upstream [out.json]
"""

from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path

PROMPT_CONSTANTS = (
    "DEFAULT_AGENT_IDENTITY",
    "HERMES_AGENT_HELP_GUIDANCE",
    "HERMES_AGENT_HELP_GUIDANCE_NO_SKILLS",
    "MEMORY_GUIDANCE",
    "USER_PROFILE_GUIDANCE",
    "SKILLS_GUIDANCE",
    "SESSION_SEARCH_GUIDANCE",
    "CRON_PROACTIVE_GUIDANCE",
    "CRON_PROACTIVE_GUIDANCE_GRANTED",
)


def _upstream_commit(root: Path) -> str | None:
    try:
        out = subprocess.run(
            ["git", "-C", str(root), "log", "-1", "--format=%H %ad %s"],
            capture_output=True,
            text=True,
            timeout=30,
            check=False,
        )
        return out.stdout.strip() or None
    except Exception:
        return None


def main(argv: list[str]) -> int:
    if len(argv) < 2:
        print(__doc__)
        return 2

    root = Path(argv[1]).resolve()
    out_path = Path(argv[2]) if len(argv) > 2 else Path("spec/hermes-contract.json")

    sys.path.insert(0, str(root))

    import tools.schemas  # noqa: F401  (importing discovers every builtin tool)
    from tools.registry import registry

    entries = registry.get_all_entries()
    tools = []
    for entry in sorted(entries, key=lambda e: (e.toolset, e.name)):
        schema = entry.schema
        tools.append(
            {
                "name": entry.name,
                "toolset": entry.toolset,
                "emoji": getattr(entry, "emoji", None),
                "max_result_size_chars": getattr(entry, "max_result_size_chars", None),
                "description": schema.get("description"),
                "parameters": schema.get("parameters"),
                # Anything else the model sees on the wire (e.g. strict flags).
                "schema_extra": {
                    k: v for k, v in schema.items() if k not in {"name", "description", "parameters"}
                },
            }
        )

    from agent import prompt_builder

    prompts = {}
    for name in PROMPT_CONSTANTS:
        value = getattr(prompt_builder, name, None)
        if isinstance(value, str):
            prompts[name] = value

    try:
        from hermes_cli import default_soul

        prompts["DEFAULT_SOUL_MD"] = default_soul.DEFAULT_SOUL_MD
    except Exception as exc:  # pragma: no cover - optional module
        print(f"warning: default_soul unavailable: {exc}", file=sys.stderr)

    payload = {
        "upstream": {
            "repo": "https://github.com/NousResearch/hermes-agent",
            "commit": _upstream_commit(root),
            "license": "MIT (c) 2025 Nous Research",
        },
        "toolsets": sorted({t["toolset"] for t in tools}),
        "tool_count": len(tools),
        "tools": tools,
        "prompts": prompts,
    }

    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(json.dumps(payload, indent=2, ensure_ascii=False, default=str) + "\n", encoding="utf-8")
    print(f"wrote {out_path} — {len(tools)} tools, {len(prompts)} prompt constants")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
