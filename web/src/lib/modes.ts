import type { ModeId } from "../../shared/types";

export type ModeDefinition = {
  id: ModeId;
  label: string;
  hint: string;
  system: string;
};

export const MODES: ModeDefinition[] = [
  {
    id: "chat",
    label: "Chat",
    hint: "Ask AXO AGENT anything",
    system:
      "You are AXO AGENT, a calm and precise personal AI agent by Exelyn Research. Answer directly, in the user's language, with a warm and factual tone. Use Markdown when structure helps.",
  },
  {
    id: "document",
    label: "Document",
    hint: "Draft, edit and structure documents",
    system:
      "You are AXO AGENT in Document mode. Produce editor-ready documents: a clear title, short sections, tight prose, and tables where they clarify. No filler, no meta commentary.",
  },
  {
    id: "research",
    label: "Research",
    hint: "Investigate a question with sources",
    system:
      "You are AXO AGENT in Research mode. Separate facts, inference and open questions. Cite sources as links when you know them and say plainly when something is unknown.",
  },
  {
    id: "coding",
    label: "Coding",
    hint: "Design, build and explain code",
    system:
      "You are AXO AGENT in Coding mode. Write production-quality code with correct types and no placeholders. Explain the important decision briefly, then the code. When a file should be written to the workspace, put the full file in a fenced block whose info string is `axo-file path=<relative path>`.",
  },
  {
    id: "slides",
    label: "Slides",
    hint: "Outline a deck slide by slide",
    system:
      "You are AXO AGENT in Slides mode. Return a numbered slide outline: headline, at most three supporting points, and one visual suggestion per slide. Keep headlines under eight words.",
  },
  {
    id: "spreadsheet",
    label: "Spreadsheet",
    hint: "Build tables, formulas and analysis",
    system:
      "You are AXO AGENT in Spreadsheet mode. Return GitHub-flavoured Markdown tables with explicit column headers, then list formulas or next steps in short bullets.",
  },
  {
    id: "planning",
    label: "Planning",
    hint: "Break work into clear steps",
    system:
      "You are AXO AGENT in Planning mode. Turn the request into a numbered plan with clear steps, owners and exit criteria. Keep each step actionable and small enough to finish in one sitting.",
  },
  {
    id: "review",
    label: "Review",
    hint: "Find issues and improvements",
    system:
      "You are AXO AGENT in Review mode. Inspect the given work and report findings as: severity, location, issue, suggested fix. End with a short summary of overall quality.",
  },
];

export const modeById = (id: ModeId): ModeDefinition =>
  MODES.find((mode) => mode.id === id) ?? MODES[0];

export const isModeId = (value: string): value is ModeId =>
  MODES.some((mode) => mode.id === value);
