import { ArrowUp, Cpu, Square, Wrench } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { api, type EngineInfo, type ToolInfo } from "../lib/api";

/** The active model first, then the catalogue, without duplicates. */
function uniqueModels(engine: EngineInfo | null) {
  const list = engine?.models ?? [];
  if (!engine?.model || list.some((entry) => entry.model === engine.model)) return list;
  return [{ model: engine.model, label: "aktif" }, ...list];
}

/**
 * The field, with the two facts the agent loop depends on: which provider and
 * model answer, and which toolsets are loaded.
 */
export function Composer({
  value,
  onValueChange,
  onSend,
  onStop,
  streaming,
  prefillKey,
}: {
  value: string;
  onValueChange: (value: string) => void;
  onSend: () => void;
  onStop: () => void;
  streaming: boolean;
  prefillKey?: number;
}) {
  const field = useRef<HTMLTextAreaElement>(null);
  const [engine, setEngine] = useState<EngineInfo | null>(null);
  const [tools, setTools] = useState<ToolInfo[]>([]);
  const [panel, setPanel] = useState<"model" | "tools" | null>(null);

  useEffect(() => {
    let alive = true;
    void Promise.all([api.engine(), api.tools()])
      .then(([info, catalogue]) => {
        if (!alive) return;
        setEngine(info);
        setTools(catalogue.tools);
      })
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, []);

  useEffect(() => {
    const node = field.current;
    if (!node) return;
    node.style.height = "0px";
    node.style.height = `${Math.min(node.scrollHeight, 126)}px`;
  }, [value]);

  useEffect(() => {
    if (prefillKey !== undefined) field.current?.focus();
  }, [prefillKey]);

  async function pickModel(model: string) {
    setPanel(null);
    try {
      await api.applyEngine({ model });
      setEngine(await api.engine());
    } catch {
      /* the next turn reports the engine's own error */
    }
  }

  return (
    <div className="chat-input-dock">
      {panel ? (
        <div className="hx-composer-panel" role="dialog" aria-label={panel === "model" ? "Model" : "Toolsets"}>
          <div className="hx-actions" style={{ justifyContent: "space-between" }}>
            <strong>{panel === "model" ? "Model" : "Toolsets"}</strong>
            <button className="hx-btn" onClick={() => setPanel(null)}>
              Tutup
            </button>
          </div>
          <div className="hx-list">
            {panel === "model"
              ? uniqueModels(engine).map((entry) => (
                  <button
                    key={entry.model}
                    type="button"
                    className={`hx-row${engine?.pinned === entry.model ? " active" : ""}`}
                    onClick={() => void pickModel(entry.model)}
                  >
                    <span className="hx-row-main">
                      <span className="hx-row-title">{entry.model}</span>
                      <span className="hx-row-meta">{entry.label}</span>
                    </span>
                  </button>
                ))
              : tools.map((tool) => (
                  <div key={tool.name} className="hx-tool">
                    <span className="hx-tool-name">{tool.name}</span>
                    <span className="hx-tool-desc">{tool.description}</span>
                  </div>
                ))}
          </div>
        </div>
      ) : null}

      <form
        className="chat-composer"
        onSubmit={(event) => {
          event.preventDefault();
          if (!streaming) onSend();
        }}
      >
        <textarea
          ref={field}
          rows={1}
          value={value}
          placeholder="Ask AXO AGENT"
          aria-label="Ask AXO AGENT"
          maxLength={16000}
          onChange={(event) => onValueChange(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter" && !event.shiftKey && !event.nativeEvent.isComposing) {
              event.preventDefault();
              if (!streaming) onSend();
            }
          }}
        />
        {/* Controls sit under the field so the text keeps the full width and
            starts at the left edge, the way a phone keyboard expects. */}
        <div className="composer-bar">
          <button
            type="button"
            className="composer-chip"
            aria-label="Provider and model"
            title={engine ? `${engine.label} · ${engine.model}` : "Provider"}
            onClick={() => setPanel(panel === "model" ? null : "model")}
          >
            <Cpu size={14} strokeWidth={1.9} />
            <span>{engine ? engine.label : "…"}</span>
          </button>
          <button
            type="button"
            className="composer-chip"
            aria-label="Active toolsets"
            title={engine ? `${engine.tools} tools aktif` : "Toolsets"}
            onClick={() => setPanel(panel === "tools" ? null : "tools")}
          >
            <Wrench size={14} strokeWidth={1.9} />
            <span>{engine ? engine.tools : "…"}</span>
          </button>
          <span className="composer-spacer" />
          <span className="composer-hint" aria-hidden="true">
            Enter kirim · Shift+Enter baris baru
          </span>
          {streaming ? (
            <button
              type="button"
              className="composer-action composer-send"
              aria-label="Stop generating"
              onClick={onStop}
            >
              <Square size={14} fill="currentColor" strokeWidth={0} />
            </button>
          ) : (
            <button
              type="submit"
              className="composer-action composer-send"
              aria-label="Send message"
              disabled={!value.trim()}
            >
              <ArrowUp size={20} strokeWidth={2.6} />
            </button>
          )}
        </div>
      </form>
    </div>
  );
}
