import { MessageSquarePlus, Search, Trash2, X } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import type { Session } from "../../shared/types";
import { CompanionAvatar } from "./Mascot";

const EDGE = 26;

const time = (value: number) =>
  new Date(value).toLocaleTimeString(undefined, {
    hour: "2-digit",
    minute: "2-digit",
  });

function groupLabel(value: number) {
  const now = new Date();
  const date = new Date(value);
  const startOfToday = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  const day = 86_400_000;
  if (value >= startOfToday) return "Today";
  if (value >= startOfToday - day) return "Yesterday";
  if (value >= startOfToday - 7 * day) return "Previous 7 days";
  if (date.getFullYear() === now.getFullYear())
    return date.toLocaleDateString(undefined, { month: "long" });
  return date.toLocaleDateString(undefined, { year: "numeric", month: "long" });
}

export function HistoryDrawer({
  open,
  sessions,
  activeId,
  onOpen,
  onClose,
  onNew,
  onSelect,
  onDelete,
}: {
  open: boolean;
  sessions: Session[];
  activeId: string | null;
  onOpen: () => void;
  onClose: () => void;
  onNew: () => void;
  onSelect: (id: string) => void;
  onDelete: (id: string) => void;
}) {
  const [confirming, setConfirming] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [drag, setDrag] = useState(0);
  const gesture = useRef<{ startX: number; active: boolean }>({
    startX: 0,
    active: false,
  });

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") onClose();
    };
    document.addEventListener("keydown", onKeyDown);
    return () => document.removeEventListener("keydown", onKeyDown);
  }, [open, onClose]);

  useEffect(() => {
    if (!confirming) return;
    const timer = window.setTimeout(() => setConfirming(null), 4000);
    return () => window.clearTimeout(timer);
  }, [confirming]);

  const filtered = useMemo(() => {
    const needle = query.trim().toLocaleLowerCase();
    if (!needle) return sessions;
    return sessions.filter((session) =>
      `${session.title} ${session.preview}`.toLocaleLowerCase().includes(needle),
    );
  }, [sessions, query]);

  const groups: Array<{ label: string; items: Session[] }> = [];
  for (const session of filtered) {
    const label = groupLabel(session.updatedAt);
    const group = groups.find((item) => item.label === label);
    if (group) group.items.push(session);
    else groups.push({ label, items: [session] });
  }

  return (
    <>
      {!open ? (
        <div
          className="axo-edge-swipe"
          aria-hidden="true"
          onPointerDown={(event) => {
            gesture.current = { startX: event.clientX, active: true };
            (event.target as HTMLElement).setPointerCapture(event.pointerId);
          }}
          onPointerMove={(event) => {
            if (!gesture.current.active) return;
            const dx = event.clientX - gesture.current.startX;
            if (dx > 0) setDrag(Math.min(dx, 300));
          }}
          onPointerUp={() => {
            if (drag > 64) onOpen();
            gesture.current.active = false;
            setDrag(0);
          }}
          onPointerCancel={() => {
            gesture.current.active = false;
            setDrag(0);
          }}
          style={{ width: EDGE, left: 0 }}
        />
      ) : null}
      <div className="axo-drawer-root" data-open={open || drag > 0}>
        <div
          className="axo-drawer-scrim"
          data-visible={open || drag > 60}
          onClick={onClose}
        />
        <aside
          className="axo-drawer sidebar-panel"
          role="dialog"
          aria-modal={open}
          aria-label="Chat history"
          aria-hidden={!open}
          style={open ? undefined : { transform: `translate3d(calc(-100% + ${drag}px), 0, 0)` }}
        >
          <header className="axo-drawer-head">
            <span className="axo-drawer-avatar">
              <CompanionAvatar />
            </span>
            <div className="axo-drawer-brand">
              <strong>AXO AGENT</strong>
              <span>Exelyn Research</span>
            </div>
            <button
              type="button"
              className="axo-icon-btn"
              aria-label="Close history"
              onClick={onClose}
            >
              <X size={18} strokeWidth={2} />
            </button>
          </header>

          <label className="sidebar-search axo-drawer-search">
            <Search size={17} />
            <input
              value={query}
              aria-label="Search conversations"
              placeholder="Search"
              onChange={(event) => setQuery(event.target.value)}
            />
          </label>

          <button type="button" className="axo-new-chat" onClick={onNew}>
            <MessageSquarePlus size={17} strokeWidth={1.9} />
            New chat
          </button>

          <div className="axo-drawer-list">
            {filtered.length === 0 ? (
              <p className="axo-drawer-empty">
                {query
                  ? "No matching chats."
                  : "Conversations you start appear here. They stay on this device."}
              </p>
            ) : (
              groups.map((group) => (
                <section key={group.label} className="axo-drawer-group">
                  <p className="axo-kicker">{group.label}</p>
                  {group.items.map((session) => (
                    <div
                      key={session.id}
                      className="axo-history-row side-chat-row"
                      data-active={session.id === activeId}
                    >
                      <button
                        type="button"
                        className="axo-history-main"
                        onClick={() => onSelect(session.id)}
                      >
                        <strong>{session.title}</strong>
                        <small>
                          {session.preview || "No messages yet"} · {time(session.updatedAt)}
                        </small>
                      </button>
                      {confirming === session.id ? (
                        <div className="axo-history-confirm">
                          <button
                            type="button"
                            className="axo-btn axo-btn-small"
                            onClick={() => onDelete(session.id)}
                          >
                            Delete
                          </button>
                          <button
                            type="button"
                            className="axo-btn axo-btn-small axo-btn-ghost"
                            onClick={() => setConfirming(null)}
                          >
                            Keep
                          </button>
                        </div>
                      ) : (
                        <button
                          type="button"
                          className="axo-history-delete"
                          aria-label={`Delete ${session.title}`}
                          onClick={() => setConfirming(session.id)}
                        >
                          <Trash2 size={14} strokeWidth={1.8} />
                        </button>
                      )}
                    </div>
                  ))}
                </section>
              ))
            )}
          </div>

          <footer className="axo-drawer-foot">
            <span>Stored on this device</span>
          </footer>
        </aside>
      </div>
    </>
  );
}
