import { Download, RefreshCw, Wand2, X } from "lucide-react";
import { useEffect, useState } from "react";
import { api } from "../lib/api";
import { parseCanvas, replaceSection, type CanvasSection } from "../lib/canvas";

/**
 * Live Canvas: the rendered page on the right, its sections on the left, and a
 * request box that rewrites one section at a time. Everything stays local: the
 * document is read from the workspace and revisions are previewed before the
 * person exports them.
 */
export function CanvasPanel({
  path,
  title,
  onClose,
}: {
  path: string;
  title: string;
  onClose: () => void;
}) {
  const [html, setHtml] = useState<string | null>(null);
  const [sections, setSections] = useState<CanvasSection[]>([]);
  const [activeId, setActiveId] = useState<string | null>(null);
  const [instruction, setInstruction] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);

  const load = async () => {
    setError(null);
    try {
      const file = await api.fileText(path);
      setHtml(file.content);
      const parsed = parseCanvas(file.content);
      setSections(parsed);
      setActiveId(parsed[0]?.id ?? null);
    } catch (failure) {
      setError((failure as Error).message);
    }
  };

  useEffect(() => {
    void load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [path]);

  const active = sections.find((section) => section.id === activeId) ?? null;

  const revise = async () => {
    if (!html || !active || !instruction.trim() || busy) return;
    setBusy(true);
    setError(null);
    setNote(null);
    try {
      const result = await api.reviseSection({
        path,
        page_title: title,
        section_id: active.id,
        section_html: active.html,
        instruction: instruction.trim(),
      });
      const next = replaceSection(html, active.id, result.section_html);
      setHtml(next);
      setSections(parseCanvas(next));
      setInstruction("");
      setNote(`Revised “${active.label}”.`);
    } catch (failure) {
      setError((failure as Error).message);
    } finally {
      setBusy(false);
    }
  };

  const exportPage = () => {
    if (!html) return;
    const blob = new Blob([html], { type: "text/html" });
    const url = URL.createObjectURL(blob);
    const link = document.createElement("a");
    link.href = url;
    link.download = path.split("/").pop() ?? "axo-canvas.html";
    link.click();
    URL.revokeObjectURL(url);
  };

  return (
    <div className="canvas-backdrop" role="dialog" aria-modal="true" aria-label={`Canvas · ${title}`}>
      <div className="canvas-panel">
        <header className="canvas-head">
          <div>
            <strong>{title}</strong>
            <small>{path}</small>
          </div>
          <div className="canvas-actions">
            <button type="button" className="axo-icon-btn" onClick={() => void load()} aria-label="Reload page">
              <RefreshCw size={15} strokeWidth={1.8} />
            </button>
            <button type="button" className="axo-icon-btn" onClick={exportPage} aria-label="Export page">
              <Download size={15} strokeWidth={1.8} />
            </button>
            <button type="button" className="axo-icon-btn" onClick={onClose} aria-label="Close canvas">
              <X size={16} strokeWidth={1.8} />
            </button>
          </div>
        </header>

        <div className="canvas-body">
          <aside className="canvas-sections">
            {sections.length === 0 ? (
              <p className="canvas-empty">This page has no sections yet.</p>
            ) : (
              sections.map((section) => (
                <button
                  key={section.id}
                  type="button"
                  className={`canvas-section${section.id === activeId ? " is-active" : ""}`}
                  onClick={() => setActiveId(section.id)}
                >
                  {section.label}
                </button>
              ))
            )}
          </aside>

          <div className="canvas-stage">
            {html ? (
              <iframe
                title={`Canvas preview of ${title}`}
                className="canvas-frame"
                sandbox="allow-scripts"
                srcDoc={html}
              />
            ) : (
              <p className="canvas-empty">{error ?? "Loading the page…"}</p>
            )}
          </div>
        </div>

        <footer className="canvas-revise">
          <label htmlFor="canvas-instruction">
            {active ? `Revise “${active.label}”` : "Select a section"}
          </label>
          <div className="canvas-revise-row">
            <input
              id="canvas-instruction"
              value={instruction}
              placeholder="Make the headline calmer, keep the layout"
              onChange={(event) => setInstruction(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === "Enter") void revise();
              }}
              disabled={!active || busy}
            />
            <button
              type="button"
              className="canvas-revise-btn"
              onClick={() => void revise()}
              disabled={!active || busy || !instruction.trim()}
            >
              <Wand2 size={15} strokeWidth={1.9} />
              {busy ? "Revising…" : "Revise"}
            </button>
          </div>
          {note ? <p className="canvas-note">{note}</p> : null}
          {error && html ? <p className="canvas-error">{error}</p> : null}
        </footer>
      </div>
    </div>
  );
}
