import { ClipboardPaste, CornerDownRight, X } from "lucide-react";
import { useEffect, useState } from "react";
import { api } from "../lib/api";
import { uiCopy, type Language } from "../lib/locale";

const ACTIONS = ["summarise", "reply", "explain", "save"] as const;

/**
 * The clipboard sheet: copy anything, then summarise, reply to, explain, or
 * remember it without leaving the page. It is opened from the mascot action
 * sheet; there is no floating button any more.
 */
export function ClipboardCompanion({
  onClose,
  language = "en",
}: {
  onClose: () => void;
  language?: Language;
}) {
  const ui = uiCopy(language);
  const [text, setText] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  const [result, setResult] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") onClose();
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [onClose]);

  const readClipboard = async () => {
    try {
      const value = await navigator.clipboard.readText();
      if (value.trim()) {
        setText(value.trim());
        setError(null);
        return;
      }
      setError(ui.clipboardEmpty);
    } catch {
      setError(ui.clipboardBlocked);
    }
  };

  const run = async (action: (typeof ACTIONS)[number]) => {
    if (!text.trim() || busy) return;
    setBusy(action);
    setError(null);
    setResult(null);
    try {
      const response = await api.quickAction(action, text.trim());
      setResult(response.result);
    } catch (failure) {
      setError((failure as Error).message);
    } finally {
      setBusy(null);
    }
  };

  const useInChat = () => {
    if (!result) return;
    window.dispatchEvent(new CustomEvent("axo-use-in-chat", { detail: { text: result } }));
    onClose();
  };

  const labelFor = (action: (typeof ACTIONS)[number]) =>
    action === "summarise"
      ? ui.clipboardSummarise
      : action === "reply"
        ? ui.clipboardReply
        : action === "explain"
          ? ui.clipboardExplain
          : ui.clipboardRemember;

  return (
    <div className="axo-sheet-scrim" onClick={onClose}>
      <div
        className="axo-clipboard-sheet"
        role="dialog"
        aria-modal="true"
        aria-label={ui.clipboardTitle}
        onClick={(event) => event.stopPropagation()}
      >
        <header className="axo-sheet-head">
          <span className="axo-sheet-who">
            <span className="axo-action-icon">
              <ClipboardPaste size={17} strokeWidth={1.9} />
            </span>
            <span>
              <strong>{ui.clipboardTitle}</strong>
              <small>{ui.clipboardSubtitle}</small>
            </span>
          </span>
          <span className="axo-companion-actions">
            <button type="button" className="axo-icon-btn" onClick={() => void readClipboard()} aria-label={ui.clipboardRead}>
              <ClipboardPaste size={15} strokeWidth={1.9} />
            </button>
            <button type="button" className="axo-icon-btn" onClick={onClose} aria-label={ui.close}>
              <X size={16} strokeWidth={1.9} />
            </button>
          </span>
        </header>

        <textarea
          value={text}
          placeholder={ui.clipboardPlaceholder}
          aria-label={ui.clipboardPlaceholder}
          onChange={(event) => setText(event.target.value)}
          rows={4}
        />

        <div className="axo-companion-chips">
          {ACTIONS.map((action) => (
            <button
              key={action}
              type="button"
              className="axo-companion-chip"
              disabled={!text.trim() || busy !== null}
              onClick={() => void run(action)}
            >
              {busy === action ? ui.clipboardWorking : labelFor(action)}
            </button>
          ))}
        </div>

        {result ? (
          <div className="axo-companion-result">
            <p>{result}</p>
            <button type="button" className="axo-companion-open" onClick={useInChat}>
              <CornerDownRight size={13} strokeWidth={2} />
              {ui.clipboardContinue}
            </button>
          </div>
        ) : null}
        {error ? <p className="axo-msg-error">{error}</p> : null}
      </div>
    </div>
  );
}
