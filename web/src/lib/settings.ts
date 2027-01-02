import type { ExecutionMode, RoutingStrategy } from "../../shared/types";

export type VoiceChoice = "gadis" | "ardi" | "ava";

export type LanguagePreference = "auto" | "id" | "en";

export type Settings = {
  theme: "dark" | "light";
  language: LanguagePreference;
  execution: ExecutionMode;
  strategy: RoutingStrategy;
  engine: "zero-setup" | "full";
  historyOpenHint: boolean;
  pipecatUrl: string;
  voice: VoiceChoice;
  ringtone: string;
  autoIncoming: boolean;
  bargeIn: boolean;
  council: boolean;
  /** Keep the mascot moving even when the system asks for reduced motion. */
  mascotMotion: boolean;
  /** Cache identical answers locally to save free-pool quota. */
  cacheAnswers: boolean;
  /** Preferred model id override (empty = router decides). */
  preferredModel: string;
};

const KEY = "axo.settings.v1";

export const defaultSettings: Settings = {
  theme: "dark",
  language: "auto",
  execution: "normal",
  strategy: "balanced",
  engine: "zero-setup",
  historyOpenHint: true,
  pipecatUrl: "",
  voice: "gadis",
  ringtone: "solarium",
  autoIncoming: true,
  bargeIn: true,
  council: false,
  mascotMotion: true,
  cacheAnswers: true,
  preferredModel: "",
};

export function readSettings(): Settings {
  try {
    const raw = localStorage.getItem(KEY);
    if (!raw) return { ...defaultSettings };
    const parsed = JSON.parse(raw) as Partial<Settings>;
    return {
      ...defaultSettings,
      ...parsed,
      theme: parsed.theme === "light" ? "light" : "dark",
      language:
        parsed.language === "id" || parsed.language === "en" ? parsed.language : "auto",
      execution:
        parsed.execution === "manual" || parsed.execution === "auto"
          ? parsed.execution
          : "normal",
      engine: parsed.engine === "full" ? "full" : "zero-setup",
      strategy:
        parsed.strategy === "smartest" ||
        parsed.strategy === "fastest" ||
        parsed.strategy === "reliable"
          ? parsed.strategy
          : "balanced",
      voice:
        parsed.voice === "ardi" || parsed.voice === "ava" ? parsed.voice : "gadis",
      ringtone: typeof parsed.ringtone === "string" ? parsed.ringtone : "solarium",
      pipecatUrl: typeof parsed.pipecatUrl === "string" ? parsed.pipecatUrl : "",
      autoIncoming: parsed.autoIncoming !== false,
      bargeIn: parsed.bargeIn !== false,
      council: parsed.council === true,
      mascotMotion: parsed.mascotMotion !== false,
      cacheAnswers: parsed.cacheAnswers !== false,
      preferredModel: typeof parsed.preferredModel === "string" ? parsed.preferredModel : "",
    };
  } catch {
    return { ...defaultSettings };
  }
}

export function writeSettings(settings: Settings) {
  try {
    localStorage.setItem(KEY, JSON.stringify(settings));
  } catch {
    /* storage can be unavailable in private windows; defaults still apply */
  }
}

export function applyTheme(theme: Settings["theme"]) {
  document.documentElement.dataset.theme = theme;
  const meta = document.querySelector('meta[name="theme-color"]');
  meta?.setAttribute("content", theme === "dark" ? "#09090B" : "#F6F5F0");
}

/** `.motion-keep` survives Reduce Motion unless the person turns this off. */
export function applyMascotMotion(enabled: boolean) {
  document.documentElement.dataset.mascotMotion = enabled ? "on" : "off";
}
