import type {
  ActiveWeb,
  SubscriptionTier,
  UpdateCheck,
  UpdateChannel,
} from "../../shared/types";
import { api } from "./api";
import { engineBase, engineUrl } from "./engine";
import { APP_VERSION, checkForUpdate } from "./version";

export function channelFor(tier: SubscriptionTier): UpdateChannel {
  return tier === "pro" ? "pro" : "free";
}

export function channelLabel(channel: UpdateChannel): string {
  return channel === "pro" ? "Pro Priority" : "Free Standard";
}

/** Release notes arrive as Markdown; Settings only needs the readable lines. */
export function changelogLines(notes: string, limit = 5): string[] {
  return notes
    .split("\n")
    .map((line) => line.replace(/^[-*+#\s]+/, "").trim())
    .filter((line) => line.length > 0)
    .slice(0, limit);
}

/**
 * The engine owns the channel logic. When it is unreachable the browser falls
 * back to the public release feed so the banner still works in a plain tab.
 */
export async function checkUpdate(channel: UpdateChannel): Promise<UpdateCheck> {
  try {
    return await api.updateCheck(channel);
  } catch {
    const release = await checkForUpdate();
    return {
      current: APP_VERSION,
      channel,
      latest: release?.version ?? null,
      update_available: Boolean(release),
      release: release
        ? {
            version: release.version,
            tag: `v${release.version}`,
            notes: "",
            url: release.url,
            prerelease: false,
            published_at: null,
            assets: [],
          }
        : null,
      bundle: null,
      installed: null,
      silent: channel === "pro",
    };
  }
}

export async function applyUpdate(channel: UpdateChannel) {
  return api.updateApply(channel);
}

/** What the engine would serve right now: the staged bundle or nothing. */
export async function activeWeb(): Promise<ActiveWeb> {
  return api.updaterActive();
}

/** True when this document already came from the engine rather than the shell. */
export function servedByEngine(): boolean {
  const base = engineBase();
  // In a plain browser the Vite dev server owns the UI and proxies to the engine.
  if (!base) return true;
  try {
    return new URL(base).origin === window.location.origin;
  } catch {
    return false;
  }
}

/**
 * A reload only lands the update when the engine serves the UI. The shell's own
 * assets are baked into the installer, so point the webview at the engine once
 * the updater has a bundle to hand out.
 */
export async function reloadIntoUpdate(): Promise<void> {
  try {
    const active = await activeWeb();
    if (active.serving === "staged" && !servedByEngine()) {
      window.location.replace(engineUrl("/"));
      return;
    }
  } catch {
    /* engine unreachable: fall through to a plain reload */
  }
  window.location.reload();
}

/** Runs once at boot so a staged bundle is used from the next start onward. */
export async function followStagedBundle(): Promise<void> {
  if (servedByEngine()) return;
  try {
    const active = await activeWeb();
    if (active.serving === "staged") window.location.replace(engineUrl("/"));
  } catch {
    /* the engine is still warming up; the shell keeps its own assets */
  }
}
