import { useCallback, useEffect, useState } from "react";
import type { SubscriptionStatus } from "../../shared/types";
import { api } from "./api";

export const PLAN_ANCHOR = "axo-plan-card";
export const UPGRADE_EVENT = "axo-open-upgrade";

/** Scrolls the plan card into view once Settings has rendered it. */
export function focusPlanCard() {
  requestAnimationFrame(() => {
    const node = document.getElementById(PLAN_ANCHOR);
    node?.scrollIntoView({ behavior: "smooth", block: "start" });
    node?.focus({ preventScroll: true });
  });
}

export function formatDeviceId(value: string): string {
  return value.trim().toUpperCase();
}

export async function copyToClipboard(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}

export function formatExpiry(unixSeconds: number, language: "id" | "en"): string {
  const date = new Date(unixSeconds * 1000);
  return date.toLocaleDateString(language === "id" ? "id-ID" : "en-GB", {
    day: "numeric",
    month: "short",
    year: "numeric",
  });
}

export function openUpgrade(reason?: string) {
  window.dispatchEvent(new CustomEvent(UPGRADE_EVENT, { detail: { reason } }));
}

/**
 * Subscription state is shared by the header pill and the Settings plan card,
 * so both read from one place and refresh after an activation.
 */
export function useSubscription() {
  const [status, setStatus] = useState<SubscriptionStatus | null>(null);
  const [error, setError] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    try {
      const next = await api.subscriptionStatus();
      setStatus(next);
      setError(null);
      return next;
    } catch (caught) {
      setError((caught as Error).message);
      return null;
    }
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  return { status, error, refresh, setStatus };
}
