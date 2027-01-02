import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import { CallPreview, isCallPreview } from "./CallPreview";
import { OverlayPreview, isOverlayPreview } from "./OverlayPreview";
import { RingtonePreview, isTonePreview } from "./RingtonePreview";
import { BootSplash } from "./SplashScreen";
import { applyMascotMotion, applyTheme, readSettings } from "./lib/settings";
import "./motion.css";
import "./companion-avatar.css";
import "./styles/tokens.css";
import "./styles/auth.css";
import "./styles/base.css";
import "./styles/call.css";
import "./styles/chat.css";
import "./styles/companion.css";
import "./styles/drawer.css";
import "./styles/overlay-preview.css";
import "./styles/pages.css";
import "./styles/settings.css";
import "./styles/splash.css";
import "./styles/fonts.css";
import "./styles/subscription.css";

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

const preview = isCallPreview();
const tones = isTonePreview();
const overlayMock = isOverlayPreview();

// Preview routes are read once at boot, so a hash change has to reload the page
// for the new route to render.
if (import.meta.env.DEV) {
  window.addEventListener("hashchange", () => {
    const route = window.location.hash.replace("#", "").split("?")[0];
    const entering =
      route === "call-preview" || route === "tone-preview" || route === "overlay-preview";
    if (entering || preview || tones || overlayMock) window.location.reload();
  });
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    {preview ? (
      <CallPreview />
    ) : tones ? (
      <RingtonePreview />
    ) : overlayMock ? (
      <OverlayPreview />
    ) : (
      <>
        <BootSplash />
        <App />
      </>
    )}
  </StrictMode>,
);
