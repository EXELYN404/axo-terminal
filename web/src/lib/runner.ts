import type { FileSystemTree, WebContainer as WebContainerType } from "@webcontainer/api";
import type { RunFile } from "../../shared/types";
import type { RunEngine } from "./run-core";
import { changedRunFiles, resolveBrowserEntry } from "./run-core";

/**
 * Browser runtimes for Projects.
 *
 * - Pyodide (Python) lives in a classic worker loaded from /runtime and fetches
 *   the interpreter from jsDelivr on the first `.py` run. Nothing Pyodide
 *   related is bundled into the web build or the Android APK.
 * - QuickJS runs plain JavaScript with CommonJS-style relative modules.
 * - WebContainers is optional (needs a commercial key and COOP/COEP headers).
 */

export const PYODIDE_INDEX_URL = "https://cdn.jsdelivr.net/pyodide/v314.0.8/full/";
const MAX_OUTPUT = 1024 * 1024;
const LOAD_TIMEOUT_MS = 120_000;

export type RunTermination = "stopped" | "timeout" | null;

export type BrowserRunResult = {
  exitCode: number | null;
  files: RunFile[] | null;
  truncated: boolean;
  terminated: RunTermination;
};

export type RunCallbacks = {
  sink: (stream: "stdout" | "stderr", text: string) => void;
  onPhase?: (phase: "loading" | "ready" | "running") => void;
  timeoutMs?: number;
  signal?: AbortSignal;
};

type Capped = {
  sink: (stream: "stdout" | "stderr", text: string) => void;
  finish: () => { truncated: boolean };
};

function cappedSink(sink: RunCallbacks["sink"]): Capped {
  const used = { stdout: 0, stderr: 0 };
  let truncated = false;
  return {
    sink(stream, text) {
      if (!text) return;
      const room = MAX_OUTPUT - used[stream];
      if (room <= 0) {
        truncated = true;
        return;
      }
      const piece = text.length > room ? text.slice(0, room) : text;
      if (piece.length < text.length) truncated = true;
      used[stream] += piece.length;
      sink(stream, piece);
    },
    finish: () => ({ truncated }),
  };
}

function emptyTerminated(termination: Exclude<RunTermination, null>): BrowserRunResult {
  return { exitCode: null, files: null, truncated: false, terminated: termination };
}

/* ------------------------------- QuickJS -------------------------------- */

let quickJsWorker: Worker | null = null;
let quickJsBusy = false;

function terminateQuickJS() {
  if (quickJsWorker) {
    quickJsWorker.terminate();
    quickJsWorker = null;
  }
}

export function runQuickJS(
  files: RunFile[],
  entry: string,
  callbacks: RunCallbacks,
): Promise<BrowserRunResult> {
  if (quickJsBusy) {
    return Promise.reject(new Error("A JavaScript run is still active. Stop it first."));
  }
  const timeoutMs = callbacks.timeoutMs ?? 30_000;
  const signal = callbacks.signal;
  if (signal?.aborted) return Promise.resolve(emptyTerminated("stopped"));
  const resolved = resolveBrowserEntry(files, entry);
  const capped = cappedSink(callbacks.sink);
  quickJsBusy = true;
  return new Promise<BrowserRunResult>((resolve, reject) => {
    let finished = false;
    let timer = 0;
    const finish = (result?: BrowserRunResult, error?: Error) => {
      if (finished) return;
      finished = true;
      quickJsBusy = false;
      window.clearTimeout(timer);
      signal?.removeEventListener("abort", onAbort);
      if (error) reject(error);
      else if (result) resolve(result);
    };
    const onAbort = () => {
      terminateQuickJS();
      finish({ ...emptyTerminated("stopped"), truncated: capped.finish().truncated });
    };
    signal?.addEventListener("abort", onAbort, { once: true });
    timer = window.setTimeout(() => {
      terminateQuickJS();
      finish({ ...emptyTerminated("timeout"), truncated: capped.finish().truncated });
    }, timeoutMs);

    try {
      if (!quickJsWorker) {
        const worker = new Worker(new URL("./quickjs.worker.ts", import.meta.url), {
          type: "module",
          name: "axo-quickjs",
        });
        worker.onmessage = (event: MessageEvent) => {
          const message = event.data as {
            type?: string;
            stream?: "stdout" | "stderr";
            text?: string;
            exitCode?: number;
            truncated?: boolean;
            message?: string;
          };
          if (message.type === "stdout" || message.type === "stderr") {
            capped.sink(message.type, message.text ?? "");
          } else if (message.type === "done") {
            finish({
              exitCode: typeof message.exitCode === "number" ? message.exitCode : 1,
              files: null,
              truncated: capped.finish().truncated || Boolean(message.truncated),
              terminated: null,
            });
          } else if (message.type === "timeout") {
            terminateQuickJS();
            finish({ ...emptyTerminated("timeout"), truncated: capped.finish().truncated });
          } else if (message.type === "fatal") {
            terminateQuickJS();
            finish(undefined, new Error(message.message || "QuickJS failed to start."));
          }
        };
        worker.onerror = (event) => {
          terminateQuickJS();
          finish(undefined, new Error(event.message || "QuickJS worker failed to start."));
        };
        quickJsWorker = worker;
      }
      callbacks.onPhase?.("running");
      quickJsWorker.postMessage({ type: "run", files, entry: resolved, timeoutMs });
    } catch (error) {
      terminateQuickJS();
      finish(undefined, error as Error);
    }
  });
}

/* ------------------------------- Pyodide -------------------------------- */

type PyodidePending = {
  sink: Capped["sink"];
  finishCapped: () => { truncated: boolean };
  onPhase?: RunCallbacks["onPhase"];
  resolve: (result: BrowserRunResult) => void;
  reject: (error: Error) => void;
  loadTimer: number;
  runTimer: number;
  timeoutMs: number;
  signal?: AbortSignal;
  onAbort: () => void;
  finished: boolean;
  entry: string;
  files: RunFile[];
};

let pyodideWorker: Worker | null = null;
let pyodideLoaded = false;
let pyodidePending: PyodidePending | null = null;

function terminatePyodide() {
  if (pyodideWorker) {
    pyodideWorker.terminate();
    pyodideWorker = null;
  }
  pyodideLoaded = false;
}

function settlePyodide(result?: BrowserRunResult, error?: Error) {
  const pending = pyodidePending;
  if (!pending || pending.finished) return;
  pending.finished = true;
  pyodidePending = null;
  window.clearTimeout(pending.loadTimer);
  window.clearTimeout(pending.runTimer);
  pending.signal?.removeEventListener("abort", pending.onAbort);
  if (error) pending.reject(error);
  else if (result) pending.resolve(result);
}

function createPyodideWorker() {
  const worker = new Worker(
    new URL("/runtime/pyodide-worker.js", window.location.href).href,
    { name: "axo-pyodide", type: "module" },
  );
  worker.onmessage = (event: MessageEvent) => {
    const message = event.data as {
      type?: string;
      phase?: "loading" | "ready";
      text?: string;
      exitCode?: number;
      files?: RunFile[];
      truncated?: boolean;
      message?: string;
    };
    const pending = pyodidePending;
    if (!pending) return;
    switch (message.type) {
      case "status":
        pending.onPhase?.(message.phase ?? "loading");
        if (message.phase === "ready") {
          pyodideLoaded = true;
          window.clearTimeout(pending.loadTimer);
          if (!pending.runTimer) {
            pending.runTimer = window.setTimeout(() => {
              terminatePyodide();
              settlePyodide({ ...emptyTerminated("timeout"), truncated: pending.finishCapped().truncated });
            }, pending.timeoutMs);
          }
        }
        break;
      case "stdout":
        pending.sink("stdout", message.text ?? "");
        break;
      case "stderr":
        pending.sink("stderr", message.text ?? "");
        break;
      case "done": {
        const truncated = pending.finishCapped().truncated || Boolean(message.truncated);
        settlePyodide({
          exitCode: typeof message.exitCode === "number" ? message.exitCode : 1,
          files: message.files ?? null,
          truncated,
          terminated: null,
        });
        break;
      }
      case "fatal":
        terminatePyodide();
        settlePyodide(
          undefined,
          new Error(message.message || "Pyodide failed to start."),
        );
        break;
    }
  };
  worker.onerror = (event) => {
    terminatePyodide();
    settlePyodide(
      undefined,
      new Error(event.message || "Pyodide worker failed to start."),
    );
  };
  return worker;
}

export function runPyodide(
  files: RunFile[],
  entry: string,
  callbacks: RunCallbacks,
): Promise<BrowserRunResult> {
  if (pyodidePending) {
    return Promise.reject(new Error("A Python run is still active. Stop it first."));
  }
  const timeoutMs = callbacks.timeoutMs ?? 30_000;
  const signal = callbacks.signal;
  if (signal?.aborted) return Promise.resolve(emptyTerminated("stopped"));
  return new Promise<BrowserRunResult>((resolve, reject) => {
    const pending: PyodidePending = {
      sink: () => undefined,
      finishCapped: () => ({ truncated: false }),
      onPhase: callbacks.onPhase,
      resolve,
      reject,
      loadTimer: 0,
      runTimer: 0,
      timeoutMs,
      signal,
      onAbort: () => {
        terminatePyodide();
        settlePyodide({
          ...emptyTerminated("stopped"),
          truncated: pending.finishCapped().truncated,
        });
      },
      finished: false,
      entry,
      files,
    };
    const capped = cappedSink(callbacks.sink);
    pending.sink = capped.sink;
    pending.finishCapped = capped.finish;
    pyodidePending = pending;
    signal?.addEventListener("abort", pending.onAbort, { once: true });

    const armRunTimer = () => {
      pending.runTimer = window.setTimeout(() => {
        terminatePyodide();
        settlePyodide({
          ...emptyTerminated("timeout"),
          truncated: pending.finishCapped().truncated,
        });
      }, timeoutMs);
    };
    if (pyodideLoaded) armRunTimer();
    else {
      pending.loadTimer = window.setTimeout(() => {
        terminatePyodide();
        settlePyodide(
          undefined,
          new Error("Python did not finish downloading. Check the connection and try again."),
        );
      }, LOAD_TIMEOUT_MS);
    }

    try {
      if (!pyodideWorker) pyodideWorker = createPyodideWorker();
      callbacks.onPhase?.(pyodideLoaded ? "running" : "loading");
      pyodideWorker.postMessage({
        type: "run",
        indexURL: PYODIDE_INDEX_URL,
        files,
        entry,
      });
    } catch (error) {
      terminatePyodide();
      settlePyodide(undefined, error as Error);
    }
  });
}

/* ----------------------------- WebContainers ----------------------------- */

let webContainer: WebContainerType | null = null;

export async function runWebContainer(
  files: RunFile[],
  entry: string,
  callbacks: RunCallbacks,
): Promise<BrowserRunResult> {
  if (typeof crossOriginIsolated === "undefined" || !crossOriginIsolated) {
    throw new Error(
      "WebContainers needs cross-origin isolation (COOP/COEP headers). Falling back is not available in this build.",
    );
  }
  const resolved = resolveBrowserEntry(files, entry);
  const capped = cappedSink(callbacks.sink);
  const timeoutMs = callbacks.timeoutMs ?? 30_000;
  const signal = callbacks.signal;
  if (signal?.aborted) return emptyTerminated("stopped");
  callbacks.onPhase?.("running");
  const { WebContainer } = await import("@webcontainer/api");
  if (!webContainer) webContainer = await WebContainer.boot({ coep: "require-corp" });
  const tree: Record<string, unknown> = {};
  for (const file of files) {
    const parts = file.path.split("/");
    let dir = tree;
    for (let i = 0; i < parts.length - 1; i += 1) {
      const part = parts[i];
      const next = dir[part] as { directory?: Record<string, unknown> } | undefined;
      if (next?.directory) dir = next.directory;
      else {
        const created = { directory: {} as Record<string, unknown> };
        dir[part] = created;
        dir = created.directory;
      }
    }
    dir[parts[parts.length - 1]] = { file: { contents: file.content } };
  }
  await webContainer.mount(tree as unknown as FileSystemTree);
  const process = await webContainer.spawn("node", [resolved]);
  let terminated: RunTermination = null;
  let aborted = false;
  let timedOut = false;
  const onAbort = () => {
    aborted = true;
    void process.kill();
  };
  signal?.addEventListener("abort", onAbort, { once: true });
  const timer = window.setTimeout(() => {
    timedOut = true;
    void process.kill();
  }, timeoutMs);
  const pump = (async () => {
    const reader = process.output.getReader();
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      capped.sink("stdout", value);
    }
  })();
  let exitCode: number | null;
  try {
    exitCode = await process.exit;
  } finally {
    window.clearTimeout(timer);
    signal?.removeEventListener("abort", onAbort);
    await pump.catch(() => undefined);
  }
  if (aborted) terminated = "stopped";
  else if (timedOut) terminated = "timeout";
  if (terminated) exitCode = null;
  return { exitCode, files: null, truncated: capped.finish().truncated, terminated };
}

/* -------------------------------- Dispatch ------------------------------- */

export function runInBrowser(
  engine: Exclude<RunEngine, "python-native" | "bun-native">,
  files: RunFile[],
  entry: string,
  callbacks: RunCallbacks,
): Promise<BrowserRunResult> {
  if (engine === "pyodide") return runPyodide(files, entry, callbacks);
  if (engine === "webcontainer") return runWebContainer(files, entry, callbacks);
  return runQuickJS(files, entry, callbacks);
}

export { changedRunFiles };
