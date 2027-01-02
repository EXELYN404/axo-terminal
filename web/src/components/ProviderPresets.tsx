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
  modelHint: string;
  note: string;
  /** OpenRouter's one-click login replaces the paste-a-key step. */
  oauth?: boolean;
  logo: ReactElement;
};

const svg = (children: ReactElement | ReactElement[]) => (
  <svg viewBox="0 0 24 24" aria-hidden="true" focusable="false">
    {children}
  </svg>
);

const PRESETS: Preset[] = [
  {
    id: "nvidia",
    name: "NVIDIA NIM",
    baseUrl: "https://integrate.api.nvidia.com/v1",
    keyHint: "nvapi-…",
    keyUrl: "https://build.nvidia.com",
    modelHint: "meta/llama-3.3-70b-instruct",
    note: "Katalog NIM: Nemotron, Llama, DeepSeek, Qwen — ada kuota gratis.",
    logo: svg(
      <path
        d="M12 5.2c5.3 0 9.4 3 10.8 6.8-1.4 3.8-5.5 6.8-10.8 6.8S2.6 15.8 1.2 12C2.6 8.2 6.7 5.2 12 5.2zm0 2.7a4.1 4.1 0 1 0 0 8.2 4.1 4.1 0 0 0 0-8.2z"
        fill="#76B900"
      />,
    ),
  },
  {
    id: "openrouter",
    name: "OpenRouter",
    baseUrl: "https://openrouter.ai/api/v1",
    keyHint: "sk-or-v1-…",
    keyUrl: "https://openrouter.ai/keys",
    modelHint: "openai/gpt-4o-mini",
    note: "Satu kunci untuk ratusan model, termasuk jalur :free.",
    oauth: true,
    logo: svg(
      <>
        <path
          d="M3 12h4.6l3-5.4 3.4 10.8 2.6-5.4H21"
          fill="none"
          stroke="#8B8B8B"
          strokeWidth="2.1"
          strokeLinecap="round"
          strokeLinejoin="round"
        />
        <circle cx="3" cy="12" r="1.7" fill="#8B8B8B" />
        <circle cx="21" cy="12" r="1.7" fill="#8B8B8B" />
      </>,
    ),
  },
  {
    id: "groq",
    name: "Groq",
    baseUrl: "https://api.groq.com/openai/v1",
    keyHint: "gsk_…",
    keyUrl: "https://console.groq.com/keys",
    modelHint: "llama-3.3-70b-versatile",
    note: "Llama dan GPT-OSS dengan latensi sangat rendah.",
    logo: svg(
      <path
        d="M12 3.4a8.6 8.6 0 1 0 8.4 10.3h-8.4v-2.6h11.2c.2.7.2 1.4.2 2.1 0 6.2-5.1 10.8-11.4 10.8A11 11 0 0 1 1 13 11 11 0 0 1 12 2c2.9 0 5.6 1.1 7.6 3l-2.5 2.5A7.6 7.6 0 0 0 12 5.4z"
        fill="#F55036"
      />,
    ),
  },
  {
    id: "gemini",
    name: "Google Gemini",
    baseUrl: "https://generativelanguage.googleapis.com/v1beta/openai",
    keyHint: "AIza…",
    keyUrl: "https://aistudio.google.com/apikey",
    modelHint: "gemini-2.0-flash",
    note: "Endpoint OpenAI-compatible resmi dari AI Studio.",
    logo: svg(
      <>
        <defs>
          <linearGradient id="axo-gemini" x1="0" y1="0" x2="1" y2="1">
            <stop offset="0%" stopColor="#4285F4" />
            <stop offset="50%" stopColor="#9B72CB" />
            <stop offset="100%" stopColor="#D96570" />
          </linearGradient>
        </defs>
        <path
          d="M12 1.6c.9 4.6 3.2 7.9 6.7 9.4-3.5 1.5-5.8 4.8-6.7 9.4-.9-4.6-3.2-7.9-6.7-9.4C8.8 9.5 11.1 6.2 12 1.6z"
          fill="url(#axo-gemini)"
        />
      </>,
    ),
  },
  {
    id: "anthropic",
    name: "Anthropic",
    baseUrl: "https://api.anthropic.com/v1",
    keyHint: "sk-ant-…",
    keyUrl: "https://console.anthropic.com/settings/keys",
    modelHint: "claude-sonnet-4-5",
    note: "Claude lewat endpoint OpenAI-compatible resmi Anthropic.",
    logo: svg(
      <path d="M6.2 20.4H4L11 3.6h3.4l7 16.8h-2.6l-1.8-4.5H8l-1.8 4.5zm2.6-6.6h6.4L12.6 7z" fill="#D97757" />,
    ),
  },
  {
    id: "openai",
    name: "OpenAI",
    baseUrl: "https://api.openai.com/v1",
    keyHint: "sk-…",
    keyUrl: "https://platform.openai.com/api-keys",
    modelHint: "gpt-4o-mini",
    note: "Model GPT resmi, berbayar.",
    logo: svg(
      <>
        <path
          d="M12 2.8c1.6 0 3 .8 3.8 2.1 1.6 0 3.1.8 3.9 2.2.8 1.4.8 3.1.1 4.5.7 1.4.7 3.1-.1 4.5-.8 1.4-2.3 2.2-3.9 2.2-.8 1.3-2.2 2.1-3.8 2.1s-3-.8-3.8-2.1c-1.6 0-3.1-.8-3.9-2.2-.8-1.4-.8-3.1-.1-4.5-.7-1.4-.7-3.1.1-4.5.8-1.4 2.3-2.2 3.9-2.2.8-1.3 2.2-2.1 3.8-2.1z"
          fill="none"
          stroke="#10A37F"
          strokeWidth="1.5"
          strokeLinejoin="round"
        />
        <path
          d="M12 6.4 16.6 9v5.4L12 17l-4.6-2.6V9z"
          fill="none"
          stroke="#10A37F"
          strokeWidth="1.4"
          strokeLinejoin="round"
        />
      </>,
    ),
  },
  {
    id: "deepseek",
    name: "DeepSeek",
    baseUrl: "https://api.deepseek.com/v1",
    keyHint: "sk-…",
    keyUrl: "https://platform.deepseek.com/api_keys",
    modelHint: "deepseek-chat",
    note: "Murah, kuat untuk coding dan tool use.",
    logo: svg(
      <>
        <path
          d="M4.6 8.4c2.6-3.4 6.6-4.6 9.8-3.1 2.2 1 3.4 3 3.1 5-.2 1.3-1 2.4-2.2 3.1l1.9 1.5c.6.5.3 1.4-.5 1.4h-1.9l-2 1.6c-.6.5-1.4.1-1.4-.6v-1.4c-2.6.4-5.2-.6-6.9-2.7-1.1-1.4-1.3-3.2-.5-4.7z"
          fill="#4D6BFE"
        />
        <circle cx="15.2" cy="9.4" r="1.05" fill="#fff" />
      </>,
    ),
  },
  {
    id: "mistral",
    name: "Mistral",
    baseUrl: "https://api.mistral.ai/v1",
    keyHint: "…",
    keyUrl: "https://console.mistral.ai/api-keys",
    modelHint: "mistral-small-latest",
    note: "Tier gratis untuk model kecil dan Codestral.",
    logo: svg(
      <>
        <rect x="3" y="4" width="18" height="4" fill="#FFD800" />
        <rect x="3" y="10" width="18" height="4" fill="#FFAF00" />
        <rect x="3" y="16" width="18" height="4" fill="#FF8205" />
        <rect x="3" y="4" width="4" height="16" fill="#FA500F" />
        <rect x="17" y="4" width="4" height="16" fill="#E10500" />
      </>,
    ),
  },
  {
    id: "xai",
    name: "xAI Grok",
    baseUrl: "https://api.x.ai/v1",
    keyHint: "xai-…",
    keyUrl: "https://console.x.ai",
    modelHint: "grok-2-latest",
    note: "Grok dengan konteks panjang.",
    logo: svg(<path d="M3 4h4.6l5 6.6L17.8 4H21l-6.9 8.9L21 20h-4.6l-5.2-6.9L5.9 20H3l7.1-9.1z" fill="#E5E5E5" />),
  },
  {
    id: "ollama",
    name: "Ollama / lokal",
    baseUrl: "http://127.0.0.1:11434/v1",
    keyHint: "kosongkan",
    modelHint: "llama3.2",
    note: "Server di perangkat atau LAN; tanpa kunci.",
    logo: svg(
      <>
        <path
          d="M8.2 4.6c.7 0 1.2.6 1.2 1.4v1.2c.9-.3 1.7-.4 2.6-.4s1.7.1 2.6.4V6c0-.8.5-1.4 1.2-1.4s1.2.6 1.2 1.4v2.3c1.4 1.3 2.2 3.1 2.2 5.1 0 3.9-3.2 6.6-7.2 6.6S5 17.3 5 13.4c0-2 .8-3.8 2.2-5.1V6c0-.8.5-1.4 1-1.4z"
          fill="none"
          stroke="currentColor"
          strokeWidth="1.7"
          strokeLinejoin="round"
        />
        <circle cx="9.9" cy="12.6" r="1.05" fill="currentColor" />
        <circle cx="14.1" cy="12.6" r="1.05" fill="currentColor" />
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
    return match ? match.id : "nvidia";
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
        await loadModels(api_key, PRESETS[1].baseUrl);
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
      const raw = error instanceof Error ? error.message : "";
      // Providers answer 404 with a JSON body; a phone shows it as noise.
      setNote(
        /HTTP 404|not found|NOT_FOUND/i.test(raw)
          ? "Provider ini tidak punya daftar model. Ketik nama model di kolom Model."
          : raw.split("\n")[0].slice(0, 140) || "Gagal mengambil daftar model",
      );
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

      <div className="hx-field">
        <span>Model {preset.name}</span>
        {models.length ? (
          <Select
            ariaLabel={`Model ${preset.name}`}
            value={model}
            onChange={setModel}
            options={models.map((id) => ({ value: id, label: id }))}
          />
        ) : (
          <input
            className="hx-input"
            type="text"
            autoComplete="off"
            spellCheck={false}
            placeholder={preset.modelHint}
            value={model}
            onChange={(event) => setModel(event.target.value)}
          />
        )}
      </div>

      {note ? (
        <p className={`hx-hint${state === "error" ? " prov-error" : ""}`} style={{ margin: 0 }}>
          {note}
        </p>
      ) : null}

      <div className="hx-actions">
        <button
          className="hx-btn primary"
          type="button"
          disabled={busy || !key.trim()}
          onClick={() => void onApply({ base_url: preset.baseUrl, api_key: key.trim(), model })}
        >
          Simpan &amp; pakai {preset.name}
        </button>
      </div>
    </div>
  );
}
