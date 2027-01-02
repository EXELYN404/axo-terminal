import { ArrowLeft, ExternalLink, Github } from "lucide-react";
import { useEffect, useState } from "react";
import type { Health } from "../../shared/types";
import { CompanionAvatar } from "../components/Mascot";
import { api } from "../lib/api";
import { APP_VERSION, RELEASES_URL } from "../lib/version";

export function AboutPage({ onBack }: { onBack: () => void }) {
  const [health, setHealth] = useState<Health | null>(null);

  useEffect(() => {
    let cancelled = false;
    api
      .health()
      .then((next) => {
        if (!cancelled) setHealth(next);
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, []);

  return (
    <section className="axo-page axo-about">
      <button type="button" className="axo-back" onClick={onBack}>
        <ArrowLeft size={16} strokeWidth={2} />
        Back
      </button>

      <div className="axo-about-hero">
        <span className="axo-about-mascot">
          <CompanionAvatar alive />
        </span>
        <h1>Axo</h1>
        <p>by Exelyn Research</p>
        <span className="axo-pill">Version {APP_VERSION}</span>
      </div>

      <p className="axo-about-copy">
        Axo is a personal AI agent for chat, documents, research, coding, slides and spreadsheets.
        It runs on a native Rust engine, keeps your conversation history on your device, and never
        invents an answer when the model is unavailable.
      </p>

      <ul className="axo-about-facts axo-card">
        <li>
          <span>Engine</span>
          <strong>axo-server · Rust</strong>
        </li>
        <li>
          <span>Models</span>
          <strong>{health ? `${health.engine.models} available` : "connecting…"}</strong>
        </li>
        <li>
          <span>Skill index</span>
          <strong>{health ? health.skills.entries.toLocaleString() : "connecting…"}</strong>
        </li>
        <li>
          <span>Browser</span>
          <strong>
            {health?.browser.engine && health.browser.engine !== "unavailable"
              ? health.browser.engine
              : "WebView (built-in)"}
          </strong>
        </li>
        <li>
          <span>License</span>
          <strong>MIT</strong>
        </li>
      </ul>

      <div className="axo-about-links">
        <a href={RELEASES_URL} target="_blank" rel="noreferrer noopener">
          <Github size={15} strokeWidth={1.8} />
          Releases
          <ExternalLink size={13} strokeWidth={1.8} />
        </a>
        <a
          href="https://github.com/EXELYN404/axo-muse"
          target="_blank"
          rel="noreferrer noopener"
        >
          Source
          <ExternalLink size={13} strokeWidth={1.8} />
        </a>
      </div>
    </section>
  );
}
