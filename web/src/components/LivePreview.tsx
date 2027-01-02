import { Check, Code2, Copy, ExternalLink, Eye, FileCode2, Maximize2, Minimize2, RefreshCw, X } from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import type { PreviewFile } from "../lib/api";
import { api } from "../lib/api";
import { engineUrl } from "../lib/engine";
import { CodeBlock, Markdown } from "./Markdown";
import { Select } from "./Select";

/** The engine token travels in the shell URL on Android; reuse it for the iframe. */
function shellToken(): string {
  if (typeof window === "undefined") return "";
  return new URLSearchParams(window.location.search).get("token") ?? "";
}

function previewUrl(path: string, nonce: number): string {
  const token = shellToken();
  const query = new URLSearchParams();
  if (token) query.set("token", token);
  if (nonce) query.set("v", String(nonce));
  const suffix = query.toString();
  return engineUrl(`/preview/${path}${suffix ? `?${suffix}` : ""}`);
}

function languageOf(path: string): string {
  const ext = path.split(".").pop()?.toLowerCase() ?? "";
  if (ext === "htm" || ext === "html") return "markup";
  if (ext === "svg") return "markup";
  if (ext === "md") return "markdown";
  return "text";
}

/**
 * The chat's Live Preview: the page the agent just wrote, rendered by the local
 * engine, with a source view beside it. Nothing is fetched from the network and
 * no bundler runs on the device — the iframe points at `/preview/<path>` on the
 * same loopback server that serves this app.
 */
export function LivePreview({
  files,
  active,
  onActive,
  onClose,
}: {
  files: PreviewFile[];
  active: string | null;
  onActive: (path: string) => void;
  onClose: () => void;
}) {
  const [mode, setMode] = useState<"preview" | "code">("preview");
  const [copied, setCopied] = useState(false);

  const copySource = useCallback(async (text: string) => {
    try {
      await navigator.clipboard.writeText(text);
    } catch {
      return;
    }
    setCopied(true);
    window.setTimeout(() => setCopied(false), 1500);
  }, []);
  const [nonce, setNonce] = useState(0);
  const [expanded, setExpanded] = useState(false);
  const [source, setSource] = useState<{ path: string; content: string } | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const current = useMemo(
    () => files.find((file) => file.path === active) ?? files[0] ?? null,
    [active, files],
  );
  const isMarkdown = current?.kind === "markdown";

  const loadSource = useCallback(async (path: string) => {
    setBusy(true);
    setError(null);
    try {
      const file = await api.workspaceFile(path);
      setSource({ path, content: file.content });
    } catch (failure) {
      setError((failure as Error).message);
    } finally {
      setBusy(false);
    }
  }, []);

  useEffect(() => {
    if (!current) return;
    // Markdown is rendered from its text, so it needs the source in either mode.
    if (mode !== "code" && current.kind !== "markdown") return;
    if (source?.path === current.path) return;
    void loadSource(current.path);
  }, [mode, current, source?.path, loadSource]);

  useEffect(() => {
    if (mode === "preview") setNonce((value) => value + 1);
  }, [mode]);

  return (
    <aside
      className="live-preview"
      data-expanded={expanded ? "true" : "false"}
      aria-label="Live preview"
    >
      <header className="live-preview-head">
        <div className="live-preview-title">
          <FileCode2 size={15} strokeWidth={1.9} />
          <span>{current ? current.name : "No page yet"}</span>
        </div>
        <div className="live-preview-actions">
          {files.length > 1 ? (
            <Select
              className="live-preview-picker"
              ariaLabel="Preview file"
              value={current?.path ?? ""}
              onChange={onActive}
              options={files.map((file) => ({ value: file.path, label: file.path }))}
            />
          ) : null}
          <button
            type="button"
            className="live-preview-btn"
            aria-label={mode === "preview" ? "Show source" : "Show preview"}
            aria-pressed={mode === "code"}
            onClick={() => setMode(mode === "preview" ? "code" : "preview")}
          >
            {mode === "preview" ? <Code2 size={15} strokeWidth={1.9} /> : <Eye size={15} strokeWidth={1.9} />}
          </button>
          <button
            type="button"
            className="live-preview-btn"
            aria-label="Reload preview"
            onClick={() => {
              setNonce((value) => value + 1);
              if (mode === "code" && current) void loadSource(current.path);
            }}
          >
            <RefreshCw size={15} strokeWidth={1.9} className={busy ? "axo-spin" : undefined} />
          </button>
          {current ? (
            <a
              className="live-preview-btn"
              href={previewUrl(current.path, 0)}
              target="_blank"
              rel="noreferrer noopener"
              aria-label="Open preview in a new tab"
            >
              <ExternalLink size={15} strokeWidth={1.9} />
            </a>
          ) : null}
          <button
            type="button"
            className="live-preview-btn live-preview-wide-only"
            aria-label={expanded ? "Restore panel" : "Expand panel"}
            onClick={() => setExpanded((value) => !value)}
          >
            {expanded ? <Minimize2 size={15} strokeWidth={1.9} /> : <Maximize2 size={15} strokeWidth={1.9} />}
          </button>
          <button
            type="button"
            className="live-preview-btn"
            aria-label="Close preview"
            onClick={onClose}
          >
            <X size={16} strokeWidth={1.9} />
          </button>
        </div>
      </header>

      <div className="live-preview-body">
        {!current ? (
          <p className="live-preview-empty">
            Ask AXO AGENT to build a page and it shows up here, straight from the local engine.
          </p>
        ) : mode === "preview" ? (
          isMarkdown ? (
            <div className="live-preview-doc">
              {source?.path === current.path ? (
                <Markdown>{source.content}</Markdown>
              ) : (
                <p className="live-preview-empty">{busy ? "Loading document…" : error ?? ""}</p>
              )}
            </div>
          ) : (
            <iframe
              key={`${current.path}-${nonce}`}
              className="live-preview-frame"
              title={`Preview of ${current.name}`}
              src={previewUrl(current.path, nonce)}
              sandbox="allow-scripts allow-forms allow-same-origin allow-popups"
              referrerPolicy="no-referrer"
            />
          )
        ) : (
          <div className="live-preview-code">
            {error ? <p className="live-preview-error">{error}</p> : null}
            {source?.path === current.path ? (
              <>
                <div className="live-preview-code-bar">
                  <span>{source.content.split("\n").length} baris</span>
                  <button
                    type="button"
                    className="live-preview-btn"
                    aria-label="Copy source"
                    onClick={() => void copySource(source.content)}
                  >
                    {copied ? <Check size={14} strokeWidth={2.4} /> : <Copy size={14} strokeWidth={1.9} />}
                    <span>{copied ? "Tersalin" : "Copy"}</span>
                  </button>
                </div>
                <CodeBlock language={languageOf(current.path)} code={source.content} />
              </>
            ) : busy ? (
              <p className="live-preview-empty">Loading source…</p>
            ) : null}
          </div>
        )}
      </div>
    </aside>
  );
}
