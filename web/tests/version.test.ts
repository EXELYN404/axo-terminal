import { describe, expect, it } from "vitest";
import { APP_VERSION, RELEASES_URL, checkForUpdate } from "../src/lib/version";

const fetcher = (payload: unknown, ok = true) =>
  (async () =>
    ({
      ok,
      json: async () => payload,
    }) as Response) as typeof fetch;

describe("release check", () => {
  it("uses the Axo GitHub releases feed", () => {
    expect(RELEASES_URL).toBe("https://github.com/EXELYN404/axo-muse/releases");
  });

  it("reports a newer release", async () => {
    const update = await checkForUpdate(fetcher({ tag_name: "v9.9.9", html_url: "x" }));
    expect(update).toEqual({ version: "9.9.9", url: "x" });
  });

  it("stays quiet for the current version", async () => {
    expect(await checkForUpdate(fetcher({ tag_name: `v${APP_VERSION}` }))).toBeNull();
  });

  it("is fail-silent when the network or the feed fails", async () => {
    expect(await checkForUpdate(fetcher({}, false))).toBeNull();
    expect(
      await checkForUpdate((async () => {
        throw new Error("offline");
      }) as typeof fetch),
    ).toBeNull();
  });
});
