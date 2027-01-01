# AXO AGENT

A terminal agent in one static Rust binary. Two front ends — a full-screen TUI and
an embedded web app — persistent memory across sessions, sixty tool schemas, and a
footprint that fits a phone.

[![CI](https://github.com/EXELYN404/axo-terminal/actions/workflows/ci.yml/badge.svg)](https://github.com/EXELYN404/axo-terminal/actions/workflows/ci.yml)
[![Version](https://img.shields.io/badge/version-0.1.4-informational)](https://github.com/EXELYN404/axo-terminal/releases)
[![License](https://img.shields.io/badge/license-MIT-blue)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-1.78%2B-orange)](Cargo.toml)

![AXO AGENT terminal UI](docs/media/tui-idle.png)

---

## Contents

- [Why it exists](#why-it-exists)
- [Preview](#preview)
- [Install](#install)
- [First run](#first-run)
- [Terminal UI](#terminal-ui)
- [Web UI](#web-ui)
- [Configuration](#configuration)
- [Models](#models)
- [Tool catalogue](#tool-catalogue)
- [Component map](#component-map)
- [Architecture](#architecture)
- [Development](#development)
- [Measured results](#measured-results)
- [Documentation](#documentation)
- [License](#license)

---

## Why it exists

Most agents assume a workstation: a Python runtime, a package tree, half a
gigabyte of RAM, a browser. AXO AGENT assumes the opposite. It targets devices
that stay on and stay close — an Android phone under Termux, a Chromebook, a
small always-on server — where the binding constraint is memory, not throughput.

Three rules follow from that.

**One binary, no runtime.** `cargo build --release` produces `target/release/axo`.
Web assets are compiled in, memory lives in SQLite, and no interpreter starts in
the background. The release binary is 6.9 MiB and idles under 10 MB of RSS.

**The provider is a choice, not a dependency.** Any OpenAI-compatible endpoint
works: a hosted frontier model, or `llama.cpp` on the same machine. Context
budget, tool schemas, and token estimates adapt to whatever is selected, so a 3B
model on four cores is a supported configuration rather than a compromise.

**Nothing is faked.** Twenty of the sixty tools address a desktop session this
build does not have. They refuse with a specific reason instead of returning
plausible output, and the interface shows the refusal. The same rule governs
exits: a command that returns a non-zero status is reported as a failure, never
as a success with a long output.

## Preview

**Terminal UI — idle.** The header is a fixed system panel drawn once at start
up: model, provider, context budget, enabled tools, session, workspace, memory,
uptime, host, CPU. It does not animate, and it does not disappear while a turn
runs.

![Terminal UI, idle](docs/media/tui-idle.png)

**Terminal UI — turn in flight.** Presence moves to the status bar; the header
stays exactly where it was.

![Terminal UI, thinking](docs/media/tui-turn.png)

**Terminal UI — turn finished.** Tool calls appear as one-line chips with their
own status, and the transcript keeps the full record.

![Terminal UI, turn complete](docs/media/tui-tool.png)

**Web UI — home.** Model picker, new conversation, recent sessions, served by the
same binary.

![Web UI, home](docs/media/web-home.png)

**Web UI — conversation.** Streaming text, tool chips, and a token footnote for
every turn.

![Web UI, conversation](docs/media/web-chat.png)

## Install

Requires Rust 1.78 or newer.

```sh
git clone https://github.com/EXELYN404/axo-terminal
cd axo-terminal
cargo build --release
./target/release/axo --version
```

For Termux and Chromebook Linux, `scripts/build-termux.sh` wraps the same build
with the flag set that keeps the binary small, plus the device settings checklist
that `docs/TERMUX.md` expands.

## First run

```sh
export AXO_API_KEY=...                       # or OPENAI_API_KEY
./target/release/axo                         # terminal UI (default command)
./target/release/axo run "ringkas isi repo ini"
./target/release/axo serve --bind 0.0.0.0:8080
```

To run a model without any provider at all — weights download in the terminal
and inference happens inside `axo`, with no `llama.cpp` next to it:

```sh
./target/release/axo local                   # Dolphin 3.0 Qwen2.5 0.5B Q4_K_M, 379 MB, once
./target/release/axo local --quant Q8_0      # same model, ten times faster, 531 MB
./target/release/axo local --serve           # keep the loopback endpoint, no UI
```

`docs/LOKAL.md` covers the download layout, the measured speeds per quantisation,
and why the release build needs AVX2.

A bigger model can also be served the old way, by anything that speaks the OpenAI
API:

```sh
scripts/dev/local-model.sh                   # llama.cpp behind an OpenAI API
export AXO_BASE_URL=http://127.0.0.1:8975/v1 AXO_API_KEY=local
export AXO_MODEL=qwen2.5-3b-instruct AXO_TOOLS=terminal,read_file,search_files,todo_list
./target/release/axo
```

The `AXO_TOOLS` line matters on small models: the full sixty-schema catalogue is
roughly thirty thousand prompt tokens, and pre-filling that on four CPU cores
takes minutes. Naming a handful of tools cuts the prompt to a few hundred tokens
without changing a single schema in the contract.

## Terminal UI

`axo banner` prints the header without starting a session:

```
............                        axo@localhost
            ..,;:ccc,.                            ─────────────────────────────────────
          ......''';lxO.                          Model      qwen2.5-3b-instruct
.....''''..........,:ld;                          Provider   llama.cpp · 127.0.0.1:8975
           .';;;:::;,,.x,                         Context    128.000 token
      ..'''.            0Xxoc:,.  ...             Tools      60 (semua)
  ....                ,ONkc;,;cokOdc',.           Session    cli · 0 pesan
 .                   OMo           ':ddo.         Workspace  /workspace/project
                    dMc               :OO;        Memory     6 MB / 16 GB
                    0M.                 .:o.      Uptime     48 menit
                    ;Wd                           Host       Debian GNU/Linux 13 (trixie) 6.8.0-1055-gke
                     ;XO,                         CPU        AMD EPYC 9B14 · 4 core
                       ,d0Odlc;,..
                           ..',;:cdOOd::,.        ████████████████████████
                                    .:d;.':;.
                                       'd,  .'
                                         ;l   ..
                                          .o
                                            c
                                            .'
                                             .
```

| Key | Action |
|---|---|
| `Enter` | send the prompt |
| `Esc` | stop the running turn; quit when nothing is running |
| `Ctrl-C` | quit, cancelling the running turn first |
| `PageUp` / `PageDown` | scroll the transcript |

The header needs 108 columns and 34 rows. Below that the UI switches to a
three-line wordmark so the transcript keeps the space instead. Colour is
truecolor when `COLORTERM` advertises it, xterm-256 otherwise, and plain text when
`NO_COLOR` is set or `TERM=dumb`.

Terminal states carry meaning and are never decorative: `Thinking…` while the
model streams reasoning, a spinner with the tool name while a tool runs, a chip
afterwards, and the phase label in the footer when idle.

## Web UI

`axo serve` exposes the same agent over HTTP and serves the interface from
embedded assets, so there is nothing to deploy beside the binary.

| Route | Purpose |
|---|---|
| `GET /` | chat interface |
| `POST /api/chat` | one turn, streamed as SSE: `phase`, `text`, `reasoning`, `tool`, `compacted`, `usage`, `error` |
| `POST /api/cancel` | stop the running turn |
| `GET /api/status` | model, session, tool count, uptime |
| `GET /api/tools` | tool list with availability |
| `GET /api/models`, `POST /api/models/select` | catalogue, switch model at runtime |
| `GET /api/sessions`, `GET /api/sessions/{id}` | list and read conversations |
| `POST /api/sessions`, `POST /api/sessions/{id}/activate` | start or reopen a conversation |
| `DELETE /api/sessions/{id}` | delete a conversation |
| `GET /api/memory`, `PUT /api/memory` | `MEMORY.md` and `USER.md` |
| `GET /api/skills`, `GET /api/todos` | skill index, work plan |
| `GET /healthz` | liveness |

Every `/api/*` route requires a token: `Authorization: Bearer $AXO_WEB_TOKEN`, the
`axo_token` cookie, or a single visit to `/?token=...` which stores it. Binding to
a non-loopback address without a token is refused at start-up, because these
routes can run shell commands. Switching models rewires the client in place — the
agent, the media tools, and sub-agents keep running against the new endpoint
without a restart.

## Configuration

| Variable | Default | Purpose |
|---|---|---|
| `AXO_API_KEY` | — | provider key (`OPENAI_API_KEY` is also read) |
| `AXO_BASE_URL` | `https://api.openai.com/v1` | any OpenAI-compatible endpoint |
| `AXO_MODEL` | `gpt-4.1-mini` | model id sent to the provider |
| `AXO_TOOLS` | all enabled | comma list, or `none`, to narrow the catalogue |
| `AXO_HOME` | `~/.axo` | memory, sessions, todos, cron, skills |
| `AXO_WORKSPACE` | current directory | root the file tools may touch |
| `AXO_CONTEXT_WINDOW` | `128000` | budget the agent plans against |
| `AXO_TIMEOUT_SECS` | `600` | longest silence tolerated from the provider |
| `AXO_BIND` | `127.0.0.1:8080` | listen address for `serve` |
| `AXO_WEB_TOKEN` | — | required for non-loopback binds |
| `AXO_SEARCH_ENDPOINT`, `AXO_SEARCH_API_KEY` | — | search API for `web_search` |
| `AXO_IMAGE_MODEL` | `gpt-image-1` | model behind `image_generate` |
| `AXO_TTS_MODEL` | `gpt-4o-mini-tts` | model behind `text_to_speech` |
| `DISCORD_BOT_TOKEN` | — | unlocks the Discord tools |

Flags mirror the variables (`--model`, `--base-url`, `--tools`, `--workspace`,
`--home`, `--context-window`). `axo doctor` prints the resolved configuration, the
effective tool catalogue, and which integrations are armed.

State under `AXO_HOME`:

| Path | Contents |
|---|---|
| `MEMORY.md`, `USER.md` | durable notes the agent reads and rewrites |
| `sessions.db` | conversations, summaries, active session, settings |
| `kanban.db`, `todos.json`, `cron.json` | boards, work plan, schedules |
| `skills/` | markdown skills, indexed and injected by relevance |
| `models.json` | optional catalogue override |

## Models

`spec/models.json` ships inside the binary. `axo models` prints it, the web UI
offers it as a picker, and `~/.axo/models.json` extends it by group. Each entry
carries an `id`, a `base_url`, a `context_window`, and an optional `api_key_env`;
while that variable is empty the row is shown as needing a key, and the refusal
comes from the provider rather than from the interface. The model in use is always
listed under a `Dari AXO_MODEL` group, so the picker never hides the active one.

Entries also declare a `tools` policy — `true`, `false`, or a list of names — which
is what keeps a 350M model from receiving a prompt larger than its context.

An entry with `"local": true` is run by `axo` itself instead of behind a server.
It names the weights (`hf_repo`, `quant`, optional `hf_file`) and, the first time
it is selected, the GGUF is downloaded in the terminal into
`~/.axo/models/<id>/`. No `llama.cpp`, no second process, no API key.

## Tool catalogue

Sixty schemas are frozen into `spec/axo-contract.json`; forty are wired to real
code and twenty refuse explicitly.

| Domain | Tools | Examples |
|---|---|---|
| Filesystem | 4 | `read_file`, `write_file`, `patch`, `search_files` |
| Shell and code | 3 | `terminal`, `process_manage`, `execute_code` |
| Web and browser | 6 | `web_search`, `web_extract`, `browser_cdp`, `browser_exec` |
| Memory and planning | 3 | `memory`, `session_search`, `todo_list` |
| Skills | 3 | `skills_list`, `skill_view`, `skill_manage` |
| Scheduling | 2 | `cronjob_manage`, `setup_beat` |
| Kanban | 15 | `kanban_create`, `kanban_block`, `kanban_complete`, `kanban_schedule` |
| Media | 5 | `image_generate`, `text_to_speech`, `vision_analyze`, `video_generate` |
| Messaging | 3 | `discord`, `discord_admin`, `react_to_message` |
| Delegation and config | 3 | `delegate_task`, `manage_catalog`, `manage_connections` |
| Desktop session | 12 | `computer_use`, `read_terminal`, `focus_pane`, `gui_tour` |
| Interaction | 1 | `clarify` |

`terminal` runs under an idle timeout rather than a wall-clock cap, so a long build
survives as long as it keeps producing output. Cancellation propagates: `Esc` in
the TUI or `■` in the web UI kills the child process group, not just the stream.

## Component map

```
axo-terminal/
├── crates/
│   ├── axo-core/     engine: turn loop, transport, tools, memory, budget
│   ├── axo-tui/      terminal interface: header, transcript, composer, status
│   ├── axo-web/      HTTP surface: routes, SSE, embedded assets
│   ├── axo-local/    local inference: GGUF download, candle engine, loopback /v1
│   └── axo/          binary: CLI, configuration resolution, wiring
├── spec/             frozen contract and model catalogue
├── assets/           web interface and mascot package
├── scripts/          build, dev servers, soak and screenshot tooling
├── docs/             architecture, invariants, audits, device guide
└── .github/          CI: fmt, clippy, tests, smoke, release packaging
```

### `crates/axo-core` — engine

| Module | Responsibility |
|---|---|
| `agent.rs` | turn loop: prompt assembly, streaming, tool dispatch, retries, cancellation |
| `llm.rs` | OpenAI-compatible client, SSE parsing, usage accounting, idle timeout |
| `message.rs` | wire messages; `tool_calls` and `tool` pairing survives every transformation |
| `prompt.rs` | three-tier system prompt: identity, workspace facts, tool guidance |
| `compaction.rs` | context folding: model-written summary, deterministic fallback, single-transaction rewrite |
| `tokens.rs` | budget planning; prunes whole tool exchanges, never half of one |
| `memory.rs` | SQLite store for sessions, summaries and settings; `MEMORY.md` and `USER.md` |
| `contract.rs` | loads the frozen contract, exposes tool schemas and prompt constants |
| `models.rs` | catalogue loading, override merge, active-model persistence |
| `presence.rs` | five phases shared by both interfaces |
| `cancel.rs` | cancellation token shared by the interface, the turn and child processes |
| `tools/` | 13 modules: `fs`, `shell`, `web`, `memory_tool`, `skills`, `todo`, `session`, `cron`, `kanban`, `media`, `messaging`, `delegate`, `desktop` |

### `crates/axo-tui` — terminal interface

| File | Responsibility |
|---|---|
| `app.rs` | event loop, layout, transcript rendering, composer, status bar, key handling |
| `banner.rs` | static header: dragon art, agent facts panel, colour modes, compact fallback |

### `crates/axo-web` — HTTP surface

| File | Responsibility |
|---|---|
| `lib.rs` | axum router, token guard, SSE chat stream, session and model endpoints, asset serving |

### `crates/axo-local` — local inference

| Module | Responsibility |
|---|---|
| `download.rs` | Hugging Face resolve URLs, `.part` file, byte-exact completion check, progress on stderr |
| `engine.rs` | GGUF → candle weights, tokenizer rebuilt from GGUF metadata, ChatML ids, sampling loop with cancellation |
| `server.rs` | `/v1/models` and `/v1/chat/completions` on loopback, stream and non-stream, usage accounting |

### `crates/axo` — binary

| File | Responsibility |
|---|---|
| `main.rs` | subcommands (`tui`, `serve`, `run`, `banner`, `doctor`, `models`), flag and environment resolution, client and executor construction |

### Supporting directories

| Path | Contents |
|---|---|
| `spec/axo-contract.json` | 60 tool schemas and 10 prompt constants, frozen |
| `spec/models.json` | model catalogue for the picker |
| `assets/web/` | `index.html`, `app.css` (1.4k lines), `app.js` (0.8k lines), icons, mascot |
| `assets/axo-mascot/` | 50-file mascot package with provenance |
| `scripts/build-termux.sh` | device build plus settings checklist |
| `scripts/dev/mock-llm.py` | fake SSE provider for tests and demos |
| `scripts/dev/local-model.sh` | real `llama.cpp` provider |
| `scripts/dev/smoke-test.sh` | token gate, turn, cancel, endpoints |
| `scripts/dev/soak.sh` | hundreds of turns and cancellations, RSS curve |
| `scripts/dev/tui-snapshot.py`, `tui-png.py` | render the TUI without a terminal (pyte + Pillow) |
| `scripts/dev/banner_preview.py` | design preview for the header, HTML and PNG |

## Architecture

A turn is a loop, not a request.

1. The prompt is assembled from identity, workspace facts, memory files, the
   active session history, and the enabled tool schemas.
2. `tokens.rs` plans the budget. If the window does not fit, whole exchanges move
   out — a `tool_calls` message never loses its matching `tool` result.
3. The request streams. Reasoning deltas, text deltas, tool-call fragments and
   usage frames reach the interface as they arrive.
4. Each tool call runs under the shared cancellation token, and its result returns
   to the transcript with an explicit success or failure.
5. Under sustained context pressure, compaction folds the older half into a
   summary written by the model, falls back to a deterministic summary when the
   model cannot write one, then commits the note and the tail in one transaction.
6. The turn ends when the model answers without a tool call, or when the user
   cancels.

`docs/INVARIANTS.md` states the rules that outlive any refactor: schemas do not
change shape, protocol field names stay as the provider defines them, reasoning
prompts are not trimmed, and persistent memory and compaction are never removed.

## Development

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace                       # 180 tests
scripts/dev/mock-llm.py 8971 &               # provider without a key
scripts/dev/smoke-test.sh ./target/release/axo
scripts/dev/soak.sh ./target/release/axo 200
python3 scripts/dev/tui-png.py ./target/release/axo docs/media/tui-idle.png --cols 120 --rows 40
```

CI runs formatting, clippy with warnings denied, the full test suite, a web smoke
test, and a pseudo-terminal render check on every push to `main`, then packages
the release binary.

## Measured results

| Metric | Value |
|---|---|
| Tool schemas | 60 dispatched, 40 wired end to end, 20 refuse with a reason |
| Tests | 180 (`cargo test --workspace`) |
| Release binary | 9.4 MiB, `opt-level=z`, LTO, strip, `panic=abort`, candle kernels at `opt-level=3` |
| Local model, Q8_0 0.5B | 17.9 tok/s, RSS ≈ 1.2 GB, no `llama.cpp` |
| Local model, Q4_K_M 0.5B | 1.7 tok/s, RSS ≈ 0.9 GB (k-quant kernels are not vectorised) |
| Tokenizer parity | 6/6 samples identical to `tokenizer.json` |
| Idle RSS | 9.7 MB |
| Peak RSS | 14.3 MB over 200 consecutive turns with compaction active |
| Web surface | 17 routes, token-guarded, SSE streaming |
| Cancellation | stream, turn and child process group |

The figures come from `docs/AUDIT-FINAL.md` and were measured on this machine
rather than estimated; the soak script reproduces the memory curve.

## Documentation

| Document | Contents |
|---|---|
| `docs/ARCHITECTURE.md` | module boundaries and data flow |
| `docs/INVARIANTS.md` | rules that must survive every change |
| `docs/AUDIT-FINAL.md` | what was measured, how, and what it proved |
| `docs/TERMUX.md` | phone and Chromebook setup, battery and wake-lock notes |
| `docs/LOKAL.md` | local models: download, quants, speeds, tokenizer parity |
| `docs/VERIFIKASI-MODEL.md` | real-model runs and the defects they exposed |
| `docs/AUDIT-TAHAP1.md` | first-stage audit, kept for the record |

## License

MIT. Third-party attributions are recorded in `NOTICE`; reference copies of
attributed sources live in `upstream/` for audit and are not built. The mascot
package is documented in `assets/axo-mascot/PROVENANCE.md`.
