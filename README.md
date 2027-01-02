# AXO AGENT

An agent that runs in your terminal and your browser. One static Rust binary, no
Python at runtime, no Node build step, no asset directory.

AXO AGENT is built on the architecture of
[NousResearch/hermes-agent](https://github.com/NousResearch/hermes-agent): the same
tool JSON Schemas, the same system-prompt text, the same memory stores and the same
agent loop, re-implemented in Rust so it fits a 2 GB Android phone or a 2.7 GB
Chromebook running for days.

```
$ axo serve --bind 0.0.0.0:8080 --token "$(openssl rand -hex 12)"
AXO AGENT web ready on http://0.0.0.0:8080
```

## What it is

| Piece | Detail |
| --- | --- |
| Engine | `crates/axo-core` — agent loop, prompt assembly, tool executors, SQLite store, compaction |
| Web | `crates/axo-web` — axum + rust-embed, SSE streaming, the Axo companion avatar |
| Binary | `crates/axo` — `axo serve`, `axo chat`, `axo --version` |
| Model | AxoLLM: a keyless OpenAI-compatible router over free endpoints, with BYOK on top |

Measured on this machine (`--release`, `strip`, `lto`, `opt-level="z"`):

| Metric | Value |
| --- | --- |
| Binary | 4.9 MB |
| RSS at rest | 6.0 MB |
| RSS after a tool-calling turn | 7.9 MB |
| Tests | `cargo test` — 17 engine tests, all green |
| Hermes parity | 12/12 tool schemas and 7/7 prompt blocks byte-identical (`scripts/dev/verify-hermes-parity.py`) |

## Build

```bash
cargo build --release          # x86_64-unknown-linux-gnu (Chromebook, server)
```

Android / Termux (aarch64):

```bash
rustup target add aarch64-linux-android
cargo build --release --target aarch64-linux-android
```

`rusqlite` is compiled with `bundled` SQLite and `reqwest` uses rustls, so the
result needs no system libraries beyond libc.

## Run

```bash
axo serve --bind 127.0.0.1:8080                 # web chat
axo chat                                        # terminal chat
axo chat --session kerja --tools terminal,read_file
```

State lives in `AXO_HOME` (default `~/.axo`):

```
~/.axo/
├── sessions.db     # sessions + messages + kv (SQLite, WAL)
├── MEMORY.md       # agent notes, injected into every turn
├── USER.md         # user profile, injected into every turn
├── SOUL.md         # optional custom identity (replaces the default identity line)
└── skills/         # <category>/<name>/SKILL.md, indexed in the prompt
```

### Environment

| Variable | Meaning |
| --- | --- |
| `AXO_HOME` | state directory (default `~/.axo`) |
| `AXO_MODEL` | pin one model instead of the AxoLLM rotation |
| `AXO_API_KEY` | BYOK key, tried before the free catalogue |
| `AXO_BASE_URL` | BYOK endpoint (default `https://api.openai.com/v1`) |
| `AXO_TOOLS` | comma-separated tool names to advertise |
| `AXO_CONTEXT_WINDOW` | token budget that triggers compaction (default 128000) |
| `AXO_MAX_ITERATIONS` | tool-call rounds per turn (default 40) |
| `AXO_TOOL_TIMEOUT_SECS` | per-tool wall clock (default 600) |
| `AXO_TOKEN` | bearer token for the web server |
| `AXO_MEMORY_LIMIT` | character budget for MEMORY.md/USER.md (default 4000) |

## Tools

The catalogue is Hermes', unchanged: `terminal`, `read_file`, `write_file`,
`patch`, `search_files`, `web_search`, `web_extract`, `memory`, `skills_list`,
`skill_view`, `session_search`, `todo_list`. `assets/tools/*.json` holds the
schemas verbatim; `crates/axo-core/src/tools.rs` holds the executors.

## The web shell

`axo serve` serves Axo's own frontend, unchanged. `web/` is the upstream
Axo Muse app (React + Vite + TypeScript, `package.json` name `axo`), copied
verbatim; the only edits are display strings that carry the product name
(`AXO AGENT`) and the mode hints in `web/src/lib/modes.ts`. The layout,
components, stylesheets, mascot, gestures and page structure are upstream's,
so the shell looks and moves like Axo because it is Axo's code.

```
web/src/            upstream UI: pages, components, lib, shared types
web/public/         mascot art, icons, manifest
web/dist/           `npm run build` output, embedded by rust-embed
crates/axo-web/src/lib.rs    static serving + auth (cookie `axo_token`)
crates/axo-web/src/muse.rs   the Muse API contract, answered by axo-core
```

Muse speaks its own API; `muse.rs` translates that contract onto the engine
instead of changing the engine:

| Muse surface | Endpoint | Engine |
| --- | --- | --- |
| Chat stream | `POST /v1/chat` | `Agent::run_turn` — `meta`, `delta`, `tool`, `error` SSE frames |
| Engine facts | `GET /health`, `GET /api/freellmapi/status` | AxoLLM catalogue, skills count, workspace |
| BYOK | `GET`/`POST /api/freellmapi/keys`, `DELETE /api/freellmapi/keys/{id}` | key list in the session store |
| Memory vault | `GET`/`POST /api/memory`, `PATCH`/`DELETE /api/memory/{id}` | `MEMORY.md` + `USER.md` entries |
| Skills | `GET /api/skills/search` | `AXO_HOME/skills/*` |
| Projects | `GET /api/projects`, `POST /api/projects/template` | the workspace tree |
| Files | `GET /api/files`, `/manifest`, `/download` | workspace files, path-checked |
| Terminal | `POST /api/terminal/exec` | `sh -lc` in the workspace, tool timeout |
| Run panel | `GET /api/run/runtime`, `POST /api/run/prepare` | platform + project snapshot |
| Browser | `GET /api/browser/status`, `/fetch` | the engine's HTTP client |

The composer's mode chip sends `mode`; the engine appends that one line as a
trailing `## Mode` section, so the Hermes instructions above it stay
byte-for-byte intact. Every other engine surface (`/api/tools`, `/api/memory`
files, sessions, `/api/stop`) still answers under its own path for the CLI and
for future screens.

## The mascot

The mascot is Axo's, taken from the upstream app (`web/public/`): the plush
body, the CSS face and the header avatar. The TUI banner is the same character
drawn in Unicode blocks. `assets/axo-mascot.png` and `assets/axo-favicon.png`
keep the source art the README and the icons were made from.

## Documentation

- [`docs/HERMES-PARITY.md`](docs/HERMES-PARITY.md) — what was ported from Hermes, where it came from, and what is deliberately not here yet
- [`docs/INVARIANTS.md`](docs/INVARIANTS.md) — the rules that keep the agent's intelligence intact
- [`AGENTS.md`](AGENTS.md) — how to work in this repository

## Licence

MIT.
