# Model lokal tanpa llama.cpp

`axo local` menjalankan model GGUF **di dalam binary `axo`**. Tidak ada
`llama.cpp`, tidak ada proses kedua, tidak ada server yang harus dinyalakan
sendiri: unduhan, bobot, tokenizer, dan endpoint `/v1/chat/completions` semuanya
ada di proses yang sama dengan UI.

```sh
axo local                         # unduh (sekali) lalu buka TUI dengan Dolphin 3.0 0.5B
axo local --pull                  # hanya unduh, keluar setelah selesai
axo local --prompt "halo"         # satu pertanyaan, jawab, keluar
axo local --serve                 # tetap melayani 127.0.0.1:8977, tanpa TUI
axo local --quant Q8_0            # --quant global: berlaku untuk local, tui, run, serve
axo local --model LFM2.5-350M-Uncensored-i1
```

`--quant` sekarang opsi global (seperti `--model`), jadi `axo serve --quant Q8_0`
dan `axo tui --model dolphin3.0-qwen2.5-0.5b --quant Q8_0` memakai GGUF yang
sama tanpa menyentuh katalog.

Port bawaan `8977` hanya bisa dipakai satu proses. Kalau sudah ada `--serve` yang
jalan, sesi kedua butuh `--port` lain; kalau tidak, `axo` berhenti sebelum memuat
bobot dengan pesan yang menyebutkan hal itu.

Entri katalog yang punya `"local": true` juga berjalan otomatis: memilih model
itu lewat `--model` (atau `AXO_MODEL`) membuat `axo` mengunduh bobotnya di
terminal lebih dulu, lalu memakai mesin lokal tanpa `OPENAI_API_KEY`.

## Bagaimana bobotnya sampai ke sini

| Langkah | Berkas | Keterangan |
|---|---|---|
| Unduh | `crates/axo-local/src/download.rs` | `huggingface.co/<repo>/resolve/main/<file>` → `~/.axo/models/<id>/<file>`, ditulis ke `.part` lalu di-`rename` setelah ukuran byte cocok |
| Tokenizer | `crates/axo-local/src/engine.rs` | dibangun ulang dari metadata GGUF (`tokenizer.ggml.tokens`, `tokenizer.ggml.merges`) |
| Bobot | candle | `gguf_file::Content` → `quantized_qwen2::ModelWeights`, langsung dari file Q4/Q8, tanpa dekuantisasi ke disk |
| Endpoint | `crates/axo-local/src/server.rs` | `/v1/models`, `/v1/chat/completions` (stream SSE dan non-stream), hanya loopback |

Alasan endpoint OpenAI-compatible: seluruh jalur di atasnya — parser SSE,
hitungan token, tool loop, tombol stop, UI web — sudah berbicara bentuk itu.
Satu jalur kode untuk model jauh dan model lokal lebih aman daripada dua jalur
yang mirip tapi tidak sama.

## Kecepatan: kuantisasi dan AVX2

Diukur pada 4 vCPU (AMD EPYC 9B14), Dolphin 3.0 Qwen2.5 0.5B:

| Kuantisasi | Ukuran | Laju | Catatan |
|---|---|---|---|
| `Q4_K_M` | 379 MB | 1,7 tok/s | bawaan katalog, sesuai permintaan; kernel k-quant candle belum divektorisasi |
| `Q4_0` | 353 MB | 16,9 tok/s | 10x lebih cepat, kualitas sedikit di bawah Q4_K_M |
| `Q8_0` | 531 MB | 17,9 tok/s | paling cepat di kelas ini dan paling akurat |

Semua angka di atas memakai kernel AVX2. Tanpa AVX2 (build x86_64 bawaan rustc)
laju `Q4_K_M` jatuh ke sekitar 0,2 tok/s — praktis tidak terpakai. Karena itu
`.cargo/config.toml` menetapkan `-C target-cpu=x86-64-v3` (semua CPU x86 sejak
2013). Bangun manual untuk perangkat lebih lama:

```sh
RUSTFLAGS="-C target-cpu=x86-64" cargo build --release   # aman di mana saja, lambat
RUSTFLAGS="-C target-cpu=native" cargo build --release   # tercepat di mesin itu
```

aarch64/Termux sudah mendapat NEON secara bawaan, tidak ada langkah tambahan.

Praktisnya: untuk mengobrol interaktif pakai `--quant Q8_0`; `Q4_K_M` tetap
tersedia karena itu yang ukurannya paling kecil untuk perangkat 512 MB.

## Tokenizer: dibangun ulang, bukan diunduh

`tokenizer.json` tidak ikut diunduh; ia dibangun lagi dari metadata GGUF. Itu
hanya aman kalau hasilnya identik, jadi ada uji paritas terhadap
`tokenizer.json` asli:

```sh
AXO_TEST_GGUF=~/.axo/models/dolphin3.0-qwen2.5-0.5b/Dolphin3.0-Qwen2.5-0.5B-Q4_K_M.gguf \
AXO_TEST_TOKENIZER_JSON=/path/tokenizer.json \
  cargo test --release -p axo-local --test tokenizer_parity -- --nocapture
```

Enam sampel (Indonesia, Inggris, kode, emoji, spasi/tab) harus menghasilkan id
yang sama persis. Dua hal yang sempat membuat id meleset dan wajib dipertahankan:

- `ByteLevel::new(false, false, false)` — `ByteLevel::default()` di crate
  `tokenizers` punya `add_prefix_space = true`, jadi setiap potongan teks
  mendapat spasi di depan (`ĠSe` bukan `Se`).
- pra-potong sendiri, tidak memakai regex bawaan ByteLevel: Qwen memakai
  `\p{N}` (satu digit), ByteLevel memakai `\p{N}{1,3}`, dan keduanya berbeda
  pada teks seperti `llama.cpp`.

Penanda giliran (`<|im_start|>`, `<|im_end|>`) **tidak** diandalkan pada BPE:
`encode_prompt` menyisipkan id-nya langsung, kalau tidak model tidak pernah
melihat batas giliran yang sebenarnya.

## Batas yang jujur

- Model 0.5B tetap model 0.5B: jawabannya sering meleset, walau bahasanya rapi.
  Katalog memasang `tools: ["terminal"]` dan `compact_prompt: true` untuk
  menekan prompt, bukan untuk menaikkan kecerdasan.
- RSS mengikuti model: 0.5B Q4_K_M ≈ 0.9 GB, bukan angka 10 MB dari mode remote.
- Binary release naik dari 6,9 MiB ke 9,4 MiB karena candle ikut di dalamnya.
- Endpoint hanya mendengarkan `127.0.0.1`; tidak ada token, tidak ada port publik.
- Tool calling tidak dipaksakan: server lokal tidak pernah mengembalikan
  `tool_calls`. Jalur tool butuh `tool_calls`, jadi model lokal murni mengobrol
  walau katalog masih menyebut `tools`.

## Uji

```sh
cargo test --workspace                  # 180 uji, tanpa unduhan
AXO_TEST_GGUF=~/.axo/models/dolphin3.0-qwen2.5-0.5b/Dolphin3.0-Qwen2.5-0.5B-Q4_K_M.gguf \
  cargo test --release -p axo-local --test generate -- --nocapture
```

Uji yang butuh bobot nyata hanya berjalan bila `AXO_TEST_GGUF` diset, sehingga
CI tidak pernah mengunduh 379 MB hanya untuk lulus.
