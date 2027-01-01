# Audit Tahap 1 — AXO AGENT

Laporan audit sumber Hermes Agent sebelum satu baris logika Rust ditulis.
Tujuan audit: memisahkan **kecerdasan inti** (yang tidak boleh disentuh) dari
**permukaan** (nama, banner, maskot, judul UI) yang boleh di-rebrand.

- Upstream: `https://github.com/NousResearch/hermes-agent`
- Commit yang diaudit: `c95675790e2ae1ffd333823613bf0f857d9da3a5` (2026-12-31)
- Lisensi: MIT © 2025 Nous Research
- Salinan referensi di repo ini: `upstream/hermes-agent/` (39 berkas, 1,6 MB)

## 1. Yang dianggap "kecerdasan inti"

| Lapisan | Berkas upstream | Baris | Status di AXO |
|---|---|---|---|
| Agentic loop | `agent/conversation_loop.py` | 1.950 | Wajib setara (Tahap 2) |
| Prompt assembly | `agent/prompt_builder.py` | 1.994 | Wording 100% disalin |
| Tool registry | `tools/registry.py` | 1.222 | Kontrak disalin |
| Tool schema | 60 tool, 28 toolset | — | Disalin byte-identik |
| Context compaction | `agent/compaction/*` | — | Setara (Tahap 2) |
| Memori persisten | `MEMORY.md`, `USER.md`, `agent/memory_manager/` | — | Dipertahankan |
| Streaming transport | SSE/WebSocket gateway | — | Ditulis ulang di Rust |

Aturan yang berlaku: **skema JSON tool, urutan tier prompt, mekanisme memori,
dan kebijakan kompresi konteks tidak boleh diubah.** Rebranding hanya menyentuh
nama CLI (`axo`), banner, judul UI, log tampilan, dan satu kalimat identitas.

## 2. Kontrak tool (dibekukan)

`spec/hermes-contract.json` dihasilkan oleh `scripts/hermes/extract_contract.py`,
yang meng-import registry Hermes yang asli lalu membuang setiap schema ke JSON.
Karena itu isinya adalah byte yang benar-benar dilihat model — termasuk
deskripsi yang dibangun dari f-string atau konstanta modul.

```
60 tool · 28 toolset · 10 konstanta prompt
```

Contoh `terminal` (tidak diubah sama sekali):

```json
{
  "name": "terminal",
  "parameters": {
    "required": ["command"],
    "properties": ["command", "background", "timeout", "workdir",
                   "pty", "notify", "heartbeat", "persist_on_release"]
  }
}
```

Kontrak ini di-embed ke binary lewat `include_str!` dan dijaga oleh uji di
`crates/axo-core/src/contract.rs`:

- `carries_every_upstream_tool` — jumlah tool harus 60
- `terminal_contract_is_untouched` — delapan parameter + `required`
- `core_toolsets_are_present` — `terminal`, `read_file`, `write_file`, `patch`,
  `search_files`, `web_search`, `memory`, `skills_list`
- `prompts_keep_the_reasoning_text` — teks reasoning asli masih ada

Payload yang dikirim ke model dibangun oleh `contract::tools_payload()` dengan
bentuk OpenAI/Hermes: `{"type": "function", "function": {name, description, parameters}}`.

## 3. Prompt assembly (tiga tier)

Hermes menyusun system prompt berlapis supaya cache prefix provider tetap hangat:

1. **stable** — identitas (`SOUL.md` atau default), guidance tool/model
2. **context** — `system_message` pemanggil, berkas proyek (`.hermes.md`,
   `AGENTS.md`, `CLAUDE.md`, `.cursorrules`), snapshot git workspace
3. **volatile** — indeks skills, snapshot `MEMORY.md`, snapshot `USER.md`,
   blok memory provider eksternal, baris timestamp/sesi/model, hint runtime

Urutan konkatenasi: `stable` → `context` → `volatile`. Memori dan profil berada
di tier **volatile** tetapi tetap bagian dari system prompt yang di-cache, bukan
overlay ad-hoc di tengah turn.

Implementasi Rust: `crates/axo-core/src/prompt.rs`. Satu-satunya perubahan teks:

```diff
- You are Hermes Agent, built by Nous Research.
+ You are AXO AGENT, built on Hermes Agent by Nous Research.
```

Sisa kalimat identitas (termasuk "Depth is earned…") tetap verbatim; uji
`identity_is_rebranded_but_reasoning_is_not` membandingkan ekor string.

Konstanta prompt yang dibekukan (panjang karakter dari kontrak):

| Konstanta | chars |
|---|---|
| `DEFAULT_AGENT_IDENTITY` | 663 |
| `MEMORY_GUIDANCE` | 1.036 |
| `USER_PROFILE_GUIDANCE` | 1.128 |
| `CRON_PROACTIVE_GUIDANCE` | 898 |
| `CRON_PROACTIVE_GUIDANCE_GRANTED` | 789 |
| `HERMES_AGENT_HELP_GUIDANCE` | 469 |
| `SESSION_SEARCH_GUIDANCE` | 186 |
| `SKILLS_GUIDANCE` | 87 |
| `DEFAULT_SOUL_MD` | 907 |

## 4. Memori persisten dan kompresi konteks

- `MEMORY.md` dan `USER.md` adalah berkas teks biasa di home profil; tool
  `memory` menulisnya, prompt membacanya setiap turn. AXO memakai
  `~/.axo/MEMORY.md` dan `~/.axo/USER.md` (`crates/axo-core/src/memory.rs`,
  `MemoryFiles`), dengan budget karakter 8.000 / 4.000 seperti upstream.
- Transkrip sesi tinggal di SQLite (`sessions.db`), dibaca **lazy**: hanya
  jendela 96 pesan yang residen (`IN_MEMORY_BUFFER_MESSAGES`), sisanya diambil
  per halaman 32 pesan (`HISTORY_PAGE`).
- Kompresi: ketika jendela sudah mengeluarkan 24 pesan, ringkasan + ekor pesan
  menggantikan transkrip (`Store::replace_with_summary`). Tahap 2 mengganti
  ringkasan deterministik ini dengan summariser upstream (prompt penuh).

## 5. Struktur TUI bawaan

`ui-tui/` adalah aplikasi Ink (React for terminals). Tata letak yang dipertahankan:

```
┌ header: banner + wordmark ────────────────────────────┐
├ transkrip: pesan user / asisten / tool call ──────────┤
├ composer: input + hint ───────────────────────────────┤
└ status: state agen · model · shortcut ────────────────┘
```

Hermes mengirim state agen (`Init`, `Running`, `AwaitingUserInput`,
`AwaitingUserConfirmation`, `Paused`, `Stopped`, `Finished`, `Rejected`,
`Error`, `RateLimited`) lewat gateway kanonik (`ui-tui/CANONICAL_GATEWAY.md`,
`gatewayCanonicalEvents.ts`: `session.info`, `message.start`, `message.complete`,
`approval.request`, `clarify.request`). AXO memetakan state itu ke fase maskot
(`crates/axo-core/src/presence.rs`):

| Agent state | Fase Axo | Efek visual |
|---|---|---|
| `Init`, `Loading` | Thinking | maskot hidup, tanpa headphone |
| `Running`, `UserConfirmed` | Working | headphone + laptop, badan "mengetik" |
| `AwaitingUserConfirmation`, `Paused` | Waiting | label "Waiting for you…" |
| `Error`, `RateLimited` | Error | label "Something went wrong" |
| `AwaitingUserInput`, `Finished`, `Stopped` | Idle | diam, hanya bernapas |

## 6. Struktur Web bawaan

Web Hermes adalah SPA dashboard (Vite + React) di atas backend FastAPI dengan
**170 endpoint unik** yang dipanggil klien, dikelompokkan antara lain:
`/api/sessions` (12), `/api/model` (7 + 3), `/api/status`, `/api/ws`,
`/api/tools` (3), `/api/memory` (4), `/api/skills` (10), `/api/cron` (5),
`/api/files` (4), `/api/gateway` (9), `/api/messaging` (14), `/api/ops` (15),
`/api/dashboard` (15).

Keputusan Tahap 1: **permukaan chat** yang diport lebih dulu — tata letak
header/transkrip/composer, streaming SSE, avatar maskot — karena itu yang
dipakai di Termux/Chromebook. Endpoint dashboard (ops, messaging, analytics)
dicatat di `docs/ARCHITECTURE.md` sebagai backlog, bukan dipalsukan.

Transport: Hermes memakai WebSocket `/api/ws` untuk TUI dan SSE untuk chat web.
AXO memakai SSE (`POST /api/chat`) karena satu arah, hemat memori, dan tetap
hidup di balik proxy Termux.

## 7. Aset maskot Axo

Sumber: repo `axo` milik pengguna, disalin utuh ke `assets/axo-mascot/`
(50 berkas) dengan path relatif aslinya dipertahankan, plus
`assets/axo-mascot.png`. Rincian dan hash ada di
`assets/axo-mascot/PROVENANCE.md`.

Yang dipakai:

| Berkas | Dipakai untuk |
|---|---|
| `assets/axo-mascot.png` | logo header web, avatar chat, `apple-touch-icon` |
| `src/assets/branding/axo-mark.svg` | mark kecil di header |
| `public/favicon.svg` | favicon (merujuk `/brand/axo-plush.png`, sudah dirutekan) |
| `src/axo/companion-avatar.css` | animasi maskot web (idle, glance, blink, working) |
| `src/axo/presence/*` | tabel fase → kelas CSS (diport ke `presence.rs`) |
| `src/axo/mascot.tsx` | markup `.companion-avatar` yang direplikasi di `index.html` |

Banner TUI dibuat dari geometri plush yang sama (hood pink `#FFB6C1`, wajah krem
`#FFF0E5`, blush, mata dan senyum), digambar sebagai grid 26×24 lalu dirender
dengan half block `▀▄█` (`crates/axo-tui/src/banner.rs`). Tanpa warna, wajah
memakai `▓` agar siluet tetap terbaca.

## 8. Hasil verifikasi Tahap 1

| Uji | Hasil |
|---|---|
| `cargo build` (workspace, 4 crate) | lolos |
| `cargo test` | 52 uji lolos (37 core + 12 tui + 3 web) |
| Integritas 50 berkas maskot vs repo `axo` | 50/50 identik |
| Kontrak tool di binary | 60 tool, 28 toolset, 10 prompt |
| `axo banner` | 12 baris, simetris kiri-kanan, 16 piksel fitur |
| `cargo build --release` | lolos, binary `axo` 5,3 MB (strip + lto + opt-level z) |
| RSS binary release saat melayani web (idle) | `VmRSS` 8,0 → 8,5 MB setelah satu request (target 30–50 MB; ukur ulang saat turn penuh di Tahap 4) |

## 9. Risiko yang dicatat

1. **Ukuran permukaan Hermes jauh lebih besar dari satu sesi kerja.** Port Rust
   penuh untuk 170 endpoint tidak realistis; Tahap 2–4 memprioritaskan loop,
   tool, memori, TUI, dan chat web.
2. **Prompt 664 karakter identitas + guidance ± 5 KB** harus dikirim utuh tiap
   turn; budget token dihitung di Tahap 2 sebelum kompresi.
3. **`rusqlite` bundled** menambah ~1 MB ke binary; tetap dipilih karena SQLite
   sistem di Termux tidak konsisten.
4. **Streaming SSE** wajib punya batas buffer; bila tidak, 24 jam streaming akan
   menahan chunk. Lihat `docs/INVARIANTS.md` butir 6.
