import type { ToolCallMessagePartProps } from "@assistant-ui/react";
import { Check, ChevronDown, Loader2, TriangleAlert } from "lucide-react";
import { useState } from "react";

type ToolState = "running" | "done" | "failed";

function readArgs(args: unknown) {
  const record = (args ?? {}) as { detail?: unknown; ms?: unknown; state?: unknown };
  return {
    detail: typeof record.detail === "string" ? record.detail : "",
    ms: typeof record.ms === "number" ? record.ms : undefined,
    state: typeof record.state === "string" ? (record.state as ToolState) : undefined,
  };
}

/**
 * assistant-ui tool-call renderer. Each Axo tool event becomes a compact
 * accordion capsule inside the assistant message.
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
  const Icon = state === "running" ? Loader2 : state === "failed" ? TriangleAlert : Check;
  const canExpand = Boolean(parsed.detail);

  return (
    <div className="axo-tool" data-status={state}>
      <button
        type="button"
        className="axo-tool-head"
        aria-expanded={canExpand ? open : undefined}
        disabled={!canExpand}
        onClick={() => setOpen((value) => !value)}
      >
        <span className="axo-tool-icon">
          <Icon
            size={13}
            strokeWidth={2.2}
            className={state === "running" ? "axo-spin" : undefined}
          />
        </span>
        <span className="axo-tool-name">{toolName}</span>
        <span className="axo-tool-state">
          {state === "running" ? "Running" : state === "failed" ? "Failed" : "Done"}
        </span>
        {parsed.ms !== undefined ? <span className="axo-tool-ms">{parsed.ms} ms</span> : null}
        {canExpand ? (
          <ChevronDown
            size={14}
            strokeWidth={2}
            className="axo-tool-chevron"
            data-open={open}
          />
        ) : null}
      </button>
      {open && canExpand ? <pre className="axo-tool-detail">{parsed.detail}</pre> : null}
    </div>
  );
}
