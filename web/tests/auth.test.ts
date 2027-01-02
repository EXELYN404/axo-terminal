import { afterEach, describe, expect, it } from "vitest";
import { api, AxoApiError } from "../src/lib/api";
import { authCopy } from "../src/lib/locale";

const original = globalThis.fetch;
afterEach(() => {
  globalThis.fetch = original;
});

function capture(payload: unknown, status = 200) {
  const calls: Array<{ url: string; body: unknown; method: string }> = [];
  globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
    calls.push({
      url: String(input),
      body: init?.body ? JSON.parse(String(init.body)) : null,
      method: init?.method ?? "GET",
    });
    return new Response(JSON.stringify(payload), {
      status,
      headers: { "content-type": "application/json" },
    });
  }) as typeof fetch;
  return calls;
}

describe("account api", () => {
  it("reads the session the engine reports", async () => {
    const calls = capture({
      authenticated: true,
      user: { name: "Rina", email: "rina@example.com" },
      devices: { active: 1, max: 2 },
      device_id: "AXO-1111-2222",
    });
    const me = await api.authMe();
    expect(calls[0]?.url).toMatch(/\/api\/auth\/me$/);
    expect(me.user?.email).toBe("rina@example.com");
    expect(me.devices).toEqual({ active: 1, max: 2 });
  });

  it("registers with the name, email and password the gate collected", async () => {
    const calls = capture({
      ok: true,
      authenticated: true,
      user: { name: "Rina", email: "rina@example.com" },
      devices: { active: 1, max: 2 },
      subscription: { tier: "free" },
      warning: null,
    });
    await api.authRegister("Rina", "rina@example.com", "rahasia123");
    expect(calls[0]?.url).toMatch(/\/api\/auth\/register$/);
    expect(calls[0]?.body).toEqual({
      name: "Rina",
      email: "rina@example.com",
      password: "rahasia123",
    });
  });

  it("asks for the oldest device to be replaced only when told to", async () => {
    const calls = capture({
      ok: true,
      authenticated: true,
      user: { name: "Rina", email: "rina@example.com" },
      devices: { active: 2, max: 2 },
      subscription: { tier: "pro" },
      warning: null,
    });
    await api.authLogin("rina@example.com", "rahasia123");
    await api.authLogin("rina@example.com", "rahasia123", true);
    expect(calls[0]?.body).toMatchObject({ replace_oldest_device: false });
    expect(calls[1]?.body).toMatchObject({ replace_oldest_device: true });
  });

  it("carries the device ceiling code so the gate can offer a replacement", async () => {
    capture(
      {
        error: "Axo Pro runs on 2 devices at once.",
        code: "DEVICE_LIMIT_REACHED",
        max_devices: 2,
      },
      409,
    );
    const error = await api
      .authLogin("rina@example.com", "rahasia123")
      .catch((caught) => caught);
    expect(error).toBeInstanceOf(AxoApiError);
    expect(error.status).toBe(409);
    expect(error.code).toBe("DEVICE_LIMIT_REACHED");
    expect(error.message).toMatch(/2 devices/);
  });

  it("posts a sign-out so the engine can drop the certificate", async () => {
    const calls = capture({ ok: true, authenticated: false });
    await api.authLogout();
    expect(calls[0]?.url).toMatch(/\/api\/auth\/logout$/);
    expect(calls[0]?.method).toBe("POST");
  });
});

describe("account copy", () => {
  it("names the two-device ceiling in both languages", () => {
    expect(authCopy("id").deviceLimitTitle).toContain("2 perangkat");
    expect(authCopy("en").deviceLimitTitle).toContain("Two active devices");
    expect(authCopy("id").devices(2, 2)).toBe("2/2 Perangkat");
    expect(authCopy("en").devices(1, 2)).toBe("1/2 devices");
  });

  it("never leaks Indonesian into the English gate", () => {
    const english = authCopy("en");
    const values = Object.values(english).filter(
      (value): value is string => typeof value === "string",
    );
    expect(values.some((value) => /Masuk|Daftar|Kata Sandi/.test(value))).toBe(false);
  });
});
