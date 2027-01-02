import { Check, ExternalLink, Loader2, Plug } from "lucide-react";
import { useEffect, useMemo, useState } from "react";

import { api } from "../lib/api";
import { BrandMark } from "./BrandMark";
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
  /** Key into BRAND_ICONS: the official mark for this provider. */
  icon: string;
};

const PRESETS: Preset[] = [
  {
    id: "nvidia",
    icon: "nvidia",
    name: "NVIDIA NIM",
    baseUrl: "https://integrate.api.nvidia.com/v1",
    keyHint: "nvapi-…",
    keyUrl: "https://build.nvidia.com",
    modelHint: "meta/llama-3.3-70b-instruct",
    note: "Katalog NIM: Nemotron, Llama, DeepSeek, Qwen — ada kuota gratis.",
  },
  {
    id: "openrouter",
    icon: "openrouter",
    name: "OpenRouter",
    baseUrl: "https://openrouter.ai/api/v1",
    keyHint: "sk-or-v1-…",
    keyUrl: "https://openrouter.ai/keys",
    modelHint: "openai/gpt-4o-mini",
    note: "Satu kunci untuk ratusan model, termasuk jalur :free.",
    oauth: true,
  },
  {
    id: "groq",
    icon: "groq",
    name: "Groq",
    baseUrl: "https://api.groq.com/openai/v1",
    keyHint: "gsk_…",
    keyUrl: "https://console.groq.com/keys",
    modelHint: "llama-3.3-70b-versatile",
    note: "Llama dan GPT-OSS dengan latensi sangat rendah.",
  },
  {
    id: "gemini",
    icon: "gemini",
    name: "Google Gemini",
    baseUrl: "https://generativelanguage.googleapis.com/v1beta/openai",
    keyHint: "AIza…",
    keyUrl: "https://aistudio.google.com/apikey",
    modelHint: "gemini-2.0-flash",
    note: "Endpoint OpenAI-compatible resmi dari AI Studio.",
  },
  {
    id: "anthropic",
    icon: "anthropic",
    name: "Anthropic",
    baseUrl: "https://api.anthropic.com/v1",
    keyHint: "sk-ant-…",
    keyUrl: "https://console.anthropic.com/settings/keys",
    modelHint: "claude-sonnet-4-5",
    note: "Claude lewat endpoint OpenAI-compatible resmi Anthropic.",
  },
  {
    id: "openai",
    icon: "openai",
    name: "OpenAI",
    baseUrl: "https://api.openai.com/v1",
    keyHint: "sk-…",
    keyUrl: "https://platform.openai.com/api-keys",
    modelHint: "gpt-4o-mini",
    note: "Model GPT resmi, berbayar.",
  },
  {
    id: "deepseek",
    icon: "deepseek",
    name: "DeepSeek",
    baseUrl: "https://api.deepseek.com/v1",
    keyHint: "sk-…",
    keyUrl: "https://platform.deepseek.com/api_keys",
    modelHint: "deepseek-chat",
    note: "Murah, kuat untuk coding dan tool use.",
  },
  {
    id: "mistral",
    icon: "mistral",
    name: "Mistral",
    baseUrl: "https://api.mistral.ai/v1",
    keyHint: "…",
    keyUrl: "https://console.mistral.ai/api-keys",
    modelHint: "mistral-small-latest",
    note: "Tier gratis untuk model kecil dan Codestral.",
  },
  {
    id: "xai",
    icon: "xai",
    name: "xAI Grok",
    baseUrl: "https://api.x.ai/v1",
    keyHint: "xai-…",
    keyUrl: "https://console.x.ai",
    modelHint: "grok-2-latest",
    note: "Grok dengan konteks panjang.",
  },
  {
    id: "ollama",
    icon: "ollama",
    name: "Ollama / lokal",
    baseUrl: "http://127.0.0.1:11434/v1",
    keyHint: "kosongkan",
    modelHint: "llama3.2",
    note: "Server di perangkat atau LAN; tanpa kunci.",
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
            <span className="prov-logo"><BrandMark id={entry.icon} size={22} /></span>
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
