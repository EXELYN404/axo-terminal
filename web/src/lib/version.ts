export const APP_VERSION =
  (import.meta.env.VITE_AXO_VERSION as string | undefined) ?? "0.1.0";

export const RELEASES_URL = "https://github.com/EXELYN404/axo-muse/releases";

export type ReleaseInfo = { version: string; url: string };

/**
 * Release checks stay silent on any failure: Axo must work offline, and a
 * missing network connection is not something the person needs to fix.
 */
export async function checkForUpdate(
  fetcher: typeof fetch = fetch,
): Promise<ReleaseInfo | null> {
  try {
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), 6000);
    const response = await fetcher(
      "https://api.github.com/repos/EXELYN404/axo-muse/releases/latest",
      {
        signal: controller.signal,
        headers: { accept: "application/vnd.github+json" },
      },
    );
    clearTimeout(timer);
    if (!response.ok) return null;
    const data = (await response.json()) as { tag_name?: string; html_url?: string };
    const version = (data.tag_name ?? "").replace(/^v/, "");
    if (!version || version === APP_VERSION) return null;
    return { version, url: data.html_url ?? RELEASES_URL };
  } catch {
    return null;
  }
}
