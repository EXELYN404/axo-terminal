/**
 * Where the Axo engine listens. The native shells start `axo-server` in-process
 * on the same loopback port `./dev-all.sh` uses, so a packaged window reaches
 * the engine directly. In a browser the UI stays on relative paths and the Vite
 * proxy forwards them, which keeps cookies, SSE and downloads same-origin.
 */
const ENGINE_PORT = 12000;

function inNativeShell(): boolean {
  if (typeof window === "undefined") return false;
  const internals = (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
  if (internals) return true;
  const { protocol, hostname } = window.location;
  return protocol === "tauri:" || hostname === "tauri.localhost";
}

export function engineBase(): string {
  const configured = import.meta.env.VITE_AXO_BACKEND;
  if (typeof configured === "string" && configured) return configured.replace(/\/$/, "");
  return inNativeShell() ? `http://127.0.0.1:${ENGINE_PORT}` : "";
}

export function engineUrl(path: string): string {
  if (/^(https?:|blob:|data:)/i.test(path)) return path;
  return `${engineBase()}${path.startsWith("/") ? path : `/${path}`}`;
}
