#!/usr/bin/env bash
# Starts a local OpenAI-compatible model server with llama.cpp, so AXO can be
# exercised against a real model without any API key or account.
#
#   MODEL=/tmp/qwen3b.gguf ./scripts/dev/local-model.sh
#
# Build the server once:
#   pip install cmake
#   git clone --depth 1 https://github.com/ggml-org/llama.cpp /tmp/llama.cpp
#   cmake -S /tmp/llama.cpp -B /tmp/llama.cpp/build -DCMAKE_BUILD_TYPE=Release -DLLAMA_CURL=OFF
#   cmake --build /tmp/llama.cpp/build -j4 --target llama-server
set -u

MODEL=${MODEL:?set MODEL to a .gguf path}
PORT=${PORT:-8975}
# The full tool catalogue alone is ~30k tokens, so a small context cannot hold the
# real request. The quantised KV cache keeps 32k affordable.
CTX=${CTX:-32768}
THREADS=${THREADS:-$(nproc)}
SERVER=${SERVER:-/tmp/llama.cpp/build/bin/llama-server}

exec "$SERVER" \
  -m "$MODEL" \
  --jinja \
  -c "$CTX" \
  -t "$THREADS" \
  --host 127.0.0.1 \
  --port "$PORT" \
  --no-webui \
  --cache-type-k q8_0 \
  --cache-type-v q8_0 \
  -fa on \
  --parallel 1
