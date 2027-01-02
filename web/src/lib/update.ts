/**
 * Self-update without leaving the app.
 *
 * The release workflow publishes `version.json` next to the APK. GitHub sends no
 * CORS headers on release assets, so the engine proxies it at `/api/update` and
 * this module only compares two integers and hands the APK URL to the Android
 * bridge, which streams it and launches the installer. In a plain browser there
 * is no bridge, so the sheet offers the download link instead.
 */

/** Android builds roll into one prerelease, so this URL never moves. */
export const VERSION_URL =
  import.meta.env.VITE_AXO_VERSION_URL ?? "/api/update";

export type ReleaseInfo = {
  versionName: string;
  versionCode: number;
  changelog: string;
  apk_url: string;
  size_bytes: number;
  sha256?: string;
  published_at?: string;
};

export type UpdateProgress = {
  phase: "download" | "install" | "done" | "error";
  percent: number;
  message?: string;
};

type NativeBridge = {
  appVersion?: () => string;
  installUpdate?: (url: string, versionName: string) => string;
  canInstallPackages?: () => string;
  openInstallSettings?: () => void;
};

declare global {
  interface Window {
    AxoNative?: NativeBridge;
    __axoUpdate?: (payload: UpdateProgress) => void;
  }
}

export function nativeBridge(): NativeBridge | null {
  return typeof window !== "undefined" ? (window.AxoNative ?? null) : null;
}

/** The installed build, or null when this is the browser shell. */
export function installedVersion(): { name: string; code: number } | null {
  const raw = nativeBridge()?.appVersion?.();
  if (!raw) return null;
  try {
    const parsed = JSON.parse(raw) as { name?: string; code?: number };
    if (!parsed.name) return null;
    return { name: parsed.name, code: Number(parsed.code ?? 0) };
  } catch {
    return null;
  }
}

export function canInstall(): boolean {
  return nativeBridge()?.canInstallPackages?.() === "true";
}

export function openInstallSettings() {
  nativeBridge()?.openInstallSettings?.();
}

/** Fetch the published metadata. Cached for a minute so a relaunch is cheap. */
let cached: { at: number; value: ReleaseInfo | null } | null = null;

export async function fetchRelease(force = false): Promise<ReleaseInfo | null> {
  if (!force && cached && Date.now() - cached.at < 60_000) return cached.value;
  try {
    const response = await fetch(VERSION_URL, { cache: "no-store" });
    if (!response.ok) throw new Error(`HTTP ${response.status}`);
    const data = (await response.json()) as ReleaseInfo;
    if (!data.versionCode || !data.apk_url) throw new Error("metadata tidak lengkap");
    cached = { at: Date.now(), value: data };
    return data;
  } catch {
    cached = { at: Date.now(), value: null };
    return null;
  }
}

export type UpdateCheck = {
  current: string;
  latest: ReleaseInfo;
  available: boolean;
};

/** Compare the installed build with the published one. */
export async function checkForUpdate(): Promise<UpdateCheck | null> {
  const release = await fetchRelease();
  if (!release) return null;
  const installed = installedVersion();
  // In a browser there is nothing to overwrite: treat the published build as
  // the current one unless it is clearly newer than the bundled shell.
  const currentCode = installed?.code ?? 0;
  return {
    current: installed?.name ?? "web",
    latest: release,
    available: installed ? release.versionCode > currentCode : false,
  };
}

/**
 * Hand the APK to the native downloader. Progress arrives through
 * `window.__axoUpdate`, which the sheet subscribes to.
 */
export function startInstall(release: ReleaseInfo, onProgress: (progress: UpdateProgress) => void): boolean {
  const bridge = nativeBridge();
  if (!bridge?.installUpdate) return false;
  window.__axoUpdate = onProgress;
  const result = bridge.installUpdate(release.apk_url, release.versionName);
  if (result !== "started") {
    onProgress({ phase: "error", percent: 0, message: result });
    return false;
  }
  return true;
}

export function formatBytes(bytes: number): string {
  if (!bytes) return "—";
  if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}
