#!/usr/bin/env bash
# Downloads the Obscura stealth engine for this machine into .build/obscura.
# The engine is gitignored: `./dev-all.sh` and the desktop bundle pick it up
# from there, and AXO_OBSCURA can point at any other copy.
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION="${OBSCURA_VERSION:-v0.3.0}"
DEST=".build/obscura"

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64) ARCHIVE="obscura-x86_64-linux-stealth.tar.gz" ;;
  Linux-aarch64 | Linux-arm64) ARCHIVE="obscura-aarch64-linux-stealth.tar.gz" ;;
  Darwin-arm64) ARCHIVE="obscura-aarch64-macos-stealth.tar.gz" ;;
  Darwin-x86_64) ARCHIVE="obscura-x86_64-macos-stealth.tar.gz" ;;
  *) echo "no Obscura build for $(uname -s)-$(uname -m); Windows uses the bundled zip" >&2; exit 1 ;;
esac

mkdir -p "$DEST"
URL="https://github.com/h4ckf0r0day/obscura/releases/download/${VERSION}/${ARCHIVE}"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

echo "downloading $URL"
curl -fsSL -o "$TMP/$ARCHIVE" "$URL"
tar xzf "$TMP/$ARCHIVE" -C "$TMP"
cp "$TMP/obscura" "$DEST/obscura"
[ -f "$TMP/obscura-worker" ] && cp "$TMP/obscura-worker" "$DEST/obscura-worker"
chmod +x "$DEST"/obscura*
"$DEST/obscura" --version
echo "Obscura ready in $DEST"
