<p align="center">
  <img src="assets/axo-mascot-96.png" width="96" alt="Axo, the AXO AGENT mascot">
</p>

<h1 align="center">AXO AGENT</h1>

<p align="center">
  <strong>A local-first autonomous agent with an ultra-lightweight footprint.</strong><br>
  One static Rust binary: no Python at runtime, no account, no server in the loop.
</p>

<p align="center">
  <a href="https://github.com/EXELYN404/axo-terminal/releases/tag/android"><img alt="Android release" src="https://img.shields.io/badge/Android%20APK-0.1.5-FFB6C1?style=flat-square"></a>
  <a href="https://github.com/EXELYN404/axo-terminal/actions/workflows/build-apk.yml"><img alt="Build status" src="https://github.com/EXELYN404/axo-terminal/actions/workflows/build-apk.yml/badge.svg?branch=main"></a>
  <img alt="Platforms" src="https://img.shields.io/badge/platform-Android%20%7C%20ChromeOS%20%7C%20Linux-1f6feb?style=flat-square">
  <img alt="Engine" src="https://img.shields.io/badge/engine-Rust%20static%20binary-111827?style=flat-square">
  <a href="https://github.com/EXELYN404/axo-terminal/releases"><img alt="Downloads" src="https://img.shields.io/github/downloads/EXELYN404/axo-terminal/total?style=flat-square&label=downloads"></a>
  <img alt="License" src="https://img.shields.io/badge/license-MIT-2ea44f?style=flat-square">
</p>

<p align="center">
  <a href="https://github.com/EXELYN404/axo-terminal/releases/tag/android"><strong>Download the APK</strong></a>
  &nbsp;·&nbsp;
  <a href="docs/INVARIANTS.md">Invariants</a>
  &nbsp;·&nbsp;
  <a href="docs/RELEASING.md">Releasing</a>
</p>

---

## Overview

AXO AGENT is an autonomous agent that runs entirely on the device it is installed
on. The engine is a single statically linked Rust binary: the agent loop, the tool
executors, the SQLite session and memory store, the HTTP client and the web server
are all compiled into it, with the chat interface embedded through `rust-embed`.
There is no Python interpreter, no Node process, and no asset directory to keep in
sync.

The design target is the workload, not the demo: an agent that starts instantly,
holds a resident footprint under 25 MB, and keeps answering for weeks without
drifting upward in memory. Every layer — the store, the stream, the sandbox, the
UI — is written against that budget.

### Performance profile

| Property | Measured |
| --- | --- |
| **Ultra-lightweight footprint** | 7.5 MB RSS serving the interface, flat after 300 requests |
| **Instant cold start** | 12 ms from exec to the first HTTP 200 |
| **24/7 background resilience** | buffers owned per request, history loaded lazily from SQLite, RSS flat under sustained load |

### Build profile

| Measured | Value |
| --- | --- |
| Engine RSS, idle | 7.1 MB |
| Engine RSS, serving the UI | 7.5 MB |
| Engine RSS after 300 requests | 7.5 MB (flat) |
| Cold start to first response | 12 ms |
| Engine binary, x86_64 release | 14.0 MB, of which 9.4 MB is the embedded UI |
| Android APK, arm64-v8a | 8.6 MB |
| Tests | 46, `cargo test --workspace` |

Numbers come from `--release` builds with `opt-level = "z"`, `lto = true`,
`codegen-units = 1`, `strip = true` and `panic = "abort"`.

## Screenshots

| Chat | Action cards and tool log |
| --- | --- |
| ![Chat](docs/screenshots/chat.png) | ![Thread](docs/screenshots/thread.png) |
| **Split artifact preview** | **Syntax-highlighted code** |
| ![Split preview](docs/screenshots/split-preview.png) | ![Code block](docs/screenshots/code-block.png) |
| **On a phone** | **Runtime and settings** |
| ![Mobile](docs/screenshots/mobile.png) | ![Runtime](docs/screenshots/runtime.png) |

## Capabilities

### Zero-setup inference engine (AxoLLM)

The engine ships with a keyless OpenAI-compatible router that rotates across a
catalogue of free endpoints, so a fresh install answers its first message without
configuration. Bring your own key and the router steps aside: `AXO_API_KEY` and
`AXO_BASE_URL` take priority over the free catalogue, and a model can be pinned
with `AXO_MODEL`. A failing endpoint falls through to the next candidate instead
of ending the turn.

### Autonomous multi-step execution

Fifteen tools, each described by a strict JSON Schema: `terminal`, `read_file`,
`write_file`, `patch`, `search_files`, `web_search`, `web_extract`, `memory`,
`skills_list`, `skill_view`, `skill_manage`, `session_search`, `todo_list`,
`delegate_task`, `cronjob_manage`. The loop keeps calling tools until the task is
finished or `AXO_MAX_ITERATIONS` (default 40) is reached.

- **Parallel sub-agents** — `delegate_task` hands a scoped job to a child agent
  that runs its own tool loop and reports back, so independent branches of a task
  do not serialize.
- **Self-managed skills** — `skill_manage` writes `SKILL.md` files into
  `AXO_HOME/skills/`, which the prompt index and the Skills tab read back.
- **Scheduling** — `cronjob_manage` registers background turns in their own
  sessions, visible in the Cron tab.
- **Memory** — `MEMORY.md` and `USER.md` are injected into every turn, edited by
  the `memory` tool, and budgeted by `AXO_MEMORY_LIMIT`.
- **Context compaction** — history is summarised when the prompt passes
  `AXO_CONTEXT_WINDOW` (default 128000 tokens), so a long session does not
  silently lose its thread.

### Dual-mode local sandbox

The `terminal` tool runs in one of two sandboxes, chosen in Settings and
remembered across restarts.

| | Standard | Isolated Linux |
| --- | --- | --- |
| Shell | device shell inside the workspace | Alpine under proot |
| Workspace | jailed to the workspace directory | mounted at `/workspace` |
| Setup | none | rootfs downloaded on demand (~7.4 MB, progress in Settings) |
| Available | the device's own utilities | `apk`, `python3`, `node`, and anything else Alpine packages |

Isolated mode is a real Linux userland: `apk add python3 nodejs` works, and the
agent installs what a task needs without touching the host. The APK carries
`libproot.so` and `libtalloc.so`; the desktop build uses the system proot and
detects whether it understands `--link2symlink` before passing it.

### Federated keyless web search and content reader

`web_search` queries a pool of backends — SearXNG instances, DuckDuckGo, Wikipedia,
GitHub and Stack Exchange — and merges the answers, so a rate limit on one source
degrades the result instead of failing the turn. No API key is involved.
`web_extract` reads the pages it finds and returns the text.

### Live artifact preview and in-app updates

Files the agent writes appear in a split preview beside the thread: HTML renders in
a sandboxed frame, Markdown and images render directly, and every artifact can be
opened full-screen. The download button takes the file on screen, or the whole
workspace as a zip, through `/api/download/{file,project}` — attachments, so the
WebView hands them to the system download manager instead of replacing the app.

The app updates itself. `version.json` is published next to the APK on every build;
the shell compares `versionCode` with the installed build, shows the changelog, and
streams the APK through `UpdateManager` into the package installer. No browser, no
uninstall, no sideload dance — the rolling release is signed with one key kept in
repository secrets.

### Messaging gateways

The engine answers from Telegram and WhatsApp as well as from the app, with a
webhook endpoint for the Meta Cloud API and a long-poll worker for Telegram. A task
started from a phone continues on the device, 24/7, because the engine is the same
process in both cases.

## Installation

### Android (arm64, Android 8.0+)

1. Download the APK from the [rolling `android` release](https://github.com/EXELYN404/axo-terminal/releases/tag/android);
   the file name carries the version that [`version.json`](https://github.com/EXELYN404/axo-terminal/releases/download/android/version.json)
   reports.
2. Open it and allow installs from this source when Android asks.
3. Launch **AXO AGENT**; the engine starts on `127.0.0.1:8787` and the interface
   opens in a WebView.

Later versions install over the top through the in-app updater. The published
`version.json` carries the version code, size and SHA-256 of the current build:

```
https://github.com/EXELYN404/axo-terminal/releases/download/android/version.json
```

### Chromebook and Linux

Build the engine, then serve it:

```bash
git clone https://github.com/EXELYN404/axo-terminal.git
cd axo-terminal

cargo build --release -p axo          # x86_64-unknown-linux-gnu
./target/release/axo serve --bind 127.0.0.1:8080
```

For Termux on Android, or any aarch64 Linux:

```bash
rustup target add aarch64-linux-android
cargo build --release --target aarch64-linux-android -p axo
```

`rusqlite` is built with `bundled` SQLite and `reqwest` uses rustls, so the binary
needs nothing beyond libc. Terminal-only use:

```bash
axo chat
axo chat --session kerja --tools terminal,read_file
```

### Configuration

State lives in `AXO_HOME` (default `~/.axo`):

```
~/.axo/
├── sessions.db     # sessions, messages, kv (SQLite, WAL)
├── MEMORY.md       # agent notes, injected into every turn
├── USER.md         # user profile, injected into every turn
├── SOUL.md         # optional identity override
└── skills/         # <category>/<name>/SKILL.md, indexed in the prompt
```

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
| `AXO_MEMORY_LIMIT` | character budget for `MEMORY.md`/`USER.md` (default 4000) |
| `AXO_RUNTIME_MODE` | `standard` (device shell) or `isolated` (Alpine under proot) |
| `AXO_PROOT` | path to the proot binary; the APK ships one as `libproot.so` |
| `AXO_ROOTFS_URL` | rootfs archive used by the Isolated Linux install |

## Footprint

Measured from this repository's release build; the Android column is the arm64
payload inside the APK.

| | Android (arm64) | Chromebook / Linux (x86_64) |
| --- | --- | --- |
| Engine | `libaxo.so` 13.4 MB | `axo` 14.0 MB |
| Sandbox helper | proot 0.3 MB + toybox 0.9 MB | system proot, none bundled |
| Install package | APK 8.6 MB | single tarball |
| Engine RSS, idle | 7.1 MB | 7.1 MB |
| Engine RSS, UI open | 7.5 MB | 7.5 MB |
| Runtime dependencies | none (static, libc only) | none (static, libc only) |
| Resident footprint | 7.5 MB, inside a 25 MB budget | 7.5 MB, inside a 25 MB budget |
| Baseline platform | Android 8.0, arm64-v8a | ChromeOS Linux container, any glibc Linux |

The chat interface runs in the platform WebView, which the device already keeps in
memory; the agent itself adds the figures above.

## Architecture

```
crates/axo-core     agent loop, prompt assembly, tool executors, SQLite store,
                    compaction, memory, AxoLLM router, sandbox runtime
crates/axo-web      axum server, rust-embed asset serving, SSE streaming,
                    chat API contract, messaging gateways
crates/axo          the CLI: axo serve, axo chat, axo --version
web/                React + Vite chat shell, built into web/dist and embedded
android-app/        Android shell: WebView, foreground service, updater
assets/tools/       the fifteen tool JSON schemas
```

The stream is Server-Sent Events (`meta`, `delta`, `tool`, `error`), the store is
SQLite in WAL mode with lazy history loading, and every long-lived task is owned by
the request that started it, so a closed tab releases its buffers.

## Documentation

- [`docs/INVARIANTS.md`](docs/INVARIANTS.md) — the rules that keep the agent's intelligence intact
- [`docs/RELEASING.md`](docs/RELEASING.md) — how the APK and the desktop releases are built, signed and pruned
- [`AGENTS.md`](AGENTS.md) — how to work in this repository

## License

MIT.
