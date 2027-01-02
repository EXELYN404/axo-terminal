import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import { BootSplash } from "./SplashScreen";
import { installMotionBudget } from "./lib/motion-budget";
import { applyMascotMotion, applyTheme, readSettings } from "./lib/settings";
import "./motion.css";
import "./companion-avatar.css";
import "./styles/tokens.css";
import "./styles/auth.css";
import "./styles/base.css";
import "./styles/chat.css";
import "./styles/code.css";
import "./styles/companion.css";
import "./styles/drawer.css";
import "./styles/pages.css";
import "./styles/settings.css";
import "./styles/splash.css";
import "./styles/fonts.css";
import "./styles/hermes.css";
import "./styles/preview.css";
import "./styles/update.css";

installMotionBudget();

const initialSettings = readSettings();
applyTheme(initialSettings.theme);
applyMascotMotion(initialSettings.mascotMotion);

// The iOS keyboard shrinks the visual viewport without resizing the layout
// viewport, so size the shell to the visible area.
const viewport = window.visualViewport;
const syncViewport = () => {
  if (viewport && viewport.scale === 1) {
    document.documentElement.style.setProperty("--app-height", `${viewport.height}px`);
  }
};
viewport?.addEventListener("resize", syncViewport);
syncViewport();

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <BootSplash />
    <App />
  </StrictMode>,
);
