# AXO AGENT

Agen terminal berwajah Axo yang berjalan sebagai **satu binary Rust statis** di
Android Termux (RAM 2 GB) dan Chromebook (RAM 2,7 GB), 24 jam nonstop tanpa
runtime Python di latar belakang.

Kecerdasannya bukan buatan sendiri: agentic loop, skema tool calling, system
prompt, memori persisten (`MEMORY.md`, `USER.md`), dan kompresi konteks berasal
dari [NousResearch/hermes-agent](https://github.com/NousResearch/hermes-agent)
(MIT). Yang diganti permukaannya — nama `axo`, banner, maskot, judul UI — dan
nama upstream di dalam prompt: `contract::rebrand()` membersihkan deskripsi 60
tool serta 10 konstanta prompt saat kontrak dimuat, jadi model tidak pernah
mendengar, dan tidak pernah menyebut, merek upstream. Atribusi lisensi tetap
ada di `NOTICE` dan `upstream/`.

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

  AXO AGENT · terminal agent · lokal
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
./target/release/axo models      # daftar model yang bisa dipilih
```

Variabel lingkungan: `AXO_API_KEY`, `AXO_BASE_URL` (default
`https://api.openai.com/v1`), `AXO_MODEL` (default `gpt-4.1-mini`), `AXO_HOME`
(default `~/.axo`, berisi `MEMORY.md`, `USER.md`, `sessions.db`, `kanban.db`,
`todos.json`, `cron.json`, `skills/`), `AXO_WORKSPACE` (default direktori kerja),
`AXO_BIND`, `AXO_CONTEXT_WINDOW` (default 128000, dipakai budget token),
`AXO_WEB_TOKEN` (rahasia untuk `/api/*`, wajib bila bind bukan loopback),
`AXO_TIMEOUT_SECS` (jeda maksimum tanpa data dari provider, default 600).

`AXO_TOOLS` (atau `--tools terminal,read_file,web_search`) membatasi katalog
tool yang dikirim ke model. Skema 60 tool memakan ~30 ribu token prompt; di CPU
kecil atau model 3B lokal, prefill sebesar itu butuh belasan menit. Menyebut
beberapa tool saja memangkas prompt dan membuat turn pertama selesai dalam
hitungan detik, tanpa mengubah satu pun skema di kontrak.

Opsional, mengaktifkan tool yang butuh layanan luar:

| Variabel | Membuka |
|---|---|
| `AXO_SEARCH_ENDPOINT` + `AXO_SEARCH_API_KEY` | `web_search` lewat API pencarian (tanpa ini: DuckDuckGo HTML) |
| `AXO_IMAGE_MODEL` | `image_generate` (default `gpt-image-1`) |
| `AXO_TTS_MODEL` | `text_to_speech` (default `gpt-4o-mini-tts`) |
| `DISCORD_BOT_TOKEN` | `discord` / `discord_admin` (REST, tanpa gateway) |

## Pemilihan model

`spec/models.json` adalah katalog model: `axo models` mencetaknya di terminal,
`axo serve` menampilkannya sebagai picker di GUI/web, dan TUI tetap memakai
`--model <id>`. Tiap entri punya `id` (juga dipakai sebagai nama model ke
provider), `base_url`, `context_window`, dan catatan singkat. Katalog itu dibekukan di dalam binary,
lalu ditimpa `~/.axo/models.json` (bentuk sama, grup digabung per `id`), dan
model yang dipakai saat `axo` dijalankan selalu ikut terdaftar di grup
`Dari AXO_MODEL` supaya picker tidak pernah menyembunyikan model yang aktif.

Model yang butuh kunci API menyebut nama variabelnya di `api_key_env`; selama
variabel itu kosong, barisnya tampil "butuh kunci" dan penolakan datang dari
server, bukan dari UI.

`tools` mempersempit kontrak tool untuk model kecil: `true` (semua tool yang
aktif), `false` (tanpa tool), atau daftar nama seperti `["terminal"]`. Skema
tool ikut dihitung ulang di budget konteks, jadi memilih model 350M tidak lagi
mengirim 3.600 token prompt yang membuatnya melantur.

Grup `Uncensored` sengaja berdiri sendiri, tidak dicampur ke grup model umum:

| Model | Endpoint | Catatan |
|---|---|---|
| `LFM2.5-350M-Uncensored-i1` | `http://127.0.0.1:8976/v1` | [mradermacher/LFM2.5-350M-Uncensored-i1-GGUF](https://huggingface.co/mradermacher/LFM2.5-350M-Uncensored-i1-GGUF), Q4_K_M |

Menyiapkan model uncensored di mesin ini:

```sh
curl -L -o /tmp/models/lfm25/LFM2.5-350M-Uncensored.i1-Q4_K_M.gguf \
  https://huggingface.co/mradermacher/LFM2.5-350M-Uncensored-i1-GGUF/resolve/main/LFM2.5-350M-Uncensored.i1-Q4_K_M.gguf
llama-server -m /tmp/models/lfm25/LFM2.5-350M-Uncensored.i1-Q4_K_M.gguf \
  --port 8976 -c 8192 -t 4 --jinja
```

Pilihan model disimpan di `settings` SQLite (`active_model`) dan dipulihkan saat
`axo serve` hidup lagi. Saat model diganti, `LlmClient` (satu `Arc` yang dipakai
agent, tool media, dan sub-agent) dipindah ke `base_url` baru dan budget konteks
ikut disesuaikan, jadi tidak perlu restart.

## Endpoint Web

`axo serve` menyajikan halaman chat dan API-nya dari satu binary. Antarmukanya
mengikuti bahasa desain iOS: bilah navigasi tembus pandang, gelembung iMessage
(biru untuk Anda, abu-abu untuk Axo), indikator mengetik, kapsul untuk tool,
sheet percakapan dari bawah, mode gelap otomatis, dan bingkai iPhone saat
dibuka di layar lebar.

| Endpoint | Isi |
|---|---|
| `GET /` | halaman chat (aset embedded via rust-embed) |
| `POST /api/chat` | satu turn, SSE: `phase`, `text`, `reasoning`, `tool`, `compacted`, `usage`, `error` |
| `GET /api/status` | model, sesi, 60 tool, tool berfungsi, uptime |
| `GET /api/tools` | daftar tool + ketersediaan |
| `GET/PUT /api/memory` | `MEMORY.md` / `USER.md` |
| `GET /api/skills`, `GET /api/todos` | indeks skill, rencana kerja |
| `GET /api/sessions`, `GET /api/sessions/{id}` | daftar & isi percakapan |
| `POST /api/sessions` | mulai percakapan baru (langsung aktif) |
| `POST /api/sessions/{id}/activate` | buka percakapan lama |
| `DELETE /api/sessions/{id}` | hapus percakapan (409 bila sedang aktif) |
| `POST /api/cancel` | hentikan turn yang sedang berjalan |
| `GET /healthz` | liveness |

`/api/*` dijaga token: kirim `Authorization: Bearer $AXO_WEB_TOKEN`, cookie
`axo_token`, atau buka sekali `http://host:port/?token=...` (browser menyimpannya
sendiri). `axo serve` menolak bind ke alamat publik tanpa token, karena API ini
bisa menjalankan perintah shell. Tombol ■ di halaman dan `Esc` di TUI
menghentikan turn: perintah `terminal` yang sedang jalan ikut dimatikan.

## Isi repo

| Path | Isi |
|---|---|
| `crates/axo-core` | loop agen, klien SSE, eksekutor tool, SQLite memori, prompt 3 tier, budget token, kompresi |
| `crates/axo-core/src/tools/` | 13 modul tool: fs, shell, web, memory, skills, todo, session, cron, kanban, media, messaging, delegate, desktop |
| `crates/axo-tui` | TUI ratatui + banner Axo half-block beranimasi 5 fase |
| `crates/axo-web` | server axum + rust-embed, chat SSE, aset web embedded |
| `crates/axo` | binary `axo` |
| `spec/axo-contract.json` | 60 skema tool + 10 konstanta prompt (dibekukan; nama upstream ditulis ulang saat dimuat) |
| `spec/models.json` | katalog model untuk picker (ditimpa `~/.axo/models.json`) |
| `assets/axo-mascot/` | paket maskot asli (50 berkas) + `PROVENANCE.md` |
| `assets/web/` | UI web: `index.html`, `app.css`, `app.js`, `companion-avatar.css` |
| `.github/workflows/ci.yml` | CI: fmt, clippy, test, smoke, artefak rilis |
| `scripts/build-termux.sh` | build Termux/Chromebook + pengingat setelan |
| `scripts/dev/mock-llm.py` | model tiruan SSE untuk uji tanpa kunci API |
| `scripts/dev/local-model.sh` | jalankan llama.cpp lokal sebagai provider sungguhan |
| `docs/VERIFIKASI-MODEL.md` | hasil uji dengan model sungguhan dan bug yang ditemukan |
| `scripts/dev/tui-snapshot.py` | render TUI tanpa terminal (pyte) untuk cek banner/transcript |
| `scripts/dev/soak.sh` | uji rendam: banyak turn + pembatalan, cek RSS bocor |
| `scripts/dev/smoke-test.sh` | uji gate token, turn, pembatalan, endpoint |
| `upstream/hermes-agent/` | salinan referensi MIT untuk audit (tidak ikut dibangun) |
| `docs/` | `AUDIT-FINAL.md`, `TERMUX.md`, `AUDIT-TAHAP1.md`, `INVARIANTS.md`, `ARCHITECTURE.md` |

## Aturan yang mengikat

Baca `docs/INVARIANTS.md` sebelum menyentuh `axo-core`. Ringkasnya: skema JSON
tool tidak boleh berubah, field protokol (`role`, `tool_calls`, `tool_call_id`)
tidak boleh diganti nama, teks reasoning prompt tidak boleh dipangkas, memori
persisten dan kompresi konteks tidak boleh dihapus, dan rebranding hanya berlaku
di permukaan.

## Status

Selesai dan siap pakai. Angka terukur ada di `docs/AUDIT-FINAL.md`:

- **60/60 tool** dari kontrak ter-dispatch; **40 berfungsi penuh**, 20 tool khusus
  sesi desktop menolak dengan alasan spesifik (tidak pernah hasil palsu).
- Kompresi konteks: ringkasan ditulis model, fallback deterministik, disimpan ke
  SQLite; budget token memangkas per request tanpa memutus pasangan
  `tool_calls`/`tool`.
- TUI: maskot Axo beranimasi per fase (Idle, Thinking, Working, Waiting, Error).
- Web: 14 endpoint, fase presence real-time lewat SSE, token wajib untuk bind
  publik, pemilih percakapan dengan riwayat yang dimuat dari SQLite.
- Turn bisa dihentikan (tombol ■ di Web, `Esc` di TUI); perintah yang sedang
  jalan ikut dimatikan.
- **150 uji lulus** (`cargo test --workspace`); CI menjalankan fmt + clippy
  `-D warnings` + test + smoke test di setiap push.
- Binary release 6,8 MB, RSS puncak **14 MB** pada 600 turn + 100 pembatalan
  (`scripts/dev/soak.sh`), kurva mendatar tanpa tren naik.
- Panduan perangkat: `docs/TERMUX.md`.

## Lisensi dan atribusi

Kode AXO AGENT: MIT. Bagian yang berasal dari Hermes Agent: MIT © 2025 Nous
Research — lihat `NOTICE` dan `upstream/hermes-agent/LICENSE`. Aset maskot Axo
milik pemilik proyek, lihat `assets/axo-mascot/PROVENANCE.md`.
