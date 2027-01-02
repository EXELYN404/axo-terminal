import { ChevronDown, Users } from "lucide-react";
import { useState } from "react";
import type { CouncilView } from "../../shared/types";

const ROLE_ORDER = ["planner", "critic", "executor"];

function rank(view: CouncilView) {
  const index = ROLE_ORDER.indexOf(view.role);
  return index === -1 ? ROLE_ORDER.length : index;
}

/**
 * The three specialist drafts behind one audited reply. Collapsed by default so
 * the answer stays the thing the person reads; opening a row shows the model,
 * the timing, and the draft that fed the chair.
 */
export function CouncilCard({ views }: { views: CouncilView[] }) {
  const [open, setOpen] = useState<string | null>(null);
  const ordered = [...views].sort((a, b) => rank(a) - rank(b));

  return (
    <section className="council-card" aria-label="Council review">
      <header className="council-head">
        <Users size={14} strokeWidth={1.9} />
        <span>Council</span>
        <span className="council-meta">{ordered.length} specialists</span>
      </header>
      <ul className="council-list">
        {ordered.map((view) => {
          const expanded = open === view.role;
          const failed = Boolean(view.error);
          return (
            <li key={view.role} className={`council-row${failed ? " is-failed" : ""}`}>
              <button
                type="button"
                className="council-row-head"
                aria-expanded={expanded}
                onClick={() => setOpen(expanded ? null : view.role)}
              >
                <span className="council-label">{view.label}</span>
                <span className="council-model">{view.model}</span>
                {typeof view.ms === "number" ? (
                  <span className="council-ms">{(view.ms / 1000).toFixed(1)}s</span>
                ) : null}
                <ChevronDown
                  size={14}
                  strokeWidth={1.9}
                  className={`council-chevron${expanded ? " is-open" : ""}`}
                />
              </button>
              {expanded ? (
                <p className="council-text">
                  {failed ? view.error : view.text || "No draft came back."}
                </p>
              ) : null}
            </li>
          );
        })}
      </ul>
    </section>
  );
}
