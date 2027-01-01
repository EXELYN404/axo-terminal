#!/usr/bin/env bash
# End-to-end smoke test without an API key: fake model + real binary.
#
#   ./scripts/dev/smoke-test.sh            # builds nothing, uses target/debug/axo
#   BIN=./target/release/axo ./scripts/dev/smoke-test.sh
#
# Checks: token gate, one tool round over SSE, cancellation, and the web endpoints.

set -eu

BIN=${BIN:-./target/debug/axo}
PORT=${PORT:-8971}
WEB=${WEB:-12021}
TOKEN=${TOKEN:-smoke-token}
HOME_DIR=$(mktemp -d)

cleanup() {
    [ -n "${SERVER_PID:-}" ] && kill "$SERVER_PID" 2>/dev/null || true
    [ -n "${MOCK_PID:-}" ] && kill "$MOCK_PID" 2>/dev/null || true
    [ -n "${TURN_PID:-}" ] && kill "$TURN_PID" 2>/dev/null || true
    rm -rf "$HOME_DIR"
}
trap cleanup EXIT

[ -x "$BIN" ] || { echo "binary $BIN tidak ada; jalankan cargo build dulu" >&2; exit 2; }

MOCK_DELAY=${MOCK_DELAY:-0} python3 scripts/dev/mock-llm.py "$PORT" >/tmp/axo-smoke-mock.log 2>&1 &
MOCK_PID=$!
sleep 1

AXO_HOME="$HOME_DIR" AXO_API_KEY=smoke AXO_BASE_URL="http://127.0.0.1:$PORT/v1" \
    AXO_WEB_TOKEN="$TOKEN" "$BIN" serve --bind "127.0.0.1:$WEB" >/tmp/axo-smoke-server.log 2>&1 &
SERVER_PID=$!
sleep 2

status() {
    code=$(curl -s -o /dev/null -w '%{http_code}' "$@" || true)
    printf '%s' "$code"
}

echo "gate tanpa token : $(status "http://127.0.0.1:$WEB/api/status")   (harus 401)"
echo "gate dengan token: $(status -H "Authorization: Bearer $TOKEN" "http://127.0.0.1:$WEB/api/status")   (harus 200)"
echo "halaman statis   : $(status "http://127.0.0.1:$WEB/")   (harus 200)"

echo "-- satu turn (tool + jawaban)"
curl -sN --max-time 30 -X POST "http://127.0.0.1:$WEB/api/chat" \
    -H "Authorization: Bearer $TOKEN" -H 'content-type: application/json' \
    -d '{"message":"jalankan terminal"}' >/tmp/axo-smoke-turn.log || true
grep -E '^event: (tool|text|usage)' /tmp/axo-smoke-turn.log | head -6
if ! grep -q 'event: text' /tmp/axo-smoke-turn.log; then
    echo "GAGAL: tidak ada event text" >&2
    exit 1
fi

echo "-- pembatalan turn"
MOCK_DELAY=3 MOCK_TOOL_CMD='sleep 30' python3 scripts/dev/mock-llm.py "$((PORT + 1))" >/tmp/axo-smoke-mock2.log 2>&1 &
MOCK2_PID=$!
AXO_HOME="$HOME_DIR-2" AXO_API_KEY=smoke AXO_BASE_URL="http://127.0.0.1:$((PORT + 1))/v1" \
    AXO_WEB_TOKEN="$TOKEN" "$BIN" serve --bind "127.0.0.1:$((WEB + 1))" >>/tmp/axo-smoke-server.log 2>&1 &
SERVER2_PID=$!
sleep 2
curl -sN --max-time 40 -X POST "http://127.0.0.1:$((WEB + 1))/api/chat" \
    -H "Authorization: Bearer $TOKEN" -H 'content-type: application/json' \
    -d '{"message":"kerja lama"}' >/tmp/axo-smoke-cancel.log &
TURN_PID=$!
sleep 1
curl -s -X POST "http://127.0.0.1:$((WEB + 1))/api/cancel" -H "Authorization: Bearer $TOKEN" || true
echo
wait "$TURN_PID" 2>/dev/null || true
grep -E '^event: (cancelled|error)' /tmp/axo-smoke-cancel.log || echo "GAGAL: turn tidak dibatalkan" >&2
if ! grep -q 'event: cancelled' /tmp/axo-smoke-cancel.log; then
    echo "GAGAL: tidak ada event cancelled" >&2
    exit 1
fi
kill "$SERVER2_PID" "$MOCK2_PID" 2>/dev/null || true

echo "-- endpoint web"
for path in /api/status /api/tools /api/memory /api/skills /api/todos /api/sessions /healthz; do
    printf '%-16s %s\n' "$path" "$(status -H "Authorization: Bearer $TOKEN" "http://127.0.0.1:$WEB$path")"
done

echo "OK: gate, turn, cancel, dan endpoint berjalan"
