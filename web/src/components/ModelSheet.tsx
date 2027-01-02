import { Check, Cpu, Loader2, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { api, type EngineInfo } from "../lib/api";

/** The pinned model first, then the catalogue, without duplicates. */
export function uniqueModels(engine: EngineInfo | null) {
  const list = engine?.models ?? [];
  const pinned = engine?.pinned ?? engine?.model;
  if (!pinned || list.some((entry) => entry.model === pinned)) return list;
  return [{ model: pinned, label: "aktif" }, ...list];
}

/** What the composer chip shows: the chosen model, not just the provider. */
export function activeModelLabel(engine: EngineInfo | null): string {
  const model = engine?.pinned ?? engine?.model ?? "";
  if (!model) return "…";
  return model.length > 22 ? `${model.slice(0, 21)}…` : model;
}

/**
 * The model picker. It is portalled to <body> and sits above everything: the
 * composer dock is a low stacking context, so an inline panel opened upward was
 * covered by the header and the mascot, and taps never reached the rows.
 */
export function ModelSheet({
  open,
  engine,
  onClose,
  onPicked,
}: {
  open: boolean;
  engine: EngineInfo | null;
  onClose: () => void;
  onPicked: (engine: EngineInfo) => void;
}) {
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const listRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    const overflow = document.body.style.overflow;
    document.body.style.overflow = "hidden";
    return () => {
      window.removeEventListener("keydown", onKey);
      document.body.style.overflow = overflow;
    };
  }, [open, onClose]);

  useEffect(() => {
    if (open) {
      setError(null);
      setBusy(null);
    }
  }, [open]);

  if (!open || typeof document === "undefined") return null;

  async function pick(model: string) {
    if (busy) return;
    setBusy(model);
    setError(null);
    try {
      await api.applyEngine({ model });
      const info = await api.engine();
      onPicked(info);
      onClose();
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Model tidak bisa disimpan.");
      setBusy(null);
    }
  }

  const current = engine?.pinned ?? engine?.model ?? "";
  const models = uniqueModels(engine);

  return createPortal(
    <div className="axo-model-scrim" role="presentation" onClick={onClose}>
      <section
        className="axo-model-sheet"
        role="dialog"
        aria-modal="true"
        aria-label="Pilih model"
        onClick={(event) => event.stopPropagation()}
      >
        <header className="axo-model-head">
          <span className="axo-model-kicker">
            <Cpu size={13} strokeWidth={2} />
            {engine ? engine.label : "Model"}
          </span>
          <button type="button" className="axo-model-close" aria-label="Tutup" onClick={onClose}>
            <X size={16} strokeWidth={2.2} />
          </button>
        </header>
        <div className="axo-model-list" ref={listRef}>
          {models.length === 0 ? (
            <p className="axo-model-empty">Belum ada model. Buka Settings untuk menyambungkan provider.</p>
          ) : (
            models.map((entry) => {
              const active = entry.model === current;
              return (
                <button
                  key={entry.model}
                  type="button"
                  className={`axo-model-row${active ? " on" : ""}`}
                  aria-pressed={active}
                  data-model={entry.model}
                  disabled={busy !== null}
                  onClick={() => void pick(entry.model)}
                >
                  <span className="axo-model-name">{entry.model}</span>
                  <span className="axo-model-meta">{entry.label}</span>
                  <span className="axo-model-mark">
                    {busy === entry.model ? (
                      <Loader2 size={14} strokeWidth={2.4} className="axo-spin" />
                    ) : active ? (
                      <Check size={14} strokeWidth={2.6} />
                    ) : null}
                  </span>
                </button>
              );
            })
          )}
        </div>
        {error ? <p className="axo-model-error">{error}</p> : null}
      </section>
    </div>,
    document.body,
  );
}
