# Menjalankan AXO AGENT di Termux dan Chromebook

Target: Android Termux (RAM 2 GB) dan Chromebook Crostini (RAM 2,7 GB), hidup
24 jam. Semua yang di bawah ini memakai satu binary tanpa runtime Python.

## 1. Termux (aarch64)

```sh
pkg update && pkg install -y rust clang make perl binutils git
git clone https://github.com/EXELYN404/axo-terminal && cd axo-terminal
./scripts/build-termux.sh            # skrip yang sama, mendeteksi Termux
```

Yang dipakai saat kompilasi:

- `rusqlite` dibangun dengan fitur `bundled`, jadi SQLite ikut dikompilasi dari
  sumber; cukup ada `clang` dan `make`.
- `ring` (lewat rustls di `reqwest`) memerlukan `perl` dan `make`.
- Tidak ada dependensi Python, Node, atau JVM di jalur runtime.

Perkiraan: 8–15 menit pada perangkat kelas menengah, hasil `target/release/axo`
sekitar 6–7 MB setelah `strip` (profil release sudah `opt-level="z"`, LTO,
`codegen-units=1`, `strip=true`, `panic="abort"`).

### Menambah target Android dari Linux (opsional)

Kalau kamu lebih suka cross-compile dari laptop dengan NDK:

```sh
rustup target add aarch64-linux-android
export NDK=$HOME/android-ndk
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android24-clang
export CC_aarch64_linux_android=$CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER
cargo build --release --target aarch64-linux-android
```

## 1b. Unduh binary rilis (Chromebook, tanpa kompilasi)

Kalau tidak ingin menunggu `cargo build` di perangkat, ambil binary yang sudah
dibangun CI:

```bash
gh release download --repo EXELYN404/axo-terminal \
  --pattern '*x86_64-unknown-linux-gnu.tar.gz*' --dir /tmp/axo
cd /tmp/axo && sha256sum -c *.sha256 && tar -xzf *.tar.gz
install -m 0755 axo-*/axo ~/bin/axo   # atau ./axo langsung
```

Pola diakhiri `*` supaya berkas `.sha256` ikut terunduh. Arsipnya berisi `axo`
(6,9 MB), `README.md`, dan `TERMUX.md`. Untuk aarch64 (Termux)
binary rilis belum tersedia — kompilasi di perangkat (bagian 1) atau salin hasil
`./scripts/build-termux.sh`.

## 2. Chromebook (x86_64, Crostini)

```sh
sudo apt install -y build-essential pkg-config
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
./scripts/build-termux.sh            # mendeteksi Linux, membangun native
```

Tidak ada lagi yang perlu dipasang: `rusqlite` bundled dan TLS memakai sumber
Rust.

## 3. Menjalankan 24 jam

```sh
export AXO_API_KEY=sk-...                                  # kunci model
export AXO_WEB_TOKEN=$(head -c 24 /dev/urandom | base64)    # wajib untuk bind publik
termux-wake-lock                                            # Android: cegah deep sleep
./target/release/axo serve --bind 127.0.0.1:8787
```

- `axo serve` **menolak** bind ke alamat non-loopback tanpa `AXO_WEB_TOKEN`.
  API-nya bisa menjalankan perintah shell, jadi port terbuka = shell terbuka.
  Buka `http://<hp>:8787/?token=<token>` sekali untuk menanamkan token di browser.
- Agar tetap hidup setelah sesi Termux ditutup:

  ```sh
  pkg install termux-services
  mkdir -p ~/.termux/service/axo/log
  cat > ~/.termux/service/axo/run <<'EOF'
  #!/data/data/com.termux/files/usr/bin/sh
  export AXO_API_KEY=sk-...
  export AXO_WEB_TOKEN=...
  exec ~/axo-terminal/target/release/axo serve --bind 127.0.0.1:8787
  EOF
  chmod +x ~/.termux/service/axo/run
  sv-enable axo
  ```

- Cron internal (`cronjob_manage`) berjalan selama proses `axo` hidup; tidak ada
  daemon terpisah. Menutup proses berarti menghentikan jadwal.

## 4. Memantau RAM dan sesi

```sh
ps -o rss,cmd -p $(pgrep -f "axo serve")     # RSS dalam KB
du -h ~/.axo/sessions.db                      # pertumbuhan transkrip
```

Angka acuan dari mesin uji x86_64: RSS diam 9,7 MB, puncak 14,3 MB setelah 200
turn dengan kompresi aktif. Di Termux, RSS biasanya 10–20% lebih tinggi karena
allocator Android, masih jauh di bawah 50 MB.

Kalau RSS naik terus tanpa turun, potong `AXO_CONTEXT_WINDOW` (mis. `16000`),
sehingga kompresi lebih sering dan transkrip lebih pendek.

## 5. Kalau kompilasi gagal

| Gejala | Penyebab dan jalan keluar |
|---|---|
| `linker 'cc' not found` | `pkg install clang binutils`, pastikan `CC` menunjuk clang |
| `failed to run custom build command for ring` | `pkg install perl make` |
| `error: could not compile libsqlite3-sys` | `pkg install clang make`; `bundled` butuh kompilasi C |
| proses mati saat layar mati | `termux-wake-lock`, dan matikan optimasi baterai untuk Termux |
| `menolak bind 0.0.0.0:8787 tanpa token` | set `AXO_WEB_TOKEN`, atau bind `127.0.0.1` |
| `Address already in use` | `pgrep -f "axo serve"` lalu hentikan proses lama |

## Uji rendam (memori 24 jam)

Setelah binary terpasang, jalankan uji rendam untuk memastikan konsumsi memori
tidak naik seiring waktu:

```bash
TURNS=400 CANCELS=60 ./scripts/dev/soak.sh
```

Skrip ini menjalankan server dengan model tiruan, mengirim banyak turn dan
pembatalan, lalu mencetak RSS setelah pemanasan, setelah semua turn, dan RSS
puncak (`VmHWM`). Gagal (exit 1) bila puncak melewati `PEAK_BUDGET_KB`
(bawaan 50 MB) atau RSS akhir tumbuh lebih dari dua kali baseline.

Hasil acuan di x86_64 (`TURNS=600 CANCELS=100`): 10 MB setelah pemanasan,
14 MB setelah 600 turn, 14 MB setelah 100 pembatalan, puncak 14 MB.
