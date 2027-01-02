import { describe, expect, it } from "vitest";
import type { SubscriptionStatus } from "../shared/types";
import { detectLanguage, planCopy, resolveLanguage } from "../src/lib/locale";
import { formatDeviceId, formatExpiry } from "../src/lib/subscription";
import { changelogLines, channelFor, channelLabel } from "../src/lib/updater";

function status(tier: "free" | "pro"): SubscriptionStatus {
  return {
    tier,
    device_id: "axo-8f92-31a4",
    order_id: tier === "pro" ? "TRK-1" : null,
    expires_at: tier === "pro" ? 1_800_000_000 : null,
    days_remaining: tier === "pro" ? 30 : 0,
    checkout_url: "https://trakteer.id/exelyn_books/tip?quantity=8",
    verifier_ready: true,
    price: { amount_idr: 40_000, unit_idr: 5_000, units: 8, period_days: 30 },
    quotas: {
      voice_calls_per_day: tier === "pro" ? null : 3,
      voice_calls_today: 0,
      voice_calls_remaining: tier === "pro" ? null : 3,
      background_autopilot: tier === "pro",
      briefing_calls: tier === "pro",
      docvault: tier === "pro",
      priority_updates: tier === "pro",
    },
  };
}

describe("plan copy", () => {
  it("prices the plan in rupiah for Indonesian", () => {
    const copy = planCopy("id");
    expect(copy.price).toBe("Rp 40.000");
    expect(copy.compareAt).toBe("Rp 99.000");
    expect(copy.period).toBe("/ bulan");
    expect(copy.badge).toBe("8 Axo Pass • Hemat 60%");
    expect(copy.pay).toBe("Bayar Rp 40.000 via Trakteer");
  });

  it("prices the plan in dollars for English", () => {
    const copy = planCopy("en");
    expect(copy.price).toBe("$2.99");
    expect(copy.compareAt).toBe("$6.99");
    expect(copy.period).toBe("/ month");
    expect(copy.badge).toBe("Save 57%");
  });

  it("lists the five Pro promises in both languages", () => {
    expect(planCopy("id").features).toHaveLength(5);
    expect(planCopy("en").features).toHaveLength(5);
    expect(planCopy("id").features[0]).toContain("Voice Call");
    expect(planCopy("en").features[0]).toContain("Voice Call");
  });
});

describe("language detection", () => {
  it("follows the browser tag", () => {
    const original = Object.getOwnPropertyDescriptor(globalThis, "navigator");
    Object.defineProperty(globalThis, "navigator", {
      value: { language: "id-ID", languages: ["id-ID", "en-US"] },
      configurable: true,
    });
    expect(detectLanguage()).toBe("id");
    Object.defineProperty(globalThis, "navigator", {
      value: { language: "en-GB", languages: ["en-GB"] },
      configurable: true,
    });
    expect(detectLanguage()).toBe("en");
    if (original) Object.defineProperty(globalThis, "navigator", original);
  });

  it("honours an explicit preference", () => {
    expect(resolveLanguage("id")).toBe("id");
    expect(resolveLanguage("en")).toBe("en");
  });
});

describe("device binding helpers", () => {
  it("shows the id the way it has to be pasted", () => {
    expect(formatDeviceId(" axo-8f92-31a4 ")).toBe("AXO-8F92-31A4");
  });

  it("formats the expiry in the active language", () => {
    const stamp = Date.UTC(2027, 0, 15, 12, 0, 0) / 1000;
    expect(formatExpiry(stamp, "id")).toMatch(/2027/);
    expect(formatExpiry(stamp, "en")).toMatch(/2027/);
  });
});

describe("update channels", () => {
  it("maps the tier to a channel", () => {
    expect(channelFor("pro")).toBe("pro");
    expect(channelFor("free")).toBe("free");
    expect(channelLabel("pro")).toBe("Pro Priority");
    expect(channelLabel("free")).toBe("Free Standard");
  });

  it("turns release notes into readable lines", () => {
    const notes = "# Axo 0.2.0\n\n- Faster voice calls\n* New updater\n\n";
    expect(changelogLines(notes)).toEqual([
      "Axo 0.2.0",
      "Faster voice calls",
      "New updater",
    ]);
  });
});

describe("status shape", () => {
  it("keeps the free allowance and drops it on pro", () => {
    expect(status("free").quotas.voice_calls_per_day).toBe(3);
    expect(status("pro").quotas.voice_calls_per_day).toBeNull();
    expect(status("pro").quotas.priority_updates).toBe(true);
  });
});
