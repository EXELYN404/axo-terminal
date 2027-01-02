import {
  ClipboardPaste,
  Info,
  MessageSquarePlus,
  Phone,
  Target,
  X,
} from "lucide-react";
import { useEffect, type ReactNode } from "react";
import { uiCopy, type Language } from "../lib/locale";
import { CompanionAvatar } from "./Mascot";

type ActionId = "clipboard" | "call" | "new-chat" | "goals" | "about";

/**
 * The mascot action hub: a glass sheet with the five things a person reaches
 * for most. It replaces the old floating clipboard button.
 */
export function ActionSheet({
  language,
  onClose,
  onAction,
}: {
  language: Language;
  onClose: () => void;
  onAction: (action: ActionId) => void;
}) {
  const ui = uiCopy(language);
  const items: Array<{
    id: ActionId;
    icon: ReactNode;
    label: string;
    hint: string;
  }> = [
    { id: "clipboard", icon: <ClipboardPaste size={18} strokeWidth={1.9} />, label: ui.actionClipboard, hint: ui.actionClipboardHint },
    { id: "call", icon: <Phone size={18} strokeWidth={1.9} />, label: ui.actionCall, hint: ui.actionCallHint },
    { id: "new-chat", icon: <MessageSquarePlus size={18} strokeWidth={1.9} />, label: ui.actionNewChat, hint: ui.actionNewChatHint },
    { id: "goals", icon: <Target size={18} strokeWidth={1.9} />, label: ui.actionGoals, hint: ui.actionGoalsHint },
    { id: "about", icon: <Info size={18} strokeWidth={1.9} />, label: ui.actionAbout, hint: ui.actionAboutHint },
  ];

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") onClose();
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [onClose]);

  return (
    <div className="axo-sheet-scrim" onClick={onClose}>
      <div
        className="axo-action-sheet"
        role="dialog"
        aria-modal="true"
        aria-label={ui.quickActions}
        onClick={(event) => event.stopPropagation()}
      >
        <header className="axo-sheet-head">
          <span className="axo-sheet-who">
            <span className="axo-sheet-avatar">
              <CompanionAvatar alive />
            </span>
            <span>
              <strong>AXO AGENT</strong>
              <small>{ui.quickActionsHint}</small>
            </span>
          </span>
          <button type="button" className="axo-icon-btn" onClick={onClose} aria-label={ui.close}>
            <X size={16} strokeWidth={1.9} />
          </button>
        </header>
        <ul className="axo-action-list">
          {items.map((item) => (
            <li key={item.id}>
              <button type="button" className="axo-action-row" onClick={() => onAction(item.id)}>
                <span className="axo-action-icon">{item.icon}</span>
                <span className="axo-action-text">
                  <strong>{item.label}</strong>
                  <small>{item.hint}</small>
                </span>
              </button>
            </li>
          ))}
        </ul>
      </div>
    </div>
  );
}
