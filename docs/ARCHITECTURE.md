# Arsitektur AXO AGENT

Satu binary statis, tanpa runtime Python. Semua bagian yang butuh kecerdasan
disalin dari Hermes Agent (lihat `docs/INVARIANTS.md`); semua bagian yang
menyangkut tampilan diberi branding Axo.

## Peta crate

```
axo-terminal/
├── Cargo.toml                  workspace + [profile.release] (opt-level="z", lto, codegen-units=1, strip)
├── crates/
│   ├── axo-core/               lib: loop, LLM, tool, memori, prompt, presence
│   │   ├── agent.rs            agentic loop + TurnObserver
│   │   ├── llm.rs              reqwest SSE streaming client
│   │   ├── contract.rs         kontrak tool dari spec/axo-contract.json (include_str!)
│   │   ├── prompt.rs           assembly 3 tier + rebrand identitas
│   │   ├── memory.rs           SQLite transcript + MEMORY.md/USER.md
│   │   ├── tools.rs            eksekutor tool (terminal, read/write/patch/search)
│   │   ├── message.rs          wire format OpenAI (role/tool_calls/tool_call_id)
│   │   └── presence.rs         state agen → label fase di status bar
│   ├── axo-tui/                ratatui + crossterm, header naga + panel fakta agen
│   ├── axo-web/                axum + rust-embed, SSE chat, aset web embedded
│   │   └── axo-local/          inferensi lokal: unduh GGUF, candle, /v1 loopback
│   └── axo/                    binary `axo`: tui | serve | run | local | banner | doctor
├── assets/
│   ├── axo-mascot/             paket maskot asli dari repo axo (50 berkas, utuh)
│   ├── axo-mascot.png          logo/avatar/favicon
│   └── web/                    UI web (index.html, app.css, app.js, companion-avatar.css, mark, favicon)
├── spec/axo-contract.json   60 tool, 28 toolset, 10 prompt (dibekukan)
├── upstream/hermes-agent/      salinan referensi MIT untuk audit
└── docs/                       AUDIT-TAHAP1, INVARIANTS, ARCHITECTURE
```

Alur satu turn:

```
composer ──► Agent::run_turn
                │  store.append(user)
                │  loop {
                │    LlmClient::stream_chat(system + window, 60 schema)
                │      ├─ StreamDelta::Content   → TurnObserver::text
                │      ├─ StreamDelta::ToolCall  → ToolCallBuilder
                │      └─ StreamDelta::Finish
                │    bila ada tool_calls:
                │      ToolExecutor::execute → ChatMessage::tool_result
                │      (diulang sampai model menjawab tanpa tool)
                │  }
                │  maybe_compact()  → summary + tail ke SQLite
                └─ TurnObserver: status bar TUI / SSE klien web
```

Alur satu turn dengan model lokal (`axo local`, tanpa llama.cpp):

```
axo local ──► ensure_weights
                │  ada? pakai. belum? unduh ke ~/.axo/models/<id>/<file>.part
                │  ukuran byte harus cocok, lalu rename
                ├─ Model::load
                │    gguf_file::Content → tokenizer dari metadata GGUF
                │    quantized_qwen2::ModelWeights (bobot Q4/Q8 tetap terkuantisasi)
                └─ server::start (127.0.0.1:8977)
                     POST /v1/chat/completions
                       ├─ stream=false → satu JSON + usage
                       └─ stream=true  → SSE chunk per delta, usage, [DONE]
                     generate: prefill prompt → sampler → decode per token,
                     dibatalkan lewat flag yang sama dengan CancelToken
```

Karena permukaannya OpenAI-compatible, `Agent`, `LlmClient`, `SseObserver` dan UI
web tidak punya cabang khusus model lokal: `Resolved.base_url` cukup diarahkan ke
loopback. Prompt ChatML disusun sebagai id token (`<|im_start|>`/`<|im_end|>`),
bukan sebagai teks, karena BPE akan memecah penanda itu menjadi beberapa token.

## Anggaran memori (target RSS 30–50 MB, 24 jam nonstop)

| Sumber | Batas | Ditegakkan oleh |
|---|---|---|
| Jendela pesan residen | 96 pesan | `memory::IN_MEMORY_BUFFER_MESSAGES` |
| Riwayat lama | per halaman 32, lazy | `Store::page_before`, `Store::recent(limit)` |
| Berkas memori | 8.000 / 4.000 char | `MemoryFiles::read` (dipotong + penanda) |
| Hasil tool | `max_result_size_chars` per tool | `tools::truncate` |
| Koneksi HTTP | pool 2 idle/host, timeout 600 s | `LlmClient::new` |
| Proses tool | `kill_on_drop` + timeout ≤ 3600 s | `ToolExecutor::terminal` |
| Buffer SSE | dibuang saat stream di-drop | `agent.rs` (`drop(stream)`) |
| Binary | `strip`, `lto`, `panic=abort` | `[profile.release]` |

Yang **tidak** dilakukan: memuat seluruh transkrip ke memori, menyimpan
`Vec<u8>` chunk tanpa batas, atau men-spawn task per chunk.

## Matriks target build

| Target | Perangkat | Catatan |
|---|---|---|
| `aarch64-linux-android` | Termux, RAM 2 GB | butuh NDK; `rustup target add aarch64-linux-android`, `cargo build --release --target aarch64-linux-android` |
| `x86_64-unknown-linux-gnu` | Chromebook (Crostini), RAM 2,7 GB | build native, binari yang sama |
| `aarch64-unknown-linux-gnu` | Chromebook ARM | opsional |

`rusqlite` memakai fitur `bundled` sehingga SQLite ikut dikompilasi — tidak
bergantung pada `libsqlite3` sistem Termux.

## Status per tahap

- **Tahap 1 (selesai)** — repo privat, aset maskot tersalin dan terverifikasi,
  audit arsitektur, kontrak tool dibekukan, skeleton 4 crate yang compile dan
  lulus 52 uji, banner Axo, web UI ter-embed.
- **Tahap 2 (berikutnya)** — summariser kompresi sesuai prompt upstream, siklus
  `patch`/`search_files` penuh, tool `web_search`, `memory`, `skills_*`,
  `todo_list`, `delegate_task`, `session_search`; perhitungan budget token
  sebelum kirim; memuat `AGENTS.md`/`.cursorrules` ke tier context.
- **Tahap 3** — TUI lengkap: transcript scroll, tool card, approval/klarify,
  slash command, resume sesi, banner responsif + animasi fase.
- **Tahap 4** — build release, ukur RSS (`/proc/self/status` → `VmRSS`),
  jalankan 24 jam dengan heartbeat, uji di Termux + Chromebook.

## Backlog web (belum diport)

Dashboard Hermes punya 170 endpoint. Prioritas setelah chat: `/api/sessions`
(daftar/ekspor/hapus), `/api/model` (pilih model), `/api/tools` (lihat tool
aktif), `/api/memory` (lihat/sunting MEMORY.md), `/api/skills` (indeks skills).
Sisanya (ops, messaging, analytics, kanban) dicatat, tidak dipalsukan.
