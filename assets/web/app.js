/* AXO AGENT — web chat client.
   Streams the agent's phases from /api/chat and drives the companion avatar:
   thinking → sway, streaming → typing (headphones + laptop), tool → carry,
   done → smile, error → shake. The reader owns the scroll: a streaming answer
   only follows the bottom while the reader is already there. */

const STICK_SLACK = 48;

const els = {
  thread: document.getElementById("thread"),
  hero: document.getElementById("hero"),
  form: document.getElementById("composer"),
  input: document.getElementById("input"),
  send: document.getElementById("send"),
  status: document.getElementById("status-line"),
  mascot: document.getElementById("mascot-avatar"),
  brandAvatar: document.getElementById("brand-avatar"),
  suggestions: document.getElementById("suggestions"),
  sheet: document.getElementById("sheet"),
  scrim: document.getElementById("scrim"),
  sessionList: document.getElementById("session-list"),
  sheetFoot: document.getElementById("sheet-foot"),
  menu: document.getElementById("menu-button"),
  newButton: document.getElementById("new-button"),
  sheetClose: document.getElementById("sheet-close"),
};

let stick = true;
let busy = false;
let currentAgentBubble = null;
let pendingChip = null;

/* ---------- rendering ---------- */

function atEnd() {
  return els.thread.scrollHeight - els.thread.scrollTop - els.thread.clientHeight <= STICK_SLACK;
}

function scrollToEnd(force = false) {
  if (force || stick) {
    els.thread.scrollTop = els.thread.scrollHeight;
  }
}

els.thread.addEventListener(
  "scroll",
  () => {
    stick = atEnd();
  },
  { passive: true },
);

function avatarNode() {
  const wrapper = document.createElement("span");
  wrapper.className = "companion-avatar alive working";
  wrapper.setAttribute("aria-hidden", "true");
  wrapper.innerHTML =
    '<span class="companion-body"></span><span class="companion-face"><i></i><i></i><b></b></span>' +
    '<span class="companion-headphones"></span><span class="companion-laptop"></span>';
  return wrapper;
}

function showThread() {
  els.hero.hidden = true;
  els.thread.hidden = false;
}

function addUserBubble(text) {
  showThread();
  const row = document.createElement("div");
  row.className = "row user";
  const bubble = document.createElement("div");
  bubble.className = "bubble";
  bubble.textContent = text;
  row.append(bubble);
  els.thread.append(row);
  scrollToEnd(true);
}

function addAgentBubble() {
  showThread();
  const row = document.createElement("div");
  row.className = "row agent";
  row.append(avatarNode());
  const bubble = document.createElement("div");
  bubble.className = "bubble";
  bubble.innerHTML = '<span class="typing"><span></span><span></span><span></span></span>';
  row.append(bubble);
  els.thread.append(row);
  scrollToEnd(true);
  return bubble;
}

function chip(label, running) {
  const node = document.createElement("div");
  node.className = `tool-chip${running ? " running" : ""}`;
  node.innerHTML = `<span class="dot"></span><span class="chip-text"></span>`;
  node.querySelector(".chip-text").textContent = label;
  els.thread.append(node);
  scrollToEnd();
  return node;
}

/* Minimal markdown: fenced code, inline code, bold, links. Enough for answers
   without shipping a parser. */
function render(text) {
  const escaped = text
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;");
  const withCodeBlocks = escaped.replace(/```(\w*)\n?([\s\S]*?)```/g, (_match, _lang, body) => {
    return `<pre><code>${body.replace(/\n$/, "")}</code></pre>`;
  });
  return withCodeBlocks
    .replace(/`([^`\n]+)`/g, "<code>$1</code>")
    .replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>")
    .replace(/(https?:\/\/[^\s<]+)/g, '<a href="$1" target="_blank" rel="noreferrer noopener">$1</a>');
}

/* ---------- phases → mascot ---------- */

const PHASE_CLASSES = ["phase-thinking", "phase-tool", "phase-error", "phase-done"];

function setPhase(phase) {
  const avatars = [els.mascot, els.brandAvatar];
  for (const avatar of avatars) {
    if (!avatar) continue;
    PHASE_CLASSES.forEach((name) => avatar.classList.remove(name));
    if (phase && phase !== "idle") avatar.classList.add(`phase-${phase}`);
    const working = phase === "thinking" || phase === "streaming" || phase === "tool";
    avatar.classList.toggle("working", working);
    avatar.classList.add("alive");
  }
  const labels = {
    idle: "siap",
    thinking: "berpikir…",
    streaming: "menulis…",
    tool: "menjalankan alat…",
    done: "siap",
    error: "ada gangguan",
  };
  els.status.textContent = labels[phase] || "siap";
}

/* ---------- chat ---------- */

function setBusy(value) {
  busy = value;
  els.send.disabled = value;
  els.input.disabled = value;
}

async function send(text) {
  const message = text.trim();
  if (!message || busy) return;
  setBusy(true);
  addUserBubble(message);
  els.input.value = "";
  autoGrow();
  currentAgentBubble = addAgentBubble();
  setPhase("thinking");

  try {
    const response = await fetch("/api/chat", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ message }),
    });
    if (!response.ok || !response.body) {
      throw new Error(`HTTP ${response.status}`);
    }
    await readStream(response.body);
  } catch (error) {
    if (currentAgentBubble) {
      currentAgentBubble.textContent = `Gagal menghubungi agen: ${error.message}`;
    }
    setPhase("error");
  } finally {
    setBusy(false);
    pendingChip = null;
    currentAgentBubble = null;
    els.input.focus();
  }
}

async function readStream(body) {
  const reader = body.getReader();
  const decoder = new TextDecoder();
  let buffer = "";
  let answer = "";

  while (true) {
    const { value, done } = await reader.read();
    if (done) break;
    buffer += decoder.decode(value, { stream: true });
    const frames = buffer.split("\n\n");
    buffer = frames.pop() || "";
    for (const frame of frames) {
      const line = frame.split("\n").find((entry) => entry.startsWith("data:"));
      if (!line) continue;
      let payload;
      try {
        payload = JSON.parse(line.slice(5).trim());
      } catch {
        continue;
      }
      handleEvent(payload, (text) => {
        answer += text;
      });
    }
  }

  if (currentAgentBubble) {
    currentAgentBubble.innerHTML = answer.trim() ? render(answer) : render("(tidak ada jawaban)");
  }
  scrollToEnd();
}

function handleEvent(payload, append) {
  const { phase, text, tool, detail } = payload;
  switch (phase) {
    case "thinking":
      setPhase("thinking");
      if (detail) {
        pendingChip = chip(detail, true);
      }
      break;
    case "streaming":
      setPhase("streaming");
      if (text && currentAgentBubble) {
        const typing = currentAgentBubble.querySelector(".typing");
        if (typing) currentAgentBubble.textContent = "";
        append(text);
        currentAgentBubble.innerHTML = render(currentAgentBubble.textContent + text);
        scrollToEnd();
      }
      break;
    case "tool": {
      setPhase("tool");
      if (pendingChip) {
        pendingChip.classList.remove("running");
        pendingChip = null;
      }
      const label = detail ? `${tool} · ${detail}` : tool;
      if (label) pendingChip = chip(label, !detail);
      break;
    }
    case "done":
      setPhase("done");
      if (pendingChip) {
        pendingChip.classList.remove("running");
        pendingChip = null;
      }
      break;
    case "error":
      setPhase("error");
      if (currentAgentBubble) currentAgentBubble.textContent = detail || "Terjadi kesalahan.";
      break;
    default:
      break;
  }
}

/* ---------- composer ---------- */

function autoGrow() {
  els.input.style.height = "auto";
  els.input.style.height = `${Math.min(els.input.scrollHeight, 132)}px`;
}

els.input.addEventListener("input", autoGrow);
els.input.addEventListener("keydown", (event) => {
  if (event.key === "Enter" && !event.shiftKey) {
    event.preventDefault();
    els.form.requestSubmit();
  }
});

els.form.addEventListener("submit", (event) => {
  event.preventDefault();
  send(els.input.value);
});

els.suggestions?.addEventListener("click", (event) => {
  const button = event.target.closest("button[data-prompt]");
  if (button) send(button.dataset.prompt);
});

/* ---------- sessions ---------- */

async function loadSessions() {
  try {
    const response = await fetch("/api/sessions");
    const data = await response.json();
    els.sessionList.innerHTML = "";
    if (!data.sessions.length) {
      els.sheetFoot.textContent = "Belum ada percakapan.";
      return;
    }
    for (const session of data.sessions) {
      const item = document.createElement("li");
      const button = document.createElement("button");
      if (session.id === data.active) button.classList.add("active");
      const title = session.title || "(tanpa judul)";
      button.innerHTML = `<span></span><small></small>`;
      button.querySelector("span").textContent = title;
      button.querySelector("small").textContent = `${session.messages} pesan · ${session.id}`;
      button.addEventListener("click", async () => {
        await fetch(`/api/sessions/${session.id}/activate`, { method: "POST" });
        closeSheet();
        await replaySession();
      });
      item.append(button);
      els.sessionList.append(item);
    }
    els.sheetFoot.textContent = `${data.sessions.length} percakapan · model ${data.active}`;
  } catch (error) {
    els.sheetFoot.textContent = `Gagal memuat percakapan: ${error.message}`;
  }
}

async function replaySession() {
  const data = await fetch("/api/messages").then((response) => response.json());
  els.thread.innerHTML = "";
  if (!data.messages.length) {
    els.thread.hidden = true;
    els.hero.hidden = false;
    return;
  }
  els.thread.hidden = false;
  els.hero.hidden = true;
  for (const message of data.messages) {
    if (message.role === "user") {
      addUserBubble(message.content);
    } else {
      const bubble = addAgentBubble();
      bubble.innerHTML = render(message.content);
    }
  }
  scrollToEnd(true);
}

function openSheet() {
  els.sheet.hidden = false;
  els.scrim.hidden = false;
  requestAnimationFrame(() => {
    els.sheet.classList.add("open");
    els.scrim.classList.add("visible");
  });
  loadSessions();
}

function closeSheet() {
  els.sheet.classList.remove("open");
  els.scrim.classList.remove("visible");
  setTimeout(() => {
    els.sheet.hidden = true;
    els.scrim.hidden = true;
  }, 320);
}

els.menu.addEventListener("click", openSheet);
els.sheetClose.addEventListener("click", closeSheet);
els.scrim.addEventListener("click", closeSheet);

els.newButton.addEventListener("click", async () => {
  await fetch("/api/sessions", { method: "POST", headers: { "content-type": "application/json" }, body: "{}" });
  els.thread.innerHTML = "";
  els.thread.hidden = true;
  els.hero.hidden = false;
  setPhase("idle");
  closeSheet();
  els.input.focus();
});

/* ---------- boot ---------- */

async function boot() {
  setPhase("idle");
  try {
    const state = await fetch("/api/state").then((response) => response.json());
    els.status.textContent = state.model || "siap";
    els.sheetFoot.textContent = `${state.tools.length} alat · ${state.model}`;
    if (state.history > 0) {
      await replaySession();
    }
  } catch {
    els.status.textContent = "luring";
  }
  els.input.focus();
}

boot();
