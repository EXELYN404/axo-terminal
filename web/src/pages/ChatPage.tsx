import { ArrowDown, ArrowUpRight } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { MODE_PROGRESS, activityForTool } from "../../shared/companion-activity";
import type { ApprovalRequest, ChatMessage, ModeId, Session, ToolEvent } from "../../shared/types";
import { Composer } from "../components/Composer";
import { MascotHome } from "../components/Mascot";
import { MessageList } from "../components/MessageList";
import { api } from "../lib/api";
import {
  createSession,
  listMessages,
  listSessions,
  newMessage,
  saveMessage,
  titleFor,
  updateSession,
} from "../lib/history";
import { axoPresence, axoProgress } from "../lib/presence";
import { appendDelta, createPaintBatcher, readSSE } from "../lib/stream";
import type { Settings } from "../lib/settings";

/** A pool-wide 429 from AxoLLM is one line for the user, not ten upstream dumps. */
function readableFailure(message: string) {
  if (!message.startsWith("AxoLLM: no endpoint answered")) return message;
  const limited = message.split("|").filter((part) => part.includes("429")).length;
  if (limited === 0) return message;
  return `Semua ${limited} model gratis di pool AxoLLM sedang kena batas dari jaringan ini. Coba lagi beberapa menit, atau isi API key sendiri di Settings (BYOK).`;
}

const SUGGESTIONS = [
  "Audit struktur project ini dan perbaiki bug yang ada",
  "Cari skill baru di Skills Hub dan jalankan di workspace",
  "Jadwalkan tugas otomatis (cron) dan simpan ringkasan ke MEMORY.md",
];

function greeting() {
  const hour = new Date().getHours();
  if (hour < 5) return "Axo masih bangun";
  if (hour < 12) return "Selamat pagi";
  if (hour < 18) return "Selamat siang";
  return "Selamat malam";
}

export function ChatPage({
  settings,
  mode,
  onModeChange,
  initialSessionId,
  composeSeed,
  onComposeSeed,
  onSessionChange,
  onSessionsChanged,
  onEmptyChange,
  onOpenActions,
  actionsLabel,
  onTurnFinished,
}: {
  settings: Settings;
  mode: ModeId;
  onModeChange: (mode: ModeId) => void;
  initialSessionId: string | null;
  composeSeed: string | null;
  onComposeSeed: () => void;
  onSessionChange?: (id: string | null) => void;
  onOpenHistory?: () => void;
  onSessionsChanged: () => void;
  onEmptyChange?: (empty: boolean) => void;
  onOpenActions?: () => void;
  actionsLabel?: string;
  /** Fired after a turn lands, so the Live Preview can re-list the workspace. */
  onTurnFinished?: () => void;
}) {
  const [session, setSession] = useState<Session | null>(null);
  const [messages, setMessages] = useState<ChatMessage[]>([]);
  const [input, setInput] = useState("");
  const [streaming, setStreaming] = useState(false);
  const [seedKey, setSeedKey] = useState(0);
  const [online, setOnline] = useState(
    typeof navigator !== "undefined" ? navigator.onLine : true,
  );
  const [queued, setQueued] = useState<string[]>(() => {
    try {
      return JSON.parse(localStorage.getItem("axo.queue.v1") || "[]") as string[];
    } catch {
      return [];
    }
  });
  const appliedSeed = useRef<string | null>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const stickToBottom = useRef(true);
  const [atBottom, setAtBottom] = useState(true);

  useEffect(() => {
    const onOnline = () => setOnline(true);
    const onOffline = () => setOnline(false);
    window.addEventListener("online", onOnline);
    window.addEventListener("offline", onOffline);
    return () => {
      window.removeEventListener("online", onOnline);
      window.removeEventListener("offline", onOffline);
    };
  }, []);

  useEffect(() => {
    try {
      localStorage.setItem("axo.queue.v1", JSON.stringify(queued));
    } catch {
      /* ignore */
    }
  }, [queued]);

  useEffect(() => {
    if (!online || queued.length === 0 || streaming) return;
    const next = queued[0];
    setQueued((q) => q.slice(1));
    void send(next);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [online, queued.length, streaming]);
  const abort = useRef<AbortController | null>(null);
  const streamingId = useRef<string | null>(null);

  useEffect(() => {
    if (!initialSessionId) return;
    // A freshly created session is already live in this view; do not reload
    // it from IndexedDB and wipe the reply that is streaming in.
    if (session?.id === initialSessionId) return;
    let cancelled = false;
    void (async () => {
      const all = await listSessions();
      const found = all.find((item) => item.id === initialSessionId);
      if (!found || cancelled) return;
      const loaded = await listMessages(found.id);
      if (cancelled) return;
      stickToBottom.current = true;
      setSession(found);
      setMessages(loaded);
      onModeChange(found.mode);
    })();
    return () => {
      cancelled = true;
    };
  }, [initialSessionId, onModeChange, session?.id]);

  useEffect(() => {
    if (!composeSeed || appliedSeed.current === composeSeed) return;
    appliedSeed.current = composeSeed;
    setInput((current) => (current ? `${current}\n\n${composeSeed}` : composeSeed));
    setSeedKey((key) => key + 1);
    onComposeSeed();
  }, [composeSeed, onComposeSeed]);

  useEffect(() => {
    const node = scroller.current;
    if (!node || messages.length === 0) return;
    // Reading back through the thread while a reply streams must not yank the
    // view down on every token; only follow when the reader is at the bottom.
    if (!stickToBottom.current) return;
    // One frame later, so a card that just mounted is already in the height.
    const frame = requestAnimationFrame(() =>
      node.scrollTo({ top: node.scrollHeight, behavior: "auto" }),
    );
    return () => cancelAnimationFrame(frame);
  }, [messages, streaming]);

  const trackScroll = useCallback(() => {
    const node = scroller.current;
    if (!node) return;
    const near = node.scrollHeight - node.scrollTop - node.clientHeight < 140;
    stickToBottom.current = near;
    setAtBottom(near);
  }, []);

  const jumpToLatest = useCallback(() => {
    const node = scroller.current;
    if (!node) return;
    stickToBottom.current = true;
    setAtBottom(true);
    node.scrollTo({ top: node.scrollHeight, behavior: "smooth" });
  }, []);

  const patchMessage = useCallback((id: string, patch: Partial<ChatMessage>) => {
    setMessages((current) =>
      current.map((message) => (message.id === id ? { ...message, ...patch } : message)),
    );
  }, []);

  const stop = useCallback(() => {
    abort.current?.abort();
    abort.current = null;
    setStreaming(false);
    axoPresence.idle();
    const id = streamingId.current;
    if (id) {
      setMessages((current) => {
        const found = current.find((message) => message.id === id);
        if (found && !found.content) {
          return current.map((message) =>
            message.id === id
              ? { ...message, streaming: false, error: "Stopped before AXO AGENT replied." }
              : message,
          );
        }
        return current.map((message) =>
          message.id === id ? { ...message, streaming: false } : message,
        );
      });
    }
  }, []);

  const send = useCallback(
    async (raw?: string) => {
      const text = (raw ?? input).trim();
      if (!text || streaming) return;
      if (!online) {
        setQueued((q) => [...q, text]);
        setInput("");
        return;
      }
      setInput("");
      stickToBottom.current = true;

      let current = session;
      if (!current) {
        current = await createSession(mode, titleFor(text));
        setSession(current);
        onSessionChange?.(current.id);
        // Show it in history now, not only after the turn finishes.
        onSessionsChanged();
      }
      const userMessage = newMessage(current.id, "user", mode, text);
      const assistantMessage = {
        ...newMessage(current.id, "assistant", mode, ""),
        streaming: true,
      };
      const history = [...messages, userMessage].map((message) => ({
        role: message.role,
        content: message.content,
      }));
      setMessages((existing) => [...existing, userMessage, assistantMessage]);
      streamingId.current = assistantMessage.id;
      setStreaming(true);
      // The companion puts on headphones and types while the turn runs; the
      // capsule text follows the newest stream event.
      axoPresence.working(mode, MODE_PROGRESS[mode].thinking, "thinking");
      await saveMessage(userMessage);

      const cacheKey = `axo.cache.v1::${mode}::${settings.strategy}::${text}`;
      if (settings.cacheAnswers) {
        try {
          const cached = localStorage.getItem(cacheKey);
          if (cached) {
            const finished: ChatMessage = {
              ...assistantMessage,
              content: cached,
              streaming: false,
              provider: "cache",
              model: "cached",
            };
            setMessages((existing) =>
              existing.map((message) =>
                message.id === assistantMessage.id ? finished : message,
              ),
            );
            setStreaming(false);
            streamingId.current = null;
            await saveMessage(finished);
            if (current) {
              await updateSession(current.id, {
                title:
                  current.title === "New conversation" && history[0]
                    ? titleFor(history[0].content)
                    : current.title,
                mode,
                preview: cached.replace(/\s+/g, " ").slice(0, 90),
                messageCount: history.length + 1,
              });
            }
            onSessionsChanged();
            return;
          }
        } catch {
          /* ignore cache errors */
        }
      }

      const controller = new AbortController();
      abort.current = controller;
      let content = "";
      let provider: string | undefined;
      let model: string | undefined;
      const tools: ToolEvent[] = [];
      let approval: ApprovalRequest | undefined;
      let councilViews: ChatMessage["council"];
      const artifacts: ChatMessage["artifacts"] = [];
      let failure: string | undefined;
      let phase: "thinking" | "working" | "speaking" | "attention" = "thinking";
      let retrying = false;
      const painter = createPaintBatcher((text) =>
        patchMessage(assistantMessage.id, { content: text }),
      );

      try {
        const response = await api.openChat(
          {
            session_id: current.id,
            mode,
            execution: settings.execution,
            strategy: settings.strategy,
            messages: history,
            council: settings.council,
            preferred_model: settings.preferredModel,
          },
          controller.signal,
        );
        if (!response.ok) {
          failure =
            response.status === 0
              ? "AXO AGENT engine is unreachable."
              : `AXO AGENT engine returned ${response.status}.`;
        } else {
          for await (const event of readSSE(response, controller.signal)) {
            if (event.event === "meta") {
              const meta = JSON.parse(event.data) as { provider?: string; model?: string };
              provider = meta.provider;
              model = meta.model;
              patchMessage(assistantMessage.id, { provider, model });
            } else if (event.event === "delta") {
              const delta = JSON.parse(event.data) as { text?: string };
              // One accumulated string, replaced into the same bubble.
              content = appendDelta(content, delta.text ?? "");
              painter.push(content);
              if (phase !== "speaking" && phase !== "attention") {
                phase = "speaking";
                axoPresence.working(mode, MODE_PROGRESS[mode].writing, "speaking");
              }
            } else if (event.event === "tool") {
              painter.flush();
              const tool = JSON.parse(event.data) as ToolEvent;
              const index = tools.findIndex((item) => item.id === tool.id);
              if (index >= 0) tools[index] = tool;
              else tools.push(tool);
              patchMessage(assistantMessage.id, { tools: [...tools] });
              if (tool.status === "running" && phase !== "attention") {
                const activity = activityForTool(tool, mode);
                if (activity.label !== MODE_PROGRESS[mode].thinking || phase === "thinking") {
                  phase = "working";
                  axoPresence.working(mode, activity.label, "working");
                }
              }
            } else if (event.event === "approval") {
              approval = JSON.parse(event.data) as ApprovalRequest;
              patchMessage(assistantMessage.id, { approval });
              phase = "attention";
              axoProgress.report("Review needed", mode);
              axoPresence.attention(mode, "Review needed");
            } else if (event.event === "artifact") {
              artifacts.push(
                JSON.parse(event.data) as NonNullable<ChatMessage["artifacts"]>[number],
              );
              patchMessage(assistantMessage.id, { artifacts: [...artifacts] });
              if (phase !== "attention") {
                phase = "working";
                axoProgress.report("Preparing the result…", mode);
              }
            } else if (event.event === "council") {
              const payload = JSON.parse(event.data) as { experts?: ChatMessage["council"] };
              councilViews = payload.experts ?? [];
              patchMessage(assistantMessage.id, { council: councilViews });
            } else if (event.event === "error") {
              const detail = JSON.parse(event.data) as { message?: string };
              failure = detail.message ? readableFailure(detail.message) : "AXO AGENT could not finish that reply.";
            }
          }
        }
      } catch (error) {
        if ((error as Error).name !== "AbortError") {
          failure =
            (error as Error).message === "Failed to fetch"
              ? "AXO AGENT engine is unreachable."
              : (error as Error).message;
        }
        const lower = (failure || "").toLowerCase();
        const rateLimited =
          lower.includes("429") ||
          lower.includes("cooling") ||
          lower.includes("rate") ||
          lower.includes("unreachable");
        // One automatic retry for transient/rate-limit failures.
        if (rateLimited && !controller.signal.aborted) {
          retrying = true;
          window.setTimeout(() => void send(text), 2000);
        }
      } finally {
        painter.flush();
        painter.stop();
        abort.current = null;
        setStreaming(false);
        streamingId.current = null;
        axoPresence.idle();
        if (!content && !failure && !controller.signal.aborted) {
          failure = "AXO AGENT returned an empty reply.";
        }
        const finished: ChatMessage = {
          ...assistantMessage,
          content,
          streaming: false,
          provider,
          model,
          tools: tools.length ? tools : undefined,
          approval,
          council: councilViews,
          artifacts: artifacts.length ? artifacts : undefined,
          error: failure,
        };
        setMessages((existing) =>
          existing.map((message) => (message.id === assistantMessage.id ? finished : message)),
        );
        if (retrying) {
          // Leave the bubble for the retry attempt; do not persist a failed turn.
          return;
        }
        if (finished.content || finished.error) await saveMessage(finished);
        onTurnFinished?.();
        if (finished.content && !finished.error && settings.cacheAnswers) {
          try {
            localStorage.setItem(cacheKey, finished.content);
          } catch {
            /* ignore */
          }
        }
        await updateSession(current.id, {
          title:
            current.title === "New conversation" && history[0]
              ? titleFor(history[0].content)
              : current.title,
          mode,
          preview: (finished.content || text).replace(/\s+/g, " ").slice(0, 90),
          messageCount: history.length + (finished.content ? 1 : 0),
        });
        onSessionsChanged();
      }
    },
    [
      input,
      messages,
      mode,
      patchMessage,
      onSessionsChanged,
      session,
      onSessionChange,
      settings.execution,
      settings.strategy,
      streaming,
      onTurnFinished,
    ],
  );

  const startNew = useCallback(() => {
    stop();
    setSession(null);
    setMessages([]);
    setInput("");
    onSessionChange?.(null);
  }, [onSessionChange, stop]);

  const decide = useCallback(async (id: string, approve: boolean) => {
    let result: Awaited<ReturnType<typeof api.approve>> | null = null;
    try {
      result = await api.approve(id, approve);
    } catch {
      result = null;
    }
    setMessages((current) =>
      current.map((message) =>
        message.approval?.id === id
          ? {
              ...message,
              approval: {
                ...message.approval,
                status:
                  result?.status === "approved"
                    ? "approved"
                    : result?.status === "denied"
                      ? "denied"
                      : approve
                        ? "approved"
                        : "denied",
              },
              artifacts: result?.artifact
                ? [...(message.artifacts ?? []), result.artifact]
                : message.artifacts,
            }
          : message,
      ),
    );
  }, []);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "n") {
        event.preventDefault();
        startNew();
      }
    };
    document.addEventListener("keydown", onKeyDown);
    return () => document.removeEventListener("keydown", onKeyDown);
  }, [startNew]);

  const empty = messages.length === 0;

  useEffect(() => {
    onEmptyChange?.(empty);
  }, [empty, onEmptyChange]);

  useEffect(() => () => axoPresence.idle(), []);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "k") {
        event.preventDefault();
        const field = document.querySelector<HTMLTextAreaElement>(".chat-composer textarea");
        field?.focus();
      }
      if (event.key === "Escape" && streaming) {
        event.preventDefault();
        stop();
      }
    };
    document.addEventListener("keydown", onKeyDown);
    return () => document.removeEventListener("keydown", onKeyDown);
  }, [streaming, stop]);

  return (
    <section className="axo-chat">
      <div className="chat-timeline axo-chat-scroll" ref={scroller} onScroll={trackScroll}>
        {empty ? (
          <div className="axo-chat-empty">
            <MascotHome
              greeting={greeting()}
              onOpenActions={onOpenActions}
              actionsLabel={actionsLabel}
            />
            <div className="axo-suggestions">
              {SUGGESTIONS.map((suggestion) => (
                <button
                  key={suggestion}
                  type="button"
                  className="axo-suggestion"
                  onClick={() => void send(suggestion)}
                >
                  <span>{suggestion}</span>
                  <ArrowUpRight size={16} strokeWidth={1.8} />
                </button>
              ))}
            </div>
          </div>
        ) : (
          <MessageList
            messages={messages}
            streaming={streaming}
            onSend={(text) => send(text)}
            onStop={stop}
            onDecide={decide}
          />
        )}
      </div>
      {!atBottom && messages.length > 0 ? (
        <button type="button" className="chat-jump" onClick={jumpToLatest} aria-label="Scroll to latest">
          <ArrowDown size={15} strokeWidth={2.2} />
          <span>Latest</span>
        </button>
      ) : null}
      {!online ? (
        <div className="axo-offline-banner" role="status">
          You are offline. Messages are queued and will send when reconnected.
          {queued.length ? ` (${queued.length} queued)` : ""}
        </div>
      ) : null}
      <Composer
        value={input}
        onValueChange={setInput}
        onSend={() => void send()}
        onStop={stop}
        streaming={streaming}
        prefillKey={seedKey}
      />
    </section>
  );
}
