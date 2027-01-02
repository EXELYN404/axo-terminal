/// <reference lib="webworker" />
import RELEASE_SYNC from "@jitl/quickjs-wasmfile-release-sync";
import {
  newQuickJSWASMModuleFromVariant,
  type QuickJSContext,
  type QuickJSHandle,
  type QuickJSWASMModule,
} from "quickjs-emscripten-core";
import type { RunFile } from "../../shared/types";

/*
 * QuickJS runs in a Worker so an infinite loop cannot freeze the Projects
 * screen: the Stop button and the 30-second timeout both terminate this
 * worker. Only the small release-by-sync WASM variant is imported.
 */

let modulePromise: Promise<QuickJSWASMModule> | null = null;

function loadQuickJS(): Promise<QuickJSWASMModule> {
  if (!modulePromise) {
    modulePromise = newQuickJSWASMModuleFromVariant(RELEASE_SYNC);
  }
  return modulePromise;
}

function safeDump(ctx: QuickJSContext, handle: QuickJSHandle): unknown {
  try {
    return ctx.dump(handle);
  } catch {
    return String(handle);
  }
}

function formatDump(value: unknown): string {
  if (value && typeof value === "object") {
    const record = value as { stack?: unknown; message?: unknown; name?: unknown };
    const name = typeof record.name === "string" && record.name ? record.name : "Error";
    const message = typeof record.message === "string" ? record.message : "";
    if (message) {
      const headline = `${name}: ${message}`;
      if (typeof record.stack === "string" && record.stack) {
        return record.stack.includes(message) ? record.stack : `${headline}\n${record.stack}`;
      }
      return headline;
    }
    if (typeof record.stack === "string" && record.stack) return record.stack;
  }
  return String(value);
}

function buildBootstrap(sources: Record<string, string>, entry: string): string {
  return `(function(){
  var __sources = ${JSON.stringify(sources)};
  var __entry = ${JSON.stringify(entry)};
  function __fmt(value) {
    if (typeof value === "string") return value;
    if (value instanceof Error) return value.stack || value.message || String(value);
    try { return JSON.stringify(value); } catch (error) { return String(value); }
  }
  function __log(stream, args) {
    __axoLog(stream, Array.prototype.map.call(args, __fmt).join(" ") + "\\n");
  }
  var console = {
    log: function(){ __log("out", arguments); },
    info: function(){ __log("out", arguments); },
    debug: function(){ __log("out", arguments); },
    warn: function(){ __log("err", arguments); },
    error: function(){ __log("err", arguments); }
  };
  globalThis.console = console;
  globalThis.print = function(){ __log("out", arguments); };
  var __cache = {};
  function __norm(p) {
    var out = [];
    var parts = p.split("/");
    for (var i = 0; i < parts.length; i += 1) {
      var part = parts[i];
      if (!part || part === ".") continue;
      if (part === "..") out.pop(); else out.push(part);
    }
    return out.join("/");
  }
  function __load(id) {
    id = __norm(id);
    if (id.slice(-5) === ".json") {
      if (!(id in __sources)) throw new Error("Cannot find module '" + id + "'");
      return JSON.parse(__sources[id]);
    }
    if (__cache[id]) return __cache[id].exports;
    if (!(id in __sources)) throw new Error("Cannot find module '" + id + "'");
    var module = { exports: {} };
    __cache[id] = module;
    var slash = id.lastIndexOf("/");
    var dir = slash >= 0 ? id.slice(0, slash + 1) : "";
    var localRequire = function(spec) {
      if (spec.slice(0, 2) === "./" || spec.slice(0, 3) === "../" || spec.slice(0, 1) === "/") {
        var base = __norm(spec.slice(0, 1) === "/" ? spec.slice(1) : dir + spec);
        var candidates = [base, base + ".js", base + ".mjs", base + ".cjs", base + "/index.js", base + ".json"];
        for (var i = 0; i < candidates.length; i += 1) {
          if (candidates[i] in __sources) return __load(candidates[i]);
        }
        throw new Error("Cannot find module '" + spec + "'");
      }
      throw new Error("Module '" + spec + "' is not available in the browser sandbox. Run this project on desktop or with WebContainers.");
    };
    var fn = (0, eval)("(function(exports, require, module, __filename, __dirname){" + __sources[id] + "\\n})");
    fn(module.exports, localRequire, module, "/" + id, "/" + dir);
    return module.exports;
  }
  __load(__entry);
})();`;
}

const MAX_OUTPUT = 1024 * 1024;

self.onmessage = async (event: MessageEvent) => {
  const message = event.data as {
    type?: string;
    files?: RunFile[];
    entry?: string;
    timeoutMs?: number;
  };
  if (message.type !== "run") return;
  const files = message.files ?? [];
  const entry = message.entry ?? "index.js";
  const timeoutMs = message.timeoutMs ?? 30_000;

  const sources: Record<string, string> = {};
  for (const file of files) {
    if (/\.(js|mjs|cjs|json)$/i.test(file.path)) sources[file.path] = file.content;
  }
  if (!(entry in sources)) {
    self.postMessage({
      type: "fatal",
      message:
        entry === "package.json"
          ? "package.json has no JavaScript entry. Open a .js file and run it."
          : `Entry file ${entry} was not found in the project.`,
    });
    return;
  }

  const used = { out: 0, err: 0 };
  let truncated = false;
  const sink = (stream: "stdout" | "stderr", text: string) => {
    if (!text) return;
    const key = stream === "stdout" ? "out" : "err";
    if (used[key] + text.length > MAX_OUTPUT) {
      truncated = true;
      return;
    }
    used[key] += text.length;
    self.postMessage({ type: stream, text });
  };

  const deadline = Date.now() + timeoutMs;
  let timedOut = false;
  let runtime: ReturnType<QuickJSWASMModule["newRuntime"]> | null = null;
  try {
    const QuickJS = await loadQuickJS();
    runtime = QuickJS.newRuntime();
    runtime.setMemoryLimit(128 * 1024 * 1024);
    runtime.setMaxStackSize(2 * 1024 * 1024);
    runtime.setInterruptHandler(() => {
      if (Date.now() > deadline) {
        timedOut = true;
        return true;
      }
      return false;
    });
    const ctx = runtime.newContext();
    let exitCode = 0;
    try {
      const log = ctx.newFunction("axoLog", (streamHandle, textHandle) => {
        const stream = ctx.getString(streamHandle) === "err" ? "stderr" : "stdout";
        sink(stream, ctx.getString(textHandle));
      });
      ctx.setProp(ctx.global, "__axoLog", log);
      log.dispose();

      const result = ctx.evalCode(buildBootstrap(sources, entry), "axo-runner.js");
      if (result.error) {
        const info = safeDump(ctx, result.error);
        result.error.dispose();
        if (!timedOut) {
          sink("stderr", `${formatDump(info)}\n`);
          exitCode = 1;
        }
      } else {
        result.value.dispose();
      }
      if (exitCode === 0 && !timedOut) {
        for (let turn = 0; turn < 10_000; turn += 1) {
          const pending = runtime.executePendingJobs();
          if (pending.error) {
            const info = safeDump(ctx, pending.error);
            pending.error.dispose();
            if (!timedOut) {
              sink("stderr", `${formatDump(info)}\n`);
              exitCode = 1;
            }
            break;
          }
          if (pending.value <= 0) break;
        }
      }
    } finally {
      ctx.dispose();
    }
    if (timedOut) {
      self.postMessage({ type: "timeout" });
    } else {
      self.postMessage({ type: "done", exitCode, truncated });
    }
  } catch (error) {
    self.postMessage({
      type: "fatal",
      message: error instanceof Error ? error.message : String(error),
    });
  } finally {
    runtime?.dispose();
  }
};
