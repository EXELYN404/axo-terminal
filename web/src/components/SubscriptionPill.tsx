import type { SubscriptionStatus } from "../../shared/types";
import { planCopy, type Language } from "../lib/locale";

function PillMark({ pro }: { pro: boolean }) {
  return (
    <svg width="13" height="13" viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <circle cx="12" cy="12" r="9" stroke="currentColor" strokeWidth="1.4" />
      {pro ? (
        <path
          d="M8.4 12.3l2.4 2.4 4.8-5"
          stroke="currentColor"
          strokeWidth="1.5"
          strokeLinecap="round"
          strokeLinejoin="round"
        />
      ) : (
        <path
          d="M12 16V9m0 0l-3 3m3-3l3 3"
          stroke="currentColor"
          strokeWidth="1.5"
          strokeLinecap="round"
          strokeLinejoin="round"
        />
      )}
    </svg>
  );
}

/**
 * The ChatGPT-style plan chip in the header. Free opens the plan card in
 * Settings; Pro is a quiet badge that leads to the same card for expiry.
 */
export function SubscriptionPill({
  status,
  language,
  onOpen,
  offset = false,
}: {
  status: SubscriptionStatus | null;
  language: Language;
  onOpen: () => void;
  offset?: boolean;
}) {
  const copy = planCopy(language);
  const pro = status?.tier === "pro";
  const label = pro ? "AXO AGENT Pro" : "AXO AGENT";

  return (
    <button
      type="button"
      className="axo-sub-pill"
      data-tier={pro ? "pro" : "free"}
      data-offset={offset ? "true" : undefined}
      aria-label={pro ? "AXO AGENT Pro plan, open plan details" : `${label}, ${copy.upgrade}`}
      onClick={onOpen}
    >
      <span className="axo-sub-pill-mark">
        <PillMark pro={pro} />
      </span>
      <span className="axo-sub-pill-label">{label}</span>
      {pro ? null : (
        <span className="axo-sub-pill-hint" aria-hidden="true">
          <span className="axo-sub-pill-dot">•</span>
          <span className="axo-sub-pill-long">{copy.upgrade}</span>
          <span className="axo-sub-pill-short">{language === "id" ? "Upgrade" : "Upgrade"}</span>
        </span>
      )}
    </button>
  );
}
