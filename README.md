# AXO AGENT

Agen terminal berwajah Axo yang berjalan sebagai **satu binary Rust statis** di
Android Termux (RAM 2 GB) dan Chromebook (RAM 2,7 GB), 24 jam nonstop tanpa
runtime Python di latar belakang.

Kecerdasannya bukan buatan sendiri: agentic loop, skema tool calling, system
prompt, memori persisten (`MEMORY.md`, `USER.md`), dan kompresi konteks berasal
dari [NousResearch/hermes-agent](https://github.com/NousResearch/hermes-agent)
(MIT). Yang diganti hanya permukaannya — nama `axo`, banner, maskot, dan judul
UI.

```
  ▄█▄                ▄█▄
  ████▄            ▄████
 ████████████████████████
▄███████▀▀██████▀▀███████▄
▀▀████▀████████████▀████▀▀
  ███████▀▀████▀▀███████
 ████████████████████████
 ████████████████████████
  █████████▀▀▀▀█████████
  ▀███▀████████████▀███▀
    ▀███▀▀██████▀▀███▀
      ▀▀██████████▀▀

  AXO AGENT · terminal agent · Hermes intelligence
```

## Pakai

```sh
cargo build --release            # satu binary: target/release/axo
export AXO_API_KEY=...           # atau OPENAI_API_KEY
./target/release/axo             # TUI (default)
./target/release/axo serve --bind 0.0.0.0:12001   # web UI
./target/release/axo run "jelaskan isi repo ini"  # sekali jalan
./target/release/axo banner      # cetak maskot
./target/release/axo doctor      # konfigurasi + kontrak tool
```

Variabel lingkungan: `AXO_API_KEY`, `AXO_BASE_URL` (default
`https://api.openai.com/v1`), `AXO_MODEL` (default `gpt-4.1-mini`), `AXO_HOME`
(default `~/.axo`, berisi `MEMORY.md`, `USER.md`, `sessions.db`),
`AXO_WORKSPACE` (default direktori kerja), `AXO_BIND`.

## Isi repo

| Path | Isi |
|---|---|
| `crates/axo-core` | loop agen, klien SSE, eksekutor tool, SQLite memori, prompt 3 tier |
| `crates/axo-tui` | TUI ratatui + banner Axo half-block |
| `crates/axo-web` | server axum + rust-embed, chat SSE, aset web embedded |
| `crates/axo` | binary `axo` |
| `spec/hermes-contract.json` | 60 skema tool + 10 konstanta prompt (dibekukan) |
| `assets/axo-mascot/` | paket maskot asli (50 berkas) + `PROVENANCE.md` |
| `assets/web/` | UI web: `index.html`, `app.css`, `app.js`, `companion-avatar.css` |
| `upstream/hermes-agent/` | salinan referensi MIT untuk audit |
| `docs/` | `AUDIT-TAHAP1.md`, `INVARIANTS.md`, `ARCHITECTURE.md` |

## Aturan yang mengikat

Baca `docs/INVARIANTS.md` sebelum menyentuh `axo-core`. Ringkasnya: skema JSON
tool tidak boleh berubah, field protokol (`role`, `tool_calls`, `tool_call_id`)
tidak boleh diganti nama, teks reasoning prompt tidak boleh dipangkas, memori
persisten dan kompresi konteks tidak boleh dihapus, dan rebranding hanya berlaku
di permukaan.

## Status

Tahap 1 selesai: struktur, aset maskot, audit arsitektur, kontrak tool beku,
52 uji lulus. Rencana Tahap 2–4 ada di `docs/ARCHITECTURE.md`.

## Lisensi dan atribusi

Kode AXO AGENT: MIT. Bagian yang berasal dari Hermes Agent: MIT © 2025 Nous
Research — lihat `NOTICE` dan `upstream/hermes-agent/LICENSE`. Aset maskot Axo
milik pemilik proyek, lihat `assets/axo-mascot/PROVENANCE.md`.
