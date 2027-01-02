// AXO AGENT web client. One file, no build step: the shell mirrors Axo's
// screens (drawer, home, thread, composer, floating tab bar) and every tab
// talks to a real endpoint on the Rust server.

const TOKEN = new URLSearchParams(location.search).get("token") || localStorage.getItem("axo.token") || "";
if (TOKEN) localStorage.setItem("axo.token", TOKEN);

const els = {
  main: document.getElementById("main"),
  home: document.getElementById("home"),
  thread: document.getElementById("thread"),
  messages: document.getElementById("messages"),
  input: document.getElementById("input"),
  composer: document.getElementById("composer"),
  send: document.getElementById("send"),
  stop: document.getElementById("stop"),
  statusModel: document.getElementById("status-model"),
  statusText: document.getElementById("status-text"),
  companionSub: document.getElementById("companion-sub"),
  promptCards: document.getElementById("prompt-cards"),
  modeToggle: document.getElementById("mode-toggle"),
  modeLabel: document.getElementById("mode-label"),
  modeChevron: document.getElementById("mode-chevron"),
  modePopover: document.getElementById("mode-popover"),
  modeList: document.getElementById("mode-list"),
  drawer: document.getElementById("drawer"),
  scrim: document.getElementById("scrim"),
  drawerList: document.getElementById("drawer-list"),
  drawerSearch: document.getElementById("drawer-search"),
  drawerWorkspace: document.getElementById("drawer-workspace"),
  page: document.getElementById("page"),
  pageTitle: document.getElementById("page-title"),
  pageBody: document.getElementById("page-body"),
  pageAction: document.getElementById("page-action"),
  tabBar: document.getElementById("tab-bar"),
};

const state = {
  phase: "idle",
  sessions: [],
  models: [],
  model: "",
  session: "",
  page: "chat",
  mode: "chat",
  memoryTab: "memory",
  skills: [],
  skillOpen: null,
  todos: [],
  tools: [],
  usage: { input: 0, output: 0 },
  context: { used: 0, limit: 128000 },
  workspace: "",
};

// Muse's composer modes: each one appends a short instruction to the message.
// Chat sends it untouched.
const MODES = [
  { id: "chat", label: "Chat", hint: "Kirim apa adanya", icon: "chat", instruction: "" },
  {
    id: "document",
    label: "Dokumen",
    hint: "Judul, bagian, dan daftar",
    icon: "document",
    instruction:
      "Answer as a structured document: start with a title, then headed sections with prose and lists.",
  },
  {
    id: "research",
    label: "Riset",
    hint: "Temuan, bukti, pertanyaan terbuka",
    icon: "research",
    instruction:
      "Answer as a research brief: findings first, then evidence with sources, then open questions.",
  },
  {
    id: "coding",
    label: "Koding",
    hint: "Berkas, perubahan, cara uji",
    icon: "coding",
    instruction:
      "Answer as a coding task: show the exact files and code changes, then how to verify them.",
  },
  {
    id: "slides",
    label: "Slide",
    hint: "Satu judul per slide, maksimal lima poin",
    icon: "slides",
    instruction:
      "Answer as slide content: one heading per slide with at most five short bullets and no images.",
  },
  {
    id: "spreadsheet",
    label: "Tabel",
    hint: "Baris tajuk, satu catatan per baris",
    icon: "spreadsheet",
    instruction:
      "Answer as a table: header row first, one record per row, and no prose outside a short note.",
  },
];

const MODE_ICONS = {
  chat: '<path d="M21 11.5a8.38 8.38 0 0 1-.9 3.8 8.5 8.5 0 0 1-7.6 4.7 8.38 8.38 0 0 1-3.8-.9L3 21l1.9-5.7a8.38 8.38 0 0 1-.9-3.8 8.5 8.5 0 0 1 4.7-7.6 8.38 8.38 0 0 1 3.8-.9h.5a8.48 8.48 0 0 1 8 8v.5z" />',
  document: '<path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z" /><path d="M14 3v5h5M9 13h6M9 17h4" />',
  research: '<circle cx="11" cy="11" r="7" /><path d="m20 20-3.5-3.5" />',
  coding: '<path d="m9 8-4 4 4 4M15 8l4 4-4 4" />',
  slides: '<rect x="3" y="4" width="18" height="12" rx="2" /><path d="M12 16v4M8 20h8" />',
  spreadsheet: '<rect x="3" y="4" width="18" height="16" rx="2" /><path d="M3 10h18M3 15h18M9 4v16" />',
};

function applyMode(mode, message) {
  const definition = MODES.find((entry) => entry.id === mode);
  const trimmed = message.trim();
  if (!definition || !definition.instruction || !trimmed || trimmed.startsWith("/")) return message;
  return `${message}\n\n${definition.instruction}`;
}

const PROMPTS = [
  { title: "Lihat isi direktori kerja", sub: "terminal" },
  { title: "Ringkas README di direktori ini", sub: "read_file" },
  { title: "Cari kabar terbaru soal Rust", sub: "web_search" },
  { title: "Ingat: saya suka jawaban singkat", sub: "memory" },
];

const PHASE_COPY = {
  idle: "siap",
  thinking: "berpikir…",
  streaming: "menulis…",
  tool: "menjalankan alat…",
  done: "selesai",
  error: "gagal",
};

const GROUP_LABEL = { today: "Hari ini", yesterday: "Kemarin", week: "Pekan ini", earlier: "Sebelumnya" };
const PAGE_TITLE = { memory: "Memori", skills: "Skill", todos: "Todo", tools: "Alat & sesi" };
const DAY = 86_400_000;

/* ------------------------------------------------------------------ utils */

async function api(path, options = {}) {
  const response = await fetch(path, {
    ...options,
    headers: {
      "content-type": "application/json",
      authorization: `Bearer ${TOKEN}`,
      ...(options.headers || {}),
    },
  });
  if (!response.ok) {
    const text = await response.text().catch(() => "");
    throw new Error(text || `HTTP ${response.status}`);
  }
  const type = response.headers.get("content-type") || "";
  return type.includes("json") ? response.json() : response.text();
}

function escapeHtml(text) {
  return String(text ?? "").replace(
    /[&<>"']/g,
    (char) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[char],
  );
}

function inline(text) {
  return escapeHtml(text)
    .replace(/`([^`]+)`/g, "<code>$1</code>")
    .replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>")
    .replace(/(^|[\s(])\*([^*\n]+)\*/g, "$1<em>$2</em>")
    .replace(/\[([^\]]+)\]\((https?:[^)\s]+)\)/g, '<a href="$2" target="_blank" rel="noreferrer">$1</a>');
}

function render(text) {
  const lines = String(text ?? "").split("\n");
  const out = [];
  let list = null;
  let fence = false;
  let code = [];

  const closeList = () => {
    if (list) {
      out.push(`</${list}>`);
      list = null;
    }
  };

  for (const line of lines) {
    if (fence) {
      if (line.startsWith("```")) {
        out.push(`<pre><code>${escapeHtml(code.join("\n"))}</code></pre>`);
        fence = false;
        code = [];
      } else {
        code.push(line);
      }
      continue;
    }
    if (line.startsWith("```")) {
      closeList();
      fence = true;
      continue;
    }
    if (!line.trim()) {
      closeList();
      continue;
    }
    const heading = /^(#{1,3})\s+(.*)$/.exec(line);
    if (heading) {
      closeList();
      const level = heading[1].length;
      out.push(`<h${level}>${inline(heading[2])}</h${level}>`);
      continue;
    }
    const bullet = /^\s*[-*+]\s+(.*)$/.exec(line);
    if (bullet) {
      if (list !== "ul") {
        closeList();
        out.push("<ul>");
        list = "ul";
      }
      out.push(`<li>${inline(bullet[1])}</li>`);
      continue;
    }
    const ordered = /^\s*\d+[.)]\s+(.*)$/.exec(line);
    if (ordered) {
      if (list !== "ol") {
        closeList();
        out.push("<ol>");
        list = "ol";
      }
      out.push(`<li>${inline(ordered[1])}</li>`);
      continue;
    }
    if (line.startsWith(">")) {
      closeList();
      out.push(`<blockquote>${inline(line.replace(/^>\s?/, ""))}</blockquote>`);
      continue;
    }
    closeList();
    out.push(`<p>${inline(line)}</p>`);
  }
  closeList();
  if (fence) out.push(`<pre><code>${escapeHtml(code.join("\n"))}</code></pre>`);
  return out.join("");
}

// Catalogue entries arrive as "id|Label"; the chip shows the label.
function shortModel(name) {
  if (!name) return "model";
  const [id, label] = String(name).split("|");
  const tail = label || id.split("/").pop();
  return tail.length > 22 ? `${tail.slice(0, 21)}…` : tail;
}

/* -------------------------------------------------------------- companion */

function setPhase(phase, detail) {
  state.phase = phase;
  const working = phase === "thinking" || phase === "streaming" || phase === "tool";
  document.querySelectorAll(".companion-avatar").forEach((avatar) => {
    avatar.classList.toggle("working", working);
    avatar.classList.toggle("alive", !working);
  });
  const copy = detail || PHASE_COPY[phase] || "siap";
  els.statusText.textContent = copy;
  if (els.companionSub) els.companionSub.textContent = copy;
  els.stop.hidden = !working;
  els.send.hidden = working;
}

/* ----------------------------------------------------------------- thread */

function showThread(visible) {
  els.home.hidden = visible;
  els.thread.hidden = !visible;
}

function scrollToEnd(force = false) {
  const nearBottom = els.main.scrollHeight - els.main.scrollTop - els.main.clientHeight < 180;
  if (force || nearBottom) {
    requestAnimationFrame(() => {
      els.main.scrollTop = els.main.scrollHeight;
    });
  }
}

function addUserBubble(text) {
  const row = document.createElement("div");
  row.className = "axo-row";
  row.dataset.role = "user";
  const bubble = document.createElement("article");
  bubble.className = "axo-bubble-user mt-6";
  bubble.innerHTML = render(text);
  row.append(bubble);
  els.messages.append(row);
  showThread(true);
  scrollToEnd(true);
  return bubble;
}

function addAgentBubble() {
  const row = document.createElement("div");
  row.className = "axo-row";
  row.dataset.role = "agent";
  const bubble = document.createElement("article");
  bubble.className = "axo-bubble-assistant mt-6";
  bubble.innerHTML = '<span class="axo-typing"><i></i><i></i><i></i></span>';
  row.append(bubble);
  els.messages.append(row);
  showThread(true);
  scrollToEnd();
  return bubble;
}

function addToolCard(tool, detail) {
  let card = els.messages.querySelector(`[data-tool="${CSS.escape(tool)}"]`);
  if (!card) {
    const row = document.createElement("div");
    row.className = "axo-row";
    row.dataset.role = "agent";
    card = document.createElement("div");
    card.className = "axo-tool-card";
    card.dataset.state = "running";
    card.dataset.tool = tool;
    card.innerHTML = `
      <button class="axo-tool-head" type="button">
        <span class="axo-tool-dot"></span>
        <strong></strong>
        <span></span>
      </button>
      <pre class="axo-tool-body" hidden></pre>`;
    row.append(card);
    els.messages.append(row);
    card.querySelector(".axo-tool-head").addEventListener("click", () => {
      const body = card.querySelector(".axo-tool-body");
      body.hidden = !body.hidden;
    });
  }
  card.querySelector("strong").textContent = tool;
  card.querySelector(".axo-tool-head span:last-child").textContent = detail || "";
  const body = card.querySelector(".axo-tool-body");
  body.textContent = detail || "";
  body.hidden = !detail || detail.length < 90;
  scrollToEnd();
}

function settleToolCards() {
  els.messages.querySelectorAll("[data-tool]").forEach((card) => {
    card.dataset.state = "done";
  });
}

/* ------------------------------------------------------------------- chat */

async function send(text) {
  const message = text.trim();
  if (!message || state.phase !== "idle") return;

  els.input.value = "";
  resizeInput();
  addUserBubble(message);
  const bubble = addAgentBubble();
  let buffer = "";
  setPhase("thinking");

  try {
    const response = await fetch("/api/chat", {
      method: "POST",
      headers: { "content-type": "application/json", authorization: `Bearer ${TOKEN}` },
      body: JSON.stringify({ message: applyMode(state.mode, message) }),
    });
    if (!response.ok || !response.body) throw new Error(`HTTP ${response.status}`);

    const reader = response.body.getReader();
    const decoder = new TextDecoder();
    let raw = "";

    for (;;) {
      const { value, done } = await reader.read();
      if (done) break;
      raw += decoder.decode(value, { stream: true });
      let boundary = raw.indexOf("\n\n");
      while (boundary >= 0) {
        const frame = raw.slice(0, boundary);
        raw = raw.slice(boundary + 2);
        boundary = raw.indexOf("\n\n");
        const line = frame.split("\n").find((entry) => entry.startsWith("data:"));
        if (!line) continue;
        let payload;
        try {
          payload = JSON.parse(line.slice(5).trim());
        } catch {
          continue;
        }
        if (payload.phase === "thinking") {
          setPhase("thinking");
        } else if (payload.phase === "streaming") {
          setPhase("streaming");
          if (payload.text) {
            buffer += payload.text;
            bubble.innerHTML = render(buffer);
            scrollToEnd();
          }
        } else if (payload.phase === "tool") {
          setPhase("tool", payload.detail || payload.tool || "alat");
          if (payload.tool) addToolCard(payload.tool, payload.detail);
        } else if (payload.phase === "done") {
          settleToolCards();
          if (payload.detail === "cancelled by the user") setPhase("idle", "dihentikan");
        } else if (payload.phase === "error") {
          settleToolCards();
          setPhase("error", payload.detail || "gagal");
          bubble.innerHTML = render(buffer || `Gagal: ${payload.detail || "tidak diketahui"}`);
        }
      }
    }

    if (!buffer.trim() && state.phase !== "error") bubble.innerHTML = render("_(tidak ada jawaban)_");
    settleToolCards();
    if (state.phase !== "error") setPhase("idle");
  } catch (error) {
    setPhase("error", String(error.message || error));
    bubble.innerHTML = render(`Gagal menghubungi agen: ${error.message || error}`);
  } finally {
    els.send.disabled = els.input.value.trim().length === 0;
    scrollToEnd();
    loadSessions();
    if (state.page !== "chat") renderPage();
  }
}

/* ----------------------------------------------------------------- models */

function renderModeMenu() {
  els.modeList.innerHTML = MODES.map(
    (mode) => `
      <button class="axo-mode-item" type="button" data-mode="${mode.id}" data-active="${mode.id === state.mode}">
        <span class="axo-mode-icon"><svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${MODE_ICONS[mode.icon]}</svg></span>
        <span class="axo-mode-copy"><strong>${escapeHtml(mode.label)}</strong><small>${escapeHtml(mode.hint)}</small></span>
      </button>`,
  ).join("");

  els.modeList.querySelectorAll("[data-mode]").forEach((button) => {
    button.addEventListener("click", () => {
      setMode(button.dataset.mode);
      togglePopover(false);
    });
  });
}

function setMode(id) {
  const mode = MODES.find((entry) => entry.id === id) || MODES[0];
  state.mode = mode.id;
  els.modeLabel.textContent = mode.label;
  const icon = document.getElementById("mode-icon");
  if (icon) icon.innerHTML = MODE_ICONS[mode.icon];
  els.modeList.querySelectorAll("[data-mode]").forEach((entry) => {
    entry.dataset.active = String(entry.dataset.mode === mode.id);
  });
}

async function loadModels() {
  try {
    const data = await api("/api/models");
    state.models = data.models || [];
    state.model = data.current || state.model;
    els.statusModel.textContent = shortModel(state.model);
  } catch {
    state.models = [];
  }
}

async function selectModel(model) {
  try {
    await api("/api/models", { method: "POST", body: JSON.stringify({ model }) });
    state.model = model;
    els.statusModel.textContent = shortModel(model);
    if (state.page === "tools") renderPage();
  } catch (error) {
    els.statusText.textContent = String(error.message || error);
  }
}

function togglePopover(open) {
  els.modePopover.hidden = !open;
  els.modeToggle.setAttribute("aria-expanded", String(open));
  els.modeChevron.dataset.open = String(open);
}

/* --------------------------------------------------------------- sessions */

function groupOf(updatedAt) {
  const value = new Date(updatedAt).getTime();
  const today = new Date();
  today.setHours(0, 0, 0, 0);
  if (!Number.isFinite(value) || value >= today.getTime()) return "today";
  if (value >= today.getTime() - DAY) return "yesterday";
  if (value >= today.getTime() - 7 * DAY) return "week";
  return "earlier";
}

function timeOf(updatedAt) {
  const value = new Date(updatedAt);
  if (Number.isNaN(value.getTime())) return "";
  return value.toLocaleTimeString("id-ID", { hour: "2-digit", minute: "2-digit" });
}

async function loadSessions() {
  try {
    const data = await api("/api/sessions");
    state.sessions = data.sessions || [];
  } catch {
    state.sessions = [];
  }
  renderDrawer();
}

function renderDrawer() {
  const needle = els.drawerSearch.value.trim().toLowerCase();
  const buckets = new Map();
  for (const session of state.sessions) {
    const title = session.title || "Tanpa judul";
    if (needle && !title.toLowerCase().includes(needle)) continue;
    const key = groupOf(session.updated_at);
    if (!buckets.has(key)) buckets.set(key, []);
    buckets.get(key).push(session);
  }

  const html = ["today", "yesterday", "week", "earlier"]
    .filter((key) => buckets.has(key))
    .map((key) => {
      const rows = buckets
        .get(key)
        .map(
          (session) => `
          <div class="axo-drawer-row" data-active="${session.id === state.session}">
            <button class="axo-drawer-item" type="button" data-session="${escapeHtml(session.id)}">
              <strong>${escapeHtml(session.title || "Tanpa judul")}</strong>
              <small>${timeOf(session.updated_at)} · ${session.messages} pesan</small>
            </button>
            <button class="axo-drawer-more" type="button" data-delete="${escapeHtml(session.id)}" aria-label="Hapus">
              <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true"><path d="M3 6h18M8 6V4h8v2M6 6l1 14h10l1-14"/></svg>
            </button>
          </div>`,
        )
        .join("");
      return `<section><p class="axo-drawer-group-label">${GROUP_LABEL[key]}</p>${rows}</section>`;
    })
    .join("");

  els.drawerList.innerHTML = html || '<p class="axo-drawer-empty">Belum ada percakapan.</p>';

  els.drawerList.querySelectorAll("[data-session]").forEach((button) => {
    button.addEventListener("click", async () => {
      await api(`/api/sessions/${button.dataset.session}/activate`, { method: "POST" });
      state.session = button.dataset.session;
      closeDrawer();
      await replay();
      loadSessions();
    });
  });

  els.drawerList.querySelectorAll("[data-delete]").forEach((button) => {
    button.addEventListener("click", async (event) => {
      event.stopPropagation();
      if (!confirm("Hapus percakapan ini?")) return;
      await api(`/api/sessions/${button.dataset.delete}`, { method: "DELETE" });
      const data = await api("/api/state");
      state.session = data.session;
      await replay();
      await loadSessions();
    });
  });
}

function openDrawer() {
  els.drawer.hidden = false;
  els.scrim.hidden = false;
  loadSessions();
}

function closeDrawer() {
  els.drawer.hidden = true;
  els.scrim.hidden = true;
}

/* ------------------------------------------------------------------ pages */

function showPage(page) {
  state.page = page;
  const order = ["chat", "memory", "skills", "todos", "tools"];
  const index = order.indexOf(page);
  els.tabBar.style.setProperty("--tab-index", String(index < 0 ? 0 : index));
  els.tabBar.querySelectorAll("a").forEach((link) => {
    if (link.dataset.page === page) link.setAttribute("aria-current", "page");
    else link.removeAttribute("aria-current");
  });

  if (page === "chat") {
    els.page.hidden = true;
    return;
  }
  els.page.hidden = false;
  els.pageAction.hidden = false;
  renderPage();
}

async function renderPage() {
  if (state.page === "chat") return;
  els.pageTitle.textContent = PAGE_TITLE[state.page] || "";
  try {
    if (state.page === "memory") await renderMemory();
    if (state.page === "skills") await renderSkills();
    if (state.page === "todos") await renderTodos();
    if (state.page === "tools") await renderTools();
  } catch (error) {
    els.pageBody.innerHTML = `<div class="axo-empty">${escapeHtml(String(error.message || error))}</div>`;
  }
}

async function renderMemory() {
  const data = await api("/api/memory");
  const active = state.memoryTab;
  const body = active === "memory" ? data.memory : data.user;
  els.pageBody.innerHTML = `
    <div class="axo-chip-row">
      <button class="axo-chip" data-tab="memory" data-active="${active === "memory"}" type="button">MEMORY.md</button>
      <button class="axo-chip" data-tab="user" data-active="${active === "user"}" type="button">USER.md</button>
    </div>
    <div class="axo-card">
      <h3>${active === "memory" ? "Catatan agen" : "Profil pengguna"}</h3>
      <p>Satu fakta per baris. Berkas ini dimuat di setiap percakapan, jadi simpan yang tahan lama.</p>
    </div>
    <textarea class="axo-field" id="memory-field" spellcheck="false">${escapeHtml(body || "")}</textarea>
    <div class="axo-chip-row">
      <button class="axo-button axo-primary" id="memory-save" type="button">Simpan</button>
      <span class="axo-chip" id="memory-count">${(body || "").length} / ${data.limit} karakter</span>
    </div>
    <p class="axo-mono">${escapeHtml(data.path)}</p>`;

  const field = document.getElementById("memory-field");
  const count = document.getElementById("memory-count");
  field.addEventListener("input", () => {
    count.textContent = `${field.value.length} / ${data.limit} karakter`;
  });
  els.pageBody.querySelectorAll("[data-tab]").forEach((chip) => {
    chip.addEventListener("click", () => {
      state.memoryTab = chip.dataset.tab;
      renderMemory();
    });
  });
  document.getElementById("memory-save").addEventListener("click", async () => {
    try {
      await api("/api/memory", { method: "PUT", body: JSON.stringify({ target: active, body: field.value }) });
      count.textContent = "tersimpan";
    } catch (error) {
      count.textContent = String(error.message || error);
    }
  });
}

async function renderSkills() {
  if (state.skillOpen) {
    const data = await api(`/api/skills/${encodeURIComponent(state.skillOpen)}`);
    els.pageBody.innerHTML = `
      <button class="axo-button" id="skill-back" type="button">← Semua skill</button>
      <div class="axo-card"><pre class="axo-mono">${escapeHtml(data.body)}</pre></div>`;
    document.getElementById("skill-back").addEventListener("click", () => {
      state.skillOpen = null;
      renderSkills();
    });
    return;
  }

  const data = await api("/api/skills");
  state.skills = data.skills || [];
  els.pageBody.innerHTML = state.skills.length
    ? `<div class="axo-card"><h3>${state.skills.length} skill terpasang</h3><p>Dimuat sebagai indeks di prompt. Ketuk untuk membaca SKILL.md.</p></div>
       <div class="axo-list">${state.skills
         .map(
           (skill) => `
         <button class="axo-list-row" type="button" data-skill="${escapeHtml(skill.name)}">
           <span class="axo-mark"></span>
           <span><strong>${escapeHtml(skill.name)}</strong><small>${escapeHtml(skill.description || skill.category || "")}</small></span>
         </button>`,
         )
         .join("")}</div>`
    : `<div class="axo-empty">Belum ada skill.<br />Taruh <code>SKILL.md</code> di <span class="axo-mono">${escapeHtml(data.dir)}</span>.</div>`;

  els.pageBody.querySelectorAll("[data-skill]").forEach((button) => {
    button.addEventListener("click", () => {
      state.skillOpen = button.dataset.skill;
      renderSkills();
    });
  });
}

async function renderTodos() {
  const data = await api("/api/todos");
  state.todos = data.todos || [];
  els.pageBody.innerHTML = state.todos.length
    ? `<div class="axo-card"><h3>${state.todos.filter((todo) => todo.status === "completed").length} / ${state.todos.length} selesai</h3><p>Daftar ini ditulis agen lewat tool <code>todo_list</code>.</p></div>
       <div class="axo-list">${state.todos
         .map(
           (todo) => `
         <div class="axo-list-row" data-status="${escapeHtml(todo.status || "pending")}">
           <span class="axo-mark"></span>
           <span><strong>${escapeHtml(todo.content || "")}</strong><small>${escapeHtml(todo.status || "pending")}</small></span>
         </div>`,
         )
         .join("")}</div>`
    : '<div class="axo-empty">Belum ada todo di sesi ini.<br />Minta agen menyusun rencana, lalu daftarnya muncul di sini.</div>';
}

async function renderTools() {
  const [tools, stateData] = await Promise.all([api("/api/tools"), api("/api/state")]);
  state.tools = tools.tools || [];
  state.usage = stateData.usage || state.usage;
  state.context = stateData.context || state.context;
  const percent = Math.min(100, Math.round((state.context.used / Math.max(1, state.context.limit)) * 100));

  els.pageBody.innerHTML = `
    <div class="axo-card">
      <h3>${escapeHtml(shortModel(stateData.model))}</h3>
      <p>${escapeHtml(stateData.provider)} · ${stateData.tools.length} alat aktif</p>
      <div class="axo-chip-row" style="margin-top:10px">
        <span class="axo-chip">konteks ${percent}%</span>
        <span class="axo-chip">masuk ${state.usage.input}</span>
        <span class="axo-chip">keluar ${state.usage.output}</span>
      </div>
      <p class="axo-mono">${escapeHtml(stateData.workspace || "")}</p>
    </div>
    <div class="axo-card">
      <h3>Model</h3>
      <p>Ganti model untuk percakapan berikutnya.</p>
      <div class="axo-chip-row" style="margin-top:10px" id="model-chips">
        <button class="axo-chip" type="button" data-model="auto" data-active="${stateData.model === "auto"}">Otomatis</button>
        ${state.models
          .map(
            (model) =>
              `<button class="axo-chip" type="button" data-model="${escapeHtml(model.split("|")[0])}" data-active="${model.split("|")[0] === stateData.model}">${escapeHtml(shortModel(model))}</button>`,
          )
          .join("")}
      </div>
    </div>
    <div class="axo-card">
      <h3>Alat</h3>
      <p>Skema tool Hermes, verbatim.</p>
    </div>
    <div class="axo-list">${state.tools
      .map(
        (tool) => `
      <div class="axo-list-row">
        <span class="axo-mark"></span>
        <span><strong>${escapeHtml(tool.name)}</strong><small>${escapeHtml(tool.description || "")}</small></span>
      </div>`,
      )
      .join("")}</div>`;

  els.pageBody.querySelectorAll("[data-model]").forEach((chip) => {
    chip.addEventListener("click", () => selectModel(chip.dataset.model));
  });
}

/* ------------------------------------------------------------------- boot */

function resizeInput() {
  els.input.style.height = "auto";
  els.input.style.height = `${Math.min(168, els.input.scrollHeight)}px`;
  els.send.disabled = els.input.value.trim().length === 0 || state.phase !== "idle";
}

async function replay() {
  const data = await api("/api/messages");
  els.messages.innerHTML = "";
  if (!data.messages.length) {
    showThread(false);
    return;
  }
  showThread(true);
  for (const message of data.messages) {
    if (message.role === "user") {
      addUserBubble(message.content);
    } else if (message.role === "tool") {
      addToolCard(message.name || "tool", message.content);
      settleToolCards();
    } else {
      const bubble = addAgentBubble();
      bubble.innerHTML = render(message.content);
    }
  }
  scrollToEnd(true);
}

function applyTheme(theme) {
  document.documentElement.dataset.theme = theme;
  localStorage.setItem("axo.theme", theme);
  const meta = document.querySelector('meta[name="theme-color"]');
  if (meta) meta.setAttribute("content", theme === "dark" ? "#000000" : "#fcfcfc");
  document.querySelectorAll("[data-theme-choice]").forEach((chip) => {
    chip.dataset.active = String(chip.dataset.themeChoice === theme);
  });
}

async function boot() {
  const stored = localStorage.getItem("axo.theme");
  const requested = new URLSearchParams(location.search).get("theme");
  const preferred = window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
  applyTheme(requested || stored || preferred);

  els.promptCards.innerHTML = PROMPTS.map(
    (prompt) => `
    <button class="axo-prompt-card" type="button" data-prompt="${escapeHtml(prompt.title)}">
      <span>${escapeHtml(prompt.title)}</span>
      <small>${escapeHtml(prompt.sub)}</small>
    </button>`,
  ).join("");
  els.promptCards.querySelectorAll("[data-prompt]").forEach((card) => {
    card.addEventListener("click", () => {
      els.input.value = card.dataset.prompt;
      resizeInput();
      els.input.focus();
    });
  });

  try {
    const data = await api("/api/state");
    state.session = data.session;
    state.model = data.model;
    state.workspace = data.workspace || "";
    els.statusModel.textContent = shortModel(data.model);
    els.drawerWorkspace.textContent = state.workspace || "lokal";
    if (data.history > 0) await replay();
    loadSessions();
    loadModels();
    renderModeMenu();
    setMode(state.mode);

    const deepLink = new URLSearchParams(location.search).get("page");
    if (deepLink && deepLink !== "chat") showPage(deepLink);
  } catch (error) {
    els.statusText.textContent = "token salah";
    els.home.querySelector(".axo-home-sub").textContent = String(error.message || error);
  }
}

/* ----------------------------------------------------------------- events */

els.composer.addEventListener("submit", (event) => {
  event.preventDefault();
  send(els.input.value);
});

els.input.addEventListener("input", resizeInput);
els.input.addEventListener("keydown", (event) => {
  if (event.key === "Enter" && !event.shiftKey) {
    event.preventDefault();
    send(els.input.value);
  }
});

els.stop.addEventListener("click", async () => {
  try {
    await api("/api/stop", { method: "POST" });
    setPhase("idle", "dihentikan");
  } catch (error) {
    els.statusText.textContent = String(error.message || error);
  }
});

els.modeToggle.addEventListener("click", (event) => {
  event.stopPropagation();
  togglePopover(els.modePopover.hidden);
});

document.addEventListener("click", (event) => {
  if (!els.modePopover.hidden && !els.modePopover.contains(event.target) && event.target !== els.modeToggle) {
    togglePopover(false);
  }
});

document.getElementById("open-drawer").addEventListener("click", openDrawer);
document.getElementById("close-drawer").addEventListener("click", closeDrawer);
els.scrim.addEventListener("click", closeDrawer);
els.drawerSearch.addEventListener("input", renderDrawer);

async function newSession() {
  await api("/api/sessions", { method: "POST", body: JSON.stringify({ title: null }) });
  closeDrawer();
  const data = await api("/api/state");
  state.session = data.session;
  els.messages.innerHTML = "";
  showThread(false);
  showPage("chat");
  await loadSessions();
}

document.getElementById("drawer-new").addEventListener("click", newSession);
document.getElementById("new-chat").addEventListener("click", newSession);

els.tabBar.querySelectorAll("a").forEach((link) => {
  link.addEventListener("click", (event) => {
    event.preventDefault();
    showPage(link.dataset.page);
  });
});

document.getElementById("page-back").addEventListener("click", () => showPage("chat"));
els.pageAction.addEventListener("click", () => renderPage());

document.querySelectorAll("[data-theme-choice]").forEach((chip) => {
  chip.addEventListener("click", () => applyTheme(chip.dataset.themeChoice));
});

document.getElementById("mascot").addEventListener("click", () => els.input.focus());

boot();
