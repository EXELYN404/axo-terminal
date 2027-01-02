import { Check, ExternalLink, Loader2, Plug } from "lucide-react";
import { useEffect, useMemo, useState, type ReactElement } from "react";

import { api } from "../lib/api";
import { Select } from "./Select";

export type ProviderChoice = { base_url: string; api_key: string; model: string };

type Preset = {
  id: string;
  name: string;
  baseUrl: string;
  keyHint: string;
  keyUrl?: string;
  note: string;
  /** OpenRouter's one-click login replaces the paste-a-key step. */
  oauth?: boolean;
  logo: ReactElement;
};

const logo = (path: ReactElement) => (
  <svg viewBox="0 0 24 24" aria-hidden="true" focusable="false">
    {path}
  </svg>
);

const PRESETS: Preset[] = [
  {
    id: "openrouter",
    name: "OpenRouter",
    baseUrl: "https://openrouter.ai/api/v1",
    keyHint: "sk-or-v1-…",
    keyUrl: "https://openrouter.ai/keys",
    note: "Satu kunci untuk ratusan model, termasuk jalur :free.",
    oauth: true,
    logo: logo(
      <path
        d="M4 12h5l2.5-4 3 8 2-4H20"
        fill="none"
        stroke="currentColor"
        strokeWidth="2"
        strokeLinecap="round"
        strokeLinejoin="round"
      />,
    ),
  },
  {
    id: "groq",
    name: "Groq",
    baseUrl: "https://api.groq.com/openai/v1",
    keyHint: "gsk_…",
    keyUrl: "https://console.groq.com/keys",
    note: "Llama dan GPT-OSS dengan latensi sangat rendah.",
    logo: logo(<path d="M5 19V9l7-4 7 4v10h-4v-6H9v6z" fill="currentColor" />),
  },
  {
    id: "cerebras",
    name: "Cerebras",
    baseUrl: "https://api.cerebras.ai/v1",
    keyHint: "csk-…",
    keyUrl: "https://cloud.cerebras.ai",
    note: "Inference wafer-scale, cepat untuk tool calling.",
    logo: logo(
      <>
        <rect x="3" y="3" width="8" height="8" rx="1.6" fill="currentColor" opacity="0.55" />
        <rect x="13" y="3" width="8" height="8" rx="1.6" fill="currentColor" opacity="0.8" />
        <rect x="3" y="13" width="8" height="8" rx="1.6" fill="currentColor" opacity="0.8" />
        <rect x="13" y="13" width="8" height="8" rx="1.6" fill="currentColor" opacity="0.35" />
      </>,
    ),
  },
  {
    id: "gemini",
    name: "Google Gemini",
    baseUrl: "https://generativelanguage.googleapis.com/v1beta/openai",
    keyHint: "AIza…",
    keyUrl: "https://aistudio.google.com/apikey",
    note: "Endpoint OpenAI-compatible resmi dari AI Studio.",
    logo: logo(
      <path
        d="M12 2.6l2.2 5.6 5.6 2.2-5.6 2.2L12 18.2l-2.2-5.6L4.2 10.4l5.6-2.2z"
        fill="currentColor"
      />,
    ),
  },
  {
    id: "mistral",
    name: "Mistral",
    baseUrl: "https://api.mistral.ai/v1",
    keyHint: "…",
    keyUrl: "https://console.mistral.ai/api-keys",
    note: "Tier gratis untuk model kecil dan Codestral.",
    logo: logo(
      <>
        <rect x="3" y="4" width="18" height="4" rx="1" fill="currentColor" />
        <rect x="3" y="10" width="18" height="4" rx="1" fill="currentColor" opacity="0.65" />
        <rect x="3" y="16" width="18" height="4" rx="1" fill="currentColor" opacity="0.35" />
      </>,
    ),
  },
  {
    id: "deepseek",
    name: "DeepSeek",
    baseUrl: "https://api.deepseek.com/v1",
    keyHint: "sk-…",
    keyUrl: "https://platform.deepseek.com/api_keys",
    note: "Murah, kuat untuk coding dan tool use.",
    logo: logo(
      <path
        d="M12 3c-4.4 0-8 3.2-8 7.2 0 2.6 1.5 4.8 3.8 6l-1.2 3.6 4-2.2c.4.1.9.1 1.4.1 4.4 0 8-3.2 8-7.5S16.4 3 12 3z"
        fill="currentColor"
      />,
    ),
  },
  {
    id: "together",
    name: "Together",
    baseUrl: "https://api.together.xyz/v1",
    keyHint: "…",
    keyUrl: "https://api.together.ai/settings/api-keys",
    note: "Katalog model open-weight yang luas.",
    logo: logo(
      <>
        <circle cx="8" cy="8" r="4.4" fill="currentColor" opacity="0.75" />
        <circle cx="16" cy="16" r="4.4" fill="currentColor" opacity="0.45" />
      </>,
    ),
  },
  {
    id: "xai",
    name: "xAI Grok",
    baseUrl: "https://api.x.ai/v1",
    keyHint: "xai-…",
    keyUrl: "https://console.x.ai",
    note: "Grok dengan konteks panjang.",
    logo: logo(
      <path
        d="M4 20L20 4M4 4l7.2 9.2M20 20l-7.2-9.2"
        fill="none"
        stroke="currentColor"
        strokeWidth="2.2"
        strokeLinecap="round"
      />,
    ),
  },
  {
    id: "openai",
    name: "OpenAI",
    baseUrl: "https://api.openai.com/v1",
    keyHint: "sk-…",
    keyUrl: "https://platform.openai.com/api-keys",
    note: "Model GPT resmi, berbayar.",
    logo: logo(
      <path
        d="M12 3.2l7 4v9.6l-7 4-7-4V7.2z"
        fill="none"
        stroke="currentColor"
        strokeWidth="1.8"
        strokeLinejoin="round"
      />,
    ),
  },
  {
    id: "ollama",
    name: "Ollama / lokal",
    baseUrl: "http://127.0.0.1:11434/v1",
    keyHint: "kosongkan",
    note: "Server di perangkat atau LAN; tanpa kunci.",
    logo: logo(
      <>
        <rect x="4" y="5" width="16" height="12" rx="2.4" fill="none" stroke="currentColor" strokeWidth="1.8" />
        <path d="M9 21h6" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" />
      </>,
    ),
  },
];

/** PKCE verifier: 64 URL-safe characters, enough entropy for a one-shot login. */
function newVerifier(): string {
  const bytes = new Uint8Array(48);
  crypto.getRandomValues(bytes);
  return btoa(String.fromCharCode(...bytes))
    .replace(/\+/g, "-")
    .replace(/\//g, "_")
    .replace(/=+$/, "");
}

async function challengeFor(verifier: string): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(verifier));
  return btoa(String.fromCharCode(...new Uint8Array(digest)))
    .replace(/\+/g, "-")
    .replace(/\//g, "_")
    .replace(/=+$/, "");
}

const OAUTH_VERIFIER_KEY = "axo-openrouter-verifier";

/**
 * Quick connect: pick a provider, paste one key, and the model list is fetched
 * from that provider instead of being typed by hand.
 */
export function ProviderPresets({
  onApply,
  busy,
  activeBaseUrl,
}: {
  onApply: (choice: ProviderChoice) => Promise<void> | void;
  busy: boolean;
  activeBaseUrl: string;
}) {
  const [selected, setSelected] = useState<string>(() => {
    const match = PRESETS.find((preset) => preset.baseUrl === activeBaseUrl);
    return match ? match.id : "openrouter";
  });
  const [key, setKey] = useState("");
  const [models, setModels] = useState<string[]>([]);
  const [model, setModel] = useState("");
  const [state, setState] = useState<"idle" | "loading" | "ready" | "error">("idle");
  const [note, setNote] = useState("");

  const preset = useMemo(
    () => PRESETS.find((entry) => entry.id === selected) ?? PRESETS[0],
    [selected],
  );

  // Finish an OpenRouter login that came back to this page with ?code=…
  useEffect(() => {
    const code = new URLSearchParams(window.location.search).get("code");
    const verifier = sessionStorage.getItem(OAUTH_VERIFIER_KEY);
    if (!code || !verifier) return;
    sessionStorage.removeItem(OAUTH_VERIFIER_KEY);
    const url = new URL(window.location.href);
    url.searchParams.delete("code");
    window.history.replaceState({}, "", url.toString());
    setState("loading");
    setNote("Menukar kode OpenRouter…");
    void api
      .openrouterExchange(code, verifier)
      .then(async ({ api_key }) => {
        setKey(api_key);
        setState("ready");
        setNote("OpenRouter terhubung. Pilih model lalu simpan.");
        await loadModels(api_key, PRESETS[0].baseUrl);
      })
      .catch((error: unknown) => {
        setState("error");
        setNote(error instanceof Error ? error.message : "Login OpenRouter gagal");
      });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  async function loadModels(apiKey = key, baseUrl = preset.baseUrl) {
    setState("loading");
    setNote("");
    try {
      const { models: fetched } = await api.providerModels(baseUrl, apiKey);
      setModels(fetched);
      setModel((current) => (fetched.includes(current) ? current : (fetched[0] ?? "")));
      setState(fetched.length ? "ready" : "error");
      setNote(fetched.length ? `${fetched.length} model tersedia.` : "Provider tidak mengembalikan model.");
    } catch (error) {
      setModels([]);
      setState("error");
      setNote(error instanceof Error ? error.message : "Gagal mengambil daftar model");
    }
  }

  async function connectOpenRouter() {
    const verifier = newVerifier();
    sessionStorage.setItem(OAUTH_VERIFIER_KEY, verifier);
    const callback = `${window.location.origin}${window.location.pathname}`;
    const challenge = await challengeFor(verifier);
    window.location.href = `https://openrouter.ai/auth?callback_url=${encodeURIComponent(
      callback,
    )}&code_challenge=${challenge}&code_challenge_method=S256`;
  }

  return (
    <div className="prov">
      <div className="prov-grid" role="radiogroup" aria-label="Provider cepat">
        {PRESETS.map((entry) => (
          <button
            key={entry.id}
            type="button"
            role="radio"
            aria-checked={entry.id === selected}
            className={`prov-card${entry.id === selected ? " on" : ""}`}
            onClick={() => {
              setSelected(entry.id);
              setModels([]);
              setModel("");
              setState("idle");
              setNote(entry.note);
            }}
          >
            <span className="prov-logo">{entry.logo}</span>
            <span className="prov-name">{entry.name}</span>
            {entry.id === selected ? <Check size={13} strokeWidth={2.6} className="prov-tick" /> : null}
          </button>
        ))}
      </div>

      <p className="hx-hint" style={{ margin: 0 }}>
        {preset.note}
      </p>

      <div className="hx-field">
        <span>API key {preset.name}</span>
        <input
          className="hx-input"
          type="password"
          inputMode="text"
          autoComplete="off"
          placeholder={preset.keyHint}
          value={key}
          onChange={(event) => setKey(event.target.value)}
        />
      </div>

      <div className="hx-actions">
        <button
          className="hx-btn"
          type="button"
          disabled={state === "loading"}
          onClick={() => void loadModels()}
        >
          {state === "loading" ? (
            <Loader2 size={14} className="axo-spin" strokeWidth={2} />
          ) : (
            <Plug size={14} strokeWidth={2} />
          )}
          Ambil model
        </button>
        {preset.oauth ? (
          <button className="hx-btn" type="button" onClick={() => void connectOpenRouter()}>
            <ExternalLink size={14} strokeWidth={2} />
            Login OpenRouter
          </button>
        ) : null}
        {preset.keyUrl ? (
          <a className="hx-btn" href={preset.keyUrl} target="_blank" rel="noreferrer">
            <ExternalLink size={14} strokeWidth={2} />
            Dapatkan kunci
          </a>
        ) : null}
      </div>

      {models.length ? (
        <div className="hx-field">
          <span>Model {preset.name}</span>
          <Select
            ariaLabel={`Model ${preset.name}`}
            value={model}
            onChange={setModel}
            options={models.map((id) => ({ value: id, label: id }))}
          />
        </div>
      ) : null}

      {note ? <p className={`hx-hint${state === "error" ? " prov-error" : ""}`} style={{ margin: 0 }}>{note}</p> : null}

      <div className="hx-actions">
        <button
          className="hx-btn primary"
          type="button"
          disabled={busy || !key.trim()}
          onClick={() =>
            void onApply({ base_url: preset.baseUrl, api_key: key.trim(), model })
          }
        >
          Simpan &amp; pakai {preset.name}
        </button>
      </div>
    </div>
  );
}
