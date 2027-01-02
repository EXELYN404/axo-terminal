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

`axo serve` embeds one page. Its layout, components and motion are Axo's: the
slide-over drawer with day-grouped history, the empty chat screen with the
mascot, wordmark and prompt cards, the floating glass tab bar, the composer with
the mode chip, and the panel pages. The stylesheets in `assets/web/muse/` are
copied from Axo, so the shell is the same design system rather than a lookalike.

Every capability of the engine has a tab:

| Tab | Surface | Endpoint |
| --- | --- | --- |
| Chat | streamed turns, tool cards, stop | `POST /api/chat`, `POST /api/stop` |
| Memori | `MEMORY.md` and `USER.md`, edited in place | `GET`/`PUT /api/memory` |
| Skill | installed `SKILL.md` index and bodies | `GET /api/skills`, `/api/skills/{name}` |
| Todo | the session's `todo_list` state | `GET /api/todos` |
| Alat | tool catalogue, model choice, usage, context | `GET /api/tools`, `GET`/`POST /api/models` |

Sessions live in the drawer: `GET /api/sessions`, `POST /api/sessions`,
`POST /api/sessions/{id}/activate`, `DELETE /api/sessions/{id}`, and
`GET /api/search?q=` searches the whole stored transcript.

Composer modes (Chat, Dokumen, Riset, Koding, Slide, Tabel) append one
instruction line to the message; they never change the tool schemas or the
system prompt.

## The companion

The mascot is Axo: the plush body from
[`EXELYN404/axo`](https://github.com/EXELYN404/axo) (`assets/web/axo-plush.png`),
with the CSS face, ears, headphones and laptop from `companion-avatar.css`. It
idles, glances and blinks on its own; the agent's phases drive the rest —
thinking sways, streaming puts the headphones on and types, a tool call tilts the
body, an error shakes, and a finished answer smiles.

## Documentation

- [`docs/HERMES-PARITY.md`](docs/HERMES-PARITY.md) — what was ported from Hermes, where it came from, and what is deliberately not here yet
- [`docs/INVARIANTS.md`](docs/INVARIANTS.md) — the rules that keep the agent's intelligence intact
- [`AGENTS.md`](AGENTS.md) — how to work in this repository

## Licence

MIT.
