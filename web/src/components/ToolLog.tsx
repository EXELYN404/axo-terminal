import type { ToolCallMessagePartProps } from "@assistant-ui/react";
import { CodeBlock, highlightSource } from "./CodeBlock";
import {
  Brain,
  Check,
  ChevronDown,
  Clock3,
  FileDiff,
  FilePlus2,
  FileText,
  FolderSearch,
  Globe,
  History,
  ListTodo,
  Loader2,
  Search,
  SquareTerminal,
  TriangleAlert,
  Users,
  Wrench,
  type LucideIcon,
} from "lucide-react";
import { useMemo, useState } from "react";

type ToolState = "running" | "done" | "failed";

type Parsed = {
  state?: ToolState;
  ms?: number;
  args?: string;
  result?: string;
  detail?: string;
};

function readArgs(args: unknown): Parsed {
  const record = (args ?? {}) as Record<string, unknown>;
  const text = (value: unknown) => (typeof value === "string" && value ? value : undefined);
  return {
    state: text(record.state) as ToolState | undefined,
    ms: typeof record.ms === "number" ? record.ms : undefined,
    args: text(record.args),
    result: text(record.result),
    detail: text(record.detail),
  };
}

/** Human titles and glyphs for the tools the engine exposes. */
const TOOLS: Record<string, { title: string; icon: LucideIcon }> = {
  write_file: { title: "Write File", icon: FilePlus2 },
  read_file: { title: "Read File", icon: FileText },
  patch: { title: "Edit File", icon: FileDiff },
  terminal: { title: "Terminal", icon: SquareTerminal },
  search_files: { title: "Search Files", icon: FolderSearch },
  web_search: { title: "Web Search", icon: Globe },
  web_extract: { title: "Read Page", icon: Globe },
  memory: { title: "Memory", icon: Brain },
  skills_list: { title: "List Skills", icon: Wrench },
  skill_view: { title: "Read Skill", icon: Wrench },
  skill_manage: { title: "Manage Skill", icon: Wrench },
  todo_list: { title: "Todo", icon: ListTodo },
  session_search: { title: "Search History", icon: History },
  cronjob_manage: { title: "Schedule", icon: Clock3 },
  delegate_task: { title: "Delegate", icon: Users },
};

function meta(name: string) {
  return TOOLS[name.toLowerCase()] ?? { title: name.replace(/_/g, " "), icon: Search };
}

type Args = Record<string, unknown>;

function parseObject(raw?: string): Args | null {
  if (!raw) return null;
  try {
    const value = JSON.parse(raw) as unknown;
    return value && typeof value === "object" ? (value as Args) : null;
  } catch {
    return null;
  }
}

function str(value: unknown): string {
  return typeof value === "string" ? value : "";
}

/** What the call touched: a path, a command, a query. */
function targetOf(name: string, args: Args | null): string {
  if (!args) return "";
  const key = name.toLowerCase();
  const pick = (...keys: string[]) => {
    for (const candidate of keys) {
      const value = str(args[candidate]);
      if (value) return value;
    }
    return "";
  };
  if (key === "terminal") return pick("command");
  if (key === "web_search" || key === "web_extract") return pick("query", "url");
  if (key === "cronjob_manage") return pick("name", "prompt", "job_id");
  if (key === "delegate_task") return pick("task", "goal");
  return pick("path", "file", "name", "query", "url", "skill");
}

function formatDuration(ms?: number): string {
  if (ms === undefined || ms <= 0) return "";
  if (ms < 1000) return `${ms} ms`;
  if (ms < 60_000) return `${(ms / 1000).toFixed(1)} s`;
  const minutes = Math.floor(ms / 60_000);
  const seconds = Math.round((ms % 60_000) / 1000);
  return `${minutes}m ${seconds}s`;
}

type DiffLine = { sign: "+" | "-" | "@" | " "; text: string };

/** A patch keeps its own signs; a written file reads as one block of additions. */
function diffLines(text: string, mode: "patch" | "added"): DiffLine[] {
  const lines = text.replace(/\n$/, "").split("\n").slice(0, 220);
  return lines.map((line) => {
    if (mode === "added") return { sign: "+", text: line };
    if (line.startsWith("+++") || line.startsWith("---")) return { sign: " ", text: line };
    if (line.startsWith("@@")) return { sign: "@", text: line };
    if (line.startsWith("+")) return { sign: "+", text: line.slice(1) };
    if (line.startsWith("-")) return { sign: "-", text: line.slice(1) };
    return { sign: " ", text: line };
  });
}

function DiffView({
  text,
  mode,
  language,
}: {
  text: string;
  mode: "patch" | "added";
  language: string;
}) {
  const lines = useMemo(() => diffLines(text, mode), [text, mode]);
  // Each line is tokenised on its own: a diff has no continuous scope to keep,
  // and the sign column already carries the add/remove meaning.
  const marked = useMemo(
    () => lines.map((line) => (line.text ? highlightSource(line.text, language) : " ")),
    [lines, language],
  );
  return (
    <pre className="axo-diff">
      {lines.map((line, index) => (
        <span key={index} className="axo-diff-line" data-sign={line.sign}>
          <span className="axo-diff-sign" aria-hidden="true">
            {line.sign === " " ? " " : line.sign}
          </span>
          <span className="axo-diff-text" dangerouslySetInnerHTML={{ __html: marked[index] }} />
        </span>
      ))}
    </pre>
  );
}

function prettyJson(raw: string): string {
  try {
    return JSON.stringify(JSON.parse(raw), null, 2);
  } catch {
    return raw;
  }
}

/**
 * assistant-ui tool-call renderer: one expandable card per call, with the target
 * in the header and the arguments or diff underneath.
 */
export function AxoToolPart({ toolName, args, status, isError }: ToolCallMessagePartProps) {
  const [open, setOpen] = useState(false);
  const parsed = readArgs(args);
  const state: ToolState =
    status.type === "running"
      ? "running"
      : isError || status.type === "incomplete"
        ? "failed"
        : (parsed.state ?? "done");
  const { title, icon: Icon } = meta(toolName);
  const parsedArgs = useMemo(() => parseObject(parsed.args), [parsed.args]);
  const target = targetOf(toolName, parsedArgs);

  const patchText = str(parsedArgs?.patch) || str(parsedArgs?.diff);
  const writtenText = str(parsedArgs?.content);
  const hasDetail = Boolean(patchText || writtenText || parsed.args || parsed.result || parsed.detail);

  const StatusIcon = state === "running" ? Loader2 : state === "failed" ? TriangleAlert : Check;
  const duration = formatDuration(parsed.ms);

  return (
    <div className="axo-tool" data-status={state}>
      <button
        type="button"
        className="axo-tool-head"
        aria-expanded={hasDetail ? open : undefined}
        disabled={!hasDetail}
        onClick={() => setOpen((value) => !value)}
      >
        <span className="axo-tool-icon">
          <Icon size={13} strokeWidth={2.1} />
        </span>
        <span className="axo-tool-title">{title}</span>
        {target ? <span className="axo-tool-target">{target}</span> : null}
        <span className="axo-tool-status">
          <StatusIcon
            size={12}
            strokeWidth={2.4}
            className={state === "running" ? "axo-spin" : undefined}
          />
          <span>{state === "running" ? "Running" : state === "failed" ? "Failed" : "Done"}</span>
          {duration ? <span className="axo-tool-ms">{duration}</span> : null}
        </span>
        {hasDetail ? (
          <ChevronDown size={14} strokeWidth={2} className="axo-tool-chevron" data-open={open} />
        ) : null}
      </button>
      {open && hasDetail ? (
        <div className="axo-tool-detail">
          {patchText ? (
            <DiffView text={patchText} mode="patch" language={target ?? "text"} />
          ) : writtenText ? (
            <DiffView text={writtenText} mode="added" language={target ?? "text"} />
          ) : parsed.args ? (
            <CodeBlock code={prettyJson(parsed.args)} language="json" wrap />
          ) : null}
          {parsed.result || parsed.detail ? (
            <CodeBlock
              code={parsed.result || parsed.detail || ""}
              language={target ?? "text"}
              wrap
            />
          ) : null}
        </div>
      ) : null}
    </div>
  );
}
