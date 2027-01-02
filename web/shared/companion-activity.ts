import type { ModeId, ToolEvent } from "./types";

// Restored from the original open-muse companion: a short live line that says
// what the companion is doing, driven by the newest stream event rather than
// a static loading indicator.
export type PresenceState = "idle" | "thinking" | "working" | "speaking" | "attention";

export type CompanionActivity = {
  state: PresenceState;
  label: string;
  attention?: boolean;
  // The companion is drawn at work: headphones on, typing on a laptop.
  working?: boolean;
};

export const MODE_PROGRESS: Record<ModeId, { thinking: string; writing: string }> = {
  chat: { thinking: "Thinking…", writing: "Writing the reply…" },
  document: { thinking: "Planning the document…", writing: "Composing the document…" },
  research: { thinking: "Gathering sources…", writing: "Writing up findings…" },
  coding: { thinking: "Planning the code…", writing: "Writing code…" },
  slides: { thinking: "Planning the slides…", writing: "Outlining slides…" },
  spreadsheet: { thinking: "Planning the sheet…", writing: "Building the spreadsheet…" },
  planning: { thinking: "Planning the work…", writing: "Writing the plan…" },
  review: { thinking: "Reviewing…", writing: "Writing findings…" },
};

const browserCommand = /muse_browser|chrome|chromium|cdp|playwright|puppeteer/i;

// The step name for one tool event, worded for the status capsule. Empty
// string means "no specific step yet"; callers fall back to the mode label.
export function toolLabel(name: string, detail = ""): string {
  const key = name.toLowerCase();
  if (key.includes("skills")) return "Recalling skills…";
  if (key.includes("web_search") || key.includes("search the web")) return "Searching the web…";
  if (key.includes("web_fetch") || key.includes("reading the web")) return "Reading the page…";
  if (key.includes("browser") || browserCommand.test(detail)) return "Reading the page…";
  if (key.includes("write") || key.includes("edit") || key.includes("workspace"))
    return "Writing files…";
  if (key.includes("page") || key.includes("fetch")) return "Reading the page…";
  if (key.includes("read") || key.includes("look")) return "Reading files…";
  if (key.includes("bash") || key.includes("shell") || key.includes("terminal") || key.includes("command"))
    return "Running commands…";
  if (key.includes("glob") || key.includes("grep") || key.includes("find")) return "Searching files…";
  if (key.includes("approval")) return "Waiting for approval…";
  if (key.includes("memory")) return "Recalling memory…";
  if (key.includes("route") || key.includes("model") || name.includes("·")) return "";
  return "Working on it…";
}

export function activityForTool(tool: ToolEvent, mode: ModeId): CompanionActivity {
  const label = toolLabel(tool.name, tool.detail ?? "") || MODE_PROGRESS[mode].thinking;
  return { state: "working", label, working: true };
}
