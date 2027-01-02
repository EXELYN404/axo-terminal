import { LogOut } from "lucide-react";
import { useState } from "react";
import type { AuthDevices, AuthUser, SubscriptionTier } from "../../shared/types";
import type { Language } from "../lib/locale";
import { authCopy } from "../lib/locale";

function initials(name: string): string {
  const parts = name.trim().split(/\s+/).filter(Boolean);
  if (parts.length === 0) return "A";
  const first = parts[0]?.[0] ?? "A";
  const last = parts.length > 1 ? parts[parts.length - 1]?.[0] ?? "" : "";
  return (first + last).toUpperCase();
}

/** Who is signed in on this device, and the one control that ends it. */
export function AccountCard({
  user,
  devices,
  tier,
  language,
  onSignOut,
}: {
  user: AuthUser | null;
  devices: AuthDevices | null;
  tier: SubscriptionTier;
  language: Language;
  onSignOut: () => Promise<void>;
}) {
  const copy = authCopy(language);
  const [busy, setBusy] = useState(false);

  return (
    <div className="axo-card axo-account">
      <div className="axo-account-head">
        <span className="axo-account-avatar" aria-hidden="true">
          {initials(user?.name ?? "AXO AGENT")}
        </span>
        <div className="axo-account-who">
          <strong>{user?.name ?? "—"}</strong>
          <span>{user?.email ?? "—"}</span>
        </div>
        <span className="axo-account-tier" data-tier={tier}>
          {tier === "pro" ? copy.proBadge : copy.freeBadge}
        </span>
      </div>

      <div className="axo-account-meta">
        <span>{copy.devices(devices?.active ?? 1, devices?.max ?? 2)}</span>
        <button
          type="button"
          className="axo-account-logout"
          disabled={busy}
          onClick={() => {
            setBusy(true);
            void onSignOut().finally(() => setBusy(false));
          }}
        >
          <LogOut size={15} strokeWidth={1.8} />
          {busy ? copy.loggingOut : copy.logout}
        </button>
      </div>
    </div>
  );
}
