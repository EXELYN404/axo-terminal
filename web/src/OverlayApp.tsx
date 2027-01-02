import { useEffect, useRef } from "react";
import { CompanionAvatar } from "./components/Mascot";
import { applyPresence, axoPresence, usePresence, type Presence } from "./lib/presence";

// The floating overlay: the plush companion at work with a live progress
// capsule. It runs in the desktop always-on-top window, the Android overlay
// WebView, and a plain browser tab (synced by BroadcastChannel).
export default function OverlayApp() {
  const presence = usePresence();
  const working = presence.state !== "idle";
  const label = presence.label || (working ? "Working on it…" : "");
  const drag = useRef<{
    x: number;
    y: number;
    lastX: number;
    lastY: number;
    moved: boolean;
  } | null>(null);

  useEffect(() => {
    const apply = (next: Partial<Presence>) => applyPresence(next);
    window.__axoOverlayUpdate = apply;
    const onPresence = (event: Event) => {
      const detail = (event as CustomEvent<Partial<Presence>>).detail;
      if (detail) apply(detail);
    };
    window.addEventListener("axo-presence", onPresence);
    const bridge = window.AxoOverlay;
    if (bridge?.getPresence) {
      try {
        apply(JSON.parse(bridge.getPresence()) as Partial<Presence>);
      } catch {
        // Ignore a malformed native snapshot.
      }
    }
    const invoke = window.__TAURI_INTERNALS__?.invoke;
    if (invoke) {
      void invoke("axo_get_presence")
        .then((value) => {
          if (value && typeof value === "object") apply(value as Partial<Presence>);
        })
        .catch(() => undefined);
    }
    return () => {
      if (window.__axoOverlayUpdate === apply) delete window.__axoOverlayUpdate;
      window.removeEventListener("axo-presence", onPresence);
    };
  }, []);

  useEffect(() => {
    document.documentElement.dataset.theme = presence.theme;
  }, [presence.theme]);

  return (
    <div
      className={`axo-overlay${working ? " working" : ""}`}
      data-state={presence.state}
      data-attention={presence.attention ? "true" : undefined}
      onPointerDown={(event) => {
        if (event.pointerType === "mouse" && event.button !== 0) return;
        drag.current = {
          x: event.clientX,
          y: event.clientY,
          lastX: event.clientX,
          lastY: event.clientY,
          moved: false,
        };
        event.currentTarget.setPointerCapture(event.pointerId);
      }}
      onPointerMove={(event) => {
        const state = drag.current;
        if (!state) return;
        const dx = event.clientX - state.x;
        const dy = event.clientY - state.y;
        if (!state.moved && Math.hypot(dx, dy) < 6) return;
        if (!state.moved) {
          state.moved = true;
          if (!window.AxoOverlay) {
            void window.__TAURI_INTERNALS__?.invoke?.("axo_overlay_drag").catch(() => undefined);
          }
        }
        if (window.AxoOverlay?.dragBy) {
          window.AxoOverlay.dragBy(event.clientX - state.lastX, event.clientY - state.lastY);
        }
        state.lastX = event.clientX;
        state.lastY = event.clientY;
      }}
      onPointerUp={(event) => {
        const state = drag.current;
        drag.current = null;
        if (!state) return;
        if (state.moved) {
          window.AxoOverlay?.savePosition?.();
        } else {
          event.preventDefault();
          axoPresence.openChat();
        }
      }}
      onPointerCancel={() => {
        drag.current = null;
      }}
    >
      <span className="axo-overlay-mascot" aria-hidden="true">
        <CompanionAvatar alive working={working} />
      </span>
      <div className="axo-overlay-bubble" role="status" aria-live="polite">
        <strong>AXO AGENT</strong>
        {working ? (
          <span key={label} className={`axo-overlay-step${presence.attention ? " attention" : ""}`}>
            {label}
          </span>
        ) : (
          <span className="axo-overlay-step idle">Tap to chat</span>
        )}
      </div>
    </div>
  );
}
