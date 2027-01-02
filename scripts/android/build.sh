#!/usr/bin/env bash
# Cross-compile the engine for Android and drop it where Gradle expects it.
set -euo pipefail

root=$(cd "$(dirname "$0")/../.." && pwd)
cd "$root"

: "${ANDROID_NDK_HOME:?set ANDROID_NDK_HOME to the NDK root (sdk/ndk/<version>)}"

api=${AXO_ANDROID_API:-26}
abi=${AXO_ANDROID_ABI:-arm64-v8a}
case "$abi" in
    arm64-v8a) target=aarch64-linux-android ;;
    armeabi-v7a) target=armv7-linux-androideabi ;;
    x86_64) target=x86_64-linux-android ;;
    *) echo "unknown ABI $abi" >&2; exit 1 ;;
esac

out="$root/android-app/app/src/main/jniLibs/$abi"
mkdir -p "$out"

echo "building axo for $target (API $api)"
# cargo-ndk only collects cdylib artifacts, and axo is a binary, so the NDK
# linker is wired up directly: the same clang wrapper cargo-ndk would use.
host=$(uname -s | tr '[:upper:]' '[:lower:]')-x86_64
toolchain="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/$host"
case "$abi" in
    arm64-v8a) clang="$toolchain/bin/aarch64-linux-android${api}-clang" ;;
    armeabi-v7a) clang="$toolchain/bin/armv7a-linux-androideabi${api}-clang" ;;
    x86_64) clang="$toolchain/bin/x86_64-linux-android${api}-clang" ;;
esac
test -x "$clang" || { echo "missing NDK linker $clang" >&2; exit 1; }
export "CARGO_TARGET_$(echo "$target" | tr 'a-z-' 'A-Z_')_LINKER=$clang"
export "CC_${target//-/_}=$clang"
export "AR_${target//-/_}=$toolchain/bin/llvm-ar"
cargo build --release --target "$target" -p axo
cp "target/$target/release/axo" "$out/libaxo.so"

test -f "$out/libaxo.so"
ls -l "$out/libaxo.so"
