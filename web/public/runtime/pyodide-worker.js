/*
 * Pyodide worker for the Projects runner.
 *
 * This file is tiny on purpose: Pyodide itself is fetched from the CDN on the
 * first `.py` run and cached by the WebView, so the Android APK does not carry
 * the Python runtime for people who never run Python.
 */
let runtime = null;
let indexURL = "https://cdn.jsdelivr.net/pyodide/v314.0.8/full/";
let readyPromise = null;
const ROOT = "/home/pyodide/axo-project";
const MAX_OUTPUT = 1024 * 1024;

let stdoutUsed = 0;
let stderrUsed = 0;
let truncated = false;

function send(message) {
  self.postMessage(message);
}

function sink(stream, text) {
  if (typeof text !== "string") text = String(text);
  if (stream === "err") {
    if (stderrUsed + text.length > MAX_OUTPUT) {
      truncated = true;
      return;
    }
    stderrUsed += text.length;
    send({ type: "stderr", text });
  } else {
    if (stdoutUsed + text.length > MAX_OUTPUT) {
      truncated = true;
      return;
    }
    stdoutUsed += text.length;
    send({ type: "stdout", text });
  }
}

async function ensure() {
  if (runtime) return runtime;
  if (!readyPromise) {
    readyPromise = (async () => {
      send({ type: "status", phase: "loading" });
      // A module worker imports the ESM build directly. This works from any
      // WebView origin, including the Tauri asset protocol on Android, and
      // keeps the interpreter out of the APK until the first Python run.
      const pyodideModule = await import(indexURL + "pyodide.mjs");
      const py = await pyodideModule.loadPyodide({ indexURL });
      py.setStdout({ batched: (line) => sink("out", line + "\n") });
      py.setStderr({ batched: (line) => sink("err", line + "\n") });
      runtime = py;
      send({ type: "status", phase: "ready" });
      return py;
    })().catch((error) => {
      readyPromise = null;
      throw error;
    });
  }
  return readyPromise;
}

function writeFiles(py, files) {
  const FS = py.FS;
  try {
    FS.rmdir(ROOT, { recursive: true });
  } catch {
    /* the folder is missing on the first run */
  }
  FS.mkdirTree(ROOT);
  for (const file of files) {
    const parts = file.path.split("/").filter(Boolean);
    if (parts.some((part) => part === ".." || part.startsWith("."))) continue;
    const target = ROOT + "/" + file.path;
    const slash = target.lastIndexOf("/");
    if (slash > 0) FS.mkdirTree(target.slice(0, slash));
    FS.writeFile(target, file.content);
  }
}

function readFiles(py) {
  const FS = py.FS;
  const files = [];
  function walk(path, prefix) {
    let names = [];
    try {
      names = FS.readdir(path);
    } catch {
      return;
    }
    for (const name of names) {
      if (name === "." || name === ".." || name.startsWith(".") || name === "__pycache__") continue;
      const full = path + "/" + name;
      let stat;
      try {
        stat = FS.stat(full);
      } catch {
        continue;
      }
      const relative = prefix ? prefix + "/" + name : name;
      if (FS.isDir(stat.mode)) {
        walk(full, relative);
      } else if (FS.isFile(stat.mode)) {
        try {
          const content = FS.readFile(full, { encoding: "utf8" });
          files.push({ path: relative, content });
        } catch {
          /* binary files are not sent back */
        }
      }
    }
  }
  walk(ROOT, "");
  return files;
}

async function run(message) {
  try {
    const py = await ensure();
    stdoutUsed = 0;
    stderrUsed = 0;
    truncated = false;
    writeFiles(py, message.files || []);
    py.FS.chdir(ROOT);
    py.globals.set("__axo_entry", message.entry);
    py.globals.set("__axo_root", ROOT);
    await py.runPythonAsync(`
import os, runpy, sys, traceback
sys.argv = [__axo_entry]
sys.path.insert(0, os.path.dirname(os.path.abspath(__axo_entry)) or __axo_root)
__axo_code = 0
try:
    runpy.run_path(__axo_entry, run_name="__main__")
except SystemExit as exc:
    if exc.code in (None, 0):
        __axo_code = 0
    elif isinstance(exc.code, int):
        __axo_code = exc.code
    else:
        print(exc.code, file=sys.stderr)
        __axo_code = 1
except BaseException:
    traceback.print_exc()
    __axo_code = 1
`);
    const code = Number(py.globals.get("__axo_code")) || 0;
    py.globals.delete("__axo_entry");
    py.globals.delete("__axo_root");
    send({ type: "done", exitCode: code, files: readFiles(py), truncated });
  } catch (error) {
    const message = error && error.message ? error.message : String(error);
    send({ type: "fatal", message });
  }
}

self.onmessage = (event) => {
  const message = event.data || {};
  if (message.type === "run") {
    if (typeof message.indexURL === "string" && message.indexURL) indexURL = message.indexURL;
    void run(message);
  }
};
