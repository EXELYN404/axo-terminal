import { PanelRight } from "lucide-react";
import { Suspense, lazy, useCallback, useEffect, useState } from "react";
import type { ModeId, Session } from "../shared/types";
import { BottomNav, TABS, type TabId } from "./components/BottomNav";
import { HistoryDrawer } from "./components/HistoryDrawer";
import { LivePreview } from "./components/LivePreview";
import { api, type PreviewFile } from "./lib/api";
import { CompanionAvatar } from "./components/Mascot";
import { AuthGateScreen } from "./components/AuthGateScreen";
import { useAuth } from "./lib/auth";
import { deleteSession, listSessions } from "./lib/history";
import { resolveLanguage, uiCopy } from "./lib/locale";
import { axoPresence, consumeOverlayAction, usePresence } from "./lib/presence";
import { applyMascotMotion, applyTheme, readSettings, writeSettings, type Settings } from "./lib/settings";
import { ChatPage } from "./pages/ChatPage";
import { UpdateSheet } from "./components/UpdateSheet";
import { checkForUpdate, type ReleaseInfo } from "./lib/update";

// Secondary tabs load on demand so the first chat paint carries less JS.
const SkillsPage = lazy(() => import("./pages/SkillsPage").then((m) => ({ default: m.SkillsPage })));
const MemoryPage = lazy(() => import("./pages/MemoryPage").then((m) => ({ default: m.MemoryPage })));
const WorkspacePage = lazy(() =>
  import("./pages/WorkspacePage").then((m) => ({ default: m.WorkspacePage })),
);
const CronPage = lazy(() => import("./pages/CronPage").then((m) => ({ default: m.CronPage })));
const SettingsPage = lazy(() =>
  import("./pages/SettingsPage").then((m) => ({ default: m.SettingsPage })),
);

function readRoute(): TabId {
  const hash = window.location.hash.replace(/^#\/?/, "");
  return TABS.some((tab) => tab.id === hash) ? (hash as TabId) : "chat";
}

export default function App() {
  const [settings, setSettings] = useState<Settings>(() => readSettings());
  const [tab, setTab] = useState<TabId>(() => readRoute());
  const [mode] = useState<ModeId>("chat");
  const [sessions, setSessions] = useState<Session[]>([]);
  const [drawer, setDrawer] = useState(false);
  const [sessionId, setSessionId] = useState<string | null>(null);
  const [chatKey, setChatKey] = useState(0);
  const [seed, setSeed] = useState<string | null>(null);
  const [chatEmpty, setChatEmpty] = useState(true);
  const [previewFiles, setPreviewFiles] = useState<PreviewFile[]>([]);
  const [previewOpen, setPreviewOpen] = useState(false);
  const [previewPath, setPreviewPath] = useState<string | null>(null);
  const presence = usePresence();
  const auth = useAuth();
  const [update, setUpdate] = useState<{ release: ReleaseInfo; current: string } | null>(null);
  const [updateOpen, setUpdateOpen] = useState(false);
  const language = resolveLanguage(settings.language);
  const ui = uiCopy(language);

  const refreshSessions = useCallback(async () => {
    setSessions(await listSessions());
  }, []);

  useEffect(() => {
    void refreshSessions();
  }, [refreshSessions]);

  // One release check per launch: the prompt should not reappear mid-session.
  useEffect(() => {
    let alive = true;
    void checkForUpdate().then((result) => {
      if (!alive || !result?.available) return;
      setUpdate({ release: result.latest, current: result.current });
      setUpdateOpen(true);
    });
    return () => {
      alive = false;
    };
  }, []);

  // What the chat can show in Live Preview: pages the agent wrote, newest first.
  const refreshPreview = useCallback(async () => {
    try {
      const listing = await api.preview();
      setPreviewFiles(listing.files);
      setPreviewPath((current) =>
        current && listing.files.some((file) => file.path === current)
          ? current
          : (listing.files[0]?.path ?? null),
      );
    } catch {
      /* the engine may still be starting; the next turn retries */
    }
  }, []);

  useEffect(() => {
    if (tab !== "chat") return;
    void refreshPreview();
  }, [tab, refreshPreview]);

  useEffect(() => {
    applyTheme(settings.theme);
    writeSettings(settings);
  }, [settings.theme, settings]);

  useEffect(() => {
    axoPresence.setTheme(settings.theme);
  }, [settings.theme]);

  useEffect(() => {
    applyMascotMotion(settings.mascotMotion);
  }, [settings.mascotMotion]);

  useEffect(() => {
    axoPresence.reset();
  }, []);

  useEffect(() => {
    const onHashChange = () => setTab(readRoute());
    window.addEventListener("hashchange", onHashChange);
    return () => window.removeEventListener("hashchange", onHashChange);
  }, []);

  const go = useCallback((next: TabId) => {
    setTab(next);
    window.history.replaceState(null, "", next === "chat" ? "#" : `#${next}`);
  }, []);

  useEffect(() => {
    const onOpenChat = () => {
      setDrawer(false);
      go("chat");
    };
    window.addEventListener("axo-open-chat", onOpenChat);
    return () => window.removeEventListener("axo-open-chat", onOpenChat);
  }, [go]);

  // The Android overlay menu delivers one action through the native bridge.
  useEffect(() => {
    const take = () => {
      void consumeOverlayAction().then((action) => {
        if (action === "chat") go("chat");
        else if (action === "goals") go("cron");
      });
    };
    take();
    const onVisible = () => {
      if (document.visibilityState === "visible") take();
    };
    document.addEventListener("visibilitychange", onVisible);
    window.addEventListener("focus", take);
    return () => {
      document.removeEventListener("visibilitychange", onVisible);
      window.removeEventListener("focus", take);
    };
  }, [go]);

  const patchSettings = useCallback((patch: Partial<Settings>) => {
    setSettings((current) => ({ ...current, ...patch }));
  }, []);

  const startNewChat = useCallback(() => {
    setSessionId(null);
    setSeed(null);
    setChatEmpty(true);
    setChatKey((key) => key + 1);
    setDrawer(false);
    go("chat");
  }, [go]);

  const openSession = useCallback(
    (id: string) => {
      setSessionId(id);
      setChatKey((key) => key + 1);
      setDrawer(false);
      go("chat");
    },
    [go],
  );

  const useInChat = useCallback(
    (text: string) => {
      setSeed(text);
      setSessionId(null);
      setChatEmpty(true);
      setChatKey((key) => key + 1);
      go("chat");
    },
    [go],
  );

  useEffect(() => {
    const onUseInChat = (event: Event) => {
      const text = (event as CustomEvent<{ text?: string }>).detail?.text;
      if (text) useInChat(text);
    };
    window.addEventListener("axo-use-in-chat", onUseInChat);
    return () => window.removeEventListener("axo-use-in-chat", onUseInChat);
  }, [useInChat]);

  if (!auth.authenticated) {
    return (
      <AuthGateScreen
        language={language}
        checking={auth.checking}
        onLanguageChange={(next) => patchSettings({ language: next })}
        onSignIn={auth.signIn}
        onSignUp={auth.signUp}
      />
    );
  }

  const chatVisible = tab === "chat";
  // One mascot at a time: the empty chat screen carries the large one, an
  // active thread carries the small header mascot, drawn at work while a reply
  // streams.
  const showHeaderMascot = !chatVisible || !chatEmpty;
  const mascotWorking = presence.state !== "idle";

  return (
    <div
      className="companion-shell muse-shell axo-app"
      data-working={mascotWorking ? "true" : undefined}
    >
      <main
        className={`companion-main axo-main ${chatVisible ? "chat-page" : "content-page"}`}
        data-preview={previewOpen ? "true" : "false"}
      >
        <header className="companion-header axo-header">
          <button
            type="button"
            className="glass-button header-left"
            aria-label="Open session history"
            onClick={() => setDrawer(true)}
          >
            <svg width="24" height="24" viewBox="0 0 24 24" aria-hidden="true">
              <path d="M3 8h18M3 16h18" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" />
            </svg>
          </button>
          {showHeaderMascot ? (
            <div
              className="companion-status"
              data-working={mascotWorking ? "true" : undefined}
              aria-label={
                mascotWorking && presence.label ? `AXO AGENT status: ${presence.label}` : ui.actionsLabel
              }
            >
              <CompanionAvatar alive working={mascotWorking} />
              <span className="companion-name">
                <span className="companion-name-text">AXO AGENT</span>
                {mascotWorking && presence.label ? (
                  <span
                    key={presence.label}
                    className={`companion-subtitle${presence.attention ? " attention" : ""}`}
                    role="status"
                    aria-live="polite"
                  >
                    {presence.label}
                  </span>
                ) : null}
              </span>
            </div>
          ) : null}
          {chatVisible ? (
            <div className="header-actions">
              <button
                type="button"
                className="glass-button header-right header-split"
                aria-label={previewOpen ? "Hide live preview" : "Show live preview"}
                aria-pressed={previewOpen}
                data-ready={previewFiles.length > 0 ? "true" : "false"}
                onClick={() => setPreviewOpen((open) => !open)}
              >
                <PanelRight size={19} strokeWidth={1.9} />
                {previewFiles.length > 0 && !previewOpen ? (
                  <span className="header-split-dot" aria-hidden="true" />
                ) : null}
              </button>
            </div>
          ) : null}
        </header>

        <Suspense fallback={null}>
          {tab === "chat" ? (
            <div className="axo-chat-split" data-preview={previewOpen ? "true" : "false"}>
            <ChatPage
              key={`chat-${chatKey}`}
              settings={settings}
              mode={mode}
              onModeChange={() => undefined}
              initialSessionId={sessionId}
              composeSeed={seed}
              onComposeSeed={() => setSeed(null)}
              onSessionChange={setSessionId}
              onSessionsChanged={() => void refreshSessions()}
              onEmptyChange={setChatEmpty}
              onOpenActions={() => undefined}
              actionsLabel={ui.actionsLabel}
              onTurnFinished={refreshPreview}
            />
            {previewOpen ? (
              <LivePreview
                files={previewFiles}
                active={previewPath}
                onActive={setPreviewPath}
                onClose={() => setPreviewOpen(false)}
              />
            ) : null}
            </div>
          ) : (
            <div className="axo-scroll companion-content">
              {tab === "skills" ? <SkillsPage /> : null}
              {tab === "memory" ? <MemoryPage /> : null}
              {tab === "workspace" ? <WorkspacePage /> : null}
              {tab === "cron" ? <CronPage /> : null}
              {tab === "settings" ? <SettingsPage settings={settings} onChange={patchSettings} /> : null}
            </div>
          )}
        </Suspense>
      </main>

      <UpdateSheet
        open={updateOpen}
        release={update?.release ?? null}
        current={update?.current ?? "web"}
        onClose={() => setUpdateOpen(false)}
      />

      <BottomNav tab={tab} onSelect={go} />

      <HistoryDrawer
        open={drawer}
        sessions={sessions}
        activeId={sessionId}
        onOpen={() => setDrawer(true)}
        onClose={() => setDrawer(false)}
        onNew={startNewChat}
        onSelect={openSession}
        onDelete={async (id) => {
          await deleteSession(id);
          if (sessionId === id) startNewChat();
          await refreshSessions();
        }}
      />
    </div>
  );
}
