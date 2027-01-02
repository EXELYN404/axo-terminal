import { useCallback, useEffect, useState } from "react";
import { api, type EngineInfo, type ToolInfo } from "../lib/api";
import { Select } from "../components/Select";
import type { Settings } from "../lib/settings";

/**
 * Settings & Gateway: the provider the agent actually calls, an optional
 * bring-your-own-key, the toolset catalogue, and the shell's own look.
 */
/** Keep the active model selectable even when it is not in the catalogue. */
function modelOptions(engine: EngineInfo | null) {
  const list = engine?.models ?? [];
  if (!engine?.model || list.some((entry) => entry.model === engine.model)) return list;
  return [{ model: engine.model, label: "aktif" }, ...list];
}

export function SettingsPage({
  settings,
  onChange,
}: {
  settings: Settings;
  onChange: (patch: Partial<Settings>) => void;
}) {
  const [engine, setEngine] = useState<EngineInfo | null>(null);
  const [tools, setTools] = useState<ToolInfo[]>([]);
  const [baseUrl, setBaseUrl] = useState("");
  const [apiKey, setApiKey] = useState("");
  const [model, setModel] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      const [info, catalogue] = await Promise.all([api.engine(), api.tools()]);
      setEngine(info);
      setTools(catalogue.tools);
      setModel((current) => current || info.pinned || info.model);
      setError(null);
    } catch (err) {
      setError((err as Error).message);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  async function apply(body: { model?: string; api_key?: string; base_url?: string }) {
    setBusy(true);
    setNotice(null);
    try {
      const result = await api.applyEngine(body);
      setNotice(`Aktif: ${result.provider === "byok" ? "BYOK" : "AxoLLM"} · ${result.model}`);
      await load();
    } catch (err) {
      setError((err as Error).message);
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="axo-page hx-page">
      <header className="axo-page-head">
        <h1>Settings &amp; Gateway</h1>
        <p className="axo-muted">
          {engine
            ? `${engine.label} · ${engine.model} · ${engine.tools} tools aktif`
            : "membaca konfigurasi engine…"}
        </p>
      </header>

      {error ? <p className="hx-error">{error}</p> : null}
      {notice ? <p className="hx-hint">{notice}</p> : null}

      <div className="hx-form">
        <strong>Provider</strong>
        <p className="hx-hint" style={{ margin: 0 }}>
          AxoLLM berjalan tanpa API key: router memilih model gratis dan berpindah saat kena limit.
          Kunci sendiri hanya perlu bila kamu ingin model tertentu.
        </p>
        <div className="hx-chip-row">
          <button
            className={`hx-chip${engine?.provider === "axollm" ? " on" : ""}`}
            disabled={busy}
            onClick={() => void apply({ api_key: "" })}
          >
            AxoLLM (zero-setup)
          </button>
          <button
            className={`hx-chip${engine?.provider === "byok" ? " on" : ""}`}
            disabled={busy}
            onClick={() => void apply({ api_key: apiKey, base_url: baseUrl, model })}
          >
            BYOK
          </button>
        </div>

        <div className="hx-field">
          <span>Model</span>
          <Select
            ariaLabel="Model"
            value={model}
            onChange={setModel}
            options={[
              { value: "", label: "(router memilih)" },
              ...modelOptions(engine).map((entry) => ({
                value: entry.model,
                label: `${entry.model} — ${entry.label}`,
              })),
            ]}
          />
        </div>

        <div className="hx-field">
          <span>Base URL (OpenAI-compatible, opsional)</span>
          <input
            className="hx-input"
            placeholder="https://openrouter.ai/api/v1"
            value={baseUrl}
            onChange={(event) => setBaseUrl(event.target.value)}
          />
        </div>
        <div className="hx-field">
          <span>API key (opsional)</span>
          <input
            className="hx-input"
            type="password"
            placeholder="sk-…"
            value={apiKey}
            onChange={(event) => setApiKey(event.target.value)}
          />
        </div>

        <div className="hx-actions">
          <button className="hx-btn primary" disabled={busy} onClick={() => void apply({ model })}>
            Pakai model ini
          </button>
          <button
            className="hx-btn"
            disabled={busy || !apiKey.trim()}
            onClick={() => void apply({ api_key: apiKey, base_url: baseUrl, model })}
          >
            Simpan kunci
          </button>
          {engine?.pinned ? (
            <button className="hx-btn" disabled={busy} onClick={() => void apply({ model: "" })}>
              Lepas pin ({engine.pinned})
            </button>
          ) : null}
        </div>
      </div>

      <div className="hx-form">
        <div className="hx-actions" style={{ justifyContent: "space-between" }}>
          <strong>Toolsets</strong>
          <span className="hx-badge ok">{tools.length} tools</span>
        </div>
        <div className="hx-list">
          {tools.map((tool) => (
            <div key={tool.name} className="hx-tool">
              <span className="hx-tool-name">{tool.name}</span>
              <span className="hx-tool-desc">{tool.description}</span>
            </div>
          ))}
        </div>
      </div>

      <div className="hx-form">
        <strong>Tampilan</strong>
        <div className="hx-chip-row">
          <button
            className={`hx-chip${settings.theme === "dark" ? " on" : ""}`}
            onClick={() => onChange({ theme: "dark" })}
          >
            Gelap
          </button>
          <button
            className={`hx-chip${settings.theme === "light" ? " on" : ""}`}
            onClick={() => onChange({ theme: "light" })}
          >
            Terang
          </button>
          <button
            className={`hx-chip${settings.mascotMotion ? " on" : ""}`}
            onClick={() => onChange({ mascotMotion: !settings.mascotMotion })}
          >
            Animasi maskot
          </button>
          <button
            className={`hx-chip${settings.language === "id" ? " on" : ""}`}
            onClick={() => onChange({ language: "id" })}
          >
            Bahasa Indonesia
          </button>
          <button
            className={`hx-chip${settings.language === "en" ? " on" : ""}`}
            onClick={() => onChange({ language: "en" })}
          >
            English
          </button>
        </div>
      </div>

      <div className="hx-form">
        <strong>Tentang</strong>
        <p className="hx-hint" style={{ margin: 0 }}>
          AXO AGENT {engine?.version ?? ""} · mesin Hermes Agent dalam Rust
        </p>
        <p className="hx-hint" style={{ margin: 0 }}>
          workspace: {engine?.workspace}
        </p>
        <p className="hx-hint" style={{ margin: 0 }}>
          home: {engine?.home}
        </p>
      </div>
    </div>
  );
}
