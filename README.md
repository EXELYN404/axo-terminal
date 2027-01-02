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

`axo serve` embeds one page: a three-column agent console, not a phone chat.
Axo supplies the palette and the mascot; the layout is this project's own, built
for a desktop browser and collapsed to a drawer plus a sheet on a phone.

```
┌──────────┬───────────────────────────┬───────────────┐
│ rail     │ stage                     │ inspector     │
│ brand    │ title · model · actions   │ Ringkasan     │
│ new chat │ thread: turns, tool cards │ Todo · Alat   │
│ search   │ composer · queue · meter  │ Memori·Skill  │
│ sessions │                           │ Setelan       │
└──────────┴───────────────────────────┴───────────────┘
```

Every capability of the engine has a surface, and each surface reads and writes
through the same core the CLI uses:

| Surface | What it does | Endpoint |
| --- | --- | --- |
| Thread | streamed answers, tool cards with arguments and output, queued messages, stop | `POST /api/chat`, `POST /api/stop` |
| Ringkasan | tokens in/out, context gauge, model pin, session and workspace facts | `GET /api/state`, `GET`/`POST /api/models` |
| Todo | the session's `todo_list` state | `GET /api/todos` |
| Alat | catalogue with the exact JSON Schema sent to the model | `GET /api/tools` |
| Memori | `MEMORY.md`, `USER.md`, `SOUL.md` edited in place | `GET`/`PUT /api/memory`, `GET`/`PUT /api/soul` |
| Skill | installed `SKILL.md` index and bodies | `GET /api/skills`, `/api/skills/{name}` |
| Setelan | temperature, iteration cap, context budget, memory budget — applied live and saved to `AXO_HOME/config.json` | `GET`/`PUT /api/settings` |
| Sessions | day groups, search, rename, export, delete | `GET`/`POST /api/sessions`, `PATCH`/`DELETE /api/sessions/{id}`, `GET /api/sessions/{id}/export` |

The status bar under the composer reports the phase, the token counters and the
context meter; the rail dot mirrors the phase. Nothing in the engine knows the
web exists.

## The mascot

The mascot is Axo's plush: the cat-eared hood, cream face and headphones from
[`EXELYN404/axo`](https://github.com/EXELYN404/axo)
(`design/axo-identity/assets/companion.svg` + `public/brand/axo-plush.png`),
rendered once to `assets/axo-mascot.png` and shipped as a plain image. The web
shell uses it in the rail, the empty state, the assistant avatar and the favicon.

## Documentation

- [`docs/HERMES-PARITY.md`](docs/HERMES-PARITY.md) — what was ported from Hermes, where it came from, and what is deliberately not here yet
- [`docs/INVARIANTS.md`](docs/INVARIANTS.md) — the rules that keep the agent's intelligence intact
- [`AGENTS.md`](AGENTS.md) — how to work in this repository

## Licence

MIT.
