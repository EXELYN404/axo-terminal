import { useCallback, useEffect, useState } from "react";
import { CodeBlock } from "../components/CodeBlock";
import { api, type WorkspaceEntry } from "../lib/api";

function formatSize(bytes: number) {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

/**
 * The directory the `terminal` tool runs in, with a shell that runs through the
 * same executor the agent uses.
 */
export function WorkspacePage() {
  const [path, setPath] = useState("");
  const [entries, setEntries] = useState<WorkspaceEntry[]>([]);
  const [root, setRoot] = useState("");
  const [openFile, setOpenFile] = useState<{ path: string; content: string; binary: boolean } | null>(null);
  const [error, setError] = useState<string | null>(null);

  const [command, setCommand] = useState("");
  const [output, setOutput] = useState("");
  const [running, setRunning] = useState(false);

  const load = useCallback(async (next: string) => {
    try {
      const data = await api.workspace(next);
      setEntries(data.entries);
      setRoot(data.root);
      setPath(next);
      setError(null);
    } catch (err) {
      setError((err as Error).message);
    }
  }, []);

  useEffect(() => {
    void load("");
  }, [load]);

  async function open(entry: WorkspaceEntry) {
    if (entry.dir) {
      await load(entry.path);
      setOpenFile(null);
      return;
    }
    try {
      const data = await api.workspaceFile(entry.path);
      setOpenFile({ path: entry.path, content: data.content, binary: data.binary });
    } catch (err) {
      setError((err as Error).message);
    }
  }

  async function run() {
    const cmd = command.trim();
    if (!cmd) return;
    setRunning(true);
    setOutput(`$ ${cmd}\n`);
    try {
      const data = await api.terminalExec(cmd, path || undefined);
      setOutput(
        `$ ${cmd}\n${data.stdout ?? ""}${data.stderr ? `\n[stderr]\n${data.stderr}` : ""}\n[exit ${data.exitCode ?? "?"}]`,
      );
    } catch (err) {
      setOutput(`$ ${cmd}\n[error] ${(err as Error).message}`);
    } finally {
      setRunning(false);
    }
  }

  const crumbs = path ? path.split("/").filter(Boolean) : [];

  return (
    <div className="axo-page hx-page">
      <header className="axo-page-head">
        <h1>Workspace</h1>
        <p className="axo-muted">{root || "direktori kerja tool terminal"}</p>
      </header>

      {error ? <p className="hx-error">{error}</p> : null}

      <div className="hx-crumbs">
        <button type="button" onClick={() => void load("")}>
          root
        </button>
        {crumbs.map((crumb, index) => {
          const target = crumbs.slice(0, index + 1).join("/");
          return (
            <button key={target} type="button" onClick={() => void load(target)}>
              {crumb}
            </button>
          );
        })}
      </div>

      <div className="hx-split">
        <div className="hx-list">
          {crumbs.length > 0 ? (
            <button
              type="button"
              className="hx-row"
              onClick={() => void load(crumbs.slice(0, -1).join("/"))}
            >
              <span className="hx-row-main">
                <span className="hx-row-title">..</span>
                <span className="hx-row-meta">naik satu tingkat</span>
              </span>
            </button>
          ) : null}
          {entries.length === 0 ? (
            <div className="hx-empty">Direktori kosong.</div>
          ) : (
            entries.map((entry) => (
              <button key={entry.path} type="button" className="hx-row" onClick={() => void open(entry)}>
                <span className="hx-row-main">
                  <span className="hx-row-title">
                    {entry.dir ? "📁" : "📄"} {entry.name}
                  </span>
                  <span className="hx-row-meta">
                    {entry.dir ? "folder" : `${entry.kind} · ${formatSize(entry.size)}`}
                  </span>
                </span>
              </button>
            ))
          )}
        </div>

        <div className="hx-form">
          <strong>Terminal</strong>
          <textarea
            className="hx-textarea short"
            rows={2}
            placeholder="ls -la"
            value={command}
            onChange={(event) => setCommand(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter" && !event.shiftKey) {
                event.preventDefault();
                void run();
              }
            }}
          />
          <div className="hx-actions">
            <button className="hx-btn primary" disabled={running || !command.trim()} onClick={() => void run()}>
              {running ? "Menjalankan…" : "Jalankan"}
            </button>
            <span className="hx-hint">cwd: {path || "root"}</span>
          </div>
          <pre className="hx-pre">{output || "belum ada output"}</pre>
        </div>
      </div>

      {openFile ? (
        <div className="hx-form">
          <div className="hx-actions" style={{ justifyContent: "space-between" }}>
            <strong>{openFile.path}</strong>
            <button className="hx-btn" onClick={() => setOpenFile(null)}>
              Tutup
            </button>
          </div>
          {openFile.binary ? (
            <p className="hx-hint">Berkas biner — tidak ditampilkan di sini.</p>
          ) : (
            <CodeBlock code={openFile.content} language={openFile.path} showLineNumbers />
          )}
        </div>
      ) : null}
    </div>
  );
}
