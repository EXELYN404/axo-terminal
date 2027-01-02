import { useEffect, useState } from "react";
import { CompanionAvatar } from "./components/Mascot";

const MIN_MS = 650;
const FADE_MS = 320;

/**
 * Boot splash. The native window background only paints the mark, so this layer
 * carries the mascot while the bundle evaluates, then hands over to the app.
 */
export function BootSplash() {
  const [phase, setPhase] = useState<"in" | "out" | "gone">("in");

  useEffect(() => {
    const start = performance.now();
    let done = false;
    let timer = 0;

    const finish = () => {
      if (done) return;
      done = true;
      const wait = Math.max(0, MIN_MS - (performance.now() - start));
      timer = window.setTimeout(() => {
        setPhase("out");
        timer = window.setTimeout(() => setPhase("gone"), FADE_MS);
      }, wait);
    };

    if (document.readyState === "complete") finish();
    else window.addEventListener("load", finish, { once: true });
    return () => {
      window.removeEventListener("load", finish);
      window.clearTimeout(timer);
    };
  }, []);

  if (phase === "gone") return null;

  return (
    <div className={`boot-splash${phase === "out" ? " leaving" : ""}`} aria-hidden="true">
      <div className="boot-splash-glow" />
      <div className="boot-splash-mascot">
        <CompanionAvatar alive />
      </div>
      <div className="boot-splash-name">Axo</div>
      <div className="boot-splash-by">Exelyn Research</div>
      <div className="boot-splash-track">
        <span />
      </div>
    </div>
  );
}
