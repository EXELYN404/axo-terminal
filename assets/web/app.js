/* AXO AGENT — the web client.
 *
 * Markup and classes are Axo's (`muse/`); this file only fills them with the
 * engine's data. Nothing here decides how the agent thinks: every turn goes
 * through `POST /api/chat` and the same core the CLI uses.
 */
"use strict";

const $ = (id) => document.getElementById(id);
const svg = (name, cls = "i") => `<svg class="${cls}"><use href="#i-${name}"/></svg>`;

const S = {
  token: "",
  screen: "home",
  page: "chat",
  session: "",
  sessions: [],
  models: { current: "", models: [], byok: false, provider: "" },
  settings: null,
  env: {},
  memory: { memory: "", user: "", soul: "", limit: 4000 },
  tools: [],
  skills: [],
  todos: [],
  usage: { input: 0, output: 0 },
  context: { used: 0, limit: 128000 },
  phase: "idle",
  mode: "chat",
  queue: [],
  memoryTab: "memory",
  hits: [],
  openTool: "",
};

const MODES = [
  { id: "chat", label: "Chat", icon: "chat", hint: "Kirim apa adanya", instruction: "" },
  {
    id: "document",
    label: "Dokumen",
    icon: "doc",
    hint: "Judul, lalu bagian berjudul",
    instruction:
      "Answer as a structured document: start with a title, then headed sections with prose and lists.",
  },
  {
    id: "research",
    label: "Riset",
    icon: "telescope",
    hint: "Temuan, bukti, pertanyaan terbuka",
    instruction:
      "Answer as a research brief: findings first, then evidence with sources, then open questions.",
  },
  {
    id: "coding",
    label: "Koding",
    icon: "code",
    hint: "File, perubahan, cara verifikasi",
    instruction:
      "Answer as a coding task: show the exact files and code changes, then how to verify them.",
  },
  {
    id: "slides",
    label: "Slide",
    icon: "slides",
    hint: "Satu judul per slide",
    instruction:
      "Answer as slide content: one heading per slide with at most five short bullets and no images.",
  },
  {
    id: "spreadsheet",
    label: "Tabel",
    icon: "table",
    hint: "Header lalu satu baris per data",
    instruction:
      "Answer as a table: header row first, one record per row, and no prose outside a short note.",
  },
];

const PHASE_TEXT = {
  idle: "siap",
  thinking: "berpikir",
  streaming: "menulis",
  tool: "menjalankan alat",
  done: "siap",
  error: "gagal",
};

const PROMPTS = [
  { icon: "folder", text: "Lihat isi direktori kerja dan ringkas strukturnya" },
  { icon: "code", text: "Jalankan tes proyek ini dan jelaskan hasilnya" },
  { icon: "globe", text: "Cari berita terbaru soal model bahasa lokal" },
  { icon: "spark", text: "Buat rencana kerja tiga langkah untuk tugas ini" },
];

/* ------------------------------------------------------------------ api */

function api(path, options = {}) {
  const headers = Object.assign({}, options.headers);
  if (S.token) headers.authorization = `Bearer ${S.token}`;
  if (options.body && !headers["content-type"]) headers["content-type"] = "application/json";
  return fetch(path, Object.assign({}, options, { headers }));
}

async function json(path, options) {
  const response = await api(path, options);
  if (!response.ok) {
    const detail = await response.text();
    throw new Error(detail || `${response.status} ${response.statusText}`);
  }
  const type = response.headers.get("content-type") || "";
  return type.includes("json") ? response.json() : response.text();
}

/* ------------------------------------------------------------- helpers */

function escapeHtml(value) {
  return String(value == null ? "" : value)
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

function inline(text) {
  return escapeHtml(text)
    .replace(/`([^`]+)`/g, "<code>$1</code>")
    .replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>")
    .replace(/(^|\s)\*([^*\n]+)\*/g, "$1<em>$2</em>")
    .replace(/\[([^\]]+)\]\((https?:[^)\s]+)\)/g, '<a href="$2" target="_blank" rel="noreferrer">$1</a>');
}

/** Small Markdown subset: fences, headings, lists, quotes, tables, rules. */
function markdown(source) {
  const lines = String(source || "").split("\n");
  const out = [];
  let list = null;
  let fence = false;
  let code = [];
  let table = null;

  const closeList = () => {
    if (list) {
      out.push(`</${list}>`);
      list = null;
    }
  };
  const closeTable = () => {
    if (table) {
      out.push(`</tbody></table>`);
      table = null;
    }
  };

  for (const line of lines) {
    if (line.trim().startsWith("```")) {
      if (fence) {
        out.push(`<pre><code>${escapeHtml(code.join("\n"))}</code></pre>`);
        code = [];
        fence = false;
      } else {
        closeList();
        closeTable();
        fence = true;
      }
      continue;
    }
    if (fence) {
      code.push(line);
      continue;
    }
    if (!line.trim()) {
      closeList();
      closeTable();
      continue;
    }
    const heading = line.match(/^(#{1,3})\s+(.*)$/);
    if (heading) {
      closeList();
      closeTable();
      const level = heading[1].length;
      out.push(`<h${level}>${inline(heading[2])}</h${level}>`);
      continue;
    }
    if (/^(\s*)([-*]|\d+\.)\s+/.test(line)) {
      closeTable();
      const ordered = /^\s*\d+\./.test(line);
      const want = ordered ? "ol" : "ul";
      if (list !== want) {
        closeList();
        out.push(`<${want}>`);
        list = want;
      }
      out.push(`<li>${inline(line.replace(/^(\s*)([-*]|\d+\.)\s+/, ""))}</li>`);
      continue;
    }
    if (line.startsWith(">")) {
      closeList();
      closeTable();
      out.push(`<blockquote>${inline(line.replace(/^>\s?/, ""))}</blockquote>`);
      continue;
    }
    if (/^\|.*\|$/.test(line)) {
      closeList();
      const cells = line.slice(1, -1).split("|").map((cell) => cell.trim());
      if (cells.every((cell) => /^:?-{2,}:?$/.test(cell))) continue;
      if (!table) {
        out.push("<table><tbody>");
        table = true;
      }
      out.push(`<tr>${cells.map((cell) => `<td>${inline(cell)}</td>`).join("")}</tr>`);
      continue;
    }
    if (/^---+$/.test(line.trim())) {
      closeList();
      closeTable();
      out.push("<hr/>");
      continue;
    }
    closeList();
    closeTable();
    out.push(`<p>${inline(line)}</p>`);
  }
  if (fence && code.length) out.push(`<pre><code>${escapeHtml(code.join("\n"))}</code></pre>`);
  closeList();
  closeTable();
  return out.join("");
}

function toast(message) {
  const box = $("toast");
  box.textContent = message;
  box.hidden = false;
  clearTimeout(toast.timer);
  toast.timer = setTimeout(() => {
    box.hidden = true;
  }, 2600);
}

/** Session rows carry Unix seconds; ISO strings and millis also arrive. */
function toDate(value) {
  if (typeof value === "number") return new Date(value < 1e12 ? value * 1000 : value);
  const numeric = Number(value);
  if (String(value).trim() !== "" && !Number.isNaN(numeric)) return toDate(numeric);
  return new Date(value);
}

function timeOfDay(value) {
  const date = toDate(value);
  if (Number.isNaN(date.getTime())) return "";
  return date.toLocaleTimeString("id-ID", { hour: "2-digit", minute: "2-digit" });
}

function dayGroup(value) {
  const date = toDate(value);
  const today = new Date();
  today.setHours(0, 0, 0, 0);
  const start = today.getTime();
  const at = Number.isNaN(date.getTime()) ? Date.now() : date.getTime();
  if (at >= start) return "Hari ini";
  if (at >= start - 86400000) return "Kemarin";
  if (at >= start - 7 * 86400000) return "Minggu ini";
  return "Lebih lama";
}

/** The catalogue is `model|provider`; the UI shows both and sends the model. */
function modelEntries() {
  const seen = new Map();
  for (const entry of S.models.models || []) {
    const [name, provider] = String(entry).split("|");
    if (!seen.has(name)) seen.set(name, provider || "");
  }
  return [...seen.entries()].map(([name, provider]) => ({ name, provider }));
}

function compact(value) {
  if (value >= 1000) return `${(value / 1000).toFixed(value >= 10000 ? 0 : 1)}k`;
  return String(value);
}

/* --------------------------------------------------------------- theme */

function applyTheme(theme) {
  document.documentElement.dataset.theme = theme;
  localStorage.setItem("axo.theme", theme);
  const icon = theme === "dark" ? "sun" : "moon";
  for (const id of ["home-theme", "page-theme"]) {
    const button = $(id);
    if (button) button.innerHTML = svg(icon);
  }
  const meta = document.querySelector('meta[name="theme-color"]');
  if (meta) meta.setAttribute("content", theme === "dark" ? "#000000" : "#fcfcfc");
}

function toggleTheme() {
  applyTheme(document.documentElement.dataset.theme === "dark" ? "light" : "dark");
}

/* -------------------------------------------------------------- screens */

const TABS = [
  { id: "chat", icon: "chat", label: "Chat" },
  { id: "memory", icon: "brain", label: "Memori" },
  { id: "tools", icon: "tool", label: "Alat" },
  { id: "todo", icon: "check-square", label: "Todo" },
  { id: "settings", icon: "sliders", label: "Setelan" },
];

function buildTabBar() {
  const bar = $("tabbar");
  bar.style.setProperty("--tab-count", TABS.length);
  bar.innerHTML =
    '<span class="tab-selection" aria-hidden="true"></span>' +
    TABS.map(
      (tab) => `
      <a href="#" role="button" data-tab="${tab.id}" aria-label="${tab.label}">
        ${svg(tab.icon, "i")}
        <span class="sr-only">${tab.label}</span>
      </a>`,
    ).join("");
  bar.querySelectorAll("[data-tab]").forEach((link) => {
    link.addEventListener("click", (event) => {
      event.preventDefault();
      go(tab0(link.dataset.tab));
    });
  });
}

function tab0(id) {
  return id;
}

function markTabs(id) {
  const index = TABS.findIndex((tab) => tab.id === id);
  const bar = $("tabbar");
  bar.style.setProperty("--tab-index", index < 0 ? 0 : index);
  bar.querySelectorAll("[data-tab]").forEach((link) => {
    if (link.dataset.tab === id) link.setAttribute("aria-current", "page");
    else link.removeAttribute("aria-current");
  });
}

function show(screen) {
  S.screen = screen;
  $("screen-home").hidden = screen !== "home";
  $("screen-chat").hidden = screen !== "chat";
  $("screen-page").hidden = screen !== "page";
}

function go(tab) {
  if (tab === "chat") {
    S.page = "chat";
    markTabs("chat");
    if (S.session && threadHasContent()) show("chat");
    else show("home");
    return;
  }
  S.page = tab;
  markTabs(tab);
  show("page");
  renderPage();
}

function threadHasContent() {
  return $("thread").childElementCount > 0;
}

/* ------------------------------------------------------------- composer */

function composerHtml(scope) {
  const mode = MODES.find((item) => item.id === S.mode) || MODES[0];
  return `
    <div class="axo-queue" data-queue hidden></div>
    <div class="axo-composer">
      <div class="axo-mode-anchor">
        <button type="button" class="axo-mode-toggle" data-mode-toggle aria-haspopup="menu" aria-expanded="false">
          ${svg(mode.icon, "i i--sm")}
          <span data-mode-label>${mode.label}</span>
          <svg class="axo-mode-chevron" data-open="false" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 15l6-6 6 6"/></svg>
        </button>
        <div class="axo-mode-popover" data-mode-popover role="menu" hidden>
          <p class="axo-mode-title">Mode jawaban</p>
          ${MODES.map(
            (item) => `
            <button type="button" class="axo-mode-item" data-mode="${item.id}" data-active="${item.id === S.mode}" role="menuitemradio">
              <span class="axo-mode-icon">${svg(item.icon, "i i--sm")}</span>
              <span class="axo-mode-copy"><strong>${item.label}</strong><small>${item.hint}</small></span>
            </button>`,
          ).join("")}
        </div>
      </div>
      <div class="axo-composer-line">
        <div class="axo-composer-field">
          <textarea data-input rows="1" placeholder="Tanya apa saja, atau minta satu tugas…"></textarea>
        </div>
        <div class="axo-composer-actions">
          <button type="button" class="axo-send" data-send aria-label="Kirim">${svg("arrow-up", "i i--sm")}</button>
        </div>
      </div>
    </div>
    <div class="composer-meta">
      <span data-phase>siap</span>
      <span data-usage>0 masuk · 0 keluar</span>
      <span class="context-meter" title="Konteks"><i data-context></i></span>
    </div>`;
}

function buildComposers() {
  for (const dock of document.querySelectorAll("[data-dock]")) {
    dock.innerHTML = composerHtml(dock.dataset.dock);
    const scope = dock;
    const input = scope.querySelector("[data-input]");
    const send = scope.querySelector("[data-send]");
    const toggle = scope.querySelector("[data-mode-toggle]");
    const popover = scope.querySelector("[data-mode-popover]");

    input.addEventListener("input", () => autoGrow(input));
    input.addEventListener("keydown", (event) => {
      if (event.key === "Enter" && !event.shiftKey) {
        event.preventDefault();
        submit(scope);
      }
    });
    send.addEventListener("click", () => {
      if (S.phase === "thinking" || S.phase === "streaming" || S.phase === "tool") stopTurn();
      else submit(scope);
    });
    toggle.addEventListener("click", () => {
      const open = popover.hidden;
      popover.hidden = !open;
      toggle.setAttribute("aria-expanded", String(open));
      toggle.querySelector(".axo-mode-chevron").dataset.open = String(open);
    });
    popover.querySelectorAll("[data-mode]").forEach((item) => {
      item.addEventListener("click", () => {
        S.mode = item.dataset.mode;
        popover.hidden = true;
        toggle.setAttribute("aria-expanded", "false");
        toggle.querySelector(".axo-mode-chevron").dataset.open = "false";
        refreshComposerModes();
      });
    });
    scope.addEventListener("click", (event) => {
      if (!popover.hidden && !scope.querySelector(".axo-mode-anchor").contains(event.target)) {
        popover.hidden = true;
        toggle.setAttribute("aria-expanded", "false");
      }
    });
    scope.querySelector("[data-queue]").addEventListener("click", (event) => {
      const button = event.target.closest("[data-unqueue]");
      if (!button) return;
      S.queue.splice(Number(button.dataset.unqueue), 1);
      renderQueue();
    });
  }
  refreshComposerModes();
}

function refreshComposerModes() {
  const mode = MODES.find((item) => item.id === S.mode) || MODES[0];
  for (const dock of document.querySelectorAll("[data-dock]")) {
    const toggle = dock.querySelector("[data-mode-toggle]");
    if (toggle) {
      toggle.querySelector("[data-mode-label]").textContent = mode.label;
      toggle.querySelector("svg.i").outerHTML = svg(mode.icon, "i i--sm");
    }
    dock.querySelectorAll("[data-mode]").forEach((item) => {
      item.dataset.active = String(item.dataset.mode === S.mode);
    });
  }
}

function autoGrow(input) {
  input.style.height = "auto";
  input.style.height = `${Math.min(input.scrollHeight, 132)}px`;
}

function applyMode(message) {
  const mode = MODES.find((item) => item.id === S.mode) || MODES[0];
  const trimmed = message.trim();
  if (!mode.instruction || !trimmed || trimmed.startsWith("/")) return message;
  return `${message}\n\n${mode.instruction}`;
}

function submit(scope) {
  const input = scope.querySelector("[data-input]");
  const message = input.value.trim();
  if (!message) return;
  input.value = "";
  autoGrow(input);
  if (S.phase !== "idle" && S.phase !== "done" && S.phase !== "error") {
    S.queue.push(message);
    renderQueue();
    toast("Diantrekan; dikirim setelah giliran ini selesai.");
    return;
  }
  sendTurn(message);
}

/* ---------------------------------------------------------------- turns */

function setPhase(phase) {
  S.phase = phase;
  const label = PHASE_TEXT[phase] || phase;
  for (const node of document.querySelectorAll("[data-phase]")) node.textContent = label;
  const status = $("home-status");
  if (status) status.innerHTML = `<span class="axo-companion-dot"></span><strong>${label}</strong>`;
  const pill = $("chat-phase");
  if (pill) pill.textContent = phase === "idle" || phase === "done" ? sessionTitle() : label;
  for (const avatar of document.querySelectorAll(".companion-avatar")) {
    avatar.classList.toggle("working", phase === "thinking" || phase === "streaming" || phase === "tool");
    avatar.classList.toggle("alive", phase === "idle" || phase === "done");
  }
  const send = document.querySelector(`[data-dock="chat"] [data-send]`);
  for (const dock of document.querySelectorAll("[data-dock]")) {
    const button = dock.querySelector("[data-send]");
    if (!button) continue;
    const running = phase === "thinking" || phase === "streaming" || phase === "tool";
    button.dataset.mode = running ? "stop" : "send";
    button.innerHTML = svg(running ? "stop" : "arrow-up", "i i--sm");
    button.setAttribute("aria-label", running ? "Hentikan" : "Kirim");
  }
  if (send) send.dataset.busy = String(phase !== "idle");
}

function sessionTitle() {
  const found = S.sessions.find((item) => item.id === S.session);
  return (found && found.title) || "Percakapan";
}

function renderQueue() {
  for (const dock of document.querySelectorAll("[data-dock]")) {
    const box = dock.querySelector("[data-queue]");
    if (!box) continue;
    box.hidden = S.queue.length === 0;
    box.innerHTML = S.queue
      .map(
        (text, index) => `
        <span class="queue-item">
          <span>${escapeHtml(text)}</span>
          <button type="button" data-unqueue="${index}" aria-label="Batalkan antrean">${svg("x", "i i--sm")}</button>
        </span>`,
      )
      .join("");
  }
}

async function ensureSession() {
  const hasMessages = $("thread").childElementCount > 0;
  if (S.session && !hasMessages) return S.session;
  if (!S.session) return S.session;
  const created = await json("/api/sessions", { method: "POST", body: "{}" });
  S.session = created.session;
  $("thread").innerHTML = "";
  await loadSessions();
  return S.session;
}

async function sendTurn(rawMessage) {
  const message = applyMode(rawMessage);
  const session = await ensureSession();
  if (!session) {
    toast("Sesi belum siap.");
    return;
  }
  go("chat");
  show("chat");
  appendUser(rawMessage);
  const answer = appendAssistant();
  setPhase("thinking");
  scrollThread();

  let buffer = "";
  let openTool = null;
  try {
    const response = await api("/api/chat", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ message }),
    });
    if (!response.ok || !response.body) throw new Error(await response.text());

    const reader = response.body.getReader();
    const decoder = new TextDecoder();
    let pending = "";
    for (;;) {
      const { value, done } = await reader.read();
      if (done) break;
      pending += decoder.decode(value, { stream: true });
      const chunks = pending.split("\n\n");
      pending = chunks.pop() || "";
      for (const chunk of chunks) {
        const line = chunk.split("\n").find((item) => item.startsWith("data:"));
        if (!line) continue;
        let event;
        try {
          event = JSON.parse(line.slice(5).trim());
        } catch {
          continue;
        }
        if (event.phase === "streaming") {
          setPhase("streaming");
          buffer += event.text || "";
          answer.innerHTML = markdown(buffer);
          const caret = document.createElement("span");
          caret.className = "caret";
          (answer.lastElementChild || answer).appendChild(caret);
          scrollThread();
        } else if (event.phase === "thinking") {
          setPhase("thinking");
        } else if (event.phase === "tool") {
          setPhase("tool");
          openTool = pushToolCall(event, openTool, answer);
          scrollThread();
        } else if (event.phase === "error") {
          throw new Error(event.detail || "giliran gagal");
        } else if (event.phase === "done") {
          if (event.detail && event.detail !== "cancelled") toast(event.detail);
        }
      }
    }
    answer.innerHTML = markdown(buffer) || `<p class="hint">(tidak ada jawaban)</p>`;
    if (buffer.includes("dibatalkan")) toast("Giliran dihentikan.");
  } catch (error) {
    answer.innerHTML = "";
    const box = document.createElement("div");
    box.className = "thread-error";
    box.textContent = String(error.message || error);
    answer.replaceWith(box);
  } finally {
    setPhase("idle");
    await Promise.all([refreshState(), loadMessages()]);
    if (S.queue.length) {
      const next = S.queue.shift();
      renderQueue();
      sendTurn(next);
    }
  }
}

function pushToolCall(event, open, answer) {
  const name = event.tool || "tool";
  const detail = event.detail || "";
  if (open && open.dataset.state === "running" && open.dataset.name === name) {
    open.dataset.state = /exit=[1-9]|error|failed|gagal/i.test(detail) ? "failed" : "done";
    open.querySelector(".tool-output").textContent = detail;
    return null;
  }
  const card = document.createElement("div");
  card.className = "tool-card";
  card.dataset.state = "running";
  card.dataset.name = name;
  card.innerHTML = `
    <button type="button" class="tool-card-head">
      <span class="tool-dot"></span>
      <span class="tool-name">${escapeHtml(name)}</span>
      <span class="tool-args">${escapeHtml(detail)}</span>
      <span class="tool-chevron">${svg("chevron-right", "i i--sm")}</span>
    </button>
    <pre class="tool-output" hidden></pre>`;
  card.querySelector(".tool-card-head").addEventListener("click", () => {
    const output = card.querySelector(".tool-output");
    output.hidden = !output.hidden;
    card.dataset.open = String(!output.hidden);
  });
  const row = document.createElement("div");
  row.className = "thread-row thread-row--agent";
  row.appendChild(card);
  const thread = $("thread");
  if (answer && answer.parentElement === thread) thread.insertBefore(row, answer.parentElement);
  else thread.appendChild(row);
  return card;
}

function appendUser(text) {
  const row = document.createElement("div");
  row.className = "thread-row thread-row--user";
  const bubble = document.createElement("div");
  bubble.className = "axo-bubble-user thread-text";
  bubble.textContent = text;
  row.appendChild(bubble);
  $("thread").appendChild(row);
  return bubble;
}

function appendAssistant() {
  const row = document.createElement("div");
  row.className = "thread-row thread-row--agent";
  const bubble = document.createElement("div");
  bubble.className = "axo-bubble-assistant thread-text";
  row.appendChild(bubble);
  $("thread").appendChild(row);
  return bubble;
}

function appendNotice(text) {
  const row = document.createElement("div");
  row.className = "thread-row thread-row--notice";
  const box = document.createElement("div");
  box.className = "thread-notice";
  box.textContent = text;
  row.appendChild(box);
  $("thread").appendChild(row);
}

function scrollThread() {
  const thread = $("thread");
  thread.scrollTop = thread.scrollHeight;
}

async function stopTurn() {
  try {
    await api("/api/stop", { method: "POST" });
    toast("Menghentikan…");
  } catch (error) {
    toast(String(error.message || error));
  }
}

/* ------------------------------------------------------------- messages */

async function loadMessages() {
  const data = await json("/api/messages");
  const thread = $("thread");
  thread.innerHTML = "";
  let lastAssistant = null;
  for (const message of data.messages || []) {
    if (message.role === "user") {
      appendUser(stripMode(message.content));
    } else if (message.role === "assistant") {
      const bubble = appendAssistant();
      bubble.innerHTML = markdown(message.content);
      lastAssistant = bubble;
    } else if (message.role === "tool") {
      const row = document.createElement("div");
      row.className = "thread-row thread-row--agent";
      row.innerHTML = `
        <div class="tool-card" data-state="done">
          <button type="button" class="tool-card-head">
            <span class="tool-dot"></span>
            <span class="tool-name">${escapeHtml(message.name || "tool")}</span>
            <span class="tool-args">${escapeHtml((message.content || "").split("\n")[0])}</span>
            <span class="tool-chevron">${svg("chevron-right", "i i--sm")}</span>
          </button>
          <pre class="tool-output" hidden>${escapeHtml(message.content || "")}</pre>
        </div>`;
      row.querySelector(".tool-card-head").addEventListener("click", () => {
        const output = row.querySelector(".tool-output");
        output.hidden = !output.hidden;
        row.querySelector(".tool-card").dataset.open = String(!output.hidden);
      });
      thread.appendChild(row);
    }
  }
  if (!thread.childElementCount) {
    appendNotice("Belum ada pesan di percakapan ini.");
  }
  scrollThread();
  requestAnimationFrame(scrollThread);
  return lastAssistant;
}

function stripMode(text) {
  let value = String(text || "");
  for (const mode of MODES) {
    if (!mode.instruction) continue;
    const suffix = `\n\n${mode.instruction}`;
    if (value.endsWith(suffix)) value = value.slice(0, -suffix.length);
  }
  return value;
}

/* ------------------------------------------------------------- sessions */

async function loadSessions() {
  const data = await json("/api/state");
  S.sessions = data.sessions || [];
  S.session = data.session || S.session;
  S.usage = data.usage || S.usage;
  S.context = data.context || S.context;
  renderDrawer();
  renderMeta();
  return data;
}

async function refreshState() {
  try {
    await loadSessions();
  } catch (error) {
    toast(String(error.message || error));
  }
}

function renderMeta() {
  const usage = `${compact(S.usage.input || 0)} masuk · ${compact(S.usage.output || 0)} keluar`;
  for (const node of document.querySelectorAll("[data-usage]")) node.textContent = usage;
  const used = S.context.used || 0;
  const limit = S.context.limit || 128000;
  const percent = Math.min(100, Math.round((used / limit) * 100));
  for (const bar of document.querySelectorAll("[data-context]")) bar.style.width = `${percent}%`;
  const pill = $("chat-phase");
  if (pill && (S.phase === "idle" || S.phase === "done")) pill.textContent = sessionTitle();
}

function renderDrawer() {
  const query = ($("drawer-search").value || "").trim().toLowerCase();
  const list = $("drawer-list");
  const groups = new Map();
  for (const session of S.sessions) {
    const title = session.title || "Tanpa judul";
    if (query && !title.toLowerCase().includes(query)) continue;
    const key = dayGroup(session.updated_at || session.created_at);
    if (!groups.has(key)) groups.set(key, []);
    groups.get(key).push(session);
  }
  if (!groups.size) {
    list.innerHTML = `<p class="drawer-empty">${query ? "Tidak ada percakapan yang cocok." : "Belum ada percakapan."}</p>`;
  } else {
    list.innerHTML = [...groups.entries()]
      .map(
        ([label, items]) => `
        <section>
          <p class="axo-drawer-group-label">${label}</p>
          ${items
            .map(
              (session) => `
            <div class="axo-drawer-row">
              <button type="button" class="axo-drawer-item" data-session="${escapeHtml(session.id)}" data-active="${session.id === S.session}">
                <strong>${escapeHtml(session.title || "Tanpa judul")}</strong>
                <small>${timeOfDay(session.updated_at || session.created_at)} · ${session.messages || 0} pesan</small>
              </button>
              <button type="button" class="axo-drawer-more" data-more="${escapeHtml(session.id)}" aria-label="Aksi percakapan">
                ${svg("more", "i i--sm")}
              </button>
            </div>`,
            )
            .join("")}
        </section>`,
      )
      .join("");
    list.querySelectorAll("[data-session]").forEach((button) => {
      button.addEventListener("click", () => openSession(button.dataset.session));
    });
    list.querySelectorAll("[data-more]").forEach((button) => {
      button.addEventListener("click", (event) => {
        event.stopPropagation();
        const session = S.sessions.find((item) => item.id === button.dataset.more);
        openSessionSheet(session);
      });
    });
  }
  if (query && S.hits.length) {
    const titles = new Map(S.sessions.map((session) => [session.id, session.title || "Tanpa judul"]));
    list.insertAdjacentHTML(
      "beforeend",
      `<section id="drawer-hits">
        <p class="axo-drawer-group-label">Cocok di pesan</p>
        ${S.hits
          .map(
            (hit) => `
          <div class="axo-drawer-row">
            <button type="button" class="axo-drawer-item" data-session="${escapeHtml(hit.session)}">
              <strong>${escapeHtml(titles.get(hit.session) || hit.session)}</strong>
              <small>${escapeHtml(hit.content || "")}</small>
            </button>
          </div>`,
          )
          .join("")}
      </section>`,
    );
    list.querySelectorAll("#drawer-hits [data-session]").forEach((button) => {
      button.addEventListener("click", () => openSession(button.dataset.session));
    });
  }
  $("drawer-footer").textContent = `${S.sessions.length} percakapan · tersimpan di ${S.env.home || "AXO_HOME"}`;
}

async function openSession(id) {
  try {
    await json(`/api/sessions/${encodeURIComponent(id)}/activate`, { method: "POST" });
    S.session = id;
    closeDrawer();
    await loadMessages();
    show("chat");
    markTabs("chat");
    renderMeta();
    renderDrawer();
  } catch (error) {
    toast(String(error.message || error));
  }
}

async function newSession() {
  try {
    const data = await json("/api/sessions", { method: "POST", body: "{}" });
    S.session = data.session;
    $("thread").innerHTML = "";
    closeDrawer();
    show("home");
    markTabs("chat");
    await loadSessions();
    toast("Percakapan baru siap.");
  } catch (error) {
    toast(String(error.message || error));
  }
}

/* ---------------------------------------------------------------- pages */

async function renderPage() {
  const body = $("page-body");
  body.innerHTML = `<p class="hint">Memuat…</p>`;
  try {
    if (S.page === "memory") await renderMemory(body);
    else if (S.page === "tools") await renderTools(body);
    else if (S.page === "todo") await renderTodo(body);
    else if (S.page === "settings") await renderSettings(body);
  } catch (error) {
    body.innerHTML = `<div class="thread-error">${escapeHtml(error.message || error)}</div>`;
  }
}

async function renderMemory(body) {
  const data = await json("/api/memory");
  const soul = await json("/api/soul");
  S.memory = { memory: data.memory || "", user: data.user || "", soul: soul.body || "", limit: data.limit || 4000 };
  const tab = S.memoryTab;
  const value = tab === "soul" ? S.memory.soul : tab === "user" ? S.memory.user : S.memory.memory;
  body.innerHTML = `
    <div class="page-head">
      <h1 class="axo-page-title">Memori</h1>
      <p class="axo-page-sub">Dibaca setiap giliran. Yang tersimpan di sini tidak pernah dipotong demi token.</p>
    </div>
    <div class="page-card">
      <div class="segmented">
        <button type="button" data-memtab="memory" data-active="${tab === "memory"}">MEMORY.md</button>
        <button type="button" data-memtab="user" data-active="${tab === "user"}">USER.md</button>
        <button type="button" data-memtab="soul" data-active="${tab === "soul"}">SOUL.md</button>
      </div>
      <label class="field">
        <textarea id="memory-text" spellcheck="false">${escapeHtml(value)}</textarea>
      </label>
      <p class="hint" id="memory-budget">${value.length} / ${S.memory.limit} karakter${
        tab === "soul" ? " · dibatasi 8000" : ""
      }</p>
      <div class="page-actions" style="margin-top:10px">
        <button type="button" class="page-button page-button--primary" id="memory-save">Simpan</button>
      </div>
    </div>
    <div class="page-card page-card--quiet">
      <h2>Berkas</h2>
      <div class="page-row"><span>MEMORY.md</span><span>${escapeHtml(S.env.home || "")}/MEMORY.md</span></div>
      <div class="page-row"><span>USER.md</span><span>${escapeHtml(S.env.home || "")}/USER.md</span></div>
      <div class="page-row"><span>SOUL.md</span><span>${escapeHtml(S.env.home || "")}/SOUL.md</span></div>
    </div>`;

  const text = $("memory-text");
  text.addEventListener("input", () => {
    $("memory-budget").textContent = `${text.value.length} / ${S.memory.limit} karakter${tab === "soul" ? " · dibatasi 8000" : ""}`;
  });
  body.querySelectorAll("[data-memtab]").forEach((button) => {
    button.addEventListener("click", () => {
      S.memoryTab = button.dataset.memtab;
      renderPage();
    });
  });
  $("memory-save").addEventListener("click", async () => {
    try {
      if (tab === "soul") {
        await json("/api/soul", { method: "PUT", body: JSON.stringify({ body: text.value }) });
      } else {
        await json("/api/memory", {
          method: "PUT",
          body: JSON.stringify({ target: tab, body: text.value }),
        });
      }
      toast("Tersimpan.");
    } catch (error) {
      toast(String(error.message || error));
    }
  });
}

async function renderTools(body) {
  const [tools, models, skills] = await Promise.all([
    json("/api/tools"),
    json("/api/models"),
    json("/api/skills"),
  ]);
  S.tools = tools.tools || [];
  S.models = models;
  S.skills = skills.skills || [];
  const list = modelEntries();

  body.innerHTML = `
    <div class="page-head">
      <h1 class="axo-page-title">Alat &amp; model</h1>
      <p class="axo-page-sub">Katalog alat yang dikirim ke model, dan model yang sedang dipakai.</p>
    </div>

    <div class="page-card">
      <h2>Pemakaian</h2>
      <div class="page-stats">
        <div class="page-stat"><strong>${compact(S.usage.input || 0)}</strong><small>token masuk</small></div>
        <div class="page-stat"><strong>${compact(S.usage.output || 0)}</strong><small>token keluar</small></div>
        <div class="page-stat"><strong>${Math.min(100, Math.round(((S.context.used || 0) / (S.context.limit || 128000)) * 100))}%</strong><small>konteks</small></div>
      </div>
    </div>

    <div class="page-card">
      <h2>Model</h2>
      <div class="chip-row">
        <button type="button" class="chip" data-model="auto" data-active="${!list.some(
          (entry) => entry.name === S.models.current,
        )}">Otomatis</button>
        ${list
          .map(
            (entry) =>
              `<button type="button" class="chip" data-model="${escapeHtml(entry.name)}" data-active="${
                entry.name === S.models.current
              }" title="${escapeHtml(entry.provider)}">${escapeHtml(entry.name)}</button>`,
          )
          .join("")}
      </div>
      <p class="hint" style="margin-top:8px">${
        S.models.byok
          ? "BYOK aktif: endpoint dan kunci dari lingkungan."
          : "Rotasi katalog gratis; memilih satu model mengunci rotasi ke model itu."
      }</p>
    </div>

    <div class="page-card">
      <h2>Alat (${S.tools.length})</h2>
      ${S.tools
        .map(
          (tool) => `
        <div class="list-item" data-tool="${escapeHtml(tool.name)}">
          <span style="flex:1 1 auto;min-width:0">
            <strong>${escapeHtml(tool.name)}</strong>
            <small>${escapeHtml((tool.description || "").split("\n")[0])}</small>
          </span>
          <span class="i">${svg("chevron-right", "i i--sm")}</span>
        </div>
        <pre class="tool-schema" data-schema="${escapeHtml(tool.name)}" hidden>${escapeHtml(
          JSON.stringify(tool.parameters || {}, null, 2),
        )}</pre>`,
        )
        .join("")}
    </div>

    <div class="page-card">
      <h2>Skill (${S.skills.length})</h2>
      ${
        S.skills.length
          ? S.skills
              .map(
                (skill) => `
        <button type="button" class="list-item" data-skill="${escapeHtml(skill.name)}">
          <span style="flex:1 1 auto;min-width:0">
            <strong>${escapeHtml(skill.name)}</strong>
            <small>${escapeHtml(skill.description || "")}</small>
          </span>
          <span class="i">${svg("chevron-right", "i i--sm")}</span>
        </button>`,
              )
              .join("")
          : `<p class="list-empty">Belum ada skill di ${escapeHtml(skills.dir || "AXO_HOME/skills")}.</p>`
      }
    </div>`;

  body.querySelectorAll("[data-model]").forEach((button) => {
    button.addEventListener("click", async () => {
      try {
        await json("/api/models", {
          method: "POST",
          body: JSON.stringify({ model: button.dataset.model }),
        });
        toast(button.dataset.model === "auto" ? "Rotasi otomatis." : `Model dikunci: ${button.dataset.model}`);
        await loadSessions();
        renderPage();
      } catch (error) {
        toast(String(error.message || error));
      }
    });
  });
  body.querySelectorAll("[data-tool]").forEach((row) => {
    row.addEventListener("click", () => {
      const schema = body.querySelector(`[data-schema="${row.dataset.tool}"]`);
      if (schema) schema.hidden = !schema.hidden;
    });
  });
  body.querySelectorAll("[data-skill]").forEach((row) => {
    row.addEventListener("click", () => openSkill(row.dataset.skill));
  });
}

async function openSkill(name) {
  try {
    const data = await json(`/api/skills/${encodeURIComponent(name)}`);
    openSheet(`
      <p class="sheet-title">${escapeHtml(name)}</p>
      <pre class="tool-schema" style="max-height:52vh">${escapeHtml(data.body || "")}</pre>
      <div class="axo-sheet-row"><button type="button" class="axo-sheet-button" data-close> Tutup</button></div>`);
  } catch (error) {
    toast(String(error.message || error));
  }
}

async function renderTodo(body) {
  const data = await json("/api/todos");
  const todos = Array.isArray(data.todos) ? data.todos : [];
  S.todos = todos;
  body.innerHTML = `
    <div class="page-head">
      <h1 class="axo-page-title">Todo</h1>
      <p class="axo-page-sub">Daftar kerja sesi ini, ditulis oleh alat <code>todo_list</code>.</p>
    </div>
    <div class="page-card">
      ${
        todos.length
          ? todos
              .map((todo) => {
                const done = todo.status === "completed" || todo.done === true;
                return `<div class="list-item">
                  <span class="i">${svg(done ? "check-square" : "chevron-right", "i i--sm")}</span>
                  <span style="flex:1 1 auto;min-width:0"><strong>${escapeHtml(todo.content || todo.title || "")}</strong>
                  <small>${escapeHtml(todo.status || (done ? "completed" : "pending"))}</small></span>
                </div>`;
              })
              .join("")
          : `<p class="list-empty">Belum ada todo. Minta agen menyusun rencana, nanti daftarnya muncul di sini.</p>`
      }
    </div>
    <div class="page-card page-card--quiet">
      <h2>Sesi</h2>
      <div class="page-row"><span>ID</span><span>${escapeHtml(S.session)}</span></div>
      <div class="page-row"><span>Judul</span><span>${escapeHtml(sessionTitle())}</span></div>
    </div>`;
}

async function renderSettings(body) {
  const data = await json("/api/settings");
  S.settings = data.settings || {};
  S.env = { home: data.home, workspace: data.workspace, bind: data.bind };
  const settings = S.settings;
  body.innerHTML = `
    <div class="page-head">
      <h1 class="axo-page-title">Setelan</h1>
      <p class="axo-page-sub">Berlaku langsung untuk giliran berikutnya dan disimpan ke AXO_HOME/config.json.</p>
    </div>
    <div class="page-card">
      <h2>Perilaku agen</h2>
      <label class="field"><span>Temperature</span><input type="number" id="set-temperature" min="0" max="2" step="0.05" value="${Number(settings.temperature).toFixed(2)}" /></label>
      <label class="field"><span>Iterasi maksimum per giliran</span><input type="number" id="set-iterations" min="1" max="200" step="1" value="${settings.max_iterations}" /></label>
      <label class="field"><span>Batas konteks (token)</span><input type="number" id="set-context" min="2000" max="2000000" step="1000" value="${settings.context_window}" /></label>
      <label class="field"><span>Budget memori (karakter)</span><input type="number" id="set-memory" min="200" max="40000" step="100" value="${settings.memory_limit}" /></label>
      <button type="button" class="page-button page-button--primary" id="settings-save">Simpan &amp; terapkan</button>
    </div>
    <div class="page-card">
      <h2>Percakapan</h2>
      <div class="page-actions">
        <button type="button" class="page-button" id="session-export">${svg("download", "i i--sm")} Ekspor Markdown</button>
        <button type="button" class="page-button page-button--danger" id="session-delete">${svg("trash", "i i--sm")} Hapus sesi</button>
      </div>
    </div>
    <div class="page-card">
      <h2>Tampilan</h2>
      <div class="page-actions">
        <button type="button" class="page-button" id="theme-toggle">${svg("moon", "i i--sm")} Ganti tema</button>
      </div>
    </div>
    <div class="page-card page-card--quiet">
      <h2>Lingkungan</h2>
      <div class="page-row"><span>Workspace</span><span>${escapeHtml(data.workspace || "")}</span></div>
      <div class="page-row"><span>AXO home</span><span>${escapeHtml(data.home || "")}</span></div>
      <div class="page-row"><span>Bind</span><span>${escapeHtml(data.bind || "")}</span></div>
      <div class="page-row"><span>Provider</span><span>${escapeHtml(data.provider || "")}</span></div>
      <div class="page-row"><span>Model</span><span>${escapeHtml(data.model || "")}</span></div>
      <div class="page-row"><span>BYOK</span><span>${data.byok ? "aktif" : "tidak"}</span></div>
      <div class="page-row"><span>Batas alat</span><span>${data.tool_timeout || 600}s</span></div>
      <div class="page-row"><span>Filter alat</span><span>${escapeHtml(data.tool_filter || "semua")}</span></div>
    </div>`;

  $("settings-save").addEventListener("click", async () => {
    try {
      const payload = {
        temperature: Number($("set-temperature").value),
        max_iterations: Number($("set-iterations").value),
        context_window: Number($("set-context").value),
        memory_limit: Number($("set-memory").value),
      };
      await json("/api/settings", { method: "PUT", body: JSON.stringify(payload) });
      toast("Setelan diterapkan.");
      await loadSessions();
    } catch (error) {
      toast(String(error.message || error));
    }
  });
  $("theme-toggle").addEventListener("click", toggleTheme);
  $("session-export").addEventListener("click", exportSession);
  $("session-delete").addEventListener("click", () => {
    const session = S.sessions.find((item) => item.id === S.session);
    openSessionSheet(session, "delete");
  });
}

async function exportSession() {
  try {
    const response = await api(`/api/sessions/${encodeURIComponent(S.session)}/export?format=md`);
    const text = await response.text();
    const blob = new Blob([text], { type: "text/markdown" });
    const url = URL.createObjectURL(blob);
    const link = document.createElement("a");
    link.href = url;
    link.download = `${S.session}.md`;
    link.click();
    URL.revokeObjectURL(url);
    toast("Transkrip diekspor.");
  } catch (error) {
    toast(String(error.message || error));
  }
}

/* --------------------------------------------------------------- sheets */

function openSheet(html) {
  $("sheet-body").innerHTML = html;
  $("sheet").hidden = false;
  $("sheet-body").querySelectorAll("[data-close]").forEach((button) => {
    button.addEventListener("click", closeSheet);
  });
}

function closeSheet() {
  $("sheet").hidden = true;
  $("sheet-body").innerHTML = "";
}

function openSessionSheet(session, mode = "menu") {
  if (!session) return;
  const title = session.title || "Tanpa judul";
  if (mode === "menu") {
    openSheet(`
      <p class="sheet-title">${escapeHtml(title)}</p>
      <button type="button" class="axo-sheet-action" data-act="rename">${svg("pencil", "i i--sm")} Ganti judul</button>
      <button type="button" class="axo-sheet-action" data-act="export">${svg("download", "i i--sm")} Ekspor Markdown</button>
      <button type="button" class="axo-sheet-action axo-sheet-action--danger" data-act="delete">${svg("trash", "i i--sm")} Hapus percakapan</button>
      <button type="button" class="axo-sheet-action axo-sheet-action--muted" data-close>Batal</button>`);
    $("sheet-body").querySelector('[data-act="rename"]').addEventListener("click", () => renameSheet(session));
    $("sheet-body").querySelector('[data-act="export"]').addEventListener("click", async () => {
      try {
        const response = await api(`/api/sessions/${encodeURIComponent(session.id)}/export?format=md`);
        const text = await response.text();
        const blob = new Blob([text], { type: "text/markdown" });
        const url = URL.createObjectURL(blob);
        const link = document.createElement("a");
        link.href = url;
        link.download = `${session.id}.md`;
        link.click();
        URL.revokeObjectURL(url);
        closeSheet();
        toast("Transkrip diekspor.");
      } catch (error) {
        toast(String(error.message || error));
      }
    });
    $("sheet-body").querySelector('[data-act="delete"]').addEventListener("click", () => openSessionSheet(session, "delete"));
    return;
  }
  if (mode === "delete") {
    openSheet(`
      <p class="sheet-title">Hapus percakapan?</p>
      <p class="sheet-hint">Transkrip "${escapeHtml(title)}" dihapus dari SQLite. Tindakan ini tidak bisa dibatalkan.</p>
      <div class="axo-sheet-row">
        <button type="button" class="axo-sheet-button" data-close>Batal</button>
        <button type="button" class="axo-sheet-button axo-sheet-button--danger" data-confirm>Hapus</button>
      </div>`);
    $("sheet-body").querySelector("[data-confirm]").addEventListener("click", async () => {
      try {
        await json(`/api/sessions/${encodeURIComponent(session.id)}`, { method: "DELETE" });
        closeSheet();
        if (session.id === S.session) {
          $("thread").innerHTML = "";
          show("home");
        }
        await loadSessions();
        toast("Percakapan dihapus.");
      } catch (error) {
        toast(String(error.message || error));
      }
    });
  }
}

function renameSheet(session) {
  openSheet(`
    <form class="axo-sheet-form" id="rename-form">
      <label class="axo-sheet-label" for="rename-input">Judul percakapan</label>
      <input id="rename-input" class="axo-sheet-input" value="${escapeHtml(session.title || "")}" />
      <div class="axo-sheet-row">
        <button type="button" class="axo-sheet-button" data-close>Batal</button>
        <button type="submit" class="axo-sheet-button axo-sheet-button--primary">Simpan</button>
      </div>
    </form>`);
  $("rename-form").addEventListener("submit", async (event) => {
    event.preventDefault();
    const title = $("rename-input").value.trim();
    if (!title) return;
    try {
      await json(`/api/sessions/${encodeURIComponent(session.id)}`, {
        method: "PATCH",
        body: JSON.stringify({ title }),
      });
      closeSheet();
      await loadSessions();
      renderMeta();
      toast("Judul disimpan.");
    } catch (error) {
      toast(String(error.message || error));
    }
  });
}

function openModelSheet() {
  const list = modelEntries();
  openSheet(`
    <p class="sheet-title">Model</p>
    <p class="sheet-hint">${
      S.models.byok ? "BYOK aktif." : "Rotasi katalog gratis. Memilih satu model mengunci rotasi."
    }</p>
    <div class="sheet-list">
      <button type="button" class="sheet-choice" data-model="auto" data-active="${!list.some(
        (entry) => entry.name === S.models.current,
      )}">
        <span>Otomatis</span><small>rotasi</small>
      </button>
      ${list
        .map(
          (entry) => `
        <button type="button" class="sheet-choice" data-model="${escapeHtml(entry.name)}" data-active="${
          entry.name === S.models.current
        }">
          <span>${escapeHtml(entry.name)}</span>
          <small>${entry.name === S.models.current ? "aktif" : escapeHtml(entry.provider)}</small>
        </button>`,
        )
        .join("")}
    </div>`);
  $("sheet-body").querySelectorAll("[data-model]").forEach((button) => {
    button.addEventListener("click", async () => {
      try {
        await json("/api/models", { method: "POST", body: JSON.stringify({ model: button.dataset.model }) });
        closeSheet();
        await loadSessions();
        toast(button.dataset.model === "auto" ? "Rotasi otomatis." : `Model dikunci: ${button.dataset.model}`);
      } catch (error) {
        toast(String(error.message || error));
      }
    });
  });
}

/* --------------------------------------------------------------- drawer */

function openDrawer() {
  $("drawer").hidden = false;
  $("scrim").hidden = false;
  requestAnimationFrame(() => $("drawer").classList.add("is-open"));
  renderDrawer();
}

function closeDrawer() {
  $("drawer").classList.remove("is-open");
  $("scrim").hidden = true;
  $("drawer").hidden = true;
}

/* ----------------------------------------------------------------- boot */

function renderPromptCards() {
  $("prompt-cards").innerHTML = PROMPTS.map(
    (prompt) => `
    <button type="button" class="axo-prompt-card" data-prompt="${escapeHtml(prompt.text)}">
      <span>${escapeHtml(prompt.text)}</span>
      ${svg(prompt.icon, "i i--sm")}
    </button>`,
  ).join("");
  $("prompt-cards").querySelectorAll("[data-prompt]").forEach((card) => {
    card.addEventListener("click", () => {
      const dock = document.querySelector('[data-dock="home"]');
      dock.querySelector("[data-input]").value = card.dataset.prompt;
      submit(dock);
    });
  });
}

function greeting() {
  const hour = new Date().getHours();
  if (hour < 4) return "Masih bangun?";
  if (hour < 11) return "Selamat pagi";
  if (hour < 15) return "Selamat siang";
  if (hour < 19) return "Selamat sore";
  return "Selamat malam";
}

async function boot() {
  const params = new URLSearchParams(location.search);
  const token = params.get("token") || localStorage.getItem("axo.token") || "";
  if (token) {
    S.token = token;
    localStorage.setItem("axo.token", token);
  }
  applyTheme(localStorage.getItem("axo.theme") || "light");
  buildTabBar();
  buildComposers();
  renderPromptCards();
  $("home-greeting").textContent = greeting();
  markTabs("chat");
  setPhase("idle");

  $("home-drawer").addEventListener("click", openDrawer);
  $("drawer-close").addEventListener("click", closeDrawer);
  $("scrim").addEventListener("click", closeDrawer);
  $("drawer-new").addEventListener("click", newSession);
  $("drawer-search").addEventListener("input", () => {
    S.hits = [];
    renderDrawer();
    clearTimeout(boot.searchTimer);
    const query = $("drawer-search").value.trim();
    if (query.length < 2) return;
    boot.searchTimer = setTimeout(async () => {
      try {
        const data = await json(`/api/search?q=${encodeURIComponent(query)}`);
        S.hits = data.hits || [];
      } catch {
        S.hits = [];
      }
      if (!$("drawer").hidden) renderDrawer();
    }, 260);
  });
  $("home-model").addEventListener("click", openModelSheet);
  $("home-theme").addEventListener("click", toggleTheme);
  $("page-theme").addEventListener("click", toggleTheme);
  $("chat-back").addEventListener("click", () => {
    show("home");
    markTabs("chat");
  });
  $("chat-more").addEventListener("click", () => {
    const session = S.sessions.find((item) => item.id === S.session);
    openSessionSheet(session);
  });
  $("page-back").addEventListener("click", () => {
    go("chat");
  });
  $("sheet").addEventListener("click", (event) => {
    if (event.target === $("sheet")) closeSheet();
  });
  $("home-mascot").addEventListener("click", () => {
    toast(`${sessionTitle()} · ${PHASE_TEXT[S.phase] || S.phase}`);
  });
  document.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
      if (!$("sheet").hidden) closeSheet();
      else if (!$("drawer").hidden) closeDrawer();
    }
  });

  try {
    const [state, settings, models] = await Promise.all([
      loadSessions(),
      json("/api/settings"),
      json("/api/models"),
    ]);
    S.settings = settings.settings;
    S.env = { home: settings.home, workspace: settings.workspace, bind: settings.bind };
    S.models = models;
    if (state.session) {
      S.session = state.session;
      const messages = await json("/api/messages");
      if ((messages.messages || []).length) {
        await loadMessages();
        show("chat");
      }
    }
    renderDrawer();
    renderMeta();
  } catch (error) {
    toast(String(error.message || error));
  }
}

boot();
