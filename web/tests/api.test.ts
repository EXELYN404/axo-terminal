import { afterEach, describe, expect, it } from "vitest";
import { api, AxoApiError } from "../src/lib/api";

const original = globalThis.fetch;
afterEach(() => {
  globalThis.fetch = original;
});

describe("api client", () => {
  it("explains an unreachable engine instead of leaking a bare status", async () => {
    globalThis.fetch = (async () => new Response("", { status: 502 })) as typeof fetch;
    await expect(api.projects()).rejects.toThrow(/unreachable/);
  });

  it("reports a connection failure with status 0", async () => {
    globalThis.fetch = (async () => {
      throw new TypeError("Failed to fetch");
    }) as typeof fetch;
    await expect(api.health()).rejects.toMatchObject({ status: 0 });
  });

  it("surfaces a server-provided detail", async () => {
    globalThis.fetch = (async () =>
      new Response("no such project", { status: 400 })) as typeof fetch;
    const error = await api.projects().catch((caught) => caught);
    expect(error).toBeInstanceOf(AxoApiError);
    expect(error.message).toBe("no such project");
  });

  it("reads the JSON error body a handler sends", async () => {
    globalThis.fetch = (async () =>
      new Response(JSON.stringify({ error: "Free plan includes 3 voice calls a day" }), {
        status: 402,
      })) as typeof fetch;
    const error = await api.voiceSession().catch((caught) => caught);
    expect(error).toBeInstanceOf(AxoApiError);
    expect(error.status).toBe(402);
    expect(error.message).toBe("Free plan includes 3 voice calls a day");
  });

  it("returns the plan status the pill renders", async () => {
    globalThis.fetch = (async () =>
      new Response(
        JSON.stringify({
          tier: "pro",
          device_id: "AXO-8F92-31A4",
          order_id: "TRK-1",
          expires_at: 1800000000,
          days_remaining: 30,
          checkout_url: "https://trakteer.id/exelyn_books/tip?quantity=8",
          price: { amount_idr: 40000, unit_idr: 5000, units: 8, period_days: 30 },
          quotas: {
            voice_calls_per_day: null,
            voice_calls_today: 0,
            voice_calls_remaining: null,
            background_autopilot: true,
            briefing_calls: true,
            docvault: true,
            priority_updates: true,
          },
        }),
        { status: 200 },
      )) as typeof fetch;
    const status = await api.subscriptionStatus();
    expect(status.tier).toBe("pro");
    expect(status.quotas.voice_calls_per_day).toBeNull();
  });
});
