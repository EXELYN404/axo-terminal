import { useCallback, useEffect, useState } from "react";
import { api, type EngineInfo, type GatewayView, type ToolInfo } from "../lib/api";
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
  const [gateway, setGateway] = useState<GatewayView | null>(null);
  const [tgToken, setTgToken] = useState("");
  const [tgAllow, setTgAllow] = useState("");
  const [tgEnabled, setTgEnabled] = useState(false);
  const [waPhoneId, setWaPhoneId] = useState("");
  const [waVerify, setWaVerify] = useState("");
  const [waToken, setWaToken] = useState("");
  const [waAllow, setWaAllow] = useState("");
  const [waEnabled, setWaEnabled] = useState(false);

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

  const loadGateway = useCallback(async () => {
    try {
      const view = await api.gateway();
      setGateway(view);
      setTgEnabled(view.telegram.enabled);
      setTgAllow(view.telegram.allow.join(", "));
      setWaEnabled(view.whatsapp.enabled);
      setWaPhoneId(view.whatsapp.phone_number_id);
      setWaAllow(view.whatsapp.allow.join(", "));
    } catch (err) {
      setError((err as Error).message);
    }
  }, []);

  useEffect(() => {
    void load();
    void loadGateway();
  }, [load, loadGateway]);

  async function saveGateway() {
    setBusy(true);
    setNotice(null);
    setError(null);
    const list = (raw: string) =>
      raw
        .split(/[,\s]+/)
        .map((item) => item.trim())
        .filter(Boolean);
    try {
      await api.saveGateway({
        telegram: { enabled: tgEnabled, token: tgToken.trim(), allow: list(tgAllow) },
        whatsapp: {
          enabled: waEnabled,
          verify_token: waVerify.trim(),
          access_token: waToken.trim(),
          phone_number_id: waPhoneId.trim(),
          allow: list(waAllow),
        },
      });
      setTgToken("");
      setWaVerify("");
      setWaToken("");
      setNotice("Gateway disimpan.");
      await loadGateway();
    } catch (err) {
      setError((err as Error).message);
    } finally {
      setBusy(false);
    }
  }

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
        <div className="hx-actions" style={{ justifyContent: "space-between" }}>
          <strong>Gateway chat</strong>
          <span className={`hx-badge${gateway?.telegram.polling ? " ok" : ""}`}>
            {gateway?.telegram.polling ? "Telegram polling" : "Telegram diam"}
          </span>
        </div>
        <p className="hx-hint" style={{ margin: 0 }}>
          Kendalikan AXO AGENT dari chat. Setiap chat punya sesi sendiri; perintah terminal dan tool berjalan di
          perangkat ini.
        </p>

        <strong>Telegram</strong>
        <div className="hx-field">
          <span>Bot token (dari @BotFather)</span>
          <input
            className="hx-input"
            type="password"
            placeholder={gateway?.telegram.token_set ? `tersimpan ${gateway.telegram.token_hint}` : "123456:ABC…"}
            value={tgToken}
            onChange={(event) => setTgToken(event.target.value)}
          />
        </div>
        <div className="hx-field">
          <span>Chat id yang boleh bicara (pisahkan koma, kosong = chat pertama)</span>
          <input
            className="hx-input"
            placeholder="123456789"
            value={tgAllow}
            onChange={(event) => setTgAllow(event.target.value)}
          />
        </div>
        <div className="hx-chip-row">
          <button className={`hx-chip${tgEnabled ? " on" : ""}`} onClick={() => setTgEnabled(!tgEnabled)}>
            {tgEnabled ? "Telegram aktif" : "Telegram mati"}
          </button>
        </div>

        <strong>WhatsApp (Cloud API)</strong>
        <div className="hx-field">
          <span>Phone number id</span>
          <input
            className="hx-input"
            placeholder="109876543210"
            value={waPhoneId}
            onChange={(event) => setWaPhoneId(event.target.value)}
          />
        </div>
        <div className="hx-field">
          <span>Verify token webhook</span>
          <input
            className="hx-input"
            type="password"
            placeholder={gateway?.whatsapp.verify_token_set ? "tersimpan" : "token rahasia pilihanmu"}
            value={waVerify}
            onChange={(event) => setWaVerify(event.target.value)}
          />
        </div>
        <div className="hx-field">
          <span>Access token (permanent)</span>
          <input
            className="hx-input"
            type="password"
            placeholder={gateway?.whatsapp.access_token_set ? `tersimpan ${gateway.whatsapp.access_token_hint}` : "EAAG…"}
            value={waToken}
            onChange={(event) => setWaToken(event.target.value)}
          />
        </div>
        <div className="hx-field">
          <span>Nomor yang boleh bicara (pisahkan koma)</span>
          <input
            className="hx-input"
            placeholder="628123456789"
            value={waAllow}
            onChange={(event) => setWaAllow(event.target.value)}
          />
        </div>
        <div className="hx-chip-row">
          <button className={`hx-chip${waEnabled ? " on" : ""}`} onClick={() => setWaEnabled(!waEnabled)}>
            {waEnabled ? "WhatsApp aktif" : "WhatsApp mati"}
          </button>
        </div>
        <p className="hx-hint" style={{ margin: 0 }}>
          Webhook WhatsApp: <code>{gateway?.webhook_path ?? "/api/gateway/whatsapp/webhook"}</code> — isi URL ini di
          Meta for Developers. WhatsApp hanya bisa membalas bila perangkat dapat diakses dari internet.
        </p>
        <div className="hx-actions">
          <button className="hx-btn primary" disabled={busy} onClick={() => void saveGateway()}>
            Simpan gateway
          </button>
          <button className="hx-btn" disabled={busy} onClick={() => void loadGateway()}>
            Muat ulang status
          </button>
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
