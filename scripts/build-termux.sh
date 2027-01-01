#!/usr/bin/env bash
# Builds the single `axo` binary on Android/Termux or on a Chromebook (Crostini).
#
#   ./scripts/build-termux.sh          # native build (Termux or x86_64 Linux)
#   ./scripts/build-termux.sh --dry-run
#
# Termux notes live in docs/TERMUX.md: the short version is that `rusqlite` is
# built with `bundled`, so only a C compiler is needed, and `ring` (through
# rustls) needs `perl` and `make`.

set -eu

dry_run=0
[ "${1:-}" = "--dry-run" ] && dry_run=1

run() {
    if [ "$dry_run" -eq 1 ]; then
        echo "+ $*"
    else
        "$@"
    fi
}

on_termux=0
if [ -n "${TERMUX_VERSION:-}" ] || [ "${PREFIX:-}" = "/data/data/com.termux/files/usr" ]; then
    on_termux=1
fi

arch=$(uname -m)
target=""
case "$arch" in
    aarch64 | arm64) target="aarch64-linux-android" ;;
    x86_64) target="" ;; # native x86_64-unknown-linux-gnu on a Chromebook
    *)
        echo "arsitektur $arch belum didukung skrip ini; jalankan cargo build --release manual" >&2
        exit 2
        ;;
esac

if [ "$on_termux" -eq 1 ]; then
    echo "== Termux ($arch) =="
    if ! command -v cargo >/dev/null 2>&1; then
        echo "-- memasang rust, clang, perl, make (perlu sekali saja)"
        run pkg install -y rust clang make perl binutils
    fi
    # Termux ships the Android target natively; no NDK plumbing needed.
    if [ -d "$HOME/.cargo/bin" ]; then
        export PATH="$HOME/.cargo/bin:$PATH"
    fi
else
    echo "== Linux ($arch) =="
    if ! command -v cargo >/dev/null 2>&1; then
        echo "cargo tidak ditemukan: pasang rustup dulu (https://rustup.rs)" >&2
        exit 2
    fi
fi

if [ -n "$target" ] && [ "$on_termux" -eq 0 ]; then
    echo "-- menambah target $target (butuh NDK untuk menautkan)"
    run rustup target add "$target"
fi

jobs=$( (nproc 2>/dev/null || echo 2) )
echo "-- cargo build --release (jobs=$jobs)"
run cargo build --release --jobs "$( [ "$jobs" -gt 2 ] && echo 2 || echo "$jobs")" \
    ${target:+--target "$target"}

binary="target/release/axo"
[ -n "$target" ] && binary="target/$target/release/axo"

if [ "$dry_run" -eq 0 ] && [ -f "$binary" ]; then
    echo "-- binary: $binary"
    ls -l "$binary"
    echo "-- cek cepat:"
    "$binary" --version 2>/dev/null || true
    cat <<'TIP'

Langkah berikutnya:
  export AXO_API_KEY=...                       # kunci model
  export AXO_WEB_TOKEN=$(head -c 24 /dev/urandom | base64)   # wajib untuk bind publik
  ./target/release/axo                         # TUI
  ./target/release/axo serve --bind 127.0.0.1:8787
  termux-wake-lock                             # agar 24 jam tidak dipause Android
TIP
fi
