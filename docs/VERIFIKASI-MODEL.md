# Verifikasi dengan model sungguhan

Model tiruan (`scripts/dev/mock-llm.py`) cukup untuk menguji logika agen, tapi
ia memaafkan kesalahan protokol: ia selalu mengirim SSE yang rapi. Halaman ini
mencatat verifikasi dengan model sungguhan yang bisa diulang tanpa akun, tanpa
API key, dan tanpa kuota — memakai llama.cpp di mesin sendiri.

## Kenapa model lokal

Percobaan memakai layanan awan gagal karena alasan di luar proyek:

| Layanan | Hasil |
|---|---|
| Hugging Face router | akun terkunci (pelanggaran ToS) |
| GitHub Models | menjawab `200 text/plain: OK` — bukan event stream (lihat di bawah) |
| Cloudflare Workers AI | `Authentication error`: token tidak punya izin Workers AI |
| Vercel AI Gateway | `403 customer_verification_required`: butuh kartu kredit |

Jawaban `OK` dari GitHub Models justru berguna: ia memunculkan bug keempat
(`docs/AUDIT-FINAL.md` §15) karena AXO dulu melaporkan turn kosong tanpa error.

## Menyiapkan server model

```bash
pip install cmake
git clone --depth 1 https://github.com/ggml-org/llama.cpp /tmp/llama.cpp
cmake -S /tmp/llama.cpp -B /tmp/llama.cpp/build -DCMAKE_BUILD_TYPE=Release -DLLAMA_CURL=OFF
cmake --build /tmp/llama.cpp/build -j4 --target llama-server

curl -L -o /tmp/qwen3b.gguf \
  "https://huggingface.co/Qwen/Qwen2.5-3B-Instruct-GGUF/resolve/main/qwen2.5-3b-instruct-q4_k_m.gguf?download=true"

MODEL=/tmp/qwen3b.gguf ./scripts/dev/local-model.sh
```

`local-model.sh` memakai `-c 32768`, KV cache `q8_0`, dan `--jinja` (template
chat Qwen yang mengerti tool call). Server mendengarkan di
`http://127.0.0.1:8975/v1`.

Konteks 32 ribu dipilih dengan sengaja: katalog 60 tool Hermes saja sudah
117.913 karakter (~30 ribu token), jadi konteks 4 ribu tidak mungkin memuat
permintaan asli. Ini juga berlaku di perangkat: model lokal butuh konteks besar.

## Hasil: satu turn penuh lewat CLI

```bash
AXO_HOME=/tmp/axo-local AXO_API_KEY=local \
AXO_BASE_URL=http://127.0.0.1:8975/v1 AXO_MODEL=qwen2.5-3b-instruct \
AXO_TIMEOUT_SECS=1800 \
./target/release/axo run "Hitung jumlah baris total semua berkas .rs di
direktori crates/axo-core/src/tools/. Gunakan tool terminal untuk menghitung
(wc -l), jangan menebak. Jawab singkat dalam bahasa Indonesia."
```

Keluaran:

```
Jumlah baris total semua berkas dengan ekstensi .rs di direktori
crates/axo-core/src/tools/ adalah 4664 baris.
```

Transkrip di SQLite (4 pesan, satu tool call):

| seq | role | isi |
|---|---|---|
| 1 | user | permintaan |
| 2 | assistant | `terminal({"command": "wc -l crates/axo-core/src/tools/*.rs", …})` |
| 3 | tool | keluaran `wc -l` per berkas |
| 4 | assistant | jawaban 4664 |

Angka 4664 dicek terpisah dengan `cat crates/axo-core/src/tools/*.rs | wc -l` →
4664. Model tidak menebak; ia benar-benar memakai tool, dan loop agen
mengembalikan hasil tool ke model apa adanya.

## Hasil: jalur Web (SSE)

Pertanyaan yang sama (jumlah berkas `.rs` di `crates/axo-tui/src`, jawaban benar
= 3) lewat `POST /api/chat` pada `axo serve`:

| Ukuran | Provider (llama.cpp) | AXO (`usage.input_tokens`) |
|---|---|---|
| prompt sungguhan | 28.417 token | 28.216 (sebelum perbaikan: 2.192) |

Dua cacat Web ikut ketahuan dan sudah diperbaiki:

- **event `phase` per token.** Turn itu mengirim 51 `phase` untuk 51 delta teks;
  sekarang hanya saat fase berubah (5 event), `idle` tidak dobel.
- **`input_tokens` meleset 13x** karena anggaran memakai konstanta 1.500 token
  untuk katalog tool yang sebenarnya ~29.500 token. Lihat
  `docs/AUDIT-FINAL.md` §17.

## Ringkasan bug yang ditemukan verifikasi ini

| # | Bug | Dampak | Ditemukan oleh |
|---|---|---|---|
| 1 | buffer `String`, dekode per chunk | emoji/aksen rusak jadi U+FFFD | harness TCP adversarial |
| 2 | hanya `\n\n` diparse | provider CRLF tidak streaming sama sekali | harness TCP adversarial |
| 3 | 200 non-SSE diterima | jawaban kosong tanpa error | GitHub Models menjawab `OK` |
| 4 | timeout total 600 detik | prompt panjang / jawaban panjang dipotong | model lokal 14 menit |
| 5 | skema tool dianggarkan 1.500 token | kompresi terlambat, 400 di sesi panjang | `usage` vs hitungan llama.cpp |
| 6 | `phase` per token | status berkedip, stream bengkak | hitungan event pada SSE asli |

Empat yang pertama tidak mungkin muncul dari model tiruan; semuanya butuh
provider atau stream yang benar-benar berperilaku buruk.

## Biaya waktu (penting untuk perangkat kecil)

| Tahap | Waktu (4 core, 3B Q4_K_M) |
|---|---|
| prompt pertama (~28 ribu token) | ~14 menit |
| turn berikutnya di sesi sama (prefix cache) | ~36 detik untuk 279 token baru |

Angka ini bukan masalah AXO melainkan aritmetika CPU: Hermes mengirim seluruh
katalog tool. Kalau perangkat hanya punya 2 GB RAM, pakai API awan
(`AXO_BASE_URL` ke provider) — itulah target utama proyek ini.
