import { useCallback, useEffect, useRef, useState, type ComponentType } from "react";
import {
  ChatGlyph,
  CronGlyph,
  MemoryGlyph,
  ProjectsGlyph,
  SettingsGlyph,
  SkillsGlyph,
} from "../TabIcons";

export type TabId = "chat" | "skills" | "memory" | "workspace" | "cron" | "settings";

export const TABS: Array<{
  id: TabId;
  label: string;
  icon: ComponentType<{ size?: number; strokeWidth?: number }>;
}> = [
  { id: "chat", label: "Chat", icon: ChatGlyph },
  { id: "skills", label: "Skills", icon: SkillsGlyph },
  { id: "memory", label: "Memory", icon: MemoryGlyph },
  { id: "workspace", label: "Workspace", icon: ProjectsGlyph },
  { id: "cron", label: "Cron", icon: CronGlyph },
  { id: "settings", label: "Settings", icon: SettingsGlyph },
];

export function BottomNav({
  tab,
  onSelect,
}: {
  tab: TabId;
  onSelect: (tab: TabId) => void;
}) {
  const bar = useRef<HTMLElement>(null);
  const buttons = useRef<Map<TabId, HTMLButtonElement>>(new Map());
  // The highlight is measured from the active button instead of computed from
  // the tab count: any number of tabs stays exactly centred, and the pill
  // animates on the compositor (transform only).
  const [pill, setPill] = useState<{ x: number; w: number } | null>(null);

  const measure = useCallback(() => {
    const nav = bar.current;
    const active = buttons.current.get(tab);
    if (!nav || !active) return;
    const navBox = nav.getBoundingClientRect();
    const buttonBox = active.getBoundingClientRect();
    const border = parseFloat(getComputedStyle(nav).borderLeftWidth) || 0;
    setPill({ x: buttonBox.left - navBox.left - border, w: buttonBox.width });
  }, [tab]);

  useEffect(() => {
    measure();
    const nav = bar.current;
    if (!nav || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(measure);
    observer.observe(nav);
    return () => observer.disconnect();
  }, [measure]);

  useEffect(() => {
    // Fonts and the safe-area change after first paint on mobile.
    const timer = window.setTimeout(measure, 120);
    return () => window.clearTimeout(timer);
  }, [measure]);

  return (
    <nav className="glass-tab-bar" aria-label="Main navigation" ref={bar}>
      <span
        className="tab-selection"
        aria-hidden="true"
        data-ready={pill ? "true" : "false"}
        style={
          pill
            ? ({ "--pill-x": `${pill.x}px`, "--pill-w": `${pill.w}px` } as React.CSSProperties)
            : undefined
        }
      />
      {TABS.map(({ id, label, icon: Icon }) => (
        <button
          key={id}
          type="button"
          ref={(node) => {
            if (node) buttons.current.set(id, node);
            else buttons.current.delete(id);
          }}
          aria-label={label}
          aria-current={tab === id ? "page" : undefined}
          className={tab === id ? "selected" : ""}
          onClick={() => onSelect(id)}
        >
          <Icon size={26} strokeWidth={2} />
          <span>{label}</span>
        </button>
      ))}
    </nav>
  );
}
