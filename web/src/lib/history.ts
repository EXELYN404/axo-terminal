import type { ChatMessage, Goal, ModeId, Session } from "../../shared/types";

const DB_NAME = "axo";
const DB_VERSION = 1;
const SESSIONS = "sessions";
const MESSAGES = "messages";
const GOALS = "goals";

let cached: Promise<IDBDatabase> | null = null;

function open(): Promise<IDBDatabase> {
  if (cached) return cached;
  cached = new Promise((resolve, reject) => {
    const request = indexedDB.open(DB_NAME, DB_VERSION);
    request.onupgradeneeded = () => {
      const db = request.result;
      if (!db.objectStoreNames.contains(SESSIONS)) {
        const store = db.createObjectStore(SESSIONS, { keyPath: "id" });
        store.createIndex("updatedAt", "updatedAt");
      }
      if (!db.objectStoreNames.contains(MESSAGES)) {
        const store = db.createObjectStore(MESSAGES, { keyPath: "id" });
        store.createIndex("sessionId", "sessionId");
      }
      if (!db.objectStoreNames.contains(GOALS)) {
        db.createObjectStore(GOALS, { keyPath: "id" });
      }
    };
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
  return cached;
}

function done<T>(request: IDBRequest<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
}

let sequence = 0;

const uid = () =>
  `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`;

export function titleFor(text: string) {
  const clean = text.replace(/\s+/g, " ").trim();
  if (!clean) return "New conversation";
  return clean.length > 58 ? `${clean.slice(0, 57)}…` : clean;
}

export async function listSessions(): Promise<Session[]> {
  const db = await open();
  const rows = await done(db.transaction(SESSIONS).objectStore(SESSIONS).getAll());
  return (rows as Session[]).sort((a, b) => b.updatedAt - a.updatedAt);
}

export async function createSession(mode: ModeId, title = "New conversation") {
  const now = Date.now();
  const session: Session = {
    id: uid(),
    title,
    mode,
    createdAt: now,
    updatedAt: now,
    messageCount: 0,
    preview: "",
  };
  const db = await open();
  await done(db.transaction(SESSIONS, "readwrite").objectStore(SESSIONS).put(session));
  return session;
}

export async function updateSession(
  id: string,
  patch: Partial<Omit<Session, "id">>,
): Promise<Session | undefined> {
  const db = await open();
  const store = db.transaction(SESSIONS, "readwrite").objectStore(SESSIONS);
  const current = (await done(store.get(id))) as Session | undefined;
  if (!current) return undefined;
  const next = { ...current, ...patch, updatedAt: patch.updatedAt ?? Date.now() };
  await done(store.put(next));
  return next;
}

export async function deleteSession(id: string) {
  const db = await open();
  await done(db.transaction(SESSIONS, "readwrite").objectStore(SESSIONS).delete(id));
  const messages = db.transaction(MESSAGES, "readwrite").objectStore(MESSAGES);
  const keys = await done(messages.index("sessionId").getAllKeys(id));
  await Promise.all(keys.map((key) => done(messages.delete(key))));
}

export async function listMessages(sessionId: string): Promise<ChatMessage[]> {
  const db = await open();
  const rows = await done(
    db.transaction(MESSAGES).objectStore(MESSAGES).index("sessionId").getAll(sessionId),
  );
  return (rows as ChatMessage[]).sort(
    (a, b) => a.createdAt - b.createdAt || (a.seq ?? 0) - (b.seq ?? 0),
  );
}

export async function saveMessage(message: ChatMessage): Promise<ChatMessage> {
  const db = await open();
  await done(
    db.transaction(MESSAGES, "readwrite").objectStore(MESSAGES).put(message),
  );
  return message;
}

export function newMessage(
  sessionId: string,
  role: ChatMessage["role"],
  mode: ModeId,
  content = "",
): ChatMessage {
  return {
    id: uid(),
    sessionId,
    role,
    content,
    mode,
    createdAt: Date.now(),
    seq: ++sequence,
  };
}

export async function listGoals(): Promise<Goal[]> {
  const db = await open();
  const rows = (await done(db.transaction(GOALS).objectStore(GOALS).getAll())) as Goal[];
  return rows.sort((a, b) => Number(a.done) - Number(b.done) || b.createdAt - a.createdAt);
}

export async function saveGoal(goal: Goal): Promise<Goal> {
  const db = await open();
  await done(db.transaction(GOALS, "readwrite").objectStore(GOALS).put(goal));
  return goal;
}

export async function deleteGoal(id: string) {
  const db = await open();
  await done(db.transaction(GOALS, "readwrite").objectStore(GOALS).delete(id));
}

export function newGoal(title: string, detail?: string): Goal {
  const now = Date.now();
  return { id: uid(), title, detail, done: false, createdAt: now, updatedAt: now };
}
