import { ArrowUp, Square, Users } from "lucide-react";
import { SkillsMenu } from "./SkillsMenu";
import { useEffect, useRef, useState } from "react";
import type { ModeId } from "../../shared/types";
import { ModePopover } from "./ModePopover";

export function Composer({
  mode,
  onModeChange,
  value,
  onValueChange,
  onSend,
  onStop,
  streaming,
  prefillKey,
  council,
  onCouncilChange,
}: {
  mode: ModeId;
  onModeChange: (mode: ModeId) => void;
  value: string;
  onValueChange: (value: string) => void;
  onSend: () => void;
  onStop: () => void;
  streaming: boolean;
  prefillKey?: number;
  council: boolean;
  onCouncilChange: (value: boolean) => void;
}) {
  const [modeOpen, setModeOpen] = useState(false);
  const field = useRef<HTMLTextAreaElement>(null);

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
        <ModePopover
          mode={mode}
          open={modeOpen}
          onChange={onModeChange}
          onOpenChange={setModeOpen}
        />
        <SkillsMenu onInsert={(text) => onValueChange(value ? `${value}\n\n${text}` : text)} />
        <button
          type="button"
          className={`composer-council${council ? " is-on" : ""}`}
          aria-pressed={council}
          aria-label={council ? "Council on: three specialists review each reply" : "Council off"}
          title="Council · three specialists review each reply (AXO AGENT Pro)"
          onClick={() => onCouncilChange(!council)}
        >
          <Users size={15} strokeWidth={1.9} />
        </button>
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
      </form>
    </div>
  );
}
