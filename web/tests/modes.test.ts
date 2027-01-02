import { describe, expect, it } from "vitest";
import { MODES, isModeId, modeById } from "../src/lib/modes";

describe("modes", () => {
  it("exposes all Axo modes", () => {
    expect(MODES.map((mode) => mode.label)).toEqual([
      "Chat",
      "Document",
      "Research",
      "Coding",
      "Slides",
      "Spreadsheet",
      "Planning",
      "Review",
    ]);
  });

  it("carries a system prompt for every mode", () => {
    for (const mode of MODES) {
      expect(mode.system).toContain("Axo");
      expect(mode.system.length).toBeGreaterThan(40);
      expect(mode.hint.includes("@")).toBe(false);
    }
  });

  it("resolves ids safely", () => {
    expect(modeById("slides").label).toBe("Slides");
    expect(isModeId("research")).toBe(true);
    expect(isModeId("telepathy")).toBe(false);
  });
});
