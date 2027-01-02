import type { ComponentType } from "react";
import {
  BrowserGlyph,
  ChatGlyph,
  GoalsGlyph,
  ProjectsGlyph,
  SettingsGlyph,
  TerminalGlyph,
} from "../TabIcons";

export type TabId = "chat" | "projects" | "browser" | "goals" | "terminal" | "settings";

export const TABS: Array<{
  id: TabId;
  label: string;
  icon: ComponentType<{ size?: number; strokeWidth?: number }>;
}> = [
  { id: "chat", label: "Chat", icon: ChatGlyph },
  { id: "projects", label: "Projects", icon: ProjectsGlyph },
  { id: "browser", label: "Browser", icon: BrowserGlyph },
  { id: "goals", label: "Goals", icon: GoalsGlyph },
  { id: "terminal", label: "Terminal", icon: TerminalGlyph },
  { id: "settings", label: "Settings", icon: SettingsGlyph },
];

export function BottomNav({
  tab,
  onSelect,
}: {
  tab: TabId;
  onSelect: (tab: TabId) => void;
}) {
  const index = Math.max(
    0,
    TABS.findIndex((item) => item.id === tab),
  );
  return (
    <nav
      className="glass-tab-bar"
      aria-label="Main navigation"
      style={{ "--tab-index": index } as React.CSSProperties}
    >
      <span className="tab-selection" aria-hidden="true" />
      {TABS.map(({ id, label, icon: Icon }) => (
        <button
          key={id}
          type="button"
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
