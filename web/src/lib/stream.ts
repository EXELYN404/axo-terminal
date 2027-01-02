export type StreamEvent = { event: string; data: string };

export function appendDelta(current: string, incoming: string): string {
  if (!incoming) return current;
  if (incoming === current && incoming.length > 3) return current;
  if (current.endsWith(incoming) && incoming.length > 8) return current;
  if (current && incoming.length > current.length && incoming.startsWith(current))
    return incoming;
  return current + incoming;
}

export async function* readSSE(
  response: Response,
  signal?: AbortSignal,
): AsyncGenerator<StreamEvent, void, void> {
  const body = response.body;
  if (!body) return;
  const reader = body.getReader();
  const decoder = new TextDecoder();
  let buffer = "";
  try {
    while (true) {
      if (signal?.aborted) return;
      const { value, done: finished } = await reader.read();
      if (finished) break;
      buffer += decoder.decode(value, { stream: true });
      buffer = buffer.replace(/\r\n/g, "\n");
      let boundary = buffer.indexOf("\n\n");
      while (boundary !== -1) {
        const raw = buffer.slice(0, boundary);
        buffer = buffer.slice(boundary + 2);
        const parsed = parseBlock(raw);
        if (parsed) yield parsed;
        boundary = buffer.indexOf("\n\n");
      }
    }
    const tail = parseBlock(buffer);
    if (tail) yield tail;
  } finally {
    reader.releaseLock();
  }
}

function parseBlock(raw: string): StreamEvent | null {
  if (!raw.trim()) return null;
  let event = "message";
  const data: string[] = [];
  for (const line of raw.split("\n")) {
    if (line.startsWith(":")) continue;
    if (line.startsWith("event:")) {
      event = line.slice(6).trim();
      continue;
    }
    if (line.startsWith("data:")) data.push(line.slice(5).replace(/^ /, ""));
  }
  if (!data.length) return null;
  return { event, data: data.join("\n") };
}

/**
 * Coalesce text updates into ~30 fps paints.
 *
 * A long answer arrives as hundreds of tiny deltas; re-rendering the bubble for
 * each one is what makes a 2 GB phone stutter while it streams. The text itself
 * is still accumulated on every chunk — only the paint is throttled.
 */
export function createPaintBatcher(
  paint: (text: string) => void,
  intervalMs = 33,
): { push: (text: string) => void; flush: () => void; stop: () => void } {
  let pending: string | null = null;
  let timer: number | null = null;

  const run = () => {
    timer = null;
    if (pending === null) return;
    const text = pending;
    pending = null;
    paint(text);
  };

  return {
    push(text: string) {
      pending = text;
      if (timer !== null) return;
      timer = window.setTimeout(run, intervalMs);
    },
    flush() {
      if (timer !== null) {
        window.clearTimeout(timer);
        timer = null;
      }
      run();
    },
    stop() {
      if (timer !== null) {
        window.clearTimeout(timer);
        timer = null;
      }
      pending = null;
    },
  };
}
