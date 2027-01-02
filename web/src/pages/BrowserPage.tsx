import {
  ArrowLeft,
  ArrowRight,
  Globe2,
  Lock,
  MessageSquareQuote,
  RotateCw,
  WifiOff,
  X,
} from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import type { BrowserEngineStatus, BrowserSession } from "../../shared/types";
import { api } from "../lib/api";
import { isUnreachable, normalizeAddress } from "../lib/browser";

const VIEWPORT = { width: 720, height: 1040 };

export function BrowserPage({ onUseInChat }: { onUseInChat: (text: string) => void }) {
  const [session, setSession] = useState<BrowserSession | null>(null);
  const [address, setAddress] = useState("https://example.com");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [unreachable, setUnreachable] = useState(false);
  const [using, setUsing] = useState(false);
  const [engine, setEngine] = useState<BrowserEngineStatus | null>(null);
  const [webSrc, setWebSrc] = useState("https://example.com");
  const [webHistory, setWebHistory] = useState<string[]>(["https://example.com"]);
  const [webIndex, setWebIndex] = useState(0);
  const [reloadKey, setReloadKey] = useState(0);
  const frameRef = useRef<HTMLDivElement>(null);
  const typed = useRef("https://example.com");

  useEffect(() => {
    let alive = true;
    api
      .browserStatus()
      .then((status) => {
        if (alive) setEngine(status);
      })
      .catch(() => {
        // The badge is decoration; an unreachable engine shows its own error.
      });
    return () => {
      alive = false;
    };
  }, []);

  const refresh = useCallback(async (id: string) => {
    try {
      const next = await api.browserFrame(id, VIEWPORT.width, VIEWPORT.height);
      setSession(next);
      if (isUnreachable(next)) {
        setUnreachable(true);
      } else {
        setUnreachable(false);
        setAddress(next.url);
        setError(null);
      }
    } catch (caught) {
      setError((caught as Error).message);
    }
  }, []);

  const openUrl = useCallback(
    async (raw: string) => {
      const target = normalizeAddress(raw);
      if (!target) return;
      typed.current = raw.trim();
      setBusy(true);
      setError(null);
      setUnreachable(false);
      try {
        // One persistent browser process: an open page navigates in place.
        const opened = session
          ? await api.browserInteract(session.id, { action: "navigate", url: target })
          : await api.browserOpen(target);
        setSession(opened);
        if (isUnreachable(opened)) {
          // Keep what the person typed in the address bar.
          setUnreachable(true);
        } else {
          setAddress(opened.url || target);
          if (!session || !opened.frame) void refresh(opened.id);
        }
      } catch (caught) {
        setError((caught as Error).message);
      } finally {
        setBusy(false);
      }
    },
    [refresh, session],
  );

  useEffect(() => {
    const id = session?.id;
    if (!id) return;
    const timer = window.setInterval(() => void refresh(id), 15000);
    return () => window.clearInterval(timer);
  }, [session?.id, refresh]);

  const interact = useCallback(
    async (payload: Parameters<typeof api.browserInteract>[1]) => {
      if (!session) return;
      setBusy(true);
      try {
        const next = await api.browserInteract(session.id, payload);
        setSession(next);
        if (isUnreachable(next)) {
          setUnreachable(true);
        } else {
          setUnreachable(false);
          setAddress(next.url);
          setError(null);
        }
      } catch (caught) {
        setError((caught as Error).message);
      } finally {
        setBusy(false);
      }
    },
    [session],
  );

  // Wheel and trackpad scrolling go to the real page, like a desktop browser.
  useEffect(() => {
    const node = frameRef.current;
    if (!node || !session || unreachable) return;
    let pending = 0;
    let timer = 0;
    const onWheel = (event: WheelEvent) => {
      if (!frameRef.current) return;
      event.preventDefault();
      const rect = frameRef.current.getBoundingClientRect();
      const scale = session.height / Math.max(rect.height, 1);
      pending += event.deltaY * scale;
      window.clearTimeout(timer);
      timer = window.setTimeout(() => {
        const deltaY = pending;
        pending = 0;
        if (Math.abs(deltaY) > 1) void interact({ action: "scroll", deltaY });
      }, 90);
    };
    node.addEventListener("wheel", onWheel, { passive: false });
    return () => {
      node.removeEventListener("wheel", onWheel);
      window.clearTimeout(timer);
    };
  }, [interact, session, unreachable]);

  const usePage = useCallback(async () => {
    if (!session || using) return;
    setUsing(true);
    const fallback = `Use this page in your answer: ${session.title ? `${session.title} — ` : ""}${session.url}`;
    try {
      const page = await api.browserText(session.id);
      // Keep the seeded turn compact so keyless providers do not reject it.
      const text = page.text.trim().slice(0, 2_500);
      onUseInChat(
        text
          ? `Use this page in your answer: ${page.title ? `${page.title} — ` : ""}${page.url}\n\nPage text:\n${text}`
          : fallback,
      );
    } catch {
      onUseInChat(fallback);
    } finally {
      setUsing(false);
    }
  }, [onUseInChat, session, using]);

  const navigateWeb = useCallback(
    (raw: string) => {
      const target = normalizeAddress(raw);
      if (!target) return;
      setAddress(target);
      setWebSrc(target);
      setWebHistory((prev) => {
        const trimmed = prev.slice(0, webIndex + 1);
        trimmed.push(target);
        return trimmed;
      });
      setWebIndex((i) => i + 1);
    },
    [webIndex],
  );

  const backWeb = useCallback(() => {
    if (webIndex <= 0) return;
    const next = webIndex - 1;
    setWebIndex(next);
    setWebSrc(webHistory[next]);
    setAddress(webHistory[next]);
  }, [webIndex, webHistory]);

  const forwardWeb = useCallback(() => {
    if (webIndex >= webHistory.length - 1) return;
    const next = webIndex + 1;
    setWebIndex(next);
    setWebSrc(webHistory[next]);
    setAddress(webHistory[next]);
  }, [webIndex, webHistory]);

  const reloadWeb = useCallback(() => setReloadKey((k) => k + 1), []);

  const useWebPage = useCallback(async () => {
    if (using) return;
    setUsing(true);
    try {
      const page = await api.browserFetch(webSrc);
      const text = page.text.trim().slice(0, 2_500);
      onUseInChat(
        text
          ? `Use this page in your answer: ${page.title ? `${page.title} — ` : ""}${page.url}\n\nPage text:\n${text}`
          : `Use this page in your answer: ${webSrc}`,
      );
    } catch {
      onUseInChat(`Use this page in your answer: ${webSrc}`);
    } finally {
      setUsing(false);
    }
  }, [onUseInChat, using, webSrc]);

  const retry = useCallback(() => {
    const target = typed.current || address;
    if (session) void interact({ action: "navigate", url: normalizeAddress(target) });
    else void openUrl(target);
  }, [address, interact, openUrl, session]);

  const onClickFrame = (event: React.MouseEvent<HTMLDivElement>) => {
    if (!session || !frameRef.current) return;
    const rect = frameRef.current.getBoundingClientRect();
    const x = Math.round(((event.clientX - rect.left) / rect.width) * session.width);
    const y = Math.round(((event.clientY - rect.top) / rect.height) * session.height);
    void interact({ action: "click", x, y });
  };

  const onKeyDown = (event: React.KeyboardEvent<HTMLDivElement>) => {
    if (!session) return;
    if (event.key === "Enter" || event.key === "Backspace" || event.key === "Tab") {
      event.preventDefault();
      void interact({ action: "key", key: event.key });
      return;
    }
    if (event.key.length === 1 && !event.metaKey && !event.ctrlKey) {
      void interact({ action: "type", text: event.key });
    }
  };

  if (engine && !(engine.available?.length)) {
    return (
      <section className="axo-browser">
        <div className="axo-page-head axo-browser-heading">
          <div>
            <h1>Browser</h1>
            <p className="axo-muted">
              Browsing with the built-in web view engine.
            </p>
          </div>
          <span className="axo-engine-badge" data-engine="webview" data-stealth="false" title="Profile: built-in WebView">
            <Lock size={12} strokeWidth={2.2} />
            Engine: WebView
          </span>
        </div>

        <div className="axo-browser-bar">
          <button
            type="button"
            className="axo-icon-btn"
            aria-label="Back"
            disabled={webIndex <= 0}
            onClick={backWeb}
          >
            <ArrowLeft size={17} strokeWidth={1.9} />
          </button>
          <button
            type="button"
            className="axo-icon-btn"
            aria-label="Forward"
            disabled={webIndex >= webHistory.length - 1}
            onClick={forwardWeb}
          >
            <ArrowRight size={17} strokeWidth={1.9} />
          </button>
          <button
            type="button"
            className="axo-icon-btn"
            aria-label="Reload"
            onClick={reloadWeb}
          >
            <RotateCw size={15} strokeWidth={1.9} />
          </button>
          <form
            className="axo-address"
            onSubmit={(event) => {
              event.preventDefault();
              navigateWeb(address);
            }}
          >
            <Lock size={12} strokeWidth={2} className="axo-address-lock" />
            <input
              value={address}
              aria-label="Address"
              spellCheck={false}
              onChange={(event) => setAddress(event.target.value)}
              onFocus={(event) => event.target.select()}
            />
          </form>
          <button
            type="button"
            className="axo-btn axo-btn-primary"
            onClick={() => navigateWeb(address)}
          >
            Go
          </button>
        </div>

        <div className="axo-browser-viewport">
          <iframe
            key={reloadKey}
            src={webSrc}
            title="Browser"
            style={{ width: "100%", height: "60vh", border: 0, borderRadius: 12 }}
            sandbox="allow-scripts allow-same-origin allow-forms allow-popups"
          />
          <div className="axo-browser-caption">
            <span className="axo-browser-title">{webSrc}</span>
            <button
              type="button"
              className="axo-use-page"
              disabled={using}
              onClick={() => void useWebPage()}
            >
              <MessageSquareQuote size={14} strokeWidth={1.9} />
              {using ? "Reading page…" : "Use This Page in Chat"}
            </button>
          </div>
        </div>
      </section>
    );
  }

  return (
    <section className="axo-browser">
      <div className="axo-page-head axo-browser-heading">
        <div>
          <h1>Browser</h1>
          <p>Browse the web with Axo.</p>
        </div>
        <span
          className="axo-engine-badge"
          data-engine={engine?.engine ?? (engine ? "none" : "unknown")}
          data-stealth={engine?.stealth ? "true" : "false"}
          title={
            engine
              ? `Profile: ${engine.profile}`
              : "Asking the engine which renderer it uses"
          }
        >
          <Lock size={12} strokeWidth={2.2} />
          Engine: {engine ? engine.label : "…"}
        </span>
      </div>

      <div className="axo-browser-bar">
        <button
          type="button"
          className="axo-icon-btn"
          aria-label="Back"
          disabled={!session?.can_back}
          onClick={() => void interact({ action: "navigate", url: "__back__" })}
        >
          <ArrowLeft size={17} strokeWidth={1.9} />
        </button>
        <button
          type="button"
          className="axo-icon-btn"
          aria-label="Forward"
          disabled={!session?.can_forward}
          onClick={() => void interact({ action: "navigate", url: "__forward__" })}
        >
          <ArrowRight size={17} strokeWidth={1.9} />
        </button>
        <button
          type="button"
          className="axo-icon-btn"
          aria-label="Reload"
          disabled={!session}
          onClick={() => void interact({ action: "navigate", url: "__reload__" })}
        >
          <RotateCw size={15} strokeWidth={1.9} />
        </button>
        <form
          className="axo-address"
          onSubmit={(event) => {
            event.preventDefault();
            void openUrl(address);
          }}
        >
          <Lock size={12} strokeWidth={2} className="axo-address-lock" />
          <input
            value={address}
            aria-label="Address"
            spellCheck={false}
            onChange={(event) => setAddress(event.target.value)}
            onFocus={(event) => event.target.select()}
          />
        </form>
        <button
          type="button"
          className="axo-icon-btn"
          aria-label="Close page"
          onClick={() => {
            if (session) void api.browserClose(session.id);
            setSession(null);
            setUnreachable(false);
            setError(null);
          }}
        >
          <X size={16} strokeWidth={1.9} />
        </button>
      </div>

      <div className="axo-browser-viewport">
        {session ? (
          unreachable ? (
            <div className="axo-browser-error-card" role="alert">
              <span className="axo-browser-error-icon">
                <WifiOff size={22} strokeWidth={1.7} />
              </span>
              <strong>Page unreachable</strong>
              <p>
                Axo could not load <code>{typed.current || address}</code>. Check the address
                or your connection, then try again.
              </p>
              <button
                type="button"
                className="axo-btn axo-btn-primary"
                disabled={busy}
                onClick={() => retry()}
              >
                Try again
              </button>
            </div>
          ) : (
            <>
              <div
                className="axo-browser-frame"
                ref={frameRef}
                role="application"
                tabIndex={0}
                aria-label={`Live page: ${session.title || session.url}`}
                onClick={onClickFrame}
                onKeyDown={onKeyDown}
                data-busy={busy}
                style={{
                  aspectRatio: `${session.width || VIEWPORT.width} / ${session.height || VIEWPORT.height}`,
                  maxHeight: "58vh",
                }}
              >
                {session.frame ? (
                  <img src={session.frame} alt={session.title || session.url} />
                ) : (
                  <span className="axo-browser-placeholder">
                    <Globe2 size={22} strokeWidth={1.6} />
                    Rendering…
                  </span>
                )}
              </div>
              <div className="axo-browser-caption">
                <span className="axo-browser-title">{session.title || "Untitled page"}</span>
                <button
                  type="button"
                  className="axo-use-page"
                  disabled={using}
                  onClick={() => void usePage()}
                >
                  <MessageSquareQuote size={14} strokeWidth={1.9} />
                  {using ? "Reading page…" : "Use This Page in Chat"}
                </button>
                {session?.frame ? (
                  <button
                    type="button"
                    className="axo-use-page"
                    onClick={() => {
                      const a = document.createElement("a");
                      a.href = session.frame as string;
                      a.download = `screenshot-${Date.now()}.png`;
                      a.click();
                    }}
                  >
                    Save screenshot
                  </button>
                ) : null}
              </div>
            </>
          )
        ) : (
          <div className="axo-browser-empty">
            <Globe2 size={28} strokeWidth={1.5} />
            <strong>Nothing open yet</strong>
            <p>
              Type an address above and press Enter. A single word such as <code>github</code>{" "}
              opens its .com site; a phrase searches the web.
            </p>
            <button
              type="button"
              className="axo-btn axo-btn-primary"
              disabled={busy}
              onClick={() => void openUrl(address)}
            >
              Open example.com
            </button>
          </div>
        )}
        {error ? <p className="axo-browser-error">{error}</p> : null}
      </div>
    </section>
  );
}
