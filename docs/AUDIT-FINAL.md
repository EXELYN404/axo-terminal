# Audit akhir AXO AGENT

Dokumen ini menggantikan pembagian "tahap": seluruh sisa pekerjaan (core engine,
tool, animasi maskot, Web UI, build, audit RAM) selesai dalam satu siklus kerja.
Setiap angka di bawah diukur di mesin ini, bukan perkiraan.

## 1. Ringkasan

| Area | Status |
|---|---|
| Tool contract | 60/60 ter-dispatch, 40 berfungsi penuh, 20 menolak dengan alasan spesifik |
| Kompresi konteks | ringkasan ditulis model + fallback deterministik, disimpan ke SQLite |
| Budget token | estimasi 4 karakter/token, pemangkasan per request, tidak memotong pasangan `tool_calls`/`tool` |
| TUI | header statis (naga + 10 fakta agen), spinner + label presence di status bar |
| Web | 17 route, 5 fase presence real-time lewat SSE |
| Uji | **173 lulus** (114 core, 8 SSE, 21 TUI, 30 web) |
| Binary release | 6,8 MB, `opt-level=z`, LTO, `strip`, `panic=abort` |
| RSS | diam 9,7 MB; puncak **14,3 MB** pada 200 turn berturut-turut dengan kompresi aktif |
| Keamanan web | `/api/*` dijaga token; bind publik tanpa token ditolak saat start |
| Pembatalan | `Esc` di TUI, tombol ■ di Web; perintah `terminal` yang jalan ikut dimatikan |

## 2. Core engine

### 2.1 Kompresi konteks (`compaction.rs`)

Alur yang dipakai:

1. Tekanan terdeteksi bila jendela sudah mengusir `compact_after_evicted` pesan
   **atau** budget input terpaksa meninggalkan pesan di disk.
2. Jendela dibelah: bagian lama dilipat, 32 pesan terakhir dipertahankan apa
   adanya (`COMPACT_KEEP_MESSAGES`).
3. Model menerima instruksi ringkas (`SUMMARISER_INSTRUCTION`) berisi transkrip
   yang dipangkas pada 60.000 karakter **ditambah catatan serah-terima
   sebelumnya**, sehingga ringkasan baru menggabung, bukan mengulang.
4. Bila panggilan gagal atau kosong, `deterministic_summary` dipakai supaya
   transkrip tidak pernah setengah terkompresi.
5. `Store::replace_with_summary` menulis `catatan + ekor` dalam satu transaksi;
   jendela di memori direset ke ekor itu, `previous_summary` diperbarui.

Bukti: pada uji beban, baris pertama `messages` hasil 200 turn adalah
`{"role":"system","content":"## Earlier conversation (compacted)…"}` dan total
baris tetap 33 — transkrip tidak tumbuh tanpa batas.

### 2.2 Budget token (`tokens.rs`)

- `estimate_text` = 4 karakter/token; `MESSAGE_OVERHEAD_TOKENS` 4 per pesan;
  `TOOL_SCHEMA_TOKENS` 1.500 untuk 60 skema.
- `Budget::trim` menyisakan `context_window − reserve_output` (default 128k −
  8k). Pesan tertua dibuang lebih dulu, tetapi **tidak pernah** memisahkan
  `assistant.tool_calls` dari `tool` hasilnya, dan membuang `tool` yatim di awal
  maupun panggilan menggantung di akhir.
- `AXO_CONTEXT_WINDOW` / `--context-window` mengatur jendela; uji beban memakai
  3.000 token untuk memaksa kompresi berulang.

### 2.3 Eksekutor tool

`ToolExecutor` menyatukan berkas, shell, web, memori, skills, todo, sesi, cron,
kanban, media, delegasi dan penolakan desktop. Aturannya:

- argumen rusak → hasil `ERROR:` ke model, bukan kegagalan turn;
- setiap hasil dipotong pada `max_result_size_chars` milik skemanya;
- proses latar menyimpan maksimum 2.000 baris log (`MAX_BACKGROUND_LOG_LINES`);
- tool yang butuh sesi desktop mengembalikan alasan + cara mendapatkannya,
  tidak pernah hasil palsu.

| Toolset | Tool | Status | Catatan |
|---|---|---|---|
| `browser` | `browser_vault` | butuh sesi desktop | menolak dengan alasan spesifik |
| `browser-cdp` | `browser_cdp` | butuh sesi desktop | menolak dengan alasan spesifik |
| `browser-cdp` | `browser_dialog` | butuh sesi desktop | menolak dengan alasan spesifik |
| `browser-use` | `browser_exec` | butuh sesi desktop | menolak dengan alasan spesifik |
| `catalog` | `manage_catalog` | butuh sesi desktop | menolak dengan alasan spesifik |
| `clarify` | `clarify` | berfungsi | headless: menjawab bahwa tidak ada pengguna interaktif, agen lanjut dengan asumsi |
| `code_execution` | `execute_code` | berfungsi | - |
| `computer_use` | `computer_use` | butuh sesi desktop | menolak dengan alasan spesifik |
| `connections` | `manage_connections` | butuh sesi desktop | menolak dengan alasan spesifik |
| `cronjob` | `cronjob_manage` | berfungsi | create/list/update/pause/resume/remove/run, matcher cron 5 field |
| `delegation` | `delegate_task` | berfungsi | sub-agen in-process dengan loop & tool yang sama, maks 4 tugas/ panggilan |
| `desktop_ui` | `annotate_preview` | butuh sesi desktop | menolak dengan alasan spesifik |
| `desktop_ui` | `close_terminal` | butuh sesi desktop | menolak dengan alasan spesifik |
| `desktop_ui` | `desktop_preview` | butuh sesi desktop | menolak dengan alasan spesifik |
| `desktop_ui` | `drive_preview` | butuh sesi desktop | menolak dengan alasan spesifik |
| `desktop_ui` | `focus_pane` | butuh sesi desktop | menolak dengan alasan spesifik |
| `desktop_ui` | `gui_tour` | butuh sesi desktop | menolak dengan alasan spesifik |
| `desktop_ui` | `react_to_message` | butuh sesi desktop | menolak dengan alasan spesifik |
| `desktop_ui` | `read_terminal` | butuh sesi desktop | menolak dengan alasan spesifik |
| `desktop_ui` | `read_window_below` | butuh sesi desktop | menolak dengan alasan spesifik |
| `desktop_ui` | `set_theme` | butuh sesi desktop | menolak dengan alasan spesifik |
| `desktop_ui` | `show_tip` | butuh sesi desktop | menolak dengan alasan spesifik |
| `discord` | `discord` | berfungsi | REST Discord: kirim/baca/hapus/ubah pesan, kanal, guild, reaksi |
| `discord_admin` | `discord_admin` | berfungsi | jalur REST yang sama dengan `discord` |
| `file` | `patch` | berfungsi | harus cocok unik, `replace_all`, menolak no-op |
| `file` | `read_file` | berfungsi | paging baris (offset/limit) + batas 8 MB per berkas |
| `file` | `search_files` | berfungsi | regex konten (context, files_only, count) atau glob nama, `order=modified` |
| `file` | `write_file` | berfungsi | tulis + buat direktori induk |
| `image_gen` | `image_generate` | berfungsi | OpenAI `/images/generations` → berkas PNG |
| `kanban` | `kanban_attach` | berfungsi | papan kanban SQLite |
| `kanban` | `kanban_attach_url` | berfungsi | papan kanban SQLite |
| `kanban` | `kanban_attachments` | berfungsi | papan kanban SQLite |
| `kanban` | `kanban_block` | berfungsi | papan kanban SQLite |
| `kanban` | `kanban_comment` | berfungsi | papan kanban SQLite |
| `kanban` | `kanban_complete` | berfungsi | papan kanban SQLite |
| `kanban` | `kanban_create` | berfungsi | papan kanban SQLite |
| `kanban` | `kanban_heartbeat` | berfungsi | papan kanban SQLite |
| `kanban` | `kanban_link` | berfungsi | papan kanban SQLite |
| `kanban` | `kanban_list` | berfungsi | papan kanban SQLite |
| `kanban` | `kanban_request_changes` | berfungsi | papan kanban SQLite |
| `kanban` | `kanban_request_review` | berfungsi | papan kanban SQLite |
| `kanban` | `kanban_schedule` | berfungsi | papan kanban SQLite |
| `kanban` | `kanban_show` | berfungsi | papan kanban SQLite |
| `kanban` | `kanban_unblock` | berfungsi | papan kanban SQLite |
| `memory` | `memory` | berfungsi | add/patch/remove atomik terhadap budget `MEMORY.md` 8000 / `USER.md` 4000 |
| `onboarding` | `setup_beat` | butuh sesi desktop | menolak dengan alasan spesifik |
| `project` | `desktop_project` | butuh sesi desktop | menolak dengan alasan spesifik |
| `session_search` | `session_search` | berfungsi | tiga bentuk: discovery, browse, scroll — langsung dari SQLite |
| `skills` | `skill_manage` | berfungsi | create/update/patch/add_file/delete |
| `skills` | `skill_view` | berfungsi | baca SKILL.md atau berkas rujukan (anti path-traversal) |
| `skills` | `skills_list` | berfungsi | indeks `<available_skills>` dari `~/.axo/skills` |
| `terminal` | `process_manage` | berfungsi | registry proses: list/poll/wait/write/submit/kill, id boleh prefiks |
| `terminal` | `terminal` | berfungsi | shell dengan timeout + `kill_on_drop`; `background` menyimpan buffer log terbatas |
| `todo` | `todo_list` | berfungsi | rencana JSON di `~/.axo/todos.json`, replace atau merge per id |
| `tts` | `text_to_speech` | berfungsi | OpenAI `/audio/speech` → berkas audio |
| `video` | `video_analyze` | berfungsi | menolak dengan saran ekstrak frame via ffmpeg + vision_analyze |
| `video_gen` | `video_generate` | berfungsi | menolak: tidak ada penyedia video terkonfigurasi |
| `vision` | `vision_analyze` | berfungsi | gambar (URL/base64) → chat multimodal |
| `web` | `web_extract` | berfungsi | fetch + HTML→teks, budget head+tail (`char_limit`) |
| `web` | `web_search` | berfungsi | DuckDuckGo HTML tanpa kunci, atau API pencarian bila `AXO_SEARCH_ENDPOINT` diset |

## 3. TUI

- `banner::header(facts, mode)` adalah fungsi murni: naga Kali 48×21 sel di kiri,
  panel 10 fakta agen di kanan (model, provider, context, tools, session,
  workspace, memory, uptime, host, CPU). Hasilnya identik setiap kali dipanggil —
  header tidak beranimasi dan tidak hilang saat turn berjalan.
- `banner::Facts::collect` mengambil snapshot sekali saat start-up; `app.rs`
  menyimpannya di `Ui`, jadi fase (Thinking/Working/…) hanya muncul di status bar
  lewat `banner::spinner(frame)` dan `presence::Phase::label()`.
- Header butuh 108 kolom × 34 baris; di bawah itu UI memakai wordmark 3 baris.
- Tata letak (header/transkrip/composer/status), navigasi, dan perilaku tombol
  tidak berubah dari Tahap 1.
- Uji: `the_header_is_static`, `the_panel_names_every_agent_fact`,
  `the_art_is_dark_blue_and_gets_deeper`, `the_spinner_cycles`,
  `the_mascot_frame_advances_with_the_tick`.

## 4. Web

| Endpoint | Isi |
|---|---|
| `GET /` | halaman chat, aset embedded |
| `GET /healthz` | `ok` |
| `GET /api/status` | nama, versi, model, sesi, 60 tool, 40 berfungsi, daftar 20 tool bergerbang, 28 toolset, uptime |
| `POST /api/chat` | satu turn sebagai SSE: `phase`, `text`, `reasoning`, `tool`, `compacted`, `usage`, `error` |
| `GET /api/tools` | 60 tool + status ketersediaan |
| `GET/PUT /api/memory` | `MEMORY.md` / `USER.md` + budget, PUT menolak kelebihan budget |
| `GET /api/skills` | indeks skill |
| `GET /api/todos` | rencana + hitungan selesai |
| `GET /api/sessions` | daftar percakapan + jumlah pesan |
| `GET /api/sessions/{id}` | 200 pesan terakhir satu sesi |

Presence: `SseObserver` mengirim `phase` pada setiap transisi; `app.js` menulis
`data-phase` ke `.axo-frame` dan `app.css` menganimasikan lima keadaan
(`thinking` bernapas, `working` berdenyut, `waiting` kuning, `error` bergetar,
`idle` tenang) dengan `prefers-reduced-motion` dihormati.

Bukti: `curl -N -X POST /api/chat` mengeluarkan urutan
`phase: thinking` → `phase: working` → `text` → `tool ▸ terminal` →
`tool ✓ terminal` → `usage`; tangkapan layar headless Chromium menunjukkan
halaman dengan maskot, label fase, dan catatan pemakaian token.

## 5. Performa

| Metrik | Nilai |
|---|---|
| `cargo test` | 173 lulus, 0 gagal |
| Binary release | 6,8 MB (strip + LTO) |
| RSS diam (server, tanpa turn) | 9,7 MB |
| RSS puncak (200 turn, `AXO_CONTEXT_WINDOW=3000`) | **14,3 MB** |
| RSS akhir setelah 200 turn | 14,0 MB (datar, bukan tumbuh) |
| Throughput uji beban | 200 turn / 73,6 detik (mock lokal, 2 panggilan model per turn) |
| Berkas sesi setelah 200 turn | 72 KB, 33 baris (kompresi bekerja) |

Cara mengulang:

```sh
python3 /tmp/mock_llm.py 8971 &                      # model tiruan SSE
AXO_HOME=/tmp/axo-load AXO_API_KEY=mock AXO_BASE_URL=http://127.0.0.1:8971/v1 \
  AXO_CONTEXT_WINDOW=3000 ./target/release/axo serve --bind 127.0.0.1:12005 &
# 200x POST /api/chat, sambil membaca VmRSS dari /proc/<pid>/status
```

## 6. Batas yang diakui

- 20 tool bergerbang memang tidak bisa jalan di binary terminal: browser/CDP,
  `computer_use`, panel desktop, katalog/connector, onboarding, `setup_beat`.
  Semuanya menolak dengan menyebut apa yang kurang.
- `video_generate`/`video_analyze` menolak: tidak ada penyedia video
  terkonfigurasi; `video_analyze` menyarankan ekstraksi frame + `vision_analyze`.
- `terminal pty=true` ditolak; jalur interaktif memakai `background` +
  `process_manage`.
- `delegate_task` hanya `action=run` (anak berjalan sampai selesai di dalam
  panggilan, tanpa proses latar).
- Cron berjalan saat `axo serve` hidup; tidak ada daemon terpisah.

## 7. Keamanan permukaan web

`/api/chat` bisa menjalankan perintah shell, jadi port terbuka sama dengan shell
terbuka. Tiga lapis pengaman:

1. `check_bind` menolak start bila bind bukan loopback dan `AXO_WEB_TOKEN` kosong:

   ```
   $ axo serve --bind 0.0.0.0:12002
   Error: menolak bind 0.0.0.0:12002 tanpa token: API ini menjalankan perintah
   shell. Set AXO_WEB_TOKEN (atau --token) atau bind ke 127.0.0.1
   ```

2. Middleware `require_token` pada seluruh `/api/*`. Token diterima lewat
   `Authorization: Bearer`, cookie `axo_token`, atau `?token=` (sekali, lalu
   dihapus dari address bar oleh klien). Perbandingan memakai `constant_time_eq`
   supaya panjang prefiks tidak bocor.
3. `/`, `/assets/*`, dan `/healthz` tetap terbuka: isinya shell statis tanpa
   rahasia, dan halaman itulah yang meminta token.

Hasil uji pada server yang hidup (`AXO_WEB_TOKEN=s3cret`):

| Permintaan | Status |
|---|---|
| `GET /api/status` tanpa token | 401 |
| `GET /api/status` + `Bearer s3cret` | 200 |
| `GET /api/tools` + cookie `axo_token=s3cret` | 200 |
| `GET /api/status` + `Bearer salah` | 401 |
| `GET /` tanpa token | 200 |

## 8. Pembatalan turn

`axo_core::cancel::CancelToken` adalah flag `Arc<AtomicBool>` yang dibagi UI,
loop agen, dan eksekutor:

- loop memeriksanya sebelum tiap iterasi, di dalam `select!` saat menunggu chunk
  stream, dan sebelum tiap tool;
- `tools/shell.rs` merace `terminal` dengan token; `kill_on_drop(true)` mematikan
  proses anak saat future dijatuhkan;
- pembatalan mengembalikan `AgentError::Cancelled`, observer menerima
  `Phase::Idle`, dan Web mengirim `event: cancelled` (bukan `error`).

Bukti pada server hidup, model tiruan yang meminta `sleep 25`:

```
event: tool  data: ▸ terminal {"command": "sleep 25"}
event: tool  data: ✗ terminal
event: phase data: idle
event: cancelled  data: turn dihentikan atas permintaan
event: phase data: idle
```

Turn berhenti sekitar 4 detik (setelah panggilan model pertama), bukan 25 detik;
log server mencatat `turn cancelled after 1 iteration(s)`. `POST /api/cancel`
tanpa turn yang berjalan menjawab `409 {"cancelled": false, "reason": "no turn
running"}`.

## 9. Verifikasi tanpa kunci API

`scripts/dev/mock-llm.py` adalah model tiruan SSE (OpenAI-compatible), dan
`scripts/dev/smoke-test.sh` menjalankan seluruh pemeriksaan ini dalam satu
perintah:

```
$ BIN=./target/debug/axo ./scripts/dev/smoke-test.sh
gate tanpa token : 401   (harus 401)
gate dengan token: 200   (harus 200)
halaman statis   : 200   (harus 200)
-- satu turn (tool + jawaban)      event: text / tool / text / usage
-- pembatalan turn                 event: cancelled
-- endpoint web                    semuanya 200
OK: gate, turn, cancel, dan endpoint berjalan
```

## 10. Multi-percakapan di Web

Satu `axo serve` kini memegang beberapa percakapan. Yang dijamin tetap benar:

- `Agent::set_session` mengosongkan window lalu menghidrasi ulang dari SQLite,
  jadi percakapan A tidak pernah melihat pesan B (uji
  `switching_conversations_keeps_each_transcript_and_title`).
- Judul diambil dari baris pertama pesan pengguna, maksimal 48 karakter, dan
  hanya ditulis bila judul masih placeholder (`title_from_first_message`), jadi
  percakapan yang sudah punya judul tidak tertimpa.
- Percakapan aktif disimpan di tabel `kv` (`active_session`) dan dibuka lagi saat
  proses start, sehingga restart binary di HP tidak melempar pengguna ke
  percakapan kosong (`a_restart_reopens_the_last_conversation`).
- Menghapus percakapan yang sedang aktif ditolak dengan 409; transkrip dan baris
  sesi dihapus dalam satu transaksi.

Endpoint baru: `POST /api/sessions`, `POST /api/sessions/{id}/activate`,
`DELETE /api/sessions/{id}`; `GET /api/sessions` kini menandai `active`.

## 11. Aset Web selalu segar setelah upgrade

Aset dikompilasi ke binary, jadi URL-nya tidak berubah antar versi. Sebelumnya
jawabannya `max-age=86400`, artinya HP bisa memakai klien lama sampai sehari
setelah `axo` diganti. Sekarang setiap aset dikirim dengan `cache-control:
no-cache` dan `etag` (hash isi), serta menjawab `304 Not Modified` bila browser
mengirim `If-None-Match` yang cocok — biaya revalidasi satu round-trip kecil,
tanpa risiko klien basi (uji `assets_are_revalidated_instead_of_cached_for_a_day`).

## 12. CI

`.github/workflows/ci.yml` menjalankan, pada setiap push ke `main` dan setiap
pull request:

```
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
BIN=./target/debug/axo ./scripts/dev/smoke-test.sh
```

Pekerjaan `release` (tag `v*` atau `workflow_dispatch`) membangun binary,
mengemas `axo-<versi>-x86_64-unknown-linux-gnu.tar.gz` + sha256, mengunggahnya
sebagai artefak, dan melampirkannya ke GitHub Release. Temuan clippy lama
(`explicit_counter_loop`, `manual_div_ceil`, dua `unnecessary_cast`,
`unnecessary_sort_by`, `useless_vec`, `single_match`) dibersihkan agar gerbang
`-D warnings` bisa dinyalakan.

## 13. Ketahanan stream terhadap provider sungguhan

Mock mengirim satu frame per field, jadi ia memaafkan parser yang ceroboh. Dua
bug ditemukan dengan `crates/axo-core/tests/sse_robustness.rs`, yang menjalankan
server TCP sungguhan (chunked encoding) dan mengirim stream yang nakal:

1. **Karakter multibyte terpotong.** Buffer sebelumnya `String` dan setiap
   chunk didekode sendiri, sehingga `🎉` atau `é` yang terbelah dua write menjadi
   `U+FFFD`. Sekarang buffer berupa `Vec<u8>` dan dekode dilakukan per frame
   (frame selalu berbatas newline ASCII, jadi tidak ada karakter yang terbelah).
2. **Pemisah frame CRLF.** Pencarian hanya `\n\n`, padahal SSE mengizinkan
   `\r\n\r\n`. Provider ber-CRLF membuat seluruh balasan baru diparse saat EOF
   — tidak ada streaming sama sekali, hanya jawaban yang muncul sekaligus di
   akhir. Sekarang kedua bentuk dikenali dan delta keluar saat tiba
   (`crlf_frames_stream_instead_of_waiting_for_the_end`, gagal di kode lama).

Uji lain menjaga hal yang sudah benar: keep-alive `: ping`, `event:` diabaikan,
tool call terpecah tiga chunk tetap dirakit (`id`, `name`, argumen), dan frame
`{"error":...}` menjadi `LlmError::Protocol` dengan pesan provider apa adanya.

Bukti uji ini bergigi: dengan `crates/axo-core/src/llm.rs` dikembalikan ke versi
lama, dua uji gagal; dengan versi baru, kelima uji lulus.

## 14. Uji rendam memori

`scripts/dev/soak.sh` menjalankan binary release, mengirim banyak turn lewat
`/api/chat`, lalu seratus pembatalan (`/api/cancel`) di tengah stream — jalur
paling mungkin menyisakan chunk buffer atau task yang bocor.

Hasil x86_64, `TURNS=600 CANCELS=100`:

| Titik ukur | RSS |
|---|---|
| setelah pemanasan | 10 MB |
| 150 turn | 13 MB |
| 300 turn | 13 MB |
| 450 turn | 14 MB |
| 600 turn | 14 MB |
| setelah 100 pembatalan | 14 MB |
| puncak (`VmHWM`) | 14 MB |

Kurva mendatar setelah ~150 turn: tidak ada pertumbuhan seiring bertambahnya
pekerjaan, yang merupakan tanda kebocoran.

Skrip gagal bila puncak melewati 50 MB atau RSS akhir tumbuh lebih dari dua kali
baseline, sehingga tren naik (indikasi kebocoran) tidak lolos diam-diam.

## 15. Jawaban kosong tanpa error

Bug ketiga dari keluarga yang sama: `stream_chat` hanya memeriksa status HTTP.
Respons `200` dengan body `text/plain` (salah URL, halaman proxy, gerbang yang
menolak dengan 200) menghasilkan stream tanpa frame, sehingga turn selesai
dengan teks kosong **dan tanpa error** — kegagalan yang paling sulit dilacak di
ponsel karena tidak ada yang bisa dilaporkan pengguna.

Sekarang `content-type` diperiksa; bila bukan `text/event-stream`,
`LlmError::Protocol` menyebutkan tipe konten dan 200 karakter awal body, jadi
"OK" dari proxy langsung terlihat sebagai masalah konfigurasi, bukan jawaban
model. Uji: `a_plain_200_is_an_error_not_an_empty_answer`.

## 16. Batas waktu: dari durasi menjadi jeda

Uji dengan model sungguhan (Qwen2.5-3B via llama.cpp, lihat
`docs/VERIFIKASI-MODEL.md`) langsung menabrak bug keempat: turn gagal setelah
10 menit dengan `operation timed out`. Penyebabnya `reqwest::Client::timeout`,
yang membatasi seluruh request **termasuk pembacaan body**. Bagi Hermes,
katalog 60 tool saja sudah ~117.900 karakter (~30 ribu token), jadi model lokal
di CPU butuh belasan menit hanya untuk memproses prompt sebelum byte pertama.

Dua kerusakan yang ditimbulkan bug ini:

1. prompt panjang (model lambat, konteks besar) selalu gagal di tengah;
2. jawaban yang mengalir lebih lama dari batas juga dipotong, padahal datanya
   terus datang.

Sekarang tidak ada timeout total. Yang ada: `connect_timeout` 20 detik dan
anggaran jeda per pembacaan (`LlmError::Stalled`), diatur `AXO_TIMEOUT_SECS`
(default 600 detik, cukup untuk API awan). Stream yang lambat tapi hidup tetap
selesai; stream yang membisu gagal cepat dengan pesan yang jelas.

## 17. Anggaran token yang berbohong

Uji dengan model sungguhan memperlihatkan `usage.input_tokens = 2192` padahal
llama.cpp mencatat 28.417 token untuk request yang sama. Penyebabnya konstanta
`TOOL_SCHEMA_TOKENS = 1_500` yang mengklaim mewakili 60 skema tool, sementara
katalog sebenarnya 117.913 karakter (~29.500 token menurut estimator 4
karakter/token). Akibatnya bukan sekadar angka di layar:

- `transcript_limit` kelebihan ~28 ribu token, jadi agen mengira masih ada ruang
  ketika jendela sudah penuh → provider menjawab 400 di tengah sesi panjang;
- di jendela kecil (32 ribu, umum untuk model lokal) `saturating_sub` membuat
  batasnya nol, tapi UI tetap menampilkan seolah ada ruang.

Sekarang `Agent::new` mengukur ukuran JSON skema yang benar-benar dikirim dan
memasukkannya ke `Budget::with_tool_schemas`. Setelah perbaikan, laporan
`input_tokens` menjadi 28.216 untuk request yang provider catat 28.417 —
selisih 0,7% dari estimator murah, bukan lagi 13x.

## 18. Event `phase` per token

Turn sungguhan mengirim 51 event `phase` untuk 51 delta teks: penanda status di
browser berkedip pada setiap token, dan stream membengkak tanpa manfaat.
`SseObserver` kini hanya mengirim phase saat nilainya berubah (dan `finished()`
lewat jalur yang sama sehingga `idle` tidak dobel). Turn yang sama turun dari 51
menjadi 5 event `phase`, dengan `text` tetap satu per delta karena itu memang
isinya.
