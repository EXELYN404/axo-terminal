import { useSyncExternalStore } from "react";
import type { ModeId } from "../../shared/types";
import type { PresenceState } from "../../shared/companion-activity";

// The live companion presence shared by the app, the floating overlay page and
// the native shell (Android overlay service / desktop always-on-top window).
export type Presence = {
  state: PresenceState;
  label: string;
  mode: ModeId;
  attention: boolean;
  enabled: boolean;
  theme: "dark" | "light";
};

const STORAGE_KEY = "axo.presence.v1";
const CHANNEL_NAME = "axo-presence";

const IDLE: Presence = {
  state: "idle",
  label: "",
  mode: "chat",
  attention: false,
  enabled: true,
  theme: "light",
};

type TauriInternals = {
  invoke?: (command: string, args?: Record<string, unknown>) => Promise<unknown>;
};

type AndroidBridge = {
  dragBy?: (dx: number, dy: number) => void;
  savePosition?: () => void;
  openChat?: () => void;
  getPresence?: () => string;
};

declare global {
  interface Window {
    __TAURI_INTERNALS__?: TauriInternals;
    __axoOverlayUpdate?: (presence: Partial<Presence>) => void;
    AxoOverlay?: AndroidBridge;
    axoPresence?: typeof axoPresence;
    axoProgress?: typeof axoProgress;
    axoState?: typeof axoState;
  }
}

function readStored(): Presence {
  if (typeof window === "undefined") return { ...IDLE };
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (raw) {
      const parsed = JSON.parse(raw) as Partial<Presence>;
      return { ...IDLE, ...parsed, enabled: true };
    }
  } catch {
    // Storage can be unavailable in a locked-down webview.
  }
  return {
    ...IDLE,
    theme: document.documentElement.dataset.theme === "dark" ? "dark" : "light",
  };
}

const listeners = new Set<() => void>();
let current: Presence = readStored();
let channel: BroadcastChannel | null = null;
try {
  if (typeof BroadcastChannel !== "undefined") channel = new BroadcastChannel(CHANNEL_NAME);
} catch {
  channel = null;
}

function notify() {
  listeners.forEach((listener) => listener());
}

function invokeNative(command: string, args?: Record<string, unknown>) {
  if (typeof window === "undefined") return;
  const invoke = window.__TAURI_INTERNALS__?.invoke;
  if (!invoke) return;
  void invoke(command, args).catch(() => undefined);
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

function commit(next: Partial<Presence>, share = true) {
  current = { ...current, ...next };
  if (typeof window !== "undefined") {
    try {
      window.localStorage.setItem(STORAGE_KEY, JSON.stringify(current));
    } catch {
      // Ignore storage failures; the in-memory state still drives the UI.
    }
    if (share) window.dispatchEvent(new CustomEvent("axo-presence", { detail: current }));
  }
  notify();
  if (share) {
    channel?.postMessage(current);
    invokeNative("axo_presence", { presence: current });
  }
}

channel?.addEventListener("message", (event: MessageEvent) => {
  const data = event.data as Partial<Presence> | null;
  if (!data || typeof data !== "object") return;
  current = { ...current, ...data };
  notify();
});

// Apply state pushed by the native shell or another window without echoing it
// back to the native bridge.
export function applyPresence(next: Partial<Presence>) {
  commit(next, false);
}

export function usePresence(): Presence {
  return useSyncExternalStore(
    subscribe,
    () => current,
    () => current,
  );
}

// Native bridge (web -> Tauri command / Android overlay service). The three
// entry points mirror the native channel names: axoPresence, axoProgress and
// axoState.
export const axoPresence = {
  working(mode: ModeId, label: string, state: PresenceState = "working", attention = false) {
    commit({ state, label, mode, attention, enabled: true });
  },
  attention(mode: ModeId, label: string) {
    commit({ state: "attention", label, mode, attention: true, enabled: true });
  },
  idle() {
    if (current.state === "idle" && !current.label && !current.attention) return;
    commit({ state: "idle", label: "", attention: false });
  },
  reset() {
    commit({ state: "idle", label: "", attention: false, mode: "chat", enabled: true });
  },
  setEnabled(enabled: boolean) {
    commit({ enabled });
  },
  setTheme(theme: "dark" | "light") {
    if (current.theme !== theme) commit({ theme });
  },
  openChat() {
    if (typeof window === "undefined") return;
    window.AxoOverlay?.openChat?.();
    invokeNative("axo_open_chat");
  },
};

/** Read one queued Android overlay action (chat, call, goals, clipboard). */
export async function consumeOverlayAction(): Promise<string | null> {
  if (typeof window === "undefined") return null;
  const invoke = window.__TAURI_INTERNALS__?.invoke;
  if (!invoke) return null;
  try {
    // Tauri commands resolve with a JSObject; keep accepting a bare string so
    // an older shell binary still works after a web-bundle update.
    const result = await invoke("plugin:axo-overlay|axoTakeAction");
    if (typeof result === "string") return result || null;
    if (result && typeof result === "object") {
      const action = (result as { action?: unknown }).action;
      return typeof action === "string" && action ? action : null;
    }
    return null;
  } catch {
    return null;
  }
}

export const axoProgress = {
  report(label: string, mode?: ModeId) {
    commit({
      state: current.state === "idle" ? "working" : current.state,
      label,
      ...(mode ? { mode } : {}),
      attention: false,
    });
  },
};

export const axoState = {
  set(state: PresenceState, label?: string) {
    commit({
      state,
      ...(label !== undefined ? { label } : {}),
      attention: state === "attention",
    });
  },
};

if (typeof window !== "undefined") {
  window.axoPresence = axoPresence;
  window.axoProgress = axoProgress;
  window.axoState = axoState;
}
