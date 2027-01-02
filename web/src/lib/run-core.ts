import type { RunChangedFile, RunFile, RunRuntime } from "../../shared/types";

export type RunEngine =
  | "python-native"
  | "bun-native"
  | "pyodide"
  | "quickjs"
  | "webcontainer";

const PYTHON_ENTRIES = ["main.py", "index.py", "app.py"];
const JS_ENTRIES = ["main.js", "index.js", "app.js", "server.js"];

export function isRunnablePath(path: string): boolean {
  return /\.(py|js|mjs|cjs)$/i.test(path);
}

/** Turns a workspace-relative path into a project-relative one. */
export function projectRelative(project: string, path: string): string {
  const prefix = `${project}/`;
  return path.startsWith(prefix) ? path.slice(prefix.length) : path;
}

/**
 * Picks the entry file for a run. The open file wins, then conventional
 * names, then package.json so Bun/WebContainers can use its `main` field.
 */
export function pickRunEntry(
  relativePaths: string[],
  preferred?: string | null,
): string | null {
  const present = new Set(relativePaths);
  if (preferred) {
    const clean = preferred.replace(/^\.\//, "");
    if ((isRunnablePath(clean) || clean === "package.json") && present.has(clean)) {
      return clean;
    }
  }
  for (const candidate of [...PYTHON_ENTRIES, ...JS_ENTRIES]) {
    if (present.has(candidate)) return candidate;
  }
  if (present.has("package.json")) return "package.json";
  return null;
}

/** Resolves package.json to a JavaScript file the WASM runtimes can start. */
export function resolveBrowserEntry(files: RunFile[], entry: string): string {
  if (entry !== "package.json") return entry;
  const present = new Set(files.map((file) => file.path));
  const packageFile = files.find((file) => file.path === "package.json");
  if (packageFile) {
    try {
      const parsed = JSON.parse(packageFile.content) as { main?: unknown };
      if (typeof parsed.main === "string") {
        const main = parsed.main.replace(/^\.\//, "");
        for (const candidate of [main, `${main}.js`, `${main}/index.js`]) {
          if (present.has(candidate)) return candidate;
        }
      }
    } catch {
      /* an invalid package.json falls through to the conventional names */
    }
  }
  for (const candidate of JS_ENTRIES) {
    if (present.has(candidate)) return candidate;
  }
  return entry;
}

export function chooseRunEngine(input: {
  entry: string;
  hasPackageJson: boolean;
  runtime: RunRuntime | null;
  crossOriginIsolated: boolean;
}): RunEngine {
  const { entry, hasPackageJson, runtime, crossOriginIsolated } = input;
  const isPython = /\.py$/i.test(entry);
  if (isPython) {
    return runtime?.native && runtime.python ? "python-native" : "pyodide";
  }
  if (runtime?.native && runtime.bun) return "bun-native";
  if (hasPackageJson && runtime?.webcontainer && crossOriginIsolated) {
    return "webcontainer";
  }
  return "quickjs";
}

export function indexFiles(files: RunFile[]): Map<string, string> {
  return new Map(files.map((file) => [file.path, file.content]));
}

/** Files a browser runtime added or changed, ready to send to finalize. */
export function changedRunFiles(before: RunFile[], after: RunFile[]): RunFile[] {
  const original = indexFiles(before);
  return after
    .filter((file) => original.get(file.path) !== file.content)
    .sort((a, b) => a.path.localeCompare(b.path));
}

/** Human-readable change list for the Run panel. */
export function diffRunFiles(before: RunFile[], after: RunFile[]): RunChangedFile[] {
  const original = indexFiles(before);
  const next = indexFiles(after);
  const changed: RunChangedFile[] = [];
  for (const path of original.keys()) {
    if (!next.has(path)) changed.push({ path, status: "deleted" });
  }
  for (const [path, content] of next) {
    const old = original.get(path);
    if (old === undefined) changed.push({ path, status: "added" });
    else if (old !== content) changed.push({ path, status: "modified" });
  }
  return changed.sort((a, b) => a.path.localeCompare(b.path));
}
