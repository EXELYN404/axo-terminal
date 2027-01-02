# Axo

**A calm personal AI agent — by Exelyn Research.**

Axo is one quiet place to think and get things done: chat, draft documents, research a
question, write code, outline slides, and build spreadsheets — with a native Rust engine that
keeps your history on your device.

- **Six modes, one composer.** Chat, Document, Research, Coding, Slides, Spreadsheet.
- **Local by default.** Sessions, goals, and settings stay in this device's storage. No sign-in.
- **Native engine.** `axo-server` (Rust) runs a 540-model router over eight free providers, an
  FTS5 skill index, and a headless Chromium; the UI talks to it over HTTP and SSE.
- **Real approvals.** When Axo wants to write a file, you see the diff and decide.
- **Native shells.** Tauri v2 targets for the Windows EXE and the Android APK.

## Screenshots

Screenshots are generated from a running build of this repository; see `docs/images/`.

## Run it

```bash
npm ci
./dev-all.sh        # engine on :12000, UI on :12001
```

Open <http://localhost:12001>. The first reply works without any API key: the engine routes
across its keyless free pool. Add provider keys in Settings for a larger monthly quota.

## Development

Build, ports, account-free configuration, and native packaging are described in
[docs/development.md](docs/development.md). How chat, modes, approvals, the browser, projects,
and the engine work is described in [docs/how-it-works.md](docs/how-it-works.md).

## License

MIT.
