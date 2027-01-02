import { useState } from "react";
import { api } from "../lib/api";

export function TerminalPage() {
  const [command, setCommand] = useState("");
  const [cwd, setCwd] = useState("");
  const [output, setOutput] = useState("");
  const [running, setRunning] = useState(false);
  const [history, setHistory] = useState<string[]>([]);
  const clear = () => {
    setOutput("");
    setCommand("");
  };

  async function run() {
    const cmd = command.trim();
    if (!cmd) return;
    setRunning(true);
    setOutput(`$ ${cmd}\n`);
    setHistory((prev) => [cmd, ...prev].slice(0, 20));
    try {
      const data = await api.terminalExec(cmd, cwd.trim() || undefined);
      setOutput(
        `$ ${cmd}\n${data.stdout ?? ""}${data.stderr ? `\n[stderr]\n${data.stderr}` : ""}\n[exit ${data.exitCode ?? "?"}]`,
      );
    } catch (err) {
      setOutput(`$ ${cmd}\n[error] ${(err as Error).message}`);
    } finally {
      setRunning(false);
    }
  }

  return (
    <div className="axo-page axo-terminal-page">
      <header className="axo-page-head">
        <h1>Terminal</h1>
        <p className="axo-muted">Run shell commands on this device.</p>
      </header>
      <div className="axo-terminal-shell">
        <div className="axo-terminal-bar">
          <span className="axo-terminal-dot red" />
          <span className="axo-terminal-dot yellow" />
          <span className="axo-terminal-dot green" />
          <span>axo@device:~</span>
        </div>
        <div className="axo-terminal-input-row">
          <span className="axo-terminal-prompt">$</span>
          <textarea
            className="axo-terminal-cmd"
            placeholder="command…"
            value={command}
            onChange={(e) => setCommand(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.shiftKey) {
                e.preventDefault();
                void run();
              }
            }}
            rows={1}
            disabled={running}
          />
        </div>
        <div className="axo-terminal-toolbar">
          <input
            className="axo-terminal-cwd"
            placeholder="cwd (optional)"
            value={cwd}
            onChange={(e) => setCwd(e.target.value)}
            disabled={running}
          />
          <button
            type="button"
            className="axo-terminal-action"
            disabled={running}
            onClick={() => void run()}
          >
            {running ? "Running…" : "Run"}
          </button>
          <button
            type="button"
            className="axo-terminal-action axo-terminal-action-ghost"
            disabled={running}
            onClick={clear}
          >
            Clear
          </button>
        </div>
        <pre className="axo-terminal-output">{output || "(no output yet)"}</pre>
        <div className="axo-terminal-meta">
          {running ? "running…" : "ready"}
        </div>
      </div>
      {history.length > 0 && (
        <div className="axo-terminal-history">
          {history.map((h, i) => (
            <button
              key={i}
              type="button"
              className="axo-terminal-hist-item"
              onClick={() => setCommand(h)}
            >
              {h}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}