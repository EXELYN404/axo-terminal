// AXO AGENT web client.
//
// Streams a turn from POST /api/chat (SSE) and mirrors the phase onto Axo: the
// companion wears headphones (`.working`) while the agent runs tools.

const axo = document.getElementById("axo");
const frame = document.querySelector(".axo-frame");
const phaseEl = document.getElementById("phase");
const transcript = document.getElementById("transcript");
const form = document.getElementById("composer");
const input = document.getElementById("prompt");
const send = document.getElementById("send");
const stop = document.getElementById("stop");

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
  idle: "idle",
  thinking: "Thinking…",
  working: "Working on it…",
  waiting: "Waiting for you…",
  error: "Something went wrong",
};

function setPhase(phase) {
  phaseEl.textContent = PHASE_LABELS[phase] ?? phase;
  phaseEl.dataset.phase = phase;
  // The frame drives the CSS animation, the avatar drives the headphones.
  frame.dataset.phase = phase;
  axo.classList.toggle("working", phase === "working");
  axo.classList.toggle("alive", phase !== "idle");
}

function bubble(kind, text) {
  const article = document.createElement("article");
  article.className = `msg ${kind}`;
  if (kind === "agent") {
    const who = document.createElement("span");
    who.className = "who";
    who.textContent = "AXO AGENT";
    article.append(who);
  }
  const body = document.createElement("div");
  body.className = "bubble";
  body.textContent = text;
  article.append(body);
  transcript.append(article);
  transcript.scrollTop = transcript.scrollHeight;
  return body;
}

function note(text, className = "tool") {
  const div = document.createElement("div");
  div.className = className;
  div.textContent = text;
  transcript.append(div);
  transcript.scrollTop = transcript.scrollHeight;
}

function autoGrow() {
  input.style.height = "auto";
  input.style.height = `${Math.min(input.scrollHeight, window.innerHeight * 0.4)}px`;
}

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

  for (;;) {
    const { value, done } = await reader.read();
    if (done) break;
    buffer += decoder.decode(value, { stream: true });

    let split;
    while ((split = buffer.indexOf("\n\n")) !== -1) {
      const frame = buffer.slice(0, split);
      buffer = buffer.slice(split + 2);
      const event = /^event:\s*(.*)$/m.exec(frame)?.[1] ?? "message";
      const data = frame
        .split("\n")
        .filter((line) => line.startsWith("data:"))
        .map((line) => line.slice(5).trim())
        .join("\n");
      if (!data) continue;

      if (event === "phase") {
        setPhase(data);
      } else if (event === "text") {
        if (!answer) answer = bubble("agent", "");
        // The server JSON-encodes chunks so newlines survive SSE framing.
        answer.textContent += JSON.parse(data);
        transcript.scrollTop = transcript.scrollHeight;
      } else if (event === "tool") {
        note(data);
      } else if (event === "error") {
        note(data, "tool error");
        setPhase("error");
      } else if (event === "reasoning") {
        // Reasoning stays out of the transcript on purpose; the phase covers it.
        setPhase("thinking");
      } else if (event === "cancelled") {
        note(data || "turn dibatalkan", "tool");
        setPhase("idle");
      } else if (event === "compacted") {
        note("konteks diringkas menjadi catatan serah-terima", "tool");
      } else if (event === "usage") {
        try {
          const usage = JSON.parse(data);
          note(
            `${usage.iterations} iterasi · ${usage.tool_calls} tool · ~${usage.input_tokens} token input${usage.compacted ? " · diringkas" : ""}`,
            "tool",
          );
        } catch {
          /* older server without usage */
        }
      }
    }
  }
  if (!answer) bubble("agent", "(tidak ada jawaban)");
}

form.addEventListener("submit", async (event) => {
  event.preventDefault();
  if (busy) return;
  const message = input.value.trim();
  if (!message) return;

  bubble("user", message);
  input.value = "";
  autoGrow();

  busy = true;
  send.disabled = true;
  stop.hidden = false;
  setPhase("thinking");
  try {
    await streamTurn(message);
    setPhase("idle");
  } catch (error) {
    note(String(error), "tool error");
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
    note(response.ok ? "menghentikan turn…" : "tidak ada turn yang berjalan", "tool");
  } catch (error) {
    note(String(error), "tool error");
  } finally {
    stop.disabled = false;
  }
});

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

input.focus();
