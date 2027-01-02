#!/usr/bin/env bash
# Fetch proot (aarch64) and its one shared dependency into jniLibs.
#
# Termux ships proot built against Bionic, which is exactly what an Android app
# can execute, but it also links two Termux-only shims (libtermux-exec,
# libandroid-shmem) that do not exist outside Termux. patchelf drops those two
# entries so the loader only needs libc and libtalloc; the talloc soname is
# rewritten to the lib*.so name the APK packager accepts.
set -euo pipefail

root=$(cd "$(dirname "$0")/../.." && pwd)
abi=${AXO_ANDROID_ABI:-arm64}
out="$root/android-app/app/src/main/jniLibs/arm64-v8a"
: "${AXO_JNI_OUT:=$out}"

work=$(mktemp -d 2>/dev/null || mktemp -d)
trap 'rm -rf "$work"' EXIT

: "${AXO_PROOT_DEB_URL:=https://packages.termux.dev/apt/termux-main/pool/main/p/proot/proot_5.1.107.107_aarch64.deb}"
: "${AXO_TALLOC_DEB_URL:=https://packages.termux.dev/apt/termux-main/pool/main/libt/libtalloc/libtalloc_2.6.0_aarch64.deb}"

fetch() {
    curl -fsSL --retry 3 -o "$2" "$1"
}

# A .deb is an ar archive: walk the members and unpack data.tar.*.
extract_deb() {
    local deb=$1 dest=$2
    python3 - "$deb" "$dest" <<'PY'
import io, sys, tarfile

raw = open(sys.argv[1], 'rb').read()
dest = sys.argv[2]
pos = 8
while pos + 60 <= len(raw):
    header = raw[pos:pos + 60]
    name = header[:16].decode(errors='replace').strip()
    size = int(header[48:58].decode().strip() or 0)
    body = raw[pos + 60:pos + 60 + size]
    pos += 60 + size + (size % 2)
    if not name.startswith('data.tar'):
        continue
    tar = tarfile.open(fileobj=io.BytesIO(body))
    for member in tar.getmembers():
        if not member.isfile():
            continue
        base = member.name.rsplit('/', 1)[-1]
        # The talloc package ships the real file as libtalloc.so.2.6.0 and
        # points symlinks at it; keep the soname proot was linked against.
        if base.startswith('libtalloc.so.2.'):
            base = 'libtalloc.so.2'
        if base in ('proot', 'libtalloc.so.2', 'libtalloc.so'):
            open(f'{dest}/{base}', 'wb').write(tar.extractfile(member).read())
PY
}

echo "fetching proot"
fetch "$AXO_PROOT_DEB_URL" "$work/proot.deb"
fetch "$AXO_TALLOC_DEB_URL" "$work/talloc.deb"
extract_deb "$work/proot.deb" "$work"
extract_deb "$work/talloc.deb" "$work"
test -f "$work/proot" || { echo "proot missing from the package" >&2; exit 1; }
test -f "$work/libtalloc.so.2" || { echo "libtalloc missing from the package" >&2; exit 1; }

command -v patchelf >/dev/null 2>&1 || {
    echo "patchelf is required (apt-get install -y patchelf)" >&2
    exit 1
}

# Drop the Termux-only shims, keep libc, and point talloc at the shipped copy.
patchelf --remove-needed libtermux-exec.so --remove-needed libandroid-shmem.so "$work/proot"
patchelf --replace-needed libtalloc.so.2 libtalloc.so "$work/proot"
patchelf --set-rpath '$ORIGIN' "$work/proot"

mkdir -p "$AXO_JNI_OUT"
cp "$work/proot" "$AXO_JNI_OUT/libproot.so"
cp "$work/libtalloc.so.2" "$AXO_JNI_OUT/libtalloc.so"
chmod 0755 "$AXO_JNI_OUT/libproot.so"

python3 - "$AXO_JNI_OUT/libproot.so" <<'PY'
import struct, sys

data = open(sys.argv[1], 'rb').read()
assert data[:4] == b'\x7fELF', 'not an ELF'
machine = struct.unpack('<H', data[18:20])[0]
print(f'libproot.so: {len(data)} bytes, e_machine={machine} (183 = aarch64)')
PY

ls -l "$AXO_JNI_OUT"/lib*
