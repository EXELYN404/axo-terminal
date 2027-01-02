import { Plus } from "lucide-react";
import { Suspense, lazy, useCallback, useEffect, useState } from "react";
import type { ModeId, Session } from "../shared/types";
import { BottomNav, TABS, type TabId } from "./components/BottomNav";
import { HistoryDrawer } from "./components/HistoryDrawer";
import { ActionSheet } from "./components/ActionSheet";
import { CompanionAvatar } from "./components/Mascot";
import { SubscriptionPill } from "./components/SubscriptionPill";
import { CallOverlay } from "./components/VoiceCall";
import { AuthGateScreen } from "./components/AuthGateScreen";
import { api } from "./lib/api";
import { useAuth } from "./lib/auth";
import { deleteSession, listSessions } from "./lib/history";
import { resolveLanguage, uiCopy } from "./lib/locale";
import { axoPresence, consumeOverlayAction, usePresence } from "./lib/presence";
import {
  applyMascotMotion,
  applyTheme,
  readSettings,
  writeSettings,
  type Settings,
} from "./lib/settings";
import { UPGRADE_EVENT, useSubscription } from "./lib/subscription";
import { followStagedBundle } from "./lib/updater";
import { useVoiceCall } from "./lib/voice-call";
import { ClipboardCompanion } from "./components/ClipboardCompanion";
import { ChatPage } from "./pages/ChatPage";

// Secondary tabs load on demand so the first chat paint carries less JS.
const AboutPage = lazy(() => import("./pages/AboutPage").then((m) => ({ default: m.AboutPage })));
const BrowserPage = lazy(() =>
  import("./pages/BrowserPage").then((m) => ({ default: m.BrowserPage })),
);
const GoalsPage = lazy(() => import("./pages/GoalsPage").then((m) => ({ default: m.GoalsPage })));
const ProjectsPage = lazy(() =>
  import("./pages/ProjectsPage").then((m) => ({ default: m.ProjectsPage })),
);
const SettingsPage = lazy(() =>
  import("./pages/SettingsPage").then((m) => ({ default: m.SettingsPage })),
);
const TerminalPage = lazy(() =>
  import("./pages/TerminalPage").then((m) => ({ default: m.TerminalPage })),
);

function readRoute(): TabId {
  const hash = window.location.hash.replace(/^#\/?/, "");
  return TABS.some((tab) => tab.id === hash) ? (hash as TabId) : "chat";
}

export default function App() {
  const [settings, setSettings] = useState<Settings>(() => readSettings());
  const [tab, setTab] = useState<TabId>(() => readRoute());
  const [about, setAbout] = useState(false);
  const [mode, setMode] = useState<ModeId>("chat");
  const [sessions, setSessions] = useState<Session[]>([]);
  const [drawer, setDrawer] = useState(false);
  const [sessionId, setSessionId] = useState<string | null>(null);
  const [chatKey, setChatKey] = useState(0);
  const [seed, setSeed] = useState<string | null>(null);
  const [companion, setCompanion] = useState(
    () => new URLSearchParams(window.location.search).get("companion") === "1",
  );
  const [chatEmpty, setChatEmpty] = useState(true);
  const [actionsOpen, setActionsOpen] = useState(false);
  const [focusPlan, setFocusPlan] = useState(false);
  const [planNotice, setPlanNotice] = useState<string | null>(null);
  const presence = usePresence();
  const auth = useAuth();
  const subscription = useSubscription();
  const language = resolveLanguage(settings.language);
  const ui = uiCopy(language);
  const call = useVoiceCall({ settings, mode });

  const refreshSessions = useCallback(async () => {
    setSessions(await listSessions());
  }, []);

  useEffect(() => {
    void refreshSessions();
  }, [refreshSessions]);

  // A staged web bundle outranks the assets the installer shipped.
  useEffect(() => {
    void followStagedBundle();
  }, []);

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
    void api.setExecution(settings.execution).catch(() => undefined);
    void api.setEngine(settings.engine, settings.strategy).catch(() => undefined);
  }, [settings.execution, settings.engine, settings.strategy]);

  useEffect(() => {
    const onHashChange = () => {
      setTab(readRoute());
      setAbout(false);
    };
    window.addEventListener("hashchange", onHashChange);
    return () => window.removeEventListener("hashchange", onHashChange);
  }, []);

  const go = useCallback((next: TabId) => {
    setTab(next);
    setAbout(false);
    window.history.replaceState(null, "", next === "chat" ? "#" : `#${next}`);
  }, []);

  // The engine answers 402 when a free install runs out of voice calls; the
  // upgrade path is the plan card, so bring it into view.
  useEffect(() => {
    const onUpgrade = (event: Event) => {
      const reason = (event as CustomEvent<{ reason?: string }>).detail?.reason;
      setPlanNotice(
        reason === "voice-quota"
          ? "Kuota Voice Call gratis hari ini habis. AXO AGENT Pro membuka panggilan tanpa batas."
          : null,
      );
      setFocusPlan(true);
      go("settings");
    };
    window.addEventListener(UPGRADE_EVENT, onUpgrade);
    return () => window.removeEventListener(UPGRADE_EVENT, onUpgrade);
  }, [go]);

  // A tap on the floating overlay opens the quick chat panel.
  useEffect(() => {
    const onOpenChat = () => {
      setAbout(false);
      setDrawer(false);
      go("chat");
    };
    window.addEventListener("axo-open-chat", onOpenChat);
    return () => window.removeEventListener("axo-open-chat", onOpenChat);
  }, [go]);

  // The Android overlay menu delivers one of four actions through the native
  // bridge; read it on launch and every time the app returns to the front.
  useEffect(() => {
    const take = () => {
      void consumeOverlayAction().then((action) => {
        if (!action) return;
        if (action === "chat") go("chat");
        else if (action === "goals") go("goals");
        else if (action === "call") call.dial();
        else if (action === "clipboard") {
          setActionsOpen(false);
          setCompanion(true);
        }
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
  }, [go, call]);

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

  // A Pro sign-in lands a fresh certificate, so the plan card and the header
  // pill must re-read the engine instead of keeping the gate-time snapshot.
  useEffect(() => {
    if (auth.authenticated) void subscription.refresh();
  }, [auth.authenticated, subscription.refresh]);

  useEffect(() => {
    const onUseInChat = (event: Event) => {
      const text = (event as CustomEvent<{ text?: string }>).detail?.text;
      if (text) useInChat(text);
    };
    window.addEventListener("axo-use-in-chat", onUseInChat);
    return () => window.removeEventListener("axo-use-in-chat", onUseInChat);
  }, [useInChat]);

  // Nothing but the gate renders until the engine reports a session, so chat,
  // projects and settings stay unreachable on a fresh install.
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

  const chatVisible = tab === "chat" && !about;
  // One mascot at a time: the empty Chat screen shows the large mascot in the
  // middle and no header pill at all; an active thread shows only the small
  // header mascot, drawn at work while a reply streams.
  const showHeaderMascot = !chatVisible || !chatEmpty;
  const mascotWorking = presence.state !== "idle";

  return (
    <div
      className="companion-shell muse-shell axo-app"
      data-working={mascotWorking ? "true" : undefined}
    >
      <main className={`companion-main axo-main ${chatVisible ? "chat-page" : "content-page"}`}>
        <header className="companion-header axo-header">
          <button
            type="button"
            className="glass-button header-left"
            aria-label="Open chat history"
            onClick={() => setDrawer(true)}
          >
            <svg width="24" height="24" viewBox="0 0 24 24" aria-hidden="true">
              <path
                d="M3 8h18M3 16h18"
                stroke="currentColor"
                strokeWidth="1.5"
                strokeLinecap="round"
              />
            </svg>
          </button>
          {showHeaderMascot ? (
            <button
              type="button"
              className="companion-status"
              data-working={mascotWorking ? "true" : undefined}
              aria-label={
                mascotWorking && presence.label
                  ? `AXO AGENT status: ${presence.label}`
                  : ui.actionsLabel
              }
              onClick={() => setActionsOpen(true)}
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
            </button>
          ) : null}
          <SubscriptionPill
            status={subscription.status}
            language={language}
            offset={chatVisible}
            onOpen={() => {
              setFocusPlan(true);
              go("settings");
            }}
          />
          {chatVisible ? (
            <div className="header-actions">
              <button
                type="button"
                className="glass-button header-phone"
                aria-label="Start voice call"
                onClick={call.dial}
              >
                <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2">
                  <path d="M22 16.92v3a2 2 0 0 1-2.18 2 19.79 19.79 0 0 1-8.63-3.07 19.5 19.5 0 0 1-6-6 19.79 19.79 0 0 1-3.07-8.67A2 2 0 0 1 4.11 2h3a2 2 0 0 1 2 1.72c.127.96.361 1.903.7 2.81a2 2 0 0 1-.45 2.11L8.09 9.91a16 16 0 0 0 6 6l1.27-1.27a2 2 0 0 1 2.11-.45c.907.339 1.85.573 2.81.7A2 2 0 0 1 22 16.92z" />
                </svg>
              </button>
              <button
                type="button"
                className="glass-button header-right"
                aria-label="New chat"
                onClick={startNewChat}
              >
                <Plus size={20} strokeWidth={2} />
              </button>
            </div>
          ) : null}
        </header>

        <Suspense fallback={null}>
        {about ? (
          <div className="axo-scroll companion-content">
            <AboutPage onBack={() => setAbout(false)} />
          </div>
        ) : tab === "chat" ? (
          <ChatPage
            key={`chat-${chatKey}`}
            settings={settings}
            onSettingsChange={patchSettings}
            mode={mode}
            onModeChange={setMode}
            initialSessionId={sessionId}
            composeSeed={seed}
            onComposeSeed={() => setSeed(null)}
            onSessionChange={setSessionId}
            onSessionsChanged={() => void refreshSessions()}
            onEmptyChange={setChatEmpty}
            onOpenActions={() => setActionsOpen(true)}
            actionsLabel={ui.actionsLabel}
          />
        ) : (
          <div className="axo-scroll companion-content">
            {tab === "projects" ? <ProjectsPage /> : null}
            {tab === "browser" ? <BrowserPage onUseInChat={useInChat} /> : null}
            {tab === "goals" ? <GoalsPage onCall={call.incoming} /> : null}
            {tab === "terminal" ? <TerminalPage /> : null}
            {tab === "settings" ? (
              <SettingsPage
                settings={settings}
                onChange={patchSettings}
                onOpenAbout={() => setAbout(true)}
                subscription={subscription.status}
                onSubscriptionChange={subscription.setStatus}
                focusPlan={focusPlan}
                onPlanFocused={() => setFocusPlan(false)}
                planNotice={planNotice}
                account={auth.user}
                devices={auth.devices}
                onSignOut={auth.signOut}
              />
            ) : null}
          </div>
        )}
        </Suspense>
      </main>

      <CallOverlay
        call={call}
        onMessage={() => {
          go("chat");
        }}
      />

      <BottomNav tab={about ? "settings" : tab} onSelect={go} />

      {actionsOpen ? (
        <ActionSheet
          language={language}
          onClose={() => setActionsOpen(false)}
          onAction={(action) => {
            setActionsOpen(false);
            if (action === "clipboard") setCompanion(true);
            else if (action === "call") call.dial();
            else if (action === "new-chat") startNewChat();
            else if (action === "goals") go("goals");
            else if (action === "about") setAbout(true);
          }}
        />
      ) : null}

      {companion ? (
        <ClipboardCompanion onClose={() => setCompanion(false)} language={language} />
      ) : null}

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
