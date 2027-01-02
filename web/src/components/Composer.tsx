import { ArrowUp, Cpu, Square } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { api, type EngineInfo } from "../lib/api";
import { ModelSheet, activeModelLabel } from "./ModelSheet";

/**
 * The field and the two controls a turn needs: the model that answers and the
 * send/stop button. The toolset catalogue lives in Settings, not here.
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
  const [panel, setPanel] = useState(false);

  useEffect(() => {
    let alive = true;
    void api
      .engine()
      .then((info) => {
        if (alive) setEngine(info);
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

  return (
    <div className="chat-input-dock">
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
            aria-label="Pilih model"
            aria-haspopup="dialog"
            aria-expanded={panel}
            title={engine ? `${engine.label} · ${engine.model}` : "Model"}
            onClick={() => setPanel(true)}
          >
            <Cpu size={14} strokeWidth={1.9} />
            <span>{activeModelLabel(engine)}</span>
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
      <ModelSheet
        open={panel}
        engine={engine}
        onClose={() => setPanel(false)}
        onPicked={setEngine}
      />
    </div>
  );
}
