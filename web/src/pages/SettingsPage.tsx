import { useCallback, useEffect, useState } from "react";
import { api, type EngineInfo, type GatewayView, type RuntimeStatus, type ToolInfo } from "../lib/api";
import { ProviderPresets } from "../components/ProviderPresets";
import { Select } from "../components/Select";
import { UpdateSheet } from "../components/UpdateSheet";
import type { Settings } from "../lib/settings";
import { checkForUpdate, fetchRelease, formatBytes, installedVersion, type ReleaseInfo } from "../lib/update";

/** Human wording for a byte count. */
function megabytes(bytes: number): string {
  if (!bytes) return "—";
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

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
  const [runtime, setRuntime] = useState<RuntimeStatus | null>(null);
  const [runtimeBusy, setRuntimeBusy] = useState(false);
  const [version, setVersion] = useState(installedVersion());
  const [release, setRelease] = useState<ReleaseInfo | null>(null);
  const [updateState, setUpdateState] = useState<"idle" | "checking" | "latest" | "available" | "unknown">("idle");
  const [sheetOpen, setSheetOpen] = useState(false);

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

  const loadRuntime = useCallback(async () => {
    try {
      setRuntime(await api.runtime());
    } catch (err) {
      setError((err as Error).message);
    }
  }, []);

  useEffect(() => {
    void load();
    void loadGateway();
    void loadRuntime();
    setVersion(installedVersion());
  }, [load, loadGateway, loadRuntime]);

  // Poll while the rootfs is downloading so the bar actually moves.
  useEffect(() => {
    if (!runtime?.busy) return;
    const timer = window.setInterval(() => void loadRuntime(), 900);
    return () => window.clearInterval(timer);
  }, [runtime?.busy, loadRuntime]);

  async function chooseRuntime(mode: "standard" | "isolated") {
    setRuntimeBusy(true);
    setError(null);
    try {
      setRuntime(await api.setRuntimeMode(mode));
    } catch (err) {
      setError((err as Error).message);
    } finally {
      setRuntimeBusy(false);
    }
  }

  async function installRuntime() {
    setRuntimeBusy(true);
    setError(null);
    try {
      setRuntime(await api.installRuntime());
    } catch (err) {
      setError((err as Error).message);
    } finally {
      setRuntimeBusy(false);
    }
  }

  async function resetRuntime() {
    setRuntimeBusy(true);
    setError(null);
    try {
      setRuntime(await api.resetRuntime());
    } catch (err) {
      setError((err as Error).message);
    } finally {
      setRuntimeBusy(false);
    }
  }

  async function checkVersion() {
    setUpdateState("checking");
    const [result, latest] = await Promise.all([checkForUpdate(), fetchRelease(true)]);
    setRelease(latest);
    if (!result) {
      setUpdateState("unknown");
      return;
    }
    setUpdateState(result.available ? "available" : "latest");
    if (result.available) setSheetOpen(true);
  }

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

        <ProviderPresets
          busy={busy}
          activeBaseUrl={baseUrl}
          onApply={async (choice) => {
            setBaseUrl(choice.base_url);
            setApiKey(choice.api_key);
            if (choice.model) setModel(choice.model);
            await apply({ api_key: choice.api_key, base_url: choice.base_url, model: choice.model });
          }}
        />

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
        <div className="hx-actions" style={{ justifyContent: "space-between" }}>
          <strong>Runtime Environment</strong>
          <span className="hx-badge">{runtime?.mode === "isolated" ? "Isolated Linux" : "Standard"}</span>
        </div>
        <p className="hx-hint" style={{ margin: 0 }}>
          Tempat perintah agen berjalan. Standard memakai shell perangkat di dalam workspace: instan dan
          ringan. Isolated Linux menjalankan Alpine di dalam proot, jadi apk, Python, dan Node tersedia.
        </p>

        <div className="hx-chip-row">
          <button
            className={`hx-chip${runtime?.mode === "standard" ? " on" : ""}`}
            disabled={runtimeBusy}
            onClick={() => void chooseRuntime("standard")}
          >
            Standard
          </button>
          <button
            className={`hx-chip${runtime?.mode === "isolated" ? " on" : ""}`}
            disabled={runtimeBusy || !runtime?.installed}
            title={runtime?.installed ? "Alpine siap" : "pasang lingkungan dulu"}
            onClick={() => void chooseRuntime("isolated")}
          >
            Isolated Linux
          </button>
        </div>

        <div className="hx-list">
          <div className="hx-tool">
            <span className="hx-tool-name">Status</span>
            <span className="hx-tool-desc">
              {runtime?.installed
                ? `Alpine terpasang · ${megabytes(runtime.rootfs_bytes)}`
                : "Alpine belum dipasang"}
              {runtime?.proot ? " · proot siap" : " · proot tidak ditemukan"}
            </span>
          </div>
        </div>

        {runtime?.busy && runtime.progress ? (
          <div className="axo-update-progress">
            <div className="axo-update-bar">
              <span style={{ width: `${Math.max(4, runtime.progress.percent)}%` }} />
            </div>
            <span className="axo-update-percent">
              {runtime.progress.message} {runtime.progress.percent}%
            </span>
          </div>
        ) : null}

        <div className="hx-actions">
          <button className="hx-btn primary" disabled={runtimeBusy || runtime?.busy} onClick={() => void installRuntime()}>
            {runtime?.installed ? "Pasang ulang" : "Install Environment"}
          </button>
          <button
            className="hx-btn"
            disabled={runtimeBusy || runtime?.busy || !runtime?.installed}
            onClick={() => void resetRuntime()}
          >
            Reset
          </button>
        </div>
      </div>

      <div className="hx-form">
        <div className="hx-actions" style={{ justifyContent: "space-between" }}>
          <strong>Versi aplikasi</strong>
          <span className={`hx-badge${updateState === "latest" ? " ok" : ""}`}>
            {updateState === "checking"
              ? "memeriksa…"
              : updateState === "latest"
                ? "terbaru"
                : updateState === "available"
                  ? "pembaruan tersedia"
                  : updateState === "unknown"
                    ? "tidak bisa memeriksa"
                    : "siap"}
          </span>
        </div>
        <p className="hx-hint" style={{ margin: 0 }}>
          {version ? `Terpasang ${version.name} (build ${version.code})` : "Versi web — pembaruan dipasang lewat APK"}
          {release ? ` · rilis terbaru ${release.versionName} (${formatBytes(release.size_bytes)})` : ""}
        </p>
        <div className="hx-actions">
          <button className="hx-btn" disabled={updateState === "checking"} onClick={() => void checkVersion()}>
            Periksa Pembaruan
          </button>
          {updateState === "available" && release ? (
            <button className="hx-btn primary" onClick={() => setSheetOpen(true)}>
              Perbarui Sekarang
            </button>
          ) : null}
        </div>
      </div>

      <div className="hx-form">
        <strong>Tentang</strong>
        <p className="hx-hint" style={{ margin: 0 }}>
          AXO AGENT {engine?.version ?? ""} · agen lokal di perangkat Anda
        </p>
        <p className="hx-hint" style={{ margin: 0 }}>
          workspace: {engine?.workspace}
        </p>
        <p className="hx-hint" style={{ margin: 0 }}>
          home: {engine?.home}
        </p>
      </div>

      <UpdateSheet
        open={sheetOpen}
        release={release}
        current={version?.name ?? "web"}
        onClose={() => setSheetOpen(false)}
      />
    </div>
  );
}
