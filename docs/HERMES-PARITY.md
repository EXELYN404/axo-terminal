# Hermes parity audit

What AXO AGENT took from [NousResearch/hermes-agent](https://github.com/NousResearch/hermes-agent),
where each piece came from, and what is deliberately not carried over yet.

The audit exists because the usual way a port like this goes wrong is quiet:
someone rewrites the identity paragraph "to fit the new name", trims a tool
schema, or drops the memory block because it looked redundant. Each of those
makes the model measurably dumber. Everything below is either **verbatim**,
**re-implemented with the same contract**, or **listed as absent**.

Verified by `scripts/dev/verify-hermes-parity.py`, which re-extracts from a
Hermes checkout and diffs the result against this repository.

```
$ python3 scripts/dev/verify-hermes-parity.py --hermes /path/to/hermes-agent
ok   schema terminal         <- tools/terminal_tool.py:TERMINAL_SCHEMA
…
parity ok: schemas and prompt text match the Hermes source
```

## 1. Tool schemas — verbatim

Twelve schemas are extracted from the Hermes source by AST and written to
`assets/tools/<name>.json` without a single edit. The extractor resolves module
constants (including `FOREGROUND_MAX_TIMEOUT = 600`, `DEFAULT_READ_LIMIT = 2000`
and the Linux value of `_MACOS_SEARCH_NOTE`) so the emitted JSON is the object
Hermes would have built at runtime.

| Tool | Hermes source |
| --- | --- |
| `terminal` | `tools/terminal_tool.py:83` `TERMINAL_SCHEMA` |
| `read_file` | `tools/builtin/files/tool.py:1517` `READ_FILE_SCHEMA` |
| `write_file` | `tools/builtin/files/tool.py:1539` `WRITE_FILE_SCHEMA` |
| `patch` | `tools/builtin/files/tool.py:1557` `PATCH_SCHEMA` |
| `search_files` | `tools/builtin/files/tool.py:1646` `SEARCH_FILES_SCHEMA` |
| `web_search` | `tools/web_tools.py:555` `WEB_SEARCH_SCHEMA` |
| `web_extract` | `tools/web_tools.py:577` `WEB_EXTRACT_SCHEMA` |
| `memory` | `tools/memory_tool.py` `MEMORY_SCHEMA` |
| `skills_list` | `tools/skills_tool.py:1134` `SKILLS_LIST_SCHEMA` |
| `skill_view` | `tools/skills_tool.py:1149` `SKILL_VIEW_SCHEMA` |
| `session_search` | `tools/session_search_tool.py:1280` `SESSION_SEARCH_SCHEMA` |
| `todo_list` | `tools/todo_tool.py` `TODO_SCHEMA` |

At send time each schema is wrapped in the OpenAI envelope
(`{"type":"function","function":<schema>}`). The envelope is protocol, not
content: `crates/axo-core/src/tools.rs` asserts the inner object equals the file
byte for byte (`advertised_schema_is_the_hermes_file_verbatim`).

Not extracted: `skill_manage` (its description is assembled by a nested builder
with a `desc_limit` parameter that the extractor cannot resolve yet) and the
kanban / cron / desktop / code-execution toolsets, which belong to subsystems AXO
does not implement.

## 2. System-prompt text — verbatim

`crates/axo-core/src/prompt_text.rs` is generated from the Hermes source by
`scripts/dev/generate-prompt-text.py`. The only substitution is the agent name
(`Hermes Agent` → `AXO AGENT`); every other byte is the upstream text.

| Constant | Hermes source |
| --- | --- |
| `IDENTITY` | `agent/prompt_builder.py:220` `DEFAULT_AGENT_IDENTITY` |
| `SESSION_SEARCH_GUIDANCE` | `agent/prompt_builder.py:299` |
| `SKILLS_GUIDANCE` | `agent/prompt_builder.py:320` |
| `TASK_COMPLETION_GUIDANCE` | `agent/prompt_builder.py` |
| `PARALLEL_TOOL_CALL_GUIDANCE` | `agent/prompt_builder.py` |
| `FOLLOW_THROUGH_GUIDANCE` | `agent/model_guidance/follow_through.py:6` |
| `GPT_REPLY_GUIDANCE` | `agent/model_guidance/follow_through.py:26` |
| `MEMORY_FRAME`, `MEMORY_SKILL_ROUTING_*`, `MEMORY_TAIL` | `agent/prompt_builder.py:254` `build_memory_guidance()` |
| `PLATFORM_HINT_CLI` | `agent/prompt_builder.py:615` `PLATFORM_HINTS["cli"]` |
| `PLATFORM_HINT_TUI` | `agent/prompt_builder.py:615` `PLATFORM_HINTS["tui"]` |
| Skills index header | `agent/prompt_builder.py:1488` `_build_skills_system_prompt_inner()` |

The identity paragraph keeps Hermes' sizing rule, its named prohibitions and its
"depth is earned" escape hatch. It was **not** rewritten, shortened or re-toned.

## 3. Prompt assembly — same tiers, same order

`crates/axo-core/src/prompt.rs` follows `agent/system_prompt.py`:

| Tier | Blocks (in order) | Hermes counterpart |
| --- | --- | --- |
| stable | identity (or `SOUL.md`) | `_identity_part` |
| stable | memory guidance, session-search guidance, skills guidance — each gated on its tool | `_tool_guidance_block` |
| stable | task completion, parallel tool calls | `_guidance_parts` |
| stable | follow-through (always), GPT reply guidance when the model is a GPT family model | `_follow_through_block`, `_gets_gpt_reply_guidance` |
| stable | platform hint (`cli` / `tui` / `web`) | `_default_platform_hint` |
| context | project context file: `.axo.md`, `AXO.md`, `AGENTS.md`, `CLAUDE.md`, `.cursorrules` — first match wins | `_project_context_part` |
| volatile | skills index (`<available_skills>`) | `build_skills_system_prompt` |
| volatile | `MEMORY.md` snapshot | `_memory_parts` |
| volatile | `USER.md` snapshot | `_memory_parts` |
| volatile | compaction summary | `_compaction_summary_part` |
| volatile | session / model / provider / platform line | `_timestamp_line` |
| volatile | runtime environment block (always last) | `_runtime_environment_block` |

Gating is preserved: a block that teaches a tool is only emitted when that tool is
advertised. That is why `SKILLS_GUIDANCE` (which mentions `skill_manage`) does not
appear in this build — advertising a tool that does not exist is worse than
saying nothing.

One deviation, deliberate: the skills index normally contains "If a skill has
issues, fix it with skill_manage(action='patch')". AXO has no `skill_manage`, so
that sentence is emitted only when the tool is present.

## 4. Agent loop — same contract

`crates/axo-core/src/agent.rs` mirrors `agent/conversation_loop.py`:

1. Append the user message, persist it, title the session on the first turn.
2. Build the system prompt, compact first if the window is over budget.
3. Stream the completion (`tools` + `tool_choice: "auto"`).
4. No tool calls → persist the assistant text, done.
5. Tool calls → persist the assistant message with `tool_calls`, run each tool,
   append one `tool` message per call with the matching `tool_call_id`, loop.

Protocol field names — `role`, `content`, `tool_calls`, `tool_call_id`, `name` —
are the wire format and are never renamed.

## 5. Memory — same two stores, same shape

`crates/axo-core/src/memory.rs` keeps `MEMORY.md` and `USER.md` as `- fact` lines
under a heading, the shape `memory_tool.py` writes, so a file written by Hermes
stays readable here. The character budget (default 4000) is enforced at write
time with the same advice Hermes gives — consolidate instead of dropping the
save.

## 6. Context compaction — same idea, simpler engine

Hermes' compaction package is ~18k lines: cut planning, anchors, in-place
compression, stall records, skill-safety rules. AXO implements the contract that
matters for correctness:

- keep the recent tail of the window verbatim,
- summarize the older block with a structured, fact-first instruction,
- carry the summary into the prompt as "Compacted history",
- leave the full transcript in SQLite for `session_search`.

What is missing: Hermes' anchor preservation (pinning the original task and
recent decisions into the summary), its cut planner, and its `[SKILL_PRUNED]`
reload rule. This is the largest known parity gap and the next piece of work.

## 7. Sessions and memory budget — built for 24/7

- The in-memory window is capped at 40 messages (`store::WINDOW`); older turns are
  loaded from SQLite only when asked for.
- SSE frames are parsed from a bounded byte buffer; each frame is dropped after
  parsing, and the response stream ends when the model stops.
- The HTTP client has no whole-request timeout, only a connect bound and a
  120 s per-read stall guard, so a slow answer cannot pin a task forever.
- Release profile: `opt-level="z"`, `lto=true`, `codegen-units=1`, `strip=true`,
  `panic="abort"`.

## 8. Not ported (and why)

| Hermes subsystem | Status in AXO |
| --- | --- |
| TUI (ratatui + crossterm) | not yet — stage 3 of the build plan |
| Plugin / extension loader | absent; tool catalogue is compiled in |
| Kanban, cron, bot mode, desktop preview, mid-turn steering | absent; their prompt blocks would teach tools that do not exist |
| Multi-provider catalogue (Anthropic, Gemini, Bedrock, …) | AxoLLM: free OpenAI-compatible endpoints + BYOK |
| Skill writing (`skill_manage`) | absent; skills are read from `~/.axo/skills` |
| `session_search` shapes | discovery + browse only; the scroll/profile shapes are accepted but not implemented |
| `terminal` background/pty/notify | foreground with timeout only; `background=true` spawns and returns the pid |

Each of these is a capability gap, not a change to what the agent already knows
how to do.

## 9. The shell: Hermes capabilities, one surface each

The web shell is Axo's shell — Axo's stylesheets, Axo's components, Axo's
mascot — served from the same binary, with every Hermes capability given a
surface inside it. Each surface reads and writes through the core the CLI uses,
so the engine still does not know the web exists.

| Hermes capability | Where it lives in the shell |
| --- | --- |
| Streaming answer, phases | chat thread: streamed Markdown, phase in the header pill and the status line |
| Tool calls with arguments and output | tool cards inside the thread: name, arguments, collapsible output, running/done/failed dot |
| Stop mid-answer | the composer's send key becomes stop; `POST /api/stop` flips the loop's flag |
| Queued input while a turn runs | Enter during a turn parks the message in the strip above the composer; it sends in order |
| `MEMORY.md` / `USER.md` | Memori page, first two segments, edited in place, budget line under the field |
| `SOUL.md` | Memori page, third segment; replaces the identity line of the prompt |
| `skills_list` / `skill_view` | Alat page: skill index; a row opens the `SKILL.md` in a sheet |
| `todo_list` | Todo page, reading the session's stored list |
| Tool catalogue | Alat page: name, description, and the exact JSON Schema sent to the model |
| Model choice and rotation | model sheet from the topbar, and the chips on the Alat page |
| Usage and context | Alat page stats, plus the counters and meter under the composer |
| Sessions and `session_search` | drawer: day groups, title filter, message search (`GET /api/search`), activate, rename, export, delete |
| Transcript export | drawer row action and Setelan action → `GET /api/sessions/{id}/export` |
| Runtime configuration | Setelan page: temperature, iteration cap, context and memory budgets |
| Environment facts | Setelan page: workspace, home, bind, provider, BYOK, tool timeout |
| Composer modes | mode chip: one instruction line appended after the user's words, stripped from the transcript |

### Deliberate gaps in the shell

| Hermes surface | Why it is not here |
| --- | --- |
| Rewind / edit a past turn | the store has no truncate path; adding one changes the loop's contract |
| Skill authoring in the UI | `skill_manage` is absent from the engine; skills are read from disk |
| Agents, connectors, billing overlays | those subsystems were not ported (see section 8) |
| Journey / usage history view | usage is a per-process counter, not a stored series |
