import { Check, Copy, Loader2 } from "lucide-react";
import { useState } from "react";
import type { SubscriptionStatus } from "../../shared/types";
import { api } from "../lib/api";
import { planCopy, type Language } from "../lib/locale";
import { PLAN_ANCHOR, copyToClipboard, formatDeviceId, formatExpiry } from "../lib/subscription";

/**
 * Axo Pass card: one price, five promises, the device binding that keeps a
 * payment tied to one install, and the Trakteer activation form.
 */
export function PlanCard({
  status,
  language,
  notice,
  onActivated,
}: {
  status: SubscriptionStatus | null;
  language: Language;
  notice?: string | null;
  onActivated: (status: SubscriptionStatus) => void;
}) {
  const copy = planCopy(language);
  const [query, setQuery] = useState("");
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);

  const pro = status?.tier === "pro";
  const deviceId = status?.device_id ?? "";
  const verifierReady = status?.verifier_ready;

  const verify = async () => {
    if (!query.trim() || busy) return;
    setBusy(true);
    setError(null);
    setMessage(null);
    try {
      const result = await api.verifyTrakteer(query.trim());
      onActivated(result.status);
      setMessage(copy.activeUntil(formatExpiry(result.status.expires_at ?? 0, language)));
      setQuery("");
    } catch (caught) {
      setError((caught as Error).message);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div
      className="axo-card axo-plan"
      id={PLAN_ANCHOR}
      tabIndex={-1}
      data-tier={pro ? "pro" : "free"}
    >
      <div className="axo-plan-head">
        <div>
          <p className="axo-kicker">Axo Pass</p>
          <h2>{pro ? "AXO AGENT Pro" : copy.freeNote}</h2>
        </div>
        <span className="axo-plan-badge" data-tone={pro ? "pro" : "free"}>
          {pro ? `Pro · ${status?.days_remaining ?? 0}d` : "Free"}
        </span>
      </div>

      {pro && status?.expires_at ? (
        <p className="axo-plan-active">{copy.activeUntil(formatExpiry(status.expires_at, language))}</p>
      ) : (
        <div className="axo-plan-price">
          <span className="axo-plan-was">{copy.compareAt}</span>
          <strong>{copy.price}</strong>
          <span className="axo-plan-period">{copy.period}</span>
          <span className="axo-plan-save">{copy.badge}</span>
        </div>
      )}

      {status ? (
        <p className="axo-plan-quota">
          {pro
            ? "Voice Call: unlimited · Background autopilot: unlimited"
            : copy.freeQuota(
                status.quotas.voice_calls_today,
                status.quotas.voice_calls_per_day ?? 3,
              )}
        </p>
      ) : null}

      <ul className="axo-plan-features">
        {copy.features.map((feature) => (
          <li key={feature}>
            <Check size={14} strokeWidth={1.6} aria-hidden="true" />
            <span>{feature}</span>
          </li>
        ))}
      </ul>

      <div className="axo-plan-device">
        <div>
          <strong>{copy.deviceTitle}</strong>
          <code>{formatDeviceId(deviceId) || "…"}</code>
        </div>
        <button
          type="button"
          className="axo-filter-pill axo-plan-copy"
          onClick={async () => {
            const ok = await copyToClipboard(formatDeviceId(deviceId));
            setCopied(ok);
            window.setTimeout(() => setCopied(false), 1800);
          }}
        >
          <Copy size={12} strokeWidth={1.6} aria-hidden="true" />
          {copied ? copy.copied : copy.copy}
        </button>
      </div>
      <p className="axo-settings-hint">{copy.deviceHint}</p>

      <div className="axo-plan-actions">
        <a
          className="axo-plan-pay"
          href={status?.checkout_url ?? "https://trakteer.id/exelyn_books/tip?quantity=8"}
          target="_blank"
          rel="noreferrer noopener"
        >
          {pro ? copy.payRenew : copy.pay}
        </a>
        <div className="axo-plan-verify">
          <input
            value={query}
            disabled={verifierReady === false}
            placeholder={copy.verifyPlaceholder}
            aria-label={copy.verifyPlaceholder}
            autoComplete="off"
            spellCheck={false}
            onChange={(event) => setQuery(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter") void verify();
            }}
          />
          <button
            type="button"
            disabled={busy || !query.trim() || verifierReady === false}
            onClick={() => void verify()}
          >
            {busy ? (
              <Loader2 size={14} strokeWidth={1.6} className="axo-spin" aria-hidden="true" />
            ) : null}
            {busy ? copy.verifying : copy.verify}
          </button>
        </div>
        <p className="axo-settings-hint">{copy.checkoutHint}</p>
        {verifierReady === false ? (
          <p className="axo-settings-hint">
            This build has no claim verifier key, so activation is closed. Rebuild with
            AXO_CLAIM_PUBLIC_KEY once the verifier is running.
          </p>
        ) : null}
        {message ? <p className="axo-plan-ok">{message}</p> : null}
        {error ? <p className="axo-settings-error">{error}</p> : null}
        {notice && !error ? <p className="axo-plan-note">{notice}</p> : null}
      </div>
    </div>
  );
}
