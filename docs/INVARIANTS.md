# Invarian kecerdasan AXO AGENT

Daftar ini mengikat setiap perubahan di repo ini. Kalau sebuah perubahan
melanggar salah satu butir, perubahan itu ditolak — sebagus apa pun tampilannya.
Setiap butir punya uji yang menjaganya; jalankan `cargo test` sebelum commit.

## 1. Skema JSON tool tidak boleh berubah

Nama tool, deskripsi, `parameters`, `required`, dan `max_result_size_chars`
berasal dari `spec/axo-contract.json`, yang dihasilkan dari registry upstream
asli (`scripts/upstream/extract_contract.py`). Dilarang mengedit JSON itu dengan
tangan; regenerasi lalu diff. Nama merek upstream tidak pernah sampai ke model
atau layar: `contract::rebrand()` menulis ulang setiap string saat kontrak
dimuat (lihat butir 3).

- Uji: `crates/axo-core/src/contract.rs` → `carries_every_upstream_tool`,
  `tool_schemas_are_object_schemas`, `terminal_contract_is_untouched`,
  `core_toolsets_are_present`
- Payload ke model: `contract::tools_payload()` — bentuk
  `{"type":"function","function":{name,description,parameters}}`

## 2. Field protokol API tidak boleh diganti nama

`role`, `content`, `tool_calls`, `tool_call_id`, `function.arguments`,
`finish_reason`, `data:` (SSE). Ini protokol, bukan branding. Rebranding hanya
boleh menyentuh: nama CLI (`axo`), banner, judul UI, teks log tampilan, dan teks
prompt yang dibaca model.

- Uji: `crates/axo-core/src/message.rs` → `tool_result_keeps_protocol_field_names`,
  `assistant_tool_calls_follow_the_openai_shape`,
  `streamed_fragments_reassemble_into_one_call`, `parallel_calls_stay_separate`
- Uji: `crates/axo-core/src/llm.rs` → `parses_text_and_tool_deltas`

## 3. Teks reasoning prompt tidak boleh dipangkas, nama upstream tidak boleh lolos

Semua konstanta prompt (`DEFAULT_AGENT_IDENTITY`, `MEMORY_GUIDANCE`,
`USER_PROFILE_GUIDANCE`, `SKILLS_GUIDANCE`, `SESSION_SEARCH_GUIDANCE`,
`AXO_AGENT_HELP_GUIDANCE`, `CRON_PROACTIVE_GUIDANCE*`, `DEFAULT_SOUL_MD`)
disalin dari kontrak. Kalimat perilaku tidak boleh dipangkas.

Yang diganti hanya nama: `contract::rebrand()` menulis ulang, sekali saat
kontrak dimuat, seluruh kemunculan merek upstream di deskripsi tool, schema
`parameters`, kunci prompt, dan isi prompt.

| Dari upstream | Menjadi |
|---|---|
| `Hermes Agent` | `AXO AGENT` |
| `Hermes` / `hermes` | `AXO` / `axo` |
| `~/.hermes` | `~/.axo` |
| `HERMES_*` | `AXO_*` |
| `hermes-agent` | `axo-terminal` |
| `built by Nous Research.` | `a terminal agent.` |

Blok bantuan upstream (`*_AGENT_HELP_GUIDANCE`) diganti utuh dengan teks AXO
karena isinya menjelaskan setelan dan pane yang tidak ada di build ini.

- Uji: `crates/axo-core/src/contract.rs` → `no_upstream_brand_reaches_the_model`,
  `rebrand_is_idempotent`; `crates/axo-core/src/prompt.rs` →
  `identity_names_axo_and_keeps_the_reasoning`,
  `no_upstream_brand_survives_in_the_prompt`, `tiers_join_in_contract_order`,
  `guidance_follows_the_enabled_tools`, `soul_overrides_identity`

## 4. Memori persisten wajib tetap hidup

`MEMORY.md` (budget 8.000 karakter) dan `USER.md` (4.000) dibaca tiap turn ke
tier volatile; tool `memory` menulis berkas yang sama. Menghapus atau
memindahkannya ke database akan memutus portabilitas dengan Hermes.

- Uji: `crates/axo-core/src/memory.rs` → `memory_files_are_plain_text`

## 5. Kompresi konteks wajib ada dan deterministik

Jendela pesan dibatasi 96 pesan; pesan yang keluar dari jendela dihitung, dan
setelah 24 pesan terbuang kompresi berjalan: ringkasan + ekor 32 pesan
menggantikan transkrip di SQLite. Riwayat lama dibaca per halaman, bukan
dimuat semua.

- Uji: `memory.rs` → `window_is_bounded`, `history_loads_lazily_in_pages`,
  `compaction_keeps_summary_and_tail`
- Uji: `compaction.rs` → `transcript_tags_every_role_and_tool_call`,
  `summariser_request_carries_the_previous_note`, `summary_round_trips_through_the_header`,
  `split_keeps_the_tail`, `deterministic_summary_never_drops_a_role`
- Uji: `agent.rs` → `compaction_summary_is_deterministic`,
  `a_tight_window_compacts_and_keeps_a_handoff_note`

## 6. Tidak boleh ada kebocoran memori di jalur async

Aturan implementasi yang dijaga review:

- Stream SSE **dimiliki** konsumen; `drop(stream)` setelah turn selesai
  (`agent.rs`), sehingga koneksi kembali ke pool dan buffer chunk dilepas.
- `reqwest::Client` dibuat sekali per proses, bukan per request (pool 2 koneksi
  idle per host).
- Channel event memakai `UnboundedSender` yang hanya hidup selama turn; task
  agen di-abort saat UI keluar (`app.rs`, `agent_task.abort()`).
- Proses tool memakai `kill_on_drop(true)` + timeout, jadi proses anak tidak
  menggantung.
- Histori tidak pernah dimuat penuh: `Store::recent(limit)` + `page_before()`.

## 7. Tool call harus dijalankan sebagai tool call

Model mengembalikan `tool_calls` → pesan asisten disimpan apa adanya → tiap call
dieksekusi → hasil masuk sebagai `role: tool` dengan `tool_call_id` yang sama →
loop berlanjut sampai model menjawab tanpa tool call atau budget iterasi habis.

- Uji: `agent.rs` → `tool_call_runs_then_the_model_answers` (memeriksa pesan
  kedua memuat `tool_calls` dan hasil tool), `budget_is_enforced`,
  `plain_answer_ends_the_turn`

## 8. Kegagalan dilaporkan ke model, bukan membunuh turn

Argumen JSON rusak, tool tak dikenal, timeout, dan exit code non-nol dikembalikan
sebagai konten `ERROR:` agar model dapat memperbaiki sendiri.

- Uji: `tools/mod.rs` → `unknown_and_broken_calls_are_reported_to_the_model`,
  `terminal_enforces_its_timeout`, `results_are_truncated_at_the_contract_budget`

## 9. Budget hasil tool dipatuhi

Hasil tool dipotong pada `max_result_size_chars` milik tool itu (30.000 default),
dengan penanda `…[truncated at N chars]`, supaya konteks tidak diledakkan satu
perintah.

- Uji: `tools/mod.rs` → `results_are_truncated_at_the_contract_budget`

## 10. Branding hanya dipermukaan

Yang boleh berubah: nama biner (`axo`), banner TUI, judul/logo/maskot web, teks
status, nama tampilan asisten. Yang tidak boleh: apa pun di butir 1–3.

- Uji: `crates/axo-web/src/lib.rs` → `index_is_branded_axo`,
  `embedded_assets_are_present`
- Uji: `crates/axo-tui/src/banner.rs` → `the_art_is_dark_blue_and_gets_deeper`,
  `the_panel_names_every_agent_fact`, `the_header_is_static`

## 11. Setiap tool kontrak punya pemilik

Dispatch di `tools/mod.rs` harus eksplisit untuk seluruh 60 nama. Tool yang butuh
sesi desktop Hermes (`tools/desktop.rs`) wajib menolak dengan alasan spesifik dan
saran pemakaian alternatif — bukan mengembalikan hasil palsu, bukan pula
"unknown tool".

- Uji: `tools/mod.rs` → `every_contract_tool_is_dispatched`,
  `coverage_reports_desktop_only_tools`
- Uji: `tools/desktop.rs` → `every_desktop_only_name_is_a_real_contract_tool`,
  `clarify_keeps_the_loop_moving`, `a_desktop_tool_names_what_is_missing`
- Uji: `axo-web/src/lib.rs` → `tools_endpoint_marks_desktop_tools_unavailable`,
  `status_reports_tool_coverage`

## 12. Budget token tidak boleh memutus pasangan tool

`tokens::Budget::trim` membuang pesan tertua, tetapi tidak pernah memisahkan
`assistant.tool_calls` dari `tool` hasilnya, tidak membiarkan `tool` yatim di awal,
dan tidak mengakhiri transkrip dengan panggilan yang belum dijawab. Pemangkasan
selalu diikuti kompresi.

- Uji: `tokens.rs` → `small_window_keeps_the_newest_messages`,
  `an_orphan_tool_result_is_dropped_with_its_call`,
  `a_trailing_pending_tool_call_is_dropped`
- Uji: `agent.rs` → `a_tight_window_compacts_and_keeps_a_handoff_note`

## 13. Maskot bereaksi pada fase yang sama di TUI dan Web

Fase presence (`Idle`, `Thinking`, `Working`, `Waiting`, `Error`) berasal dari
`presence::Phase`; TUI menggambar `banner::grid_for(phase, frame)` dan Web menulis
`data-phase` pada `.axo-frame`. Menambah fase berarti memperbarui keduanya plus
gaya CSS-nya.

- Uji: `axo-tui` → `every_phase_has_its_own_face`,
  `idle_blinks_and_working_sweats`, `animation_keeps_the_plush_inside_its_grid`,
  `the_spinner_cycles`
- Uji: `axo-web` → `every_presence_phase_has_a_style`

## 14. API web tidak boleh terbuka tanpa token

`/api/*` bisa menjalankan perintah shell, jadi setiap bind non-loopback wajib
punya `AXO_WEB_TOKEN`; `check_bind` menolak start kalau tidak. Perbandingan token
memakai `constant_time_eq` (bukan `==`), dan `/`, `/assets/*`, `/healthz` tetap
terbuka karena tidak memuat rahasia.

- Uji: `axo-web` → `api_is_gated_when_a_token_is_set`,
  `a_loopback_server_without_a_token_stays_open`,
  `a_public_bind_requires_a_token`, `token_comparison_is_exact`,
  `the_page_offers_a_stop_control_and_sends_the_token`

## 15. Turn wajib bisa dihentikan tanpa merusak transkrip

`CancelToken` diperiksa di antara chunk stream, antar iterasi, dan sebelum tiap
tool. Pembatalan mengembalikan `AgentError::Cancelled` (bukan `Error`), observer
menerima `Phase::Idle`, dan pesan yang sudah tersimpan tetap utuh — tidak ada
`tool_calls` menggantung yang masuk ke SQLite. Perintah `terminal` yang sedang
berjalan dimatikan lewat `kill_on_drop`.

- Uji: `cancel.rs` → `clones_share_the_flag`, `wait_returns_after_a_cancel`
- Uji: `agent.rs` → `a_cancelled_turn_stops_before_the_next_iteration`,
  `an_uncancelled_turn_matches_the_plain_run`
- Uji: `tools/mod.rs` → `a_cancelled_terminal_is_killed_early`
- Uji: `axo-tui` → `esc_cancels_a_running_turn_instead_of_quitting`,
  `esc_quits_when_the_prompt_is_idle`, `a_cancelled_turn_rests_the_mascot`
- Uji: `axo-web` → `cancel_flips_the_running_turn_token`,
  `cancel_reports_when_nothing_is_running`

## 16. Ganti percakapan tidak boleh mencampur riwayat

`Agent::set_session` mengosongkan window dan menghidrasi ulang dari SQLite.
Jangan pernah memindahkan `session_id` tanpa memanggil `set_session`, dan jangan
menyalin isi window antar sesi. Judul percakapan hanya diisi sekali
(`title_from_first_message` dengan placeholder), agar judul pilihan pengguna
tidak tertimpa turn berikutnya.

- Uji: `switching_conversations_keeps_each_transcript_and_title`,
  `titles_are_one_short_line`, `sessions_can_be_created_activated_and_deleted`,
  `a_restart_reopens_the_last_conversation`

## 17. Aset Web harus bisa diganti tanpa menunggu cache

Aset di-embed ke binary dengan URL tetap, jadi jangan pernah menjawab dengan
`max-age` panjang: kirim `no-cache` + `etag` dan dukung `304`, supaya HP yang
sudah upgrade binary tidak menjalankan klien lama.

- Uji: `assets_are_revalidated_instead_of_cached_for_a_day`

## 18. Parser SSE: buffer byte, dekode per frame

Jangan pernah menyimpan buffer stream sebagai `String` atau mendekode tiap chunk
sendiri — provider boleh memotong karakter multibyte di tengah TCP chunk. Buffer
berupa `Vec<u8>`, pemisah frame dikenali sebagai `\n\n` **atau** `\r\n\r\n`, dan
dekode dilakukan setelah satu frame utuh. Jangan menunggu EOF untuk memparse:
delta harus keluar saat frame tiba, kalau tidak streaming-nya hilang.

- Uji: `a_character_split_across_chunks_survives`,
  `crlf_frames_stream_instead_of_waiting_for_the_end`,
  `crlf_frames_and_keepalives_are_understood`,
  `a_tool_call_split_over_chunks_is_assembled`,
  `a_provider_error_frame_becomes_a_clean_failure`

## 19. Jawaban kosong bukan jawaban

Respons HTTP 200 dengan isi bukan `text/event-stream` (salah URL, halaman proxy,
gerbang yang menolak) dulu tampak seperti stream kosong: turn "berhasil" dengan
teks kosong dan tanpa error sama sekali. Sekarang `stream_chat` memeriksa
`content-type`, dan bila bukan event stream, ia mengembalikan
`LlmError::Protocol` berisi tipe konten dan 200 karakter awal body.

Uji: `a_plain_200_is_an_error_not_an_empty_answer`.

## 20. Timeout adalah jeda, bukan durasi

`reqwest` dengan `.timeout()` membatasi **seluruh** request termasuk pembacaan
body. Itu memotong prompt panjang (model lokal bisa butuh belasan menit untuk
memproses 28 ribu token) dan jawaban yang mengalir lebih lama dari batas —
dua-duanya turn sah. Karena itu client tidak memberi timeout total; ia memakai:

- `connect_timeout` 20 detik untuk koneksi,
- `timeout_secs` sebagai **jeda** maksimum tanpa byte (`LlmError::Stalled`),
  dapat diatur lewat `AXO_TIMEOUT_SECS` untuk provider lambat.

Uji: `a_slow_but_steady_stream_is_not_cut_off` (1 detik jeda, stream 2 detik,
lulus) dan `a_stalled_stream_fails_on_the_idle_budget` (diam → `Stalled`).

## 21. Anggaran token harus menghitung skema tool yang benar-benar dikirim

Katalog 60 tool Hermes berukuran 117.913 karakter (~30 ribu token) dan dikirim
pada **setiap** request. Anggaran yang menganggapnya 1.500 token membuat
`transcript_limit` terlalu besar, sehingga:

- `input_tokens` yang dilaporkan ke UI meleset 13x (2.192 vs 28.417 sungguhan);
- kompresi konteks baru berjalan setelah jendela sudah terlampaui, dan provider
  menolak request dengan 400 di tengah sesi panjang.

`Agent::new` mengukur `serde_json::to_string(&tools_payload)` lalu memasukkannya
ke `Budget::with_tool_schemas`. Jangan kembali ke konstanta tebakan.

Uji: `input_tokens_counts_the_tool_schemas`,
`measured_schemas_shrink_the_transcript_limit`, `the_request_never_exceeds_the_window`.

## 22. Satu event `phase` per perubahan, bukan per token

`TurnObserver::phase` dipanggil pada setiap delta stream (benar untuk redraw
lokal). Lapisan Web harus menekan pengulangan sebelum menulis ke SSE: tanpa itu
satu jawaban 51 token menjadi 51 event `phase`, dan penanda status di browser
berkedip tanpa arti. `SseObserver` menyimpan `last_phase` dan melewati nilai
yang sama; `finished()` juga lewat jalur itu agar `idle` tidak dikirim dua kali.

Uji: `repeated_phases_are_not_repeated_on_the_wire`.

## 23. Model lokal tidak boleh butuh llama.cpp atau proses kedua

`axo local` mengunduh GGUF di terminal lalu menjalankannya di dalam proses `axo`
(candle). Tidak ada `llama.cpp`, tidak ada server yang harus dinyalakan sendiri,
tidak ada `OPENAI_API_KEY`. Endpoint `/v1/chat/completions` hanya mendengarkan
`127.0.0.1` dan bentuknya sama dengan provider jauh, supaya `Agent`,
`LlmClient`, dan UI web tidak punya cabang khusus.

Yang tidak boleh dilonggarkan:

- unduhan ditulis ke `<file>.part` dan baru di-`rename` setelah jumlah byte
  sesuai `content-length`; file terpotong tidak boleh terlihat selesai;
- bobot dibaca langsung dari GGUF (tetap terkuantisasi), tidak didekuantisasi ke
  disk;
- penanda giliran disisipkan sebagai id token, bukan teks;
- tokenizer yang dibangun dari metadata GGUF harus identik dengan
  `tokenizer.json` asli (uji paritas 6 sampel).

Uji: `file_names_follow_the_quant`, `the_rebuilt_tokenizer_matches_hugging_face`,
`a_local_model_answers_and_reports_speed` (butuh `AXO_TEST_GGUF`).

## 24. Tanpa flag target AVX2, inferensi lokal 10x lebih lambat

Kernel kuantisasi candle hanya dikompilasi kalau target mengizinkan AVX2
(`#[cfg(target_feature = "avx2")]`). Build x86_64 bawaan rustc berjalan di jalur
skalar: Q4_K_M 1,7 tok/s menjadi ±0,2 tok/s. Karena itu `.cargo/config.toml`
memasang `-C target-cpu=x86-64-v3` untuk x86_64 Linux; perangkat pra-2013 harus
membangun sendiri dengan `-C target-cpu=x86-64` dan menerima laju itu.

Diukur pada 4 vCPU: Q4_K_M 1,7 tok/s, Q4_0 16,9 tok/s, Q8_0 17,9 tok/s.

Jangan menghapus flag itu tanpa menggantinya dengan setara; jangan pula
menjanjikan kecepatan llama.cpp untuk kuantisasi k-quant di jalur candle.
