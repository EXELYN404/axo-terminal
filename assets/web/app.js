// AXO AGENT web client.
//
// Streams a turn from POST /api/chat (SSE), groups bubbles the way iMessage
// does, and mirrors the phase onto Axo: the companion wears headphones while
// the agent runs tools.

const axo = document.getElementById("axo");
const frame = document.getElementById("axo-frame");
const phaseEl = document.getElementById("phase");
const transcript = document.getElementById("transcript");
const form = document.getElementById("composer");
const input = document.getElementById("prompt");
const send = document.getElementById("send");
const stop = document.getElementById("stop");
const sessionList = document.getElementById("session-list");
const newSession = document.getElementById("new-session");
const openSessions = document.getElementById("open-sessions");
const sheet = document.getElementById("sessions-sheet");

let busy = false;
const TOKEN_KEY = "axo_token";

// The API can run shell commands, so a server bound to a public interface
// demands a token. It is kept in localStorage and sent on every call.
function token() {
  return localStorage.getItem(TOKEN_KEY) ?? "";
}

// A link like /?token=... signs this browser in once, then drops the token from
// the address bar so it does not end up in a screenshot or history entry.
{
  const fromUrl = new URLSearchParams(location.search).get("token");
  if (fromUrl) {
    localStorage.setItem(TOKEN_KEY, fromUrl.trim());
    history.replaceState(null, "", location.pathname);
  }
}

async function apiFetch(url, options = {}) {
  const withAuth = (value) => ({
    ...options,
    headers: { ...(options.headers ?? {}), ...(value ? { authorization: `Bearer ${value}` } : {}) },
  });
  let response = await fetch(url, withAuth(token()));
  if (response.status !== 401) return response;

  const typed = window.prompt("Token akses AXO (AXO_WEB_TOKEN):", "");
  if (!typed) return response;
  localStorage.setItem(TOKEN_KEY, typed.trim());
  return fetch(url, withAuth(token()));
}

const PHASE_LABELS = {
  idle: "siap",
  thinking: "berpikir…",
  working: "bekerja…",
  waiting: "menunggu…",
  error: "gagal",
};

function setPhase(phase) {
  phaseEl.textContent = PHASE_LABELS[phase] ?? phase;
  phaseEl.dataset.phase = phase;
  // The ring drives the CSS animation, the avatar drives the headphones.
  frame.dataset.phase = phase;
  axo.classList.toggle("working", phase === "working");
  axo.classList.toggle("alive", phase !== "idle");
}

// ---------------------------------------------------------------- transcript

const AVATAR_HTML = `
  <span class="companion-avatar motion-keep alive" aria-hidden="true">
    <span class="companion-body"></span>
    <span class="companion-face"><i></i><i></i><b></b></span>
    <span class="companion-headphones"></span>
    <span class="companion-laptop"></span>
  </span>`;

let lastGroup = null;
let lastKind = null;
let typing = null;

function scrollToEnd() {
  transcript.scrollTop = transcript.scrollHeight;
}

function miniAvatar() {
  const span = document.createElement("span");
  span.className = "mini-avatar";
  span.innerHTML = AVATAR_HTML;
  return span;
}

/// Renders `backticked` spans as inline code without trusting the rest as HTML.
function setRichText(el, text) {
  el.replaceChildren();
  text.split("`").forEach((part, index) => {
    if (!part) return;
    if (index % 2 === 1) {
      const code = document.createElement("code");
      code.textContent = part;
      el.append(code);
    } else {
      el.append(document.createTextNode(part));
    }
  });
}

function openGroup(kind) {
  const group = document.createElement("div");
  group.className = `group ${kind}`;
  transcript.append(group);
  lastGroup = group;
  lastKind = kind;
  return group;
}

/// Appends a bubble, continuing the previous group when the author is the same.
function bubble(kind, text = "") {
  if (!lastGroup || lastKind !== kind) openGroup(kind);
  const row = document.createElement("div");
  row.className = "bubble-row";
  if (kind === "agent") row.append(miniAvatar());
  const body = document.createElement("div");
  body.className = `msg ${kind}`;
  setRichText(body, text);
  row.append(body);
  lastGroup.append(row);
  scrollToEnd();
  return body;
}

/// Tool calls and usage notes are system capsules, so they break the bubble run.
function chip(text, className = "") {
  lastGroup = null;
  lastKind = null;
  const div = document.createElement("div");
  div.className = `chip ${className}`.trim();
  div.textContent = text;
  transcript.append(div);
  scrollToEnd();
  return div;
}

function showTyping() {
  if (typing) return;
  lastGroup = null;
  lastKind = null;
  const group = openGroup("agent");
  const row = document.createElement("div");
  row.className = "bubble-row";
  row.append(miniAvatar());
  typing = document.createElement("div");
  typing.className = "typing";
  typing.innerHTML = "<i></i><i></i><i></i>";
  row.append(typing);
  group.append(row);
  lastKind = "typing";
  scrollToEnd();
}

function hideTyping() {
  if (!typing) return;
  typing.closest(".group")?.remove();
  typing = null;
  lastGroup = null;
  lastKind = null;
}

function autoGrow() {
  input.style.height = "auto";
  input.style.height = `${Math.min(input.scrollHeight, window.innerHeight * 0.4)}px`;
}

// ---------------------------------------------------------------- sessions

let activeSession = null;

function clearTranscript() {
  hideSuggestions();
  for (const child of [...transcript.children]) {
    if (!child.classList.contains("daybreak")) child.remove();
  }
  lastGroup = null;
  lastKind = null;
  typing = null;
}

const EMPTY_GREETING = "Halo. Saya AXO AGENT, agen terminal berbasis Hermes. Tanyakan apa saja.";

function greeting() {
  bubble("agent", EMPTY_GREETING);
  lastGroup = null;
  lastKind = null;
  showSuggestions();
}

// Starter prompts, the way iOS apps offer a first tap instead of a blank box.
const SUGGESTIONS = ["Lihat isi folder ini", "Jalankan tes", "Ringkas README"];

let suggestions = null;

function hideSuggestions() {
  suggestions?.remove();
  suggestions = null;
}

function showSuggestions() {
  hideSuggestions();
  suggestions = document.createElement("div");
  suggestions.className = "suggestions";
  for (const text of SUGGESTIONS) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "suggestion";
    button.textContent = text;
    button.addEventListener("click", () => {
      input.value = text;
      autoGrow();
      form.requestSubmit();
    });
    suggestions.append(button);
  }
  transcript.append(suggestions);
  scrollToEnd();
}

function renderMessage(message) {
  const role = message.role ?? "";
  const content = message.content ?? "";
  if (role === "user") {
    bubble("user", content);
  } else if (role === "assistant" && content) {
    bubble("agent", content);
  } else if (role === "tool") {
    const firstLine = (content.trim().split("\n")[0] ?? "").replace(/^↳\s*/, "");
    chip(firstLine.slice(0, 240));
  }
}

function relativeTime(seconds) {
  const ago = Math.max(0, Math.round(Date.now() / 1000 - seconds));
  if (ago < 60) return "baru saja";
  if (ago < 3600) return `${Math.round(ago / 60)} menit lalu`;
  if (ago < 86_400) return `${Math.round(ago / 3600)} jam lalu`;
  return `${Math.round(ago / 86_400)} hari lalu`;
}

function renderSessions(sessions) {
  sessionList.replaceChildren();
  if (!sessions.length) {
    const empty = document.createElement("p");
    empty.className = "row-empty";
    empty.textContent = "Belum ada percakapan.";
    sessionList.append(empty);
    return;
  }
  for (const session of sessions) {
    const row = document.createElement("button");
    row.type = "button";
    row.className = "row-item";
    row.dataset.id = session.id;
    row.setAttribute("aria-current", session.active ? "true" : "false");

    const text = document.createElement("span");
    text.className = "row-text";
    const title = document.createElement("strong");
    title.textContent = session.title || "Tanpa judul";
    const meta = document.createElement("small");
    meta.textContent = `${session.messages} pesan · ${relativeTime(session.updated_at)}`;
    text.append(title, meta);

    const check = document.createElement("span");
    check.className = "row-check";
    check.textContent = session.active ? "✓" : "";

    row.append(text, check);
    row.addEventListener("click", () => {
      if (busy || session.active) {
        closeSheet();
        return;
      }
      activate(session.id);
    });
    sessionList.append(row);
  }
}

async function loadSessions() {
  const response = await apiFetch("/api/sessions");
  if (!response.ok) return null;
  const sessions = await response.json();
  renderSessions(sessions);
  activeSession = sessions.find((session) => session.active)?.id ?? null;
  return activeSession;
}

async function showSession(id) {
  clearTranscript();
  const response = await apiFetch(`/api/sessions/${encodeURIComponent(id)}`);
  if (response.ok) {
    const messages = await response.json();
    if (messages.length) {
      for (const message of messages) renderMessage(message);
    } else {
      greeting();
    }
    scrollToEnd();
  }
}

async function activate(id) {
  const response = await apiFetch(`/api/sessions/${encodeURIComponent(id)}/activate`, {
    method: "POST",
  });
  if (!response.ok) {
    chip("gagal membuka percakapan", "error");
    return;
  }
  activeSession = id;
  closeSheet();
  await loadSessions();
  await showSession(id);
  input.focus();
}

function openSheet() {
  sheet.dataset.open = "true";
  sheet.setAttribute("aria-hidden", "false");
  loadSessions();
}

function closeSheet() {
  sheet.dataset.open = "false";
  sheet.setAttribute("aria-hidden", "true");
  openSessions.focus({ preventScroll: true });
}

openSessions.addEventListener("click", openSheet);

for (const closer of sheet.querySelectorAll("[data-close]")) {
  closer.addEventListener("click", closeSheet);
}

document.addEventListener("keydown", (event) => {
  if (event.key === "Escape" && sheet.dataset.open === "true") closeSheet();
});

newSession.addEventListener("click", async () => {
  if (busy) return;
  const response = await apiFetch("/api/sessions", { method: "POST" });
  if (!response.ok) {
    chip("gagal membuat percakapan", "error");
    return;
  }
  const created = await response.json();
  activeSession = created.id;
  clearTranscript();
  greeting();
  closeSheet();
  await loadSessions();
  input.focus();
});

// ------------------------------------------------------------------- a turn

async function streamTurn(message) {
  const response = await apiFetch("/api/chat", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ message }),
  });
  if (!response.ok || !response.body) {
    throw new Error(`server menolak: ${response.status}`);
  }

  const reader = response.body.getReader();
  const decoder = new TextDecoder();
  let buffer = "";
  let answer = null;
  let answerText = "";

  for (;;) {
    const { value, done } = await reader.read();
    if (done) break;
    buffer += decoder.decode(value, { stream: true });

    let split;
    while ((split = buffer.indexOf("\n\n")) !== -1) {
      const frameText = buffer.slice(0, split);
      buffer = buffer.slice(split + 2);
      const event = /^event:\s*(.*)$/m.exec(frameText)?.[1] ?? "message";
      const data = frameText
        .split("\n")
        .filter((line) => line.startsWith("data:"))
        .map((line) => line.slice(5).trim())
        .join("\n");
      if (!data) continue;

      if (event === "phase") {
        setPhase(data);
      } else if (event === "text") {
        hideTyping();
        if (!answer) answer = bubble("agent", "");
        // The server JSON-encodes chunks so newlines survive SSE framing.
        const chunk = JSON.parse(data);
        answerText += chunk;
        answer.textContent += chunk;
        scrollToEnd();
      } else if (event === "tool") {
        hideTyping();
        const started = data.startsWith("▸");
        chip(data, started ? "" : "done");
        if (!answer && !started) showTyping();
      } else if (event === "error") {
        hideTyping();
        chip(data, "error");
        setPhase("error");
      } else if (event === "reasoning") {
        // Reasoning stays out of the transcript on purpose; the phase covers it.
        setPhase("thinking");
      } else if (event === "cancelled") {
        hideTyping();
        chip(data || "turn dibatalkan");
        setPhase("idle");
      } else if (event === "compacted") {
        chip("konteks diringkas menjadi catatan serah-terima");
      } else if (event === "usage") {
        try {
          const usage = JSON.parse(data);
          chip(
            `${usage.iterations} iterasi · ${usage.tool_calls} tool · ~${usage.input_tokens} token input${usage.compacted ? " · diringkas" : ""}`,
          );
        } catch {
          /* older server without usage */
        }
      }
    }
  }
  hideTyping();
  if (answer) setRichText(answer, answerText);
  else bubble("agent", "(tidak ada jawaban)");
}

form.addEventListener("submit", async (event) => {
  event.preventDefault();
  if (busy) return;
  const message = input.value.trim();
  if (!message) return;

  hideSuggestions();
  bubble("user", message);
  input.value = "";
  autoGrow();
  showTyping();

  busy = true;
  send.disabled = true;
  stop.hidden = false;
  setPhase("thinking");
  try {
    await streamTurn(message);
    setPhase("idle");
    await loadSessions();
  } catch (error) {
    hideTyping();
    chip(String(error), "error");
    setPhase("error");
  } finally {
    busy = false;
    send.disabled = false;
    stop.hidden = true;
    input.focus();
  }
});

stop.addEventListener("click", async () => {
  stop.disabled = true;
  try {
    const response = await apiFetch("/api/cancel", { method: "POST" });
    chip(response.ok ? "menghentikan turn…" : "tidak ada turn yang berjalan");
  } catch (error) {
    chip(String(error), "error");
  } finally {
    stop.disabled = false;
  }
});

// The mockup status bar shows a real clock, so it never looks frozen.
const clockEl = document.getElementById("sb-time");

function tickClock() {
  if (!clockEl) return;
  clockEl.textContent = new Date().toLocaleTimeString("id-ID", {
    hour: "2-digit",
    minute: "2-digit",
    hour12: false,
  });
}

tickClock();
setInterval(tickClock, 20_000);

input.addEventListener("input", autoGrow);
input.addEventListener("keydown", (event) => {
  if (event.key === "Enter" && !event.shiftKey) {
    event.preventDefault();
    form.requestSubmit();
  }
});

apiFetch("/api/status")
  .then((response) => response.json())
  .then((status) => {
    document.title = `AXO AGENT · ${status.model}`;
    phaseEl.title = `${status.functional_tools}/${status.tools} tool siap · ${status.toolsets} toolset`;
  })
  .catch(() => {});

setPhase("idle");

loadSessions().then((active) => {
  if (active) showSession(active);
  else greeting();
});

input.focus();
