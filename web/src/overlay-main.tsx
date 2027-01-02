import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import OverlayApp from "./OverlayApp";
import "./motion.css";
import "./companion-avatar.css";
import "./styles/tokens.css";
import "./styles/overlay.css";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <OverlayApp />
  </StrictMode>,
);
