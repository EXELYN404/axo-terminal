import { describe, expect, it } from "vitest";
import type { RunRuntime } from "../shared/types";
import {
  changedRunFiles,
  chooseRunEngine,
  diffRunFiles,
  pickRunEntry,
  projectRelative,
  resolveBrowserEntry,
} from "../src/lib/run-core";

const runtime = (overrides: Partial<RunRuntime> = {}): RunRuntime => ({
  platform: "windows",
  native: true,
  python: true,
  bun: true,
  webcontainer: false,
  timeout_secs: 30,
  ...overrides,
});

describe("run entry selection", () => {
  it("prefers the open runnable file", () => {
    expect(pickRunEntry(["main.py", "tools/report.py"], "tools/report.py")).toBe("tools/report.py");
    expect(pickRunEntry(["main.py", "index.js"], "index.js")).toBe("index.js");
  });

  it("falls back to conventional entry names and package.json", () => {
    expect(pickRunEntry(["README.md", "main.py"])).toBe("main.py");
    expect(pickRunEntry(["src/app.js", "index.js"])).toBe("index.js");
    expect(pickRunEntry(["package.json", "src/app.js"])).toBe("package.json");
    expect(pickRunEntry(["README.md"])).toBeNull();
  });

  it("keeps a non-runnable preview from becoming the entry", () => {
    expect(pickRunEntry(["main.py", "notes.md"], "notes.md")).toBe("main.py");
  });

  it("strips the project prefix from workspace paths", () => {
    expect(projectRelative("demo", "demo/src/main.py")).toBe("src/main.py");
    expect(projectRelative("demo", "notes.md")).toBe("notes.md");
  });
});

describe("run engine choice", () => {
  it("uses native Python and Bun on Windows", () => {
    expect(
      chooseRunEngine({ entry: "main.py", hasPackageJson: false, runtime: runtime(), crossOriginIsolated: false }),
    ).toBe("python-native");
    expect(
      chooseRunEngine({ entry: "index.js", hasPackageJson: false, runtime: runtime(), crossOriginIsolated: false }),
    ).toBe("bun-native");
  });

  it("uses Pyodide on Android and on web", () => {
    const android = runtime({ platform: "android", native: false, python: false, bun: false });
    expect(
      chooseRunEngine({ entry: "main.py", hasPackageJson: false, runtime: android, crossOriginIsolated: false }),
    ).toBe("pyodide");
    const web = runtime({ native: false, python: false, bun: false });
    expect(
      chooseRunEngine({ entry: "main.py", hasPackageJson: false, runtime: web, crossOriginIsolated: false }),
    ).toBe("pyodide");
    expect(
      chooseRunEngine({ entry: "main.py", hasPackageJson: false, runtime: web, crossOriginIsolated: true }),
    ).toBe("pyodide");
  });

  it("uses QuickJS for plain JS in the browser and WebContainers only when enabled", () => {
    const web = runtime({ native: false, python: false, bun: false });
    expect(
      chooseRunEngine({ entry: "main.js", hasPackageJson: false, runtime: web, crossOriginIsolated: false }),
    ).toBe("quickjs");
    expect(
      chooseRunEngine({ entry: "package.json", hasPackageJson: true, runtime: web, crossOriginIsolated: true }),
    ).toBe("quickjs");
    const enabled = runtime({ native: false, bun: false, webcontainer: true });
    expect(
      chooseRunEngine({ entry: "package.json", hasPackageJson: true, runtime: enabled, crossOriginIsolated: false }),
    ).toBe("quickjs");
    expect(
      chooseRunEngine({ entry: "package.json", hasPackageJson: true, runtime: enabled, crossOriginIsolated: true }),
    ).toBe("webcontainer");
  });
});

describe("browser entry resolution and diffs", () => {
  const files = [
    { path: "package.json", content: JSON.stringify({ main: "./src/start" }) },
    { path: "src/start.js", content: "console.log('start')" },
    { path: "index.js", content: "console.log('index')" },
  ];

  it("resolves package.json main before conventional names", () => {
    expect(resolveBrowserEntry(files, "package.json")).toBe("src/start.js");
    expect(
      resolveBrowserEntry(
        [
          { path: "package.json", content: JSON.stringify({ main: "missing.js" }) },
          { path: "index.js", content: "" },
        ],
        "package.json",
      ),
    ).toBe("index.js");
    expect(
      resolveBrowserEntry([{ path: "package.json", content: "{}" }], "package.json"),
    ).toBe("package.json");
  });

  it("lists only changed files to save and describes additions, edits, removals", () => {
    const before = [
      { path: "main.py", content: "print(1)" },
      { path: "old.txt", content: "bye" },
    ];
    const after = [
      { path: "main.py", content: "print(2)" },
      { path: "out.txt", content: "new" },
    ];
    expect(changedRunFiles(before, after)).toEqual([
      { path: "main.py", content: "print(2)" },
      { path: "out.txt", content: "new" },
    ]);
    expect(diffRunFiles(before, after)).toEqual([
      { path: "main.py", status: "modified" },
      { path: "old.txt", status: "deleted" },
      { path: "out.txt", status: "added" },
    ]);
  });
});
