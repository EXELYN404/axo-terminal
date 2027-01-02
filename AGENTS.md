# AGENTS.md

Notes for anyone — human or agent — working in this repository.

## What this is

AXO AGENT: a Rust re-implementation of [NousResearch/hermes-agent](https://github.com/NousResearch/hermes-agent).
The intelligence (prompt text, tool schemas, memory behaviour, loop contract) is
ported verbatim; the runtime is new. Read [`docs/INVARIANTS.md`](docs/INVARIANTS.md)
before changing anything that touches the prompt, the schemas or the loop.

## Layout

```
crates/axo-core/   engine: agent loop, prompt, tools, store, memory, compaction
crates/axo-web/    axum server + rust-embed assets (SSE streaming)
crates/axo/        the `axo` binary (serve, chat, version)
assets/tools/      Hermes tool JSON Schemas, verbatim — do not edit
assets/            mascot PNGs rendered from Axo's companion.svg
web/               Axo Muse's own frontend (React + Vite), copied verbatim
web/dist/          its build output, embedded by rust-embed — rebuild, never edit
android-app/       Android shell: WebView, foreground service, updater
scripts/dev/       extractors and the parity verifier
docs/              parity audit, invariants, release process, screenshots
```

## Commands

```bash
cargo test --workspace                       # 46 tests
cargo build --release -p axo                 # 14 MB binary, UI embedded
cargo run -- serve --bind 127.0.0.1:8080     # web chat
cargo run -- chat                            # terminal chat
python3 scripts/dev/verify-engine-parity.py --upstream /tmp/hermes-upstream
```

## Conventions

- Rust 2021, `cargo fmt` defaults, no `unsafe`.
- Errors are `anyhow::Result`; user-visible failures become tool results, never panics.
- Comments explain a non-obvious invariant or a deliberate trade-off. Do not
  narrate a diff or restate the code.
- New prompt text goes in `prompt_text.rs` only if it comes from Hermes; anything
  AXO invents belongs in `prompt.rs` next to the block that uses it, and gets a
  line in `docs/ENGINE-PROVENANCE.md`.
- New tools: schema file in `assets/tools/`, executor in `tools.rs`, name in the
  `SCHEMAS` table, and a test that the schema is a valid OpenAI function.
- The web UI is upstream's. Edit `web/src/*` only for display strings; then
  `cd web && npm run build` and commit `web/dist`. Never hand-edit `web/dist`.
- `crates/axo-web/src/muse.rs` holds the Muse API contract. Add a route there
  instead of changing the engine when the shell needs a new shape.


## Testing without a network

`cargo test` is offline: the store uses SQLite in memory, the tools touch temp
directories. Only a live turn needs the network, and AxoLLM rotates across free
endpoints by itself.

## Release

The Android APK ships from a rolling prerelease tagged `android` on every push to
`main`; the desktop engine ships from `vX.Y.Z` tags. Signing secrets, the
`version.json` contract and the two-release retention rule are in
[`docs/RELEASING.md`](docs/RELEASING.md).
