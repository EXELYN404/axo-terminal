#!/usr/bin/env bash
# Soak test for the 24-hour claim: run turns and cancellations against the real
# binary and watch RSS. A leak shows up as a rising trend, not a single number.
#
#   TURNS=400 CANCELS=60 ./scripts/dev/soak.sh
#
# Exit code 1 means either the peak or the trend went over budget.
set -u

BIN=${BIN:-./target/release/axo}
PORT=${PORT:-18090}
MOCK_PORT=${MOCK_PORT:-18091}
TURNS=${TURNS:-200}
CANCELS=${CANCELS:-40}
PEAK_BUDGET_KB=${PEAK_BUDGET_KB:-51200}   # 50 MB, the ceiling promised in the README

WORK=$(mktemp -d)
AXO_HOME_DIR="$WORK/home"
mkdir -p "$AXO_HOME_DIR"
TOKEN=soak-token
AUTH="Authorization: Bearer $TOKEN"
BASE="http://127.0.0.1:$PORT"

cleanup() {
  [ -n "${SERVER_PID:-}" ] && kill "$SERVER_PID" 2>/dev/null
  [ -n "${MOCK_PID:-}" ] && kill "$MOCK_PID" 2>/dev/null
  rm -rf "$WORK"
}
trap cleanup EXIT

rss_kb() { awk '/^VmRSS/{print $2}' "/proc/$1/status"; }
peak_kb() { awk '/^VmHWM/{print $2}' "/proc/$1/status"; }

MOCK_DELAY=${MOCK_DELAY:-0.15} python3 scripts/dev/mock-llm.py "$MOCK_PORT" >"$WORK/mock.log" 2>&1 &
MOCK_PID=$!

AXO_HOME="$AXO_HOME_DIR" \
AXO_API_KEY=soak \
AXO_BASE_URL="http://127.0.0.1:$MOCK_PORT/v1" \
AXO_WEB_TOKEN="$TOKEN" \
  "$BIN" serve --bind "127.0.0.1:$PORT" >"$WORK/server.log" 2>&1 &
SERVER_PID=$!

for _ in $(seq 1 50); do
  curl -fsS "$BASE/healthz" >/dev/null 2>&1 && break
  sleep 0.2
done

turn() {
  curl -sS -N --max-time 120 -X POST "$BASE/api/chat" \
    -H "$AUTH" -H 'content-type: application/json' \
    -d "{\"message\":\"$1\"}" >/dev/null
}

echo "== soak: $TURNS turn, $CANCELS pembatalan =="
turn "pemanasan"
sleep 0.3
BASE_KB=$(rss_kb "$SERVER_PID")
echo "RSS setelah pemanasan: $((BASE_KB / 1024)) MB"

SAMPLE=$(( TURNS / 4 ))
[ "$SAMPLE" -lt 1 ] && SAMPLE=1
for i in $(seq 1 "$TURNS"); do
  turn "turn $i"
  if [ $(( i % SAMPLE )) -eq 0 ]; then
    echo "  turn $i: RSS $(( $(rss_kb "$SERVER_PID") / 1024 )) MB"
  fi
done
AFTER_TURNS_KB=$(rss_kb "$SERVER_PID")

# Cancelling leaves a half-consumed SSE stream behind, which is exactly where a
# leaked chunk buffer or task would hide.
for i in $(seq 1 "$CANCELS"); do
  curl -sS -N --max-time 30 -X POST "$BASE/api/chat" \
    -H "$AUTH" -H 'content-type: application/json' \
    -d '{"message":"batal"}' >/dev/null 2>&1 &
  CURL_PID=$!
  sleep 0.25
  curl -sS -o /dev/null -X POST "$BASE/api/cancel" -H "$AUTH" 2>/dev/null
  wait "$CURL_PID" 2>/dev/null
done
sleep 0.5
AFTER_CANCELS_KB=$(rss_kb "$SERVER_PID")
PEAK=$(peak_kb "$SERVER_PID")

echo "RSS setelah $TURNS turn    : $((AFTER_TURNS_KB / 1024)) MB"
echo "RSS setelah $CANCELS batal : $((AFTER_CANCELS_KB / 1024)) MB"
echo "RSS puncak (VmHWM)        : $((PEAK / 1024)) MB"

FAILED=0
if [ "$PEAK" -gt "$PEAK_BUDGET_KB" ]; then
  echo "GAGAL: RSS puncak melebihi $((PEAK_BUDGET_KB / 1024)) MB"
  FAILED=1
fi
# A leak grows with work; allow a generous 2x over the warm baseline.
if [ "$((AFTER_CANCELS_KB))" -gt "$((BASE_KB * 2))" ]; then
  echo "GAGAL: RSS bertambah lebih dari 2x dari baseline (indikasi kebocoran)"
  FAILED=1
fi
[ "$FAILED" -eq 0 ] && echo "LULUS: konsumsi memori stabil"
exit "$FAILED"
