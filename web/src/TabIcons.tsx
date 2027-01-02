import type { ReactNode, SVGProps } from "react";

// Tab bar glyphs drawn on a 24pt grid with rounded 2pt strokes, matching the
// weight of the system tab bar symbols used by the original open-muse app.
type IconProps = { size?: number; strokeWidth?: number } & Omit<
  SVGProps<SVGSVGElement>,
  "children"
>;

function Glyph({
  size = 24,
  strokeWidth = 2,
  children,
  ...rest
}: IconProps & { children: ReactNode }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={strokeWidth}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      {...rest}
    >
      {children}
    </svg>
  );
}

export function SkillsGlyph(props: IconProps) {
  return (
    <Glyph {...props}>
      <path d="M4.2 5.4A2.2 2.2 0 0 1 6.4 3.2H12v17.6H6.4a2.2 2.2 0 0 0-2.2 2.2Z" transform="translate(0 -1)" />
      <path d="M19.8 5.4a2.2 2.2 0 0 0-2.2-2.2H12v17.6h5.6a2.2 2.2 0 0 1 2.2 2.2Z" transform="translate(0 -1)" />
    </Glyph>
  );
}

export function MemoryGlyph(props: IconProps) {
  return (
    <Glyph {...props}>
      <rect x="3.4" y="4.4" width="17.2" height="6.4" rx="2.2" />
      <rect x="3.4" y="13.2" width="17.2" height="6.4" rx="2.2" />
      <path d="M7 7.6h.01M7 16.4h.01" />
    </Glyph>
  );
}

export function CronGlyph(props: IconProps) {
  return (
    <Glyph {...props}>
      <circle cx="12" cy="12.6" r="8.2" />
      <path d="M12 8.4v4.2l3 1.8" />
      <path d="M9.4 2.6h5.2" />
    </Glyph>
  );
}

export function ChatGlyph(props: IconProps) {
  return (
    <Glyph {...props}>
      <path d="M12.4 3.4c-5.2 0-9.4 3.4-9.4 7.7 0 2.1 1 4 2.7 5.4.2 1.4-.3 2.8-1.4 3.9 1.9.2 3.8-.4 5-1.5.9.2 2 .4 3.1.4 5.2 0 9.4-3.5 9.4-7.9S17.6 3.4 12.4 3.4Z" />
    </Glyph>
  );
}

export function ProjectsGlyph(props: IconProps) {
  return (
    <Glyph {...props}>
      <path d="M3.2 7.4A2.4 2.4 0 0 1 5.6 5h3.6l2 2.2h7.2a2.4 2.4 0 0 1 2.4 2.4v7.2a2.4 2.4 0 0 1-2.4 2.4H5.6a2.4 2.4 0 0 1-2.4-2.4Z" />
      <path d="M3.4 10.2h17.2" />
    </Glyph>
  );
}

export function BrowserGlyph(props: IconProps) {
  return (
    <Glyph {...props}>
      <circle cx="12" cy="12" r="8.8" />
      <path d="M3.4 12h17.2" />
      <path d="M12 3.2c2.4 2.4 3.6 5.4 3.6 8.8s-1.2 6.4-3.6 8.8c-2.4-2.4-3.6-5.4-3.6-8.8S9.6 5.6 12 3.2Z" />
    </Glyph>
  );
}

export function GoalsGlyph(props: IconProps) {
  return (
    <Glyph {...props}>
      <rect x="3.2" y="3.2" width="17.6" height="17.6" rx="4.4" />
      <path d="m8.2 12.4 2.7 3.1 5-6.6" />
    </Glyph>
  );
}

export function TerminalGlyph(props: IconProps) {
  return (
    <Glyph {...props}>
      <path d="M4 7l4 5-4 5" />
      <path d="M11 17h9" />
    </Glyph>
  );
}

export function SettingsGlyph(props: IconProps) {
  return (
    <Glyph {...props}>
      <path d="M12.2 2.6h-.4a1.9 1.9 0 0 0-1.9 1.9v.2a1.9 1.9 0 0 1-.95 1.64l-.4.24a1.9 1.9 0 0 1-1.9 0l-.15-.08a1.9 1.9 0 0 0-2.6.7l-.2.36a1.9 1.9 0 0 0 .7 2.6l.14.09a1.9 1.9 0 0 1 .95 1.65v.48a1.9 1.9 0 0 1-.95 1.65l-.14.08a1.9 1.9 0 0 0-.7 2.6l.2.36a1.9 1.9 0 0 0 2.6.7l.14-.08a1.9 1.9 0 0 1 1.9 0l.4.24a1.9 1.9 0 0 1 .95 1.64v.2a1.9 1.9 0 0 0 1.9 1.9h.4a1.9 1.9 0 0 0 1.9-1.9v-.2a1.9 1.9 0 0 1 .95-1.64l.4-.24a1.9 1.9 0 0 1 1.9 0l.14.08a1.9 1.9 0 0 0 2.6-.7l.2-.36a1.9 1.9 0 0 0-.7-2.6l-.14-.08a1.9 1.9 0 0 1-.95-1.65v-.48a1.9 1.9 0 0 1 .95-1.65l.14-.09a1.9 1.9 0 0 0 .7-2.6l-.2-.36a1.9 1.9 0 0 0-2.6-.7l-.14.08a1.9 1.9 0 0 1-1.9 0l-.4-.24a1.9 1.9 0 0 1-.95-1.64v-.2a1.9 1.9 0 0 0-1.9-1.9Z" />
      <circle cx="12" cy="12" r="2.9" />
    </Glyph>
  );
}
