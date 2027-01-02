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
| `AXO_RUNTIME_MODE` | `standard` (device shell) or `isolated` (Alpine under proot) |
| `AXO_PROOT` | path to the proot binary; the APK ships one as `libproot.so` |
| `AXO_ROOTFS_URL` | rootfs archive used by the Isolated Linux install (default Alpine aarch64) |

## Runtime environments

`terminal` runs in one of two sandboxes, chosen in Settings and remembered
across restarts:

- **Standard** — the device's own shell inside the workspace. Android's bundled
  toybox plus the static toybox in `filesDir/bin`, a strict path jail around the
  workspace, no setup, a few megabytes of RSS.
- **Isolated Linux** — Alpine running under proot. The engine downloads the
  rootfs itself (~3.5 MB, on demand, with a progress bar in Settings) and binds
  the workspace to `/workspace`, so `apk add python3` works and the agent gets
  `python`, `node` and friends. The APK carries `libproot.so` and `libtalloc.so`
  in `jniLibs`; `scripts/android/fetch-proot.sh` fetches, patches and packages
  them at build time.

## Updates

The app updates itself. `build-apk.yml` publishes `version.json` beside the APK
on every release; the web shell compares `versionCode` with the installed build,
shows the in-app sheet with the changelog, and hands the APK URL to
`UpdateManager`, which streams it into cache and opens the package installer.
No browser, no `DownloadManager`, no uninstall — provided every build is signed
with the same key, which is why `AXO_KEYSTORE_BASE64` and its passwords live in
repository secrets.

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

The shell keeps Axo's look but carries Hermes' surfaces. `muse.rs` still answers
the chat stream and the account gate; everything else comes from the engine:

| Tab | Endpoint | Engine |
| --- | --- | --- |
| Chat | `POST /v1/chat` | `Agent::run_turn` — `meta`, `delta`, `tool`, `error` SSE frames |
| Skills | `GET`/`POST /api/skills`, `PUT`/`DELETE /api/skills/{name}`, `POST /api/skills/install` | `AXO_HOME/skills/*/SKILL.md`, the files `skills_list` and `skill_view` read |
| Memory | `GET`/`PUT /api/memory/file?target=memory\|user` | `MEMORY.md` and `USER.md`, byte budget enforced |
| Workspace | `GET /api/workspace`, `/api/workspace/file`, `POST /api/terminal/exec` | the workspace tree and `sh -lc`, path-checked |
| Cron | `GET`/`POST /api/cron`, `PATCH`, `DELETE`, `POST /api/cron/{id}/run` | background turns in their own session |
| Settings | `GET`/`POST /api/engine`, `GET /api/tools` | provider choice (AxoLLM or BYOK), model pin, toolset catalogue |

The composer carries two chips instead of a mode picker: the provider and model
answering right now, and the number of loaded toolsets. Tapping either lists the
real catalogue. Nothing else in the field changed.

Muse's own extras are gone: the subscription pill, the voice-call button and its
ringtone stack, the plan and updater cards, and the goals, projects and browser
tabs. Their routes were removed from `muse.rs`; the account gate, the chat
stream, the terminal panel and the mascot stay.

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
