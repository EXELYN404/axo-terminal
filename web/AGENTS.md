# AGENTS.md

## Language

- Keep repository documentation, code comments, identifiers, and commit messages in English.
- When talking to the user, match the language they use in the conversation.
- Never translate user-authored content, chat history, or model output as UI copy.

## Project

Axo is a personal AI agent by **Exelyn Research**: one calm, mobile-first interface for chat,
documents, research, coding, slides, and spreadsheets, backed by a native Rust engine.

- The web UI is React 19 + Vite, served on `12001`.
- `axo-rust/` is the engine: an `axum` server on `12000`, SQLite storage, an OpenAI-compatible
  model router, an FTS5 skill registry, and a headless browser.
- `src-tauri/` is the native shell for the Windows EXE and Android APK builds (Tauri v2).
- Conversation history, goals, and preferences live on the device. There is no sign-in.

## Layout

- `src/` — React app: `App.tsx` shell, `pages/`, `components/`, `lib/`, `styles/`
- `shared/types.ts` — the contract shared by the UI and the Rust engine
- `axo-rust/crates/` — `axo-server`, `axo-agent`, `axo-skill-loader`, `axo-browser` (Obscura
  stealth engine first, headless Chromium as the fallback),
  `axo-workspace`, `axo-verifier`
- `src-tauri/` — Tauri v2 shell, icons, bundle configuration
- `tests/` — Vitest unit tests
- `scripts/` — asset and release helpers
- `docs/` — development and behaviour notes

## Commands

```bash
npm ci                 # always available dependencies
./dev-all.sh           # axo-server on 12000 + Vite on 12001
npm run check          # tsc --noEmit + vitest run
npm run build          # type-check and production web build
npm run icons          # regenerate PWA icons from public/icon.svg
cargo test --manifest-path axo-rust/Cargo.toml
cargo build --release --manifest-path axo-rust/Cargo.toml -p axo-server
```

## Conventions

- Commit automatically once a logical change is complete and its checks pass; do not push
  unless asked. Use Conventional Commits, one logical change per commit.
- Run `npm run check` and `npm run build` before committing UI work; run `cargo test` before
  committing engine work. State which checks were not run and why.
- Never fabricate model output. Every reply comes from the configured LLM. If no provider is
  reachable, return an explicit error event; never a templated or cached "answer".
- Report verification by the evidence it rests on: unit tests, a native build, a real HTTP call,
  or a screenshot of a running build.
- Keep secrets out of the repository: no keys, tokens, account IDs, or private hostnames in
  source, fixtures, docs, commit messages, or screenshots.

## UI standards

- One design language: elevated glass surfaces, precise radii, quiet typography, no loud
  primary colours. Accent is silver-cyan (`#38BDF8`); never raw green/red buttons.
- Every component reads its colours from the theme variables in `src/styles/tokens.css` so
  `data-theme="dark"` and `data-theme="light"` both stay consistent.
- Motion follows touch: springs for gesture-driven movement, short fades for non-interactive
  changes, and Reduce Motion turns large movement into a crossfade.
- Five bottom tabs only: Chat, Projects, Browser, Goals, Settings. The chat history lives in the
  left drawer (edge swipe on mobile, header button on desktop), not in a sixth tab.
- One cream plush mascot at a time: the empty Chat screen shows the large mascot in the middle
  and hides the header pill completely; an active conversation shows only the small header
  mascot and keeps the thread unobstructed.
- While a reply streams the mascot wears headphones and types on a laptop, and a live progress
  capsule under its name follows the newest stream step (thinking, reading, writing, running
  commands, composing, review needed).
- The same presence (`axoPresence`, `axoProgress`, `axoState`) drives the floating overlay:
  an always-on-top `overlay.html` window in `src-tauri` and an Android foreground overlay
  service in `src-tauri/plugins/tauri-plugin-axo-overlay`. Tap opens chat; drag moves it.

## Safety

- Every launch starts at the account gate. The shell renders nothing until
  `/api/auth/me` answers `authenticated: true`; registering or signing in goes
  through the engine to the Cloudflare verifier, which owns the passwords and
  mints the Pro certificate. One account carries Axo Pro on up to two devices.

- Writes to the workspace are staged and require approval unless the person chose "Otomatis" in
  Settings. Never auto-retry a write; re-read state instead.
- The browser runs locally with a persistent profile under `workspace/.browser-profile`; never point
  it at internal hosts, and never upload profile data.
- Model keys are encrypted at rest in the local SQLite database and are sent only to the
  provider they belong to.

## Concurrent sessions

- Multiple sessions may share this directory. Read `git status --short` before editing, keep
  edits scoped, and never revert another session's work.
