import { beforeEach, describe, expect, it } from "vitest";
import {
  defaultSettings,
  readSettings,
  writeSettings,
  type Settings,
} from "../src/lib/settings";

const store = new Map<string, string>();
globalThis.localStorage = {
  getItem: (key: string) => store.get(key) ?? null,
  setItem: (key: string, value: string) => void store.set(key, value),
  removeItem: (key: string) => void store.delete(key),
  clear: () => store.clear(),
  key: () => null,
  length: 0,
} as unknown as Storage;

describe("settings", () => {
  beforeEach(() => store.clear());

  it("falls back to the Axo defaults", () => {
    expect(readSettings()).toEqual(defaultSettings);
    expect(defaultSettings.theme).toBe("dark");
    expect(defaultSettings.execution).toBe("normal");
    expect(defaultSettings.engine).toBe("zero-setup");
  });

  it("round-trips a saved preference", () => {
    const next: Settings = {
      theme: "light",
      language: "id",
      execution: "auto",
      engine: "full",
      strategy: "fastest",
      historyOpenHint: false,
      pipecatUrl: "http://x",
      voice: "ardi",
      ringtone: "opening",
      autoIncoming: false,
      bargeIn: false,
      council: true,
      mascotMotion: false,
      cacheAnswers: false,
      preferredModel: "gpt-4",
    };
    writeSettings(next);
    expect(readSettings()).toEqual(next);
  });

  it("rejects unknown values instead of trusting storage", () => {
    store.set(
      "axo.settings.v1",
      JSON.stringify({ theme: "neon", execution: "chaos", engine: "x", strategy: "y" }),
    );
    const settings = readSettings();
    expect(settings.theme).toBe("dark");
    expect(settings.execution).toBe("normal");
    expect(settings.engine).toBe("zero-setup");
    expect(settings.strategy).toBe("balanced");
  });

  it("survives corrupt JSON", () => {
    store.set("axo.settings.v1", "{not json");
    expect(readSettings()).toEqual(defaultSettings);
  });
});
