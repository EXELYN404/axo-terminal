// AXO AGENT web client.
//
// Streams a turn from POST /api/chat (SSE) and mirrors the phase onto Axo: the
// companion wears headphones (`.working`) while the agent runs tools.

const axo = document.getElementById("axo");
const phaseEl = document.getElementById("phase");
const transcript = document.getElementById("transcript");
const form = document.getElementById("composer");
const input = document.getElementById("prompt");
const send = document.getElementById("send");

let busy = false;

function setPhase(phase) {
  phaseEl.textContent = phase;
  phaseEl.dataset.phase = phase;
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
  const response = await fetch("/api/chat", {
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
    input.focus();
  }
});

input.addEventListener("input", autoGrow);
input.addEventListener("keydown", (event) => {
  if (event.key === "Enter" && !event.shiftKey) {
    event.preventDefault();
    form.requestSubmit();
  }
});

fetch("/api/status")
  .then((response) => response.json())
  .then((status) => {
    document.title = `AXO AGENT · ${status.model}`;
  })
  .catch(() => {});

input.focus();
