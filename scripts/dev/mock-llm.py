#!/usr/bin/env python3
"""A fake OpenAI-compatible model for tests and demos.

`axo` only needs an SSE endpoint that streams `chat.completion.chunk` frames, so
this script lets the whole loop be exercised without an API key: it always
answers, and on the first round it asks for one `terminal` call.

    python3 scripts/dev/mock-llm.py 8971 &
    AXO_API_KEY=mock AXO_BASE_URL=http://127.0.0.1:8971/v1 ./target/debug/axo \
        serve --bind 127.0.0.1:8787

Environment knobs:
    MOCK_DELAY     seconds to wait before streaming (default 0)
    MOCK_TOOL_CMD  the command the fake tool call asks for (default "seq 1 300")
    MOCK_TEXT      the final answer (default "Selesai: <last tool result>")
"""

import json
import os
import sys
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

DELAY = float(os.environ.get("MOCK_DELAY", "0"))
TOOL_CMD = os.environ.get("MOCK_TOOL_CMD", "seq 1 300")
TEXT = os.environ.get("MOCK_TEXT", "")


def is_summariser(messages):
    return any("compacted" in (message.get("content") or "") for message in messages)


def reply_for(messages):
    tool_result = next((m for m in reversed(messages) if m.get("role") == "tool"), None)
    if is_summariser(messages):
        return {"content": "Ringkasan: tujuan, keputusan, path, dan langkah berikutnya."}
    if tool_result is None:
        return {
            "content": "Menjalankan terminal dulu.\n",
            "tool_calls": [
                {
                    "id": "call_mock_1",
                    "type": "function",
                    "function": {
                        "name": "terminal",
                        "arguments": json.dumps({"command": TOOL_CMD}),
                    },
                }
            ],
        }
    lines = (tool_result.get("content") or "").strip().splitlines()
    preview = lines[0] if lines else ""
    return {"content": TEXT or f"Selesai: {preview}"}


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, fmt, *args):
        sys.stderr.write("mock: " + fmt % args + "\n")

    def do_POST(self):
        length = int(self.headers.get("content-length") or 0)
        body = json.loads(self.rfile.read(length) or b"{}")
        reply = reply_for(body.get("messages", []))
        if DELAY:
            time.sleep(DELAY)

        self.send_response(200)
        self.send_header("content-type", "text/event-stream")
        self.send_header("cache-control", "no-cache")
        # Without `close`, reqwest waits for EOF that never comes.
        self.send_header("connection", "close")
        self.end_headers()

        def emit(delta, finish=None):
            chunk = {
                "id": "chatcmpl-mock",
                "object": "chat.completion.chunk",
                "model": body.get("model", "mock"),
                "choices": [{"index": 0, "delta": delta, "finish_reason": finish}],
            }
            self.wfile.write(b"data: " + json.dumps(chunk).encode() + b"\n\n")
            self.wfile.flush()

        emit({"role": "assistant"})
        if reply.get("content"):
            emit({"content": reply["content"]})
        for index, call in enumerate(reply.get("tool_calls") or []):
            emit(
                {
                    "tool_calls": [
                        {
                            "index": index,
                            "id": call["id"],
                            "type": "function",
                            "function": call["function"],
                        }
                    ]
                }
            )
        emit({}, finish="tool_calls" if reply.get("tool_calls") else "stop")
        self.wfile.write(b"data: [DONE]\n\n")
        self.wfile.flush()
        self.close_connection = True


if __name__ == "__main__":
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 8971
    ThreadingHTTPServer(("127.0.0.1", port), Handler).serve_forever()
