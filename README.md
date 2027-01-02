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

`axo serve` embeds Axo's own phone shell: the stylesheets in `assets/web/muse/`
are Axo's, copied verbatim (`tokens`, `axo-shell`, `axo-home`, `axo-chat`,
`axo-pages`, `axo-skin`, `companion-avatar`), and the markup uses Axo's class
names, so the shell looks and moves like Axo because it is Axo's CSS.

```
┌───────────────────────────┐
│ ☰      • siap      ⌗   ◐  │  topbar
│                           │
│          (mascot)         │  home: the companion, the wordmark,
│         AXO AGENT         │  one greeting line
│    Selamat malam          │
│  ┌─────────────────────┐  │
│  │ prompt card      ▸  │  │  openings, glass, 18px
│  ╰─────────────────────╯  │
│  ╭─────────────────────╮  │
│  │ Chat  field     (↑) │  │  composer: mode chip, field, accent key
│  ╰─────────────────────╯  │
│    ╭───────────────────╮  │
│    │ ◉  ◫  ⚒  ☑  ⚙   │  │  floating glass tab bar
│    ╰───────────────────╯  │
└───────────────────────────┘
```

The column is the app at every width: a 520px paper column on a desktop, the
full screen on a phone. `assets/web/agent.css` is the only local layer and it
holds what Axo gets from Tailwind — the resets, the frame, the thread, the
drawer scrim, the toast — plus one restatement of Axo's `max-width: 767px`
layout rules, which a 520px column would otherwise never match.

Every capability of the engine has a surface, and each surface reads and writes
through the same core the CLI uses:

| Surface | What it does | Endpoint |
| --- | --- | --- |
| Home | mascot, wordmark, greeting, four openings, composer | `GET /api/state` |
| Chat | streamed Markdown, tool cards with arguments and output, stop, queued messages | `POST /api/chat`, `POST /api/stop`, `GET /api/messages` |
| Drawer | day groups, title filter plus content search, new chat, rename, export, delete | `GET`/`POST /api/sessions`, `PATCH`/`DELETE /api/sessions/{id}`, `GET /api/sessions/{id}/export`, `GET /api/search` |
| Memori | `MEMORY.md`, `USER.md`, `SOUL.md` edited in place, budget meter | `GET`/`PUT /api/memory`, `GET`/`PUT /api/soul` |
| Alat | usage, model chips plus "Otomatis", the tool catalogue with the exact JSON Schema, the skill index | `GET /api/tools`, `GET`/`POST /api/models`, `GET /api/skills` |
| Todo | the session's `todo_list` state | `GET /api/todos` |
| Setelan | temperature, iteration cap, context budget, memory budget — applied live and saved to `AXO_HOME/config.json` | `GET`/`PUT /api/settings` |

The composer's mode chip (Chat, Dokumen, Riset, Koding, Slide, Tabel) appends
one instruction line after the user's words, never before: the engine titles a
conversation from the start of its first message, and the transcript strips the
line again. The status under the composer reports the phase, the token counters
and the context meter. Nothing in the engine knows the web exists.

## The mascot

The mascot is Axo's companion, exactly as Axo draws it: the plush body from
[`EXELYN404/axo`](https://github.com/EXELYN404/axo)
(`public/brand/axo-plush.png`, served at `/brand/axo-plush.png`) with the CSS
face, headphones and laptop from `companion-avatar.css`. While a turn runs the
`working` class puts the headphones and laptop on; the header pill and the
status dot carry the phase. The favicon is the rendered PNG
(`assets/axo-favicon.png`).

## Documentation

- [`docs/HERMES-PARITY.md`](docs/HERMES-PARITY.md) — what was ported from Hermes, where it came from, and what is deliberately not here yet
- [`docs/INVARIANTS.md`](docs/INVARIANTS.md) — the rules that keep the agent's intelligence intact
- [`AGENTS.md`](AGENTS.md) — how to work in this repository

## Licence

MIT.
