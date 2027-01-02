import { FileCode2, ShieldCheck } from "lucide-react";
import { useState } from "react";
import type { ApprovalRequest } from "../../shared/types";

export function ApprovalCard({
  approval,
  onDecide,
}: {
  approval: ApprovalRequest;
  onDecide: (id: string, approve: boolean) => void;
}) {
  const [busy, setBusy] = useState<"yes" | "no" | null>(null);
  const pending = approval.status === "pending" && busy === null;

  return (
    <section className="axo-approval" data-status={approval.status}>
      <header>
        <span className="axo-approval-icon">
          <ShieldCheck size={15} strokeWidth={1.9} />
        </span>
        <div>
          <strong>{approval.title}</strong>
          <p>{approval.summary}</p>
        </div>
      </header>

      <ul className="axo-approval-files">
        {approval.files.map((file) => (
          <li key={file.path}>
            <FileCode2 size={13} strokeWidth={1.8} />
            <code>{file.path}</code>
            <span className="axo-approval-diff">
              <em>+{file.added}</em>
              <i>−{file.removed}</i>
            </span>
            {file.preview ? <pre>{file.preview}</pre> : null}
          </li>
        ))}
      </ul>

      {approval.status === "pending" ? (
        <div className="axo-approval-actions">
          <button
            type="button"
            className="axo-btn axo-btn-primary axo-btn-small"
            disabled={!pending}
            onClick={() => {
              setBusy("yes");
              onDecide(approval.id, true);
            }}
          >
            {busy === "yes" ? "Writing…" : "Approve & write"}
          </button>
          <button
            type="button"
            className="axo-btn axo-btn-small axo-btn-ghost"
            disabled={!pending}
            onClick={() => {
              setBusy("no");
              onDecide(approval.id, false);
            }}
          >
            {busy === "no" ? "Discarding…" : "Not now"}
          </button>
        </div>
      ) : (
        <p className="axo-approval-state">
          {approval.status === "approved"
            ? "Approved · written to the workspace"
            : "Declined · nothing was written"}
        </p>
      )}
    </section>
  );
}
