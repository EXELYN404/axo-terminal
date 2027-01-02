/**
 * Smart address handling for the Browser tab. Mirrors the intent of the Rust
 * engine's URL normalizer, with two additions the UI needs: a bare word such
 * as `github` becomes `https://github.com`, and a query with spaces goes to
 * DuckDuckGo.
 */
export function normalizeAddress(raw: string): string {
  const value = raw.trim();
  if (!value) return "";
  if (/^(https?|file|about):\/\//i.test(value) || /^about:/i.test(value)) return value;
  if (/^[a-z][a-z0-9+.-]*:\/\//i.test(value)) return value;
  if (/\s/.test(value)) {
    return `https://duckduckgo.com/?q=${encodeURIComponent(value)}`;
  }
  if (/^localhost(:\d+)?(\/.*)?$/i.test(value)) return `http://${value}`;
  if (/^\d{1,3}(\.\d{1,3}){3}(:\d+)?(\/.*)?$/.test(value)) return `http://${value}`;
  const host = value.replace(/^\/+/, "");
  // A single word without a dot: treat it as a .com host.
  if (!host.includes(".") && !host.includes(":")) return `https://${host}.com`;
  return `https://${host}`;
}

/** True when Chromium landed on its internal error page. */
export function isBrowserErrorUrl(url: string): boolean {
  return /^chrome-error:\/\//i.test(url) || /chromewebdata/i.test(url);
}

/** True when a browser session shows an unreachable page. */
export function isUnreachable(session: { url?: string; title?: string } | null): boolean {
  if (!session) return false;
  return isBrowserErrorUrl(session.url ?? "") || /^chrome-error/i.test(session.title ?? "");
}
