import { describe, expect, it } from "vitest";
import { appendDelta, readSSE } from "../src/lib/stream";

function sseResponse(chunks: string[]): Response {
  const encoder = new TextEncoder();
  const stream = new ReadableStream<Uint8Array>({
    start(controller) {
      for (const chunk of chunks) controller.enqueue(encoder.encode(chunk));
      controller.close();
    },
  });
  return new Response(stream, {
    headers: { "content-type": "text/event-stream" },
  });
}

describe("appendDelta", () => {
  it("appends incremental text exactly once", () => {
    let text = "";
    for (const delta of ["Hel", "lo", " wor", "ld"]) text = appendDelta(text, delta);
    expect(text).toBe("Hello world");
  });

  it("does not repeat an echoed snapshot", () => {
    expect(appendDelta("Hello world", "Hello world")).toBe("Hello world");
  });

  it("still appends genuinely repeated words", () => {
    expect(appendDelta("la", "la")).toBe("lala");
  });

  it("replaces accumulated text when the upstream sends a cumulative snapshot", () => {
    expect(appendDelta("Hello", "Hello world")).toBe("Hello world");
  });

  it("ignores empty deltas", () => {
    expect(appendDelta("abc", "")).toBe("abc");
  });
});

describe("readSSE", () => {
  it("parses named events split across chunk boundaries", async () => {
    const response = sseResponse([
      'event: meta\ndata: {"model":"axo"}\n\n',
      'event: del',
      'ta\ndata: {"text":"Hi"}\n\nevent: delta\ndata: {"text":" there"}\n\n',
      "event: done\ndata: {}\n\n",
    ]);
    const events = [];
    for await (const event of readSSE(response)) events.push(event);
    expect(events.map((event) => event.event)).toEqual(["meta", "delta", "delta", "done"]);
    expect(JSON.parse(events[1].data)).toEqual({ text: "Hi" });
  });

  it("joins multi-line data and skips comment blocks", async () => {
    const response = sseResponse([
      ": keep-alive\n\n",
      "event: note\ndata: first\ndata: second\n\n",
    ]);
    const events = [];
    for await (const event of readSSE(response)) events.push(event);
    expect(events).toHaveLength(1);
    expect(events[0]).toEqual({ event: "note", data: "first\nsecond" });
  });

  it("handles CRLF line endings", async () => {
    const response = sseResponse(["event: delta\r\ndata: {\"text\":\"a\"}\r\n\r\n"]);
    const events = [];
    for await (const event of readSSE(response)) events.push(event);
    expect(events).toEqual([{ event: "delta", data: '{"text":"a"}' }]);
  });
});
