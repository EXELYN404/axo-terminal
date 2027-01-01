# Invarian kecerdasan AXO AGENT

Daftar ini mengikat setiap perubahan di repo ini. Kalau sebuah perubahan
melanggar salah satu butir, perubahan itu ditolak — sebagus apa pun tampilannya.
Setiap butir punya uji yang menjaganya; jalankan `cargo test` sebelum commit.

## 1. Skema JSON tool tidak boleh berubah

Nama tool, deskripsi, `parameters`, `required`, dan `max_result_size_chars`
berasal dari `spec/hermes-contract.json`, yang dihasilkan dari registry Hermes
asli (`scripts/hermes/extract_contract.py`). Dilarang mengedit JSON itu dengan
tangan; regenerasi lalu diff.

- Uji: `crates/axo-core/src/contract.rs` → `carries_every_upstream_tool`,
  `tool_schemas_are_object_schemas`, `terminal_contract_is_untouched`,
  `core_toolsets_are_present`
- Payload ke model: `contract::tools_payload()` — bentuk
  `{"type":"function","function":{name,description,parameters}}`

## 2. Field protokol API tidak boleh diganti nama

`role`, `content`, `tool_calls`, `tool_call_id`, `function.arguments`,
`finish_reason`, `data:` (SSE). Ini protokol, bukan branding. Rebranding hanya
boleh menyentuh: nama CLI (`axo`), banner, judul UI, teks log tampilan, dan satu
kalimat identitas di system prompt.

- Uji: `crates/axo-core/src/message.rs` → `tool_result_keeps_protocol_field_names`,
  `assistant_tool_calls_follow_the_openai_shape`,
  `streamed_fragments_reassemble_into_one_call`, `parallel_calls_stay_separate`
- Uji: `crates/axo-core/src/llm.rs` → `parses_text_and_tool_deltas`

## 3. Teks reasoning prompt tidak boleh dipangkas

Semua konstanta prompt (`DEFAULT_AGENT_IDENTITY`, `MEMORY_GUIDANCE`,
`USER_PROFILE_GUIDANCE`, `SKILLS_GUIDANCE`, `SESSION_SEARCH_GUIDANCE`,
`HERMES_AGENT_HELP_GUIDANCE`, `CRON_PROACTIVE_GUIDANCE*`, `DEFAULT_SOUL_MD`)
disalin dari kontrak. Satu-satunya suntingan: kalimat identitas.

```diff
- You are Hermes Agent, built by Nous Research.
+ You are AXO AGENT, built on Hermes Agent by Nous Research.
```

- Uji: `crates/axo-core/src/prompt.rs` → `identity_is_rebranded_but_reasoning_is_not`
  (membandingkan ekor string byte-per-byte), `tiers_join_in_hermes_order`,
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
- Uji: `agent.rs` → `compaction_summary_is_deterministic`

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

- Uji: `tools.rs` → `unknown_and_broken_calls_are_reported_to_the_model`,
  `terminal_enforces_its_timeout`, `results_are_truncated_at_the_contract_budget`

## 9. Budget hasil tool dipatuhi

Hasil tool dipotong pada `max_result_size_chars` milik tool itu (30.000 default),
dengan penanda `…[truncated at N chars]`, supaya konteks tidak diledakkan satu
perintah.

- Uji: `tools.rs` → `results_are_truncated_at_the_contract_budget`

## 10. Branding hanya dipermukaan

Yang boleh berubah: nama biner (`axo`), banner TUI, judul/logo/maskot web, teks
status, nama tampilan asisten. Yang tidak boleh: apa pun di butir 1–3.

- Uji: `crates/axo-web/src/lib.rs` → `index_is_branded_axo`,
  `embedded_assets_are_present`
- Uji: `crates/axo-tui/src/banner.rs` → `palette_is_axo_pink_and_cream`,
  `plush_has_ears_eyes_blush_and_a_smile`, `plush_is_left_right_symmetric`
