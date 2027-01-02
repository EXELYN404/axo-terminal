// AXO AGENT web console. One file, no build step. Every panel reads and
// writes through the same endpoints the CLI uses, so nothing here duplicates
// agent logic: this is a surface, not a second engine.

const TOKEN = new URLSearchParams(location.search).get("token") || localStorage.getItem("axo.token") || "";
if (TOKEN) localStorage.setItem("axo.token", TOKEN);

const $ = (id) => document.getElementById(id);
const el = {
  app: document.querySelector(".app"),
  thread: $("thread"),
  input: $("input"),
  send: $("send"),
  stop: $("stop"),
  hint: $("composer-hint"),
  statusLeft: $("status-left"),
  statusTokens: $("status-tokens"),
  statusMeter: $("status-meter"),
  railDot: $("rail-dot"),
  railStatus: $("rail-status"),
  railWorkspace: $("rail-workspace"),
  railList: $("session-list"),
  search: $("search"),
  title: $("session-title"),
  meta: $("session-meta"),
  modelName: $("model-name"),
  panel: $("panel"),
  tabs: $("tabs"),
  scrim: $("scrim"),
  toast: $("toast"),
};

const S = {
  sessions: [],
  session: "",
  messages: [],
  tools: [],
  models: [],
  model: "",
  provider: "",
  platform: "",
  usage: { input: 0, output: 0 },
  context: { used: 0, limit: 0 },
  workspace: "",
  home: "",
  settings: null,
  memory: { memory: "", user: "", limit: 4000 },
  soul: "",
  skills: [],
  skillOpen: null,
  todos: [],
  panel: "overview",
  queue: [],
  memoryTab: "memory",
  phase: "idle",
  filter: "",
};

const PHASE_TEXT = {
  idle: "siap",
  thinking: "berpikir",
  tool: "menjalankan alat",
  streaming: "menulis",
  done: "selesai",
  error: "galat",
};

// ── transport ──────────────────────────────────────────────────────────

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

function toast(message) {
  el.toast.textContent = message;
  el.toast.hidden = false;
  clearTimeout(toast.timer);
  toast.timer = setTimeout(() => {
    el.toast.hidden = true;
  }, 2400);
}

// ── markdown (small, deliberate subset) ────────────────────────────────

const escapeHtml = (text) =>
  String(text ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);

function inline(text) {
  return escapeHtml(text)
    .replace(/`([^`]+)`/g, "<code>$1</code>")
    .replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>")
    .replace(/(^|[\s(])\*([^*\n]+)\*/g, "$1<em>$2</em>")
    .replace(/\[([^\]]+)\]\((https?:[^)\s]+)\)/g, '<a href="$2" target="_blank" rel="noreferrer">$1</a>');
}

function markdown(text) {
  const lines = String(text ?? "").split("\n");
  const out = [];
  let list = null;
  let fence = null;
  let buffer = [];

  const flushList = () => {
    if (list) {
      out.push(`<${list}>${buffer.join("")}</${list}>`);
      list = null;
      buffer = [];
    }
  };
  const flushParagraph = () => {
    if (buffer.length) {
      out.push(`<p>${buffer.join(" ")}</p>`);
      buffer = [];
    }
  };

  for (const raw of lines) {
    const line = raw.replace(/\s+$/, "");
    const fenceMatch = line.match(/^```(\w*)\s*$/);
    if (fence !== null) {
      if (fenceMatch) {
        out.push(`<pre><code>${escapeHtml(fence.join("\n"))}</code></pre>`);
        fence = null;
      } else {
        fence.push(raw);
      }
      continue;
    }
    if (fenceMatch) {
      flushParagraph();
      flushList();
      fence = [];
      continue;
    }
    if (!line.trim()) {
      flushParagraph();
      flushList();
      continue;
    }
    const heading = line.match(/^(#{1,4})\s+(.*)$/);
    if (heading) {
      flushParagraph();
      flushList();
      const level = Math.min(heading[1].length + 1, 4);
      out.push(`<h${level}>${inline(heading[2])}</h${level}>`);
      continue;
    }
    if (/^>\s?/.test(line)) {
      flushParagraph();
      flushList();
      out.push(`<blockquote>${inline(line.replace(/^>\s?/, ""))}</blockquote>`);
      continue;
    }
    const bullet = line.match(/^\s*[-*+]\s+(.*)$/);
    if (bullet) {
      flushParagraph();
      if (list !== "ul") {
        flushList();
        list = "ul";
      }
      buffer.push(`<li>${inline(bullet[1])}</li>`);
      continue;
    }
    const ordered = line.match(/^\s*\d+[.)]\s+(.*)$/);
    if (ordered) {
      flushParagraph();
      if (list !== "ol") {
        flushList();
        list = "ol";
      }
      buffer.push(`<li>${inline(ordered[1])}</li>`);
      continue;
    }
    flushList();
    buffer.push(inline(line));
  }
  if (fence !== null) out.push(`<pre><code>${escapeHtml(fence.join("\n"))}</code></pre>`);
  flushParagraph();
  flushList();
  return out.join("");
}

// ── state loading ──────────────────────────────────────────────────────

async function loadState() {
  const data = await api("/api/state");
  Object.assign(S, {
    sessions: data.sessions || [],
    session: data.session || "",
    model: data.model || "",
    provider: data.provider || "",
    platform: data.platform || "",
    usage: data.usage || { input: 0, output: 0 },
    context: data.context || { used: 0, limit: 0 },
    workspace: data.workspace || "",
  });
  el.modelName.textContent = S.model || "model";
  el.railWorkspace.textContent = S.workspace;
  el.railWorkspace.title = S.workspace;
  renderRail();
  renderStatus();
}

async function loadMessages() {
  const data = await api("/api/messages");
  S.messages = data.messages || [];
  renderThread();
  renderHeaderMeta();
}

async function loadModels() {
  const data = await api("/api/models");
  S.models = data.models || [];
  S.model = data.current || S.model;
  S.provider = data.provider || S.provider;
}

async function loadTools() {
  const data = await api("/api/tools");
  S.tools = data.tools || [];
}

async function loadMemory() {
  S.memory = await api("/api/memory");
  const soul = await api("/api/soul");
  S.soul = soul.body || "";
}

async function loadSkills() {
  const data = await api("/api/skills");
  S.skills = data.skills || [];
}

async function loadTodos() {
  const data = await api("/api/todos");
  S.todos = data.todos || [];
}

async function loadSettings() {
  S.settings = await api("/api/settings");
}

// ── render: rail ───────────────────────────────────────────────────────

const DAY = 86_400_000;

function groupLabel(timestamp) {
  const then = new Date(timestamp * 1000);
  const now = new Date();
  const days = Math.floor((new Date(now.toDateString()) - new Date(then.toDateString())) / DAY);
  if (days <= 0) return "Hari ini";
  if (days === 1) return "Kemarin";
  if (days < 7) return "Pekan ini";
  return "Sebelumnya";
}

function renderRail() {
  const filter = S.filter.trim().toLowerCase();
  const sessions = filter
    ? S.sessions.filter((s) => `${s.title || ""} ${s.id}`.toLowerCase().includes(filter))
    : S.sessions;

  if (!sessions.length) {
    el.railList.innerHTML = `<p class="rail-empty">${filter ? "Tidak ada yang cocok." : "Belum ada percakapan."}</p>`;
    return;
  }

  let html = "";
  let group = "";
  for (const session of sessions) {
    const label = groupLabel(session.updated_at || session.created_at || 0);
    if (label !== group) {
      group = label;
      html += `<div class="rail-group">${label}</div>`;
    }
    const active = session.id === S.session ? " active" : "";
    const title = session.title || "Tanpa judul";
    const count = session.messages ?? 0;
    html += `
      <button class="rail-item${active}" data-act="open" data-id="${escapeHtml(session.id)}" type="button">
        <span class="rail-item-text">
          <span class="rail-item-title">${escapeHtml(title)}</span>
          <span class="rail-item-meta">${count} pesan</span>
        </span>
      </button>`;
  }
  el.railList.innerHTML = html;
}

// ── render: header + status ────────────────────────────────────────────

function renderHeaderMeta() {
  const userMessages = S.messages.filter((m) => m.role === "user").length;
  const toolCalls = S.messages.filter((m) => m.role === "tool").length;
  const title = S.sessions.find((s) => s.id === S.session)?.title;
  el.title.textContent = title || "Percakapan baru";
  el.meta.textContent = S.messages.length
    ? `${userMessages} permintaan · ${toolCalls} tool · ${S.model || "model"}`
    : "belum ada pesan";
}

function renderStatus() {
  const { input, output } = S.usage;
  el.statusTokens.textContent = `${formatNumber(input)} masuk · ${formatNumber(output)} keluar`;
  const pct = S.context.limit ? Math.min(100, Math.round((S.context.used / S.context.limit) * 100)) : 0;
  el.statusMeter.style.width = `${pct}%`;
  el.statusMeter.classList.toggle("hot", pct >= 70);
  el.statusMeter.parentElement.title = `Konteks ${formatNumber(S.context.used)} / ${formatNumber(S.context.limit)} token (${pct}%)`;
  el.statusLeft.textContent = PHASE_TEXT[S.phase] || "siap";
  el.railStatus.textContent = PHASE_TEXT[S.phase] || "siap";
  el.railDot.className = `dot${S.phase === "idle" ? "" : S.phase === "error" ? " err" : " busy"}`;
}

const formatNumber = (value) => {
  const n = Number(value) || 0;
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}k`;
  return String(n);
};

function setPhase(phase) {
  S.phase = phase;
  const running = phase !== "idle" && phase !== "done" && phase !== "error";
  el.send.hidden = running;
  el.stop.hidden = !running;
  el.input.placeholder = running ? "Antrekan pesan berikutnya…" : "Tanya apa saja, atau minta tugas…";
  renderStatus();
}

// ── render: thread ─────────────────────────────────────────────────────

function emptyState() {
  return `
    <div class="empty">
      <img class="empty-mascot" src="/assets/axo-mascot.png" alt="Axo" />
      <h2>AXO AGENT</h2>
      <p>Agen yang bekerja di perangkatmu: membaca berkas, menjalankan perintah, mencari di web, dan mengingat apa yang penting.</p>
      <div class="starters">
        <button class="starter" data-act="prompt" data-prompt="Lihat isi direktori kerja lalu ringkas isinya.">
          <strong>Lihat direktori kerja</strong><span>terminal</span>
        </button>
        <button class="starter" data-act="prompt" data-prompt="Ringkas README di direktori ini.">
          <strong>Ringkas README</strong><span>read_file</span>
        </button>
        <button class="starter" data-act="prompt" data-prompt="Cari kabar terbaru soal Rust 1.90.">
          <strong>Cari kabar Rust</strong><span>web_search</span>
        </button>
        <button class="starter" data-act="prompt" data-prompt="Ingat: saya suka jawaban singkat dan bahasa Indonesia.">
          <strong>Simpan preferensi</strong><span>memory</span>
        </button>
      </div>
    </div>`;
}

function renderThread() {
  if (!S.messages.length) {
    el.thread.innerHTML = `<div class="thread-inner">${emptyState()}</div>`;
    return;
  }
  const blocks = S.messages.map(messageBlock).filter(Boolean);
  el.thread.innerHTML = `<div class="thread-inner">${blocks.join("")}</div>`;
  el.thread.scrollTop = el.thread.scrollHeight;
}

function messageBlock(message) {
  if (message.role === "user") {
    return `<div class="msg msg-user"><div class="bubble">${escapeHtml(message.content)}</div></div>`;
  }
  if (message.role === "tool") {
    return toolCard(message.name || "tool", "", message.content || "", "done");
  }
  if (message.role === "assistant") {
    return `
      <div class="msg">
        <img class="msg-avatar" src="/assets/axo-mascot-96.png" alt="" />
        <div class="msg-body"><div class="prose">${markdown(message.content)}</div></div>
      </div>`;
  }
  return "";
}

function toolCard(name, args, output, status) {
  const preview = args || (output || "").split("\n")[0].slice(0, 80);
  return `
    <div class="tool" data-tool="${escapeHtml(name)}">
      <button class="tool-head" data-act="toggle-tool" type="button">
        <i class="tool-status ${status}"></i>
        <span class="tool-name">${escapeHtml(name)}</span>
        <span class="tool-args">${escapeHtml(preview)}</span>
        <svg class="tool-chevron" viewBox="0 0 20 20" aria-hidden="true"><path d="M8 5l5 5-5 5" /></svg>
      </button>
      <div class="tool-body" hidden><pre>${escapeHtml(output || "")}</pre></div>
    </div>`;
}

// ── chat ───────────────────────────────────────────────────────────────

function appendBlock(html) {
  let inner = el.thread.querySelector(".thread-inner");
  if (!inner) {
    el.thread.innerHTML = `<div class="thread-inner"></div>`;
    inner = el.thread.querySelector(".thread-inner");
  }
  inner.insertAdjacentHTML("beforeend", html);
  el.thread.scrollTop = el.thread.scrollHeight;
  return inner.lastElementChild;
}

function scrollThread() {
  el.thread.scrollTop = el.thread.scrollHeight;
}

async function send(text) {
  const message = String(text ?? el.input.value).trim();
  if (!message) return;
  if (S.phase !== "idle" && S.phase !== "done" && S.phase !== "error") {
    S.queue.push(message);
    el.input.value = "";
    autoGrow();
    renderQueue();
    toast("Diantrekan; dikirim setelah giliran ini selesai.");
    return;
  }

  el.input.value = "";
  autoGrow();
  if (S.messages.length === 0) el.thread.innerHTML = `<div class="thread-inner"></div>`;
  appendBlock(`<div class="msg msg-user"><div class="bubble">${escapeHtml(message)}</div></div>`);
  S.messages.push({ role: "user", content: message });
  renderHeaderMeta();

  const body = appendBlock(`
    <div class="msg">
      <img class="msg-avatar" src="/assets/axo-mascot-96.png" alt="" />
      <div class="msg-body">
        <div class="thinking" data-role="thinking"><i></i><i></i><i></i><span data-role="thinking-text">berpikir</span></div>
        <div class="prose" data-role="answer" hidden></div>
      </div>
    </div>`);
  const answer = body.querySelector('[data-role="answer"]');
  const thinking = body.querySelector('[data-role="thinking"]');
  const thinkingText = body.querySelector('[data-role="thinking-text"]');
  let buffer = "";
  let activeTool = null;

  setPhase("thinking");

  try {
    const response = await fetch("/api/chat", {
      method: "POST",
      headers: { "content-type": "application/json", authorization: `Bearer ${TOKEN}` },
      body: JSON.stringify({ message }),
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
          thinkingText.textContent = payload.detail || "berpikir";
          thinking.hidden = false;
        } else if (payload.phase === "tool") {
          setPhase("tool");
          const detail = payload.detail || "";
          const isResult = /^(exit=|ok |error|stdout|\[)/i.test(detail) || detail.includes("--- stdout ---");
          if (!isResult) {
            activeTool = appendBlock(toolCard(payload.tool || "tool", detail, "berjalan…", "running"));
          } else if (activeTool) {
            activeTool.querySelector(".tool-status").className = "tool-status";
            activeTool.querySelector(".tool-body pre").textContent = detail;
            activeTool = null;
          } else {
            appendBlock(toolCard(payload.tool || "tool", "", detail, "done"));
          }
          thinkingText.textContent = `menjalankan ${payload.tool || "alat"}`;
        } else if (payload.phase === "streaming") {
          if (buffer === "") {
            thinking.hidden = true;
            answer.hidden = false;
          }
          setPhase("streaming");
          buffer += payload.text || "";
          answer.innerHTML = markdown(buffer);
          const caret = document.createElement("span");
          caret.className = "caret";
          (answer.lastElementChild || answer).appendChild(caret);
          scrollThread();
        } else if (payload.phase === "done") {
          if (payload.detail) thinkingText.textContent = payload.detail;
          if (buffer) {
            answer.innerHTML = markdown(buffer);
            thinking.hidden = true;
            answer.hidden = false;
          }
          setPhase("done");
        } else if (payload.phase === "error") {
          setPhase("error");
          thinking.hidden = true;
          appendBlock(`<div class="notice err">${escapeHtml(payload.detail || "galat")}</div>`);
        }
      }
    }
  } catch (error) {
    setPhase("error");
    thinking.hidden = true;
    appendBlock(`<div class="notice err">${escapeHtml(error.message)}</div>`);
  } finally {
    if (buffer) {
      answer.innerHTML = markdown(buffer);
      answer.hidden = false;
      thinking.hidden = true;
      S.messages.push({ role: "assistant", content: buffer });
    }
    setPhase("idle");
    // Only the counters are refreshed: re-rendering the thread from the
    // server would erase the tool cards and any error notice of this turn.
    try {
      await loadState();
      renderHeaderMeta();
      if (S.panel === "overview") await renderPanel();
    } catch {
      /* the turn is over; a refresh failure is not worth a modal */
    }
    el.input.focus();
    if (S.queue.length) {
      const next = S.queue.shift();
      renderQueue();
      send(next);
    }
  }
}

function renderQueue() {
  const box = $("queue");
  if (!S.queue.length) {
    box.hidden = true;
    box.innerHTML = "";
    return;
  }
  box.hidden = false;
  box.innerHTML = S.queue
    .map(
      (text, index) => `
      <span class="queue-item">
        <span>${escapeHtml(text)}</span>
        <button data-act="unqueue" data-index="${index}" type="button" aria-label="Batalkan antrean">
          <svg viewBox="0 0 20 20" aria-hidden="true" width="14" height="14"><path d="M5 5l10 10M15 5L5 15" /></svg>
        </button>
      </span>`,
    )
    .join("");
}

async function stop() {
  try {
    await api("/api/stop", { method: "POST", body: "{}" });
    toast("Dihentikan.");
  } catch (error) {
    toast(error.message);
  }
}

// ── sessions ───────────────────────────────────────────────────────────

async function openSession(id) {
  if (S.phase !== "idle" && S.phase !== "done" && S.phase !== "error") {
    toast("Hentikan giliran ini dulu.");
    return;
  }
  await api(`/api/sessions/${encodeURIComponent(id)}/activate`, { method: "POST", body: "{}" });
  closeOverlays();
  await refreshAll();
}

async function newSession() {
  await api("/api/sessions", { method: "POST", body: "{}" });
  closeOverlays();
  await refreshAll();
  el.input.focus();
}

async function renameSession() {
  const current = S.sessions.find((s) => s.id === S.session);
  const title = prompt("Judul percakapan", current?.title || "");
  if (title === null) return;
  await api(`/api/sessions/${encodeURIComponent(S.session)}`, {
    method: "PATCH",
    body: JSON.stringify({ title }),
  });
  await loadState();
  renderHeaderMeta();
  toast("Judul diperbarui.");
}

async function deleteSession() {
  const current = S.sessions.find((s) => s.id === S.session);
  if (!confirm(`Hapus percakapan "${current?.title || S.session}"? Tindakan ini tidak bisa dibatalkan.`)) return;
  try {
    await api(`/api/sessions/${encodeURIComponent(S.session)}`, { method: "DELETE" });
  } catch (error) {
    toast(error.message);
    return;
  }
  await api("/api/sessions", { method: "POST", body: "{}" });
  await refreshAll();
  toast("Percakapan dihapus.");
}

async function exportSession() {
  const url = `/api/sessions/${encodeURIComponent(S.session)}/export?format=md`;
  const response = await fetch(url, { headers: { authorization: `Bearer ${TOKEN}` } });
  if (!response.ok) {
    toast("Ekspor gagal.");
    return;
  }
  const blob = await response.blob();
  const link = document.createElement("a");
  link.href = URL.createObjectURL(blob);
  link.download = `axo-${S.session}.md`;
  link.click();
  URL.revokeObjectURL(link.href);
}

// ── panels ─────────────────────────────────────────────────────────────

async function renderPanel() {
  for (const tab of el.tabs.querySelectorAll(".tab")) {
    tab.classList.toggle("active", tab.dataset.panel === S.panel);
  }
  el.panel.innerHTML = `<div class="empty-note">memuat…</div>`;
  try {
    if (S.panel === "overview") await renderOverview();
    if (S.panel === "todos") await renderTodos();
    if (S.panel === "tools") await renderTools();
    if (S.panel === "memory") await renderMemory();
    if (S.panel === "skills") await renderSkills();
    if (S.panel === "settings") await renderSettings();
  } catch (error) {
    el.panel.innerHTML = `<div class="notice err">${escapeHtml(error.message)}</div>`;
  }
}

async function renderOverview() {
  await Promise.all([loadModels(), loadTools()]);
  const contextPct = S.context.limit ? Math.round((S.context.used / S.context.limit) * 100) : 0;
  el.panel.innerHTML = `
    <div class="stat-row">
      <div class="stat"><b>${formatNumber(S.usage.input)}</b><span>token masuk</span></div>
      <div class="stat"><b>${formatNumber(S.usage.output)}</b><span>token keluar</span></div>
      <div class="stat"><b>${contextPct}%</b><span>konteks</span></div>
    </div>

    <div class="card">
      <h3 class="card-title">Model</h3>
      <div class="chips" id="model-chips">
        <button class="chip${S.model === "auto" ? " active" : ""}" data-act="model" data-model="auto" type="button">Otomatis</button>
        ${S.models
          .map((entry) => {
            const [id, label] = entry.split("|");
            return `<button class="chip${id === S.model ? " active" : ""}" data-act="model" data-model="${escapeHtml(id)}" type="button">${escapeHtml(label || id)}</button>`;
          })
          .join("")}
      </div>
      <p class="field-hint">Otomatis memutar katalog saat satu model kena batas laju; memilih satu model mengunci rotasi ke model itu.</p>
    </div>

    <div class="card">
      <h3 class="card-title">Sesi</h3>
      <dl class="kv">
        <dt>ID</dt><dd class="mono">${escapeHtml(S.session || "-")}</dd>
        <dt>Model</dt><dd>${escapeHtml(S.model || "-")}</dd>
        <dt>Provider</dt><dd>${escapeHtml(S.provider || "-")}</dd>
        <dt>Platform</dt><dd>${escapeHtml(S.platform || "-")}</dd>
        <dt>Pesan</dt><dd>${S.messages.length}</dd>
        <dt>Alat</dt><dd>${S.tools.length} terpasang</dd>
      </dl>
    </div>

    <div class="card">
      <h3 class="card-title">Tindakan sesi</h3>
      <div class="chips">
        <button class="chip" data-act="rename" type="button">Ganti judul</button>
        <button class="chip" data-act="export" type="button">Ekspor Markdown</button>
        <button class="chip" data-act="delete" type="button">Hapus sesi</button>
      </div>
    </div>

    <div class="card">
      <h3 class="card-title">Tempat kerja</h3>
      <dl class="kv">
        <dt>Workspace</dt><dd class="mono">${escapeHtml(S.workspace || "-")}</dd>
        <dt>AXO home</dt><dd class="mono">${escapeHtml(S.home || "-")}</dd>
      </dl>
    </div>`;
}

async function renderTodos() {
  await loadTodos();
  el.panel.innerHTML = S.todos.length
    ? `<div class="list">${S.todos
        .map(
          (todo) => `
          <div class="row${todo.status === "completed" || todo.status === "done" ? " done" : ""}">
            <div class="row-text">
              <strong>${escapeHtml(todo.content || todo.title || "")}</strong>
              <span>${escapeHtml(todo.status || "")}</span>
            </div>
          </div>`,
        )
        .join("")}</div>`
    : `<div class="empty-note">Belum ada todo. Agen mengisinya lewat tool <code>todo_list</code> saat tugasnya panjang.</div>`;
}

async function renderTools() {
  await loadTools();
  el.panel.innerHTML = `
    <div class="card">
      <h3 class="card-title">Katalog alat <span class="badge">${S.tools.length}</span></h3>
      <div class="list">
        ${S.tools
          .map(
            (tool) => `
          <div class="row clickable" data-act="toggle-schema">
            <div class="row-text">
              <strong>${escapeHtml(tool.name)}</strong>
              <span>${escapeHtml((tool.description || "").split("\n")[0])}</span>
            </div>
            <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M8 5l5 5-5 5" /></svg>
            <div class="schema" hidden><pre>${escapeHtml(JSON.stringify(tool.parameters || {}, null, 2))}</pre></div>
          </div>`,
          )
          .join("")}
      </div>
      <p class="field-hint">Skema ini dikirim apa adanya ke model; mengubahnya berarti mengubah cara agen memanggil alat.</p>
    </div>`;
}

async function renderMemory() {
  await loadMemory();
  const used = S.memoryTab === "soul" ? S.soul.length : (S.memory[S.memoryTab] || "").length;
  const limit = S.memoryTab === "soul" ? 8000 : S.memory.limit;
  el.panel.innerHTML = `
    <div class="seg" id="memory-seg">
      <button data-act="memory-tab" data-tab="memory" class="${S.memoryTab === "memory" ? "active" : ""}" type="button">MEMORY.md</button>
      <button data-act="memory-tab" data-tab="user" class="${S.memoryTab === "user" ? "active" : ""}" type="button">USER.md</button>
      <button data-act="memory-tab" data-tab="soul" class="${S.memoryTab === "soul" ? "active" : ""}" type="button">SOUL.md</button>
    </div>
    <div class="field">
      <textarea id="memory-body" spellcheck="false">${escapeHtml(S.memoryTab === "soul" ? S.soul : S.memory[S.memoryTab] || "")}</textarea>
      <p class="field-hint">${used} / ${limit} karakter${S.memoryTab === "soul" ? " · SOUL.md menggantikan baris identitas di system prompt" : " · dibaca ulang setiap giliran"}</p>
    </div>
    <button class="btn btn-primary" data-act="save-memory" type="button">Simpan</button>`;
}

async function renderSkills() {
  await loadSkills();
  if (S.skillOpen) {
    const skill = await api(`/api/skills/${encodeURIComponent(S.skillOpen)}`);
    el.panel.innerHTML = `
      <button class="btn btn-ghost" data-act="skill-back" type="button" style="margin-bottom:10px">← Semua skill</button>
      <div class="card">
        <h3 class="card-title">${escapeHtml(skill.name)}</h3>
        <div class="prose" style="font-size:13px">${markdown(skill.body || "")}</div>
      </div>`;
    return;
  }
  el.panel.innerHTML = S.skills.length
    ? `<div class="list">${S.skills
        .map(
          (skill) => `
          <button class="row clickable" data-act="skill-open" data-name="${escapeHtml(skill.name)}" type="button">
            <div class="row-text">
              <strong>${escapeHtml(skill.name)}</strong>
              <span>${escapeHtml(skill.description || "tanpa deskripsi")}</span>
            </div>
            ${skill.category ? `<span class="badge">${escapeHtml(skill.category)}</span>` : ""}
          </button>`,
        )
        .join("")}</div>`
    : `<div class="empty-note">Belum ada skill di <code>AXO_HOME/skills</code>. Setiap <code>SKILL.md</code> di sana masuk ke indeks prompt.</div>`;
}

async function renderSettings() {
  await loadSettings();
  const s = S.settings;
  const v = s.settings;
  el.panel.innerHTML = `
    <div class="card">
      <h3 class="card-title">Perilaku agen</h3>
      <div class="field">
        <label for="set-temp">Temperature <span class="badge">${v.temperature.toFixed(2)}</span></label>
        <input id="set-temp" type="range" min="0" max="1.5" step="0.05" value="${v.temperature}" />
      </div>
      <div class="field">
        <label for="set-iter">Iterasi maksimum per giliran</label>
        <input id="set-iter" type="number" min="1" max="200" value="${v.max_iterations}" />
      </div>
      <div class="field">
        <label for="set-ctx">Batas konteks (token)</label>
        <input id="set-ctx" type="number" min="2000" max="2000000" step="1000" value="${v.context_window}" />
      </div>
      <div class="field">
        <label for="set-mem">Budget memori (karakter)</label>
        <input id="set-mem" type="number" min="200" max="40000" step="100" value="${v.memory_limit}" />
      </div>
      <button class="btn btn-primary" data-act="save-settings" type="button">Simpan &amp; terapkan</button>
      <p class="field-hint">Berlaku langsung untuk giliran berikutnya dan disimpan ke <code>AXO_HOME/config.json</code>.</p>
    </div>

    <div class="card">
      <h3 class="card-title">Lingkungan</h3>
      <dl class="kv">
        <dt>Workspace</dt><dd class="mono">${escapeHtml(s.workspace)}</dd>
        <dt>AXO home</dt><dd class="mono">${escapeHtml(s.home)}</dd>
        <dt>Bind</dt><dd class="mono">${escapeHtml(s.bind)}</dd>
        <dt>Provider</dt><dd>${escapeHtml(s.provider)}${s.byok ? " · BYOK aktif" : " · katalog gratis"}</dd>
        <dt>Batas alat</dt><dd>${s.tool_timeout_secs}s per panggilan</dd>
        <dt>Filter alat</dt><dd>${s.tools_filter ? escapeHtml(s.tools_filter.join(", ")) : "semua"}</dd>
        <dt>SOUL.md</dt><dd class="mono">${escapeHtml(s.soul_path)}</dd>
      </dl>
      <p class="field-hint">Nilai lingkungan dibaca saat start; ubah lewat variabel AXO_* lalu jalankan ulang.</p>
    </div>`;
}

async function saveSettings() {
  const body = {
    temperature: Number($("set-temp").value),
    max_iterations: Number($("set-iter").value),
    context_window: Number($("set-ctx").value),
    memory_limit: Number($("set-mem").value),
  };
  await api("/api/settings", { method: "PUT", body: JSON.stringify(body) });
  await loadState();
  await renderSettings();
  toast("Setelan diterapkan.");
}

async function saveMemory() {
  const body = $("memory-body").value;
  if (S.memoryTab === "soul") {
    await api("/api/soul", { method: "PUT", body: JSON.stringify({ body }) });
    S.soul = body;
  } else {
    await api("/api/memory", { method: "PUT", body: JSON.stringify({ target: S.memoryTab, body }) });
    S.memory[S.memoryTab] = body;
  }
  toast("Tersimpan.");
  await renderMemory();
}

async function selectModel(model) {
  await api("/api/models", { method: "POST", body: JSON.stringify({ model }) });
  S.model = model === "auto" ? "auto" : model;
  el.modelName.textContent = S.model === "auto" ? "otomatis" : S.model;
  await renderOverview();
  toast(`Model: ${S.model}`);
}

// ── theme + overlays ───────────────────────────────────────────────────

function applyTheme(theme) {
  document.documentElement.dataset.theme = theme;
  localStorage.setItem("axo.theme", theme);
}

function toggleTheme() {
  applyTheme(document.documentElement.dataset.theme === "dark" ? "light" : "dark");
}

function closeOverlays() {
  el.app.classList.remove("rail-open", "inspector-open");
  el.scrim.hidden = true;
}

function openOverlay(which) {
  el.app.classList.add(which);
  el.scrim.hidden = false;
}

// ── composer helpers ───────────────────────────────────────────────────

function autoGrow() {
  el.input.style.height = "auto";
  el.input.style.height = `${Math.min(el.input.scrollHeight, 220)}px`;
}

// ── wiring ─────────────────────────────────────────────────────────────

document.addEventListener("click", async (event) => {
  const target = event.target.closest("[data-act]");
  if (!target) return;
  const act = target.dataset.act;
  try {
    if (act === "open") await openSession(target.dataset.id);
    if (act === "prompt") {
      await send(target.dataset.prompt);
    }
    if (act === "toggle-tool") {
      const card = target.closest(".tool");
      const body = card.querySelector(".tool-body");
      body.hidden = !body.hidden;
      card.classList.toggle("open", !body.hidden);
    }
    if (act === "toggle-schema") {
      const schema = target.querySelector(".schema");
      if (schema) schema.hidden = !schema.hidden;
    }
    if (act === "memory-tab") {
      S.memoryTab = target.dataset.tab;
      await renderMemory();
    }
    if (act === "save-memory") await saveMemory();
    if (act === "skill-open") {
      S.skillOpen = target.dataset.name;
      await renderSkills();
    }
    if (act === "skill-back") {
      S.skillOpen = null;
      await renderSkills();
    }
    if (act === "model") await selectModel(target.dataset.model);
    if (act === "unqueue") {
      S.queue.splice(Number(target.dataset.index), 1);
      renderQueue();
    }
    if (act === "rename") await renameSession();
    if (act === "export") await exportSession();
    if (act === "delete") await deleteSession();
    if (act === "save-settings") await saveSettings();
  } catch (error) {
    toast(error.message);
  }
});

el.send.addEventListener("click", () => send());
el.stop.addEventListener("click", () => stop());

el.input.addEventListener("keydown", (event) => {
  if (event.key === "Enter" && !event.shiftKey) {
    event.preventDefault();
    send();
  }
});
el.input.addEventListener("input", autoGrow);

$("new-session").addEventListener("click", () => newSession());
$("rename-session").addEventListener("click", () => renameSession());
$("delete-session").addEventListener("click", () => deleteSession());
$("export-session").addEventListener("click", () => exportSession());
$("theme-toggle").addEventListener("click", toggleTheme);
$("open-settings").addEventListener("click", async () => {
  S.panel = "settings";
  await renderPanel();
  openOverlay("inspector-open");
});
$("open-rail").addEventListener("click", () => openOverlay("rail-open"));
$("rail-close").addEventListener("click", () => closeOverlays());
$("open-inspector").addEventListener("click", () => openOverlay("inspector-open"));
$("inspector-close").addEventListener("click", () => closeOverlays());
el.scrim.addEventListener("click", () => closeOverlays());

el.search.addEventListener("input", () => {
  S.filter = el.search.value;
  renderRail();
});

el.tabs.addEventListener("click", async (event) => {
  const tab = event.target.closest(".tab");
  if (!tab) return;
  S.panel = tab.dataset.panel;
  S.skillOpen = null;
  await renderPanel();
});

document.addEventListener("keydown", (event) => {
  if (event.key === "Escape") closeOverlays();
  if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "k") {
    event.preventDefault();
    el.search.focus();
  }
});

async function refreshAll() {
  await loadState();
  await loadMessages();
  S.home = S.settings?.home || "";
  await renderPanel();
}

async function boot() {
  applyTheme(localStorage.getItem("axo.theme") || (matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light"));
  setPhase("idle");
  try {
    await loadState();
    await loadMessages();
    await loadSettings();
    S.home = S.settings.home || "";
    await renderPanel();
  } catch (error) {
    el.thread.innerHTML = `<div class="thread-inner"><div class="notice err">${escapeHtml(error.message)}</div></div>`;
  }
  autoGrow();
  el.input.focus();
}

boot();
