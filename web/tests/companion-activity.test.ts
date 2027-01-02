import { describe, expect, it } from "vitest";
import { MODE_PROGRESS, activityForTool, toolLabel } from "../shared/companion-activity";

describe("companion activity", () => {
  it("names tool steps for the live progress capsule", () => {
    expect(toolLabel("web_fetch")).toBe("Reading the page…");
    expect(toolLabel("write_file")).toBe("Writing files…");
    expect(toolLabel("bash")).toBe("Running commands…");
    expect(toolLabel("skills")).toBe("Recalling skills…");
    expect(toolLabel("workspace")).toBe("Writing files…");
  });

  it("falls back to the mode label for model routes", () => {
    expect(toolLabel("route")).toBe("");
    expect(toolLabel("openai · gpt-4.1")).toBe("");
    const activity = activityForTool(
      { id: "model-0", name: "openai · gpt-4.1", status: "running" },
      "document",
    );
    expect(activity).toEqual({
      state: "working",
      label: MODE_PROGRESS.document.thinking,
      working: true,
    });
  });

  it("uses the tool step when the stream reports one", () => {
    const activity = activityForTool(
      { id: "tool-1", name: "bash", status: "running", detail: "npm run build" },
      "coding",
    );
    expect(activity.label).toBe("Running commands…");
    expect(activity.working).toBe(true);
  });

  it("has a distinct composing label for every mode", () => {
    const labels = Object.values(MODE_PROGRESS).map((mode) => mode.writing);
    expect(new Set(labels).size).toBe(labels.length);
    expect(MODE_PROGRESS.document.writing).toBe("Composing the document…");
  });
});
