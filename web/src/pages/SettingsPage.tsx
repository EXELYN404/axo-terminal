import {
  BadgeCheck,
  ChevronRight,
  Download,
  Gauge,
  KeyRound,
  Moon,
  Play,
  Plus,
  Sun,
  Trash2,
  Upload,
} from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import type {
  AuthDevices,
  AuthUser,
  EngineStatus,
  ExecutionMode,
  ProviderKey,
  RoutingStrategy,
  SubscriptionStatus,
} from "../../shared/types";
import { AccountCard } from "../components/AccountCard";
import { MemoryVault } from "../components/MemoryVault";
import { PlanCard } from "../components/PlanCard";
import { Select } from "../components/Select";
import { UpdateCard } from "../components/UpdateCard";
import { api } from "../lib/api";
import { authCopy, resolveLanguage, uiCopy } from "../lib/locale";
import { fetchNeuralSpeech } from "../lib/neural-tts";
import { focusPlanCard } from "../lib/subscription";
import { RINGTONES, previewRingtone } from "../lib/ringtones";
import type { Settings } from "../lib/settings";
import { APP_VERSION } from "../lib/version";

const PLATFORMS = [
  { value: "openrouter", label: "OpenRouter" },
  { value: "groq", label: "Groq" },
  { value: "cerebras", label: "Cerebras" },
  { value: "gemini", label: "Google AI Studio" },
  { value: "mistral", label: "Mistral" },
  { value: "together", label: "Together" },
  { value: "custom", label: "Custom OpenAI-compatible" },
];

const EXECUTION: ExecutionMode[] = ["manual", "normal", "auto"];
const STRATEGIES: RoutingStrategy[] = ["balanced", "smartest", "fastest", "reliable"];

export function SettingsPage({
  settings,
  onChange,
  onOpenAbout,
  subscription,
  onSubscriptionChange,
  focusPlan = false,
  onPlanFocused,
  planNotice,
  account,
  devices,
  onSignOut,
}: {
  settings: Settings;
  onChange: (patch: Partial<Settings>) => void;
  onOpenAbout: () => void;
  subscription: SubscriptionStatus | null;
  onSubscriptionChange: (status: SubscriptionStatus) => void;
  focusPlan?: boolean;
  onPlanFocused?: () => void;
  planNotice?: string | null;
  account: AuthUser | null;
  devices: AuthDevices | null;
  onSignOut: () => Promise<void>;
}) {
  const [status, setStatus] = useState<EngineStatus | null>(null);
  const [keys, setKeys] = useState<ProviderKey[]>([]);
  const [platform, setPlatform] = useState("openrouter");
  const [secret, setSecret] = useState("");
  const [customBaseUrl, setCustomBaseUrl] = useState("");
  const [customModelId, setCustomModelId] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [voiceNote, setVoiceNote] = useState<string | null>(null);
  const [voiceError, setVoiceError] = useState<string | null>(null);
  const [checkingVoice, setCheckingVoice] = useState(false);
  const [engineOpen, setEngineOpen] = useState(false);
  type SavedSkill = { name: string; content: string };
  const [skills, setSkills] = useState<SavedSkill[]>(() => {
    try {
      return JSON.parse(localStorage.getItem("axo.savedSkills") || "[]");
    } catch {
      return [];
    }
  });
  const [skillName, setSkillName] = useState("");
  const [skillContent, setSkillContent] = useState("");
  const language = resolveLanguage(settings.language);
  const ui = uiCopy(language);

  const executionCopy: Record<ExecutionMode, { label: string; hint: string }> = {
    manual: { label: ui.executionManual, hint: ui.executionManualHint },
    normal: { label: ui.executionNormal, hint: ui.executionNormalHint },
    auto: { label: ui.executionAuto, hint: ui.executionAutoHint },
  };
  const strategyCopy: Record<RoutingStrategy, string> = {
    balanced: ui.balanced,
    smartest: ui.smartest,
    fastest: ui.fastest,
    reliable: ui.reliable,
  };

  const load = useCallback(async () => {
    try {
      const [engine, keyList] = await Promise.all([api.engineStatus(), api.keys()]);
      setStatus(engine);
      setKeys(keyList.keys);
      setError(null);
    } catch (caught) {
      setError((caught as Error).message);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => {
    try {
      localStorage.setItem("axo.savedSkills", JSON.stringify(skills));
    } catch {
      /* ignore */
    }
  }, [skills]);

  useEffect(() => {
    if (!focusPlan) return;
    focusPlanCard();
    onPlanFocused?.();
  }, [focusPlan, onPlanFocused]);

  const chooseEngine = async (engine: Settings["engine"]) => {
    onChange({ engine });
    try {
      await api.setEngine(engine, settings.strategy);
      await load();
    } catch (caught) {
      setError((caught as Error).message);
    }
  };

  const chooseStrategy = async (strategy: RoutingStrategy) => {
    onChange({ strategy });
    try {
      await api.setEngine(settings.engine, strategy);
      await load();
    } catch (caught) {
      setError((caught as Error).message);
    }
  };

  const addKey = async () => {
    if (!secret.trim()) return;
    if (platform === "custom" && !customModelId.trim()) return;
    setBusy(true);
    try {
      await api.addKey(
        platform,
        secret.trim(),
        "",
        platform === "custom" ? customBaseUrl.trim() : "",
        platform === "custom" ? customModelId.trim() : "",
      );
      setSecret("");
      if (platform === "custom") {
        setCustomBaseUrl("");
        setCustomModelId("");
      }
      onChange({ engine: "full" });
      await api.setEngine("full", settings.strategy);
      await load();
    } catch (caught) {
      setError((caught as Error).message);
    } finally {
      setBusy(false);
    }
  };

  const checkVoice = async () => {
    setCheckingVoice(true);
    setVoiceError(null);
    try {
      const s = await api.voiceStatus(settings.pipecatUrl || undefined);
      setVoiceNote(`Pipecat: ${s.mode} (${s.pipecat_online ? ui.pipecatOnline : ui.pipecatOffline})`);
    } catch (caught) {
      setVoiceNote(null);
      setVoiceError((caught as Error).message);
    } finally {
      setCheckingVoice(false);
    }
  };

  const testVoice = async () => {
    setVoiceError(null);
    try {
      const blob = await fetchNeuralSpeech(ui.voiceTestLine, settings.voice);
      const url = URL.createObjectURL(blob);
      const audio = new Audio(url);
      audio.onended = () => URL.revokeObjectURL(url);
      audio.onerror = () => URL.revokeObjectURL(url);
      await audio.play();
      setVoiceNote(ui.testVoice);
    } catch (caught) {
      const bridge = (window as unknown as { AxoTts?: { speak(text: string): void } }).AxoTts;
      if (bridge?.speak) {
        bridge.speak(ui.voiceTestLine);
        setVoiceNote(ui.testVoice);
        return;
      }
      const synth = window.speechSynthesis;
      if (synth) {
        synth.cancel();
        const utterance = new SpeechSynthesisUtterance(ui.voiceTestLine);
        utterance.lang = language === "en" ? "en-US" : "id-ID";
        synth.speak(utterance);
        setVoiceNote(ui.testVoice);
        return;
      }
      setVoiceError((caught as Error).message);
    }
  };

  const quota = status?.usage;
  const used = quota?.tokens_used ?? 0;
  const budget = quota?.monthly_token_budget ?? 0;
  const percent = budget > 0 ? Math.min(100, (used / budget) * 100) : 0;

  return (
    <section className="axo-page axo-settings">
      <div className="axo-page-head">
        <div>
          <h1>{ui.settingsTitle}</h1>
          <p>{ui.settingsSubtitle}</p>
        </div>
      </div>

      <div className="axo-section">
        <div className="axo-section-head">
          <p className="axo-kicker">{authCopy(language).account}</p>
        </div>
        <AccountCard
          user={account}
          devices={devices}
          tier={subscription?.tier ?? "free"}
          language={language}
          onSignOut={onSignOut}
        />
      </div>

      <div className="axo-section">
        <div className="axo-section-head">
          <p className="axo-kicker">Axo Pass</p>
        </div>
        <PlanCard
          status={subscription}
          language={language}
          notice={planNotice}
          onActivated={onSubscriptionChange}
        />
      </div>

      <div className="axo-section">
        <div className="axo-section-head">
          <p className="axo-kicker">{ui.appearance}</p>
        </div>
        <div className="axo-card axo-settings-card">
          <div className="axo-segmented" role="radiogroup" aria-label={ui.appearance}>
            <button
              type="button"
              role="radio"
              aria-checked={settings.theme === "dark"}
              data-active={settings.theme === "dark"}
              onClick={() => onChange({ theme: "dark" })}
            >
              <Moon size={15} strokeWidth={1.6} />
              {ui.dark}
            </button>
            <button
              type="button"
              role="radio"
              aria-checked={settings.theme === "light"}
              data-active={settings.theme === "light"}
              onClick={() => onChange({ theme: "light" })}
            >
              <Sun size={15} strokeWidth={1.6} />
              {ui.light}
            </button>
          </div>
          <div className="axo-segmented axo-segmented-3" role="radiogroup" aria-label={ui.language}>
            {([
              { id: "auto", label: ui.auto },
              { id: "id", label: ui.indonesian },
              { id: "en", label: ui.english },
            ] as const).map((item) => (
              <button
                key={item.id}
                type="button"
                role="radio"
                aria-checked={settings.language === item.id}
                data-active={settings.language === item.id}
                onClick={() => onChange({ language: item.id })}
              >
                {item.label}
              </button>
            ))}
          </div>
          <label className="axo-settings-toggle">
            <input
              type="checkbox"
              checked={settings.mascotMotion}
              onChange={(event) => onChange({ mascotMotion: event.target.checked })}
            />
            <span>
              <strong>{ui.mascotAnimation}</strong>
              <small>{ui.mascotAnimationHint}</small>
            </span>
          </label>
        </div>
      </div>

      <div className="axo-section">
        <div className="axo-section-head">
          <p className="axo-kicker">Performance</p>
        </div>
        <div className="axo-card axo-settings-card">
          <label className="axo-settings-toggle">
            <input
              type="checkbox"
              checked={settings.cacheAnswers}
              onChange={(event) => onChange({ cacheAnswers: event.target.checked })}
            />
            <span>
              <strong>Cache identical answers</strong>
              <small>Reuse a cached reply for the exact same prompt to save quota.</small>
            </span>
          </label>
          <input
            className="axo-voice-input"
            value={settings.preferredModel}
            type="text"
            placeholder="Preferred model id (optional)"
            aria-label="Preferred model id"
            onChange={(event) => onChange({ preferredModel: event.target.value })}
          />
        </div>
      </div>

      <div className="axo-section">
        <div className="axo-section-head">
          <p className="axo-kicker">{ui.memoryKicker}</p>
        </div>
        <MemoryVault language={language} />
      </div>

      <div className="axo-section">
        <div className="axo-section-head">
          <p className="axo-kicker">{ui.executionKicker}</p>
        </div>
        <div className="axo-card axo-settings-card">
          <div className="axo-segmented axo-segmented-3" role="radiogroup" aria-label={ui.executionKicker}>
            {EXECUTION.map((id) => (
              <button
                key={id}
                type="button"
                role="radio"
                aria-checked={settings.execution === id}
                data-active={settings.execution === id}
                onClick={() => {
                  onChange({ execution: id });
                  void api.setExecution(id).catch(() => undefined);
                }}
              >
                {executionCopy[id].label}
              </button>
            ))}
          </div>
          <p className="axo-settings-hint">{executionCopy[settings.execution].hint}</p>
        </div>
      </div>

      <div className="axo-section">
        <div className="axo-section-head">
          <p className="axo-kicker">{ui.engineKicker}</p>
        </div>
        <div className="axo-engine-choices">
          <button
            type="button"
            className="axo-engine-card"
            data-active={settings.engine === "zero-setup"}
            onClick={() => void chooseEngine("zero-setup")}
          >
            <strong>{ui.zeroSetup}</strong>
            <small>{ui.zeroSetupHint}</small>
            {settings.engine === "zero-setup" ? (
              <span className="axo-engine-badge">
                <BadgeCheck size={12} strokeWidth={2.2} /> {ui.active}
              </span>
            ) : null}
          </button>
          <button
            type="button"
            className="axo-engine-card"
            data-active={settings.engine === "full"}
            onClick={() => void chooseEngine("full")}
          >
            <strong>{ui.fullQuota}</strong>
            <small>{ui.fullQuotaHint}</small>
            {settings.engine === "full" ? (
              <span className="axo-engine-badge">
                <BadgeCheck size={12} strokeWidth={2.2} /> {ui.active}
              </span>
            ) : null}
          </button>
        </div>

        <div className="axo-card axo-settings-card">
          <div className="axo-quota-head">
            <span>
              <Gauge size={14} strokeWidth={1.9} />
              {ui.monthlyBudget}
            </span>
            <strong>
              {budget > 0
                ? `${used.toLocaleString()} / ${budget.toLocaleString()}`
                : used.toLocaleString()}
            </strong>
          </div>
          <div className="axo-quota-bar">
            <span style={{ width: `${budget > 0 ? Math.max(percent, 1.5) : 0}%` }} />
          </div>
          <div className="axo-quota-meta">
            <span>{status ? `${status.models} ${ui.models}` : "…"} </span>
            <span>{status ? `${status.providers.length} ${ui.providers}` : "…"}</span>
            <span>{status ? `${status.usage.requests} ${ui.requests}` : "…"}</span>
          </div>

          <div className="axo-strategy-row" role="radiogroup" aria-label={ui.strategy}>
            {STRATEGIES.map((id) => (
              <button
                key={id}
                type="button"
                role="radio"
                aria-checked={settings.strategy === id}
                className="axo-filter-pill"
                data-active={settings.strategy === id}
                onClick={() => void chooseStrategy(id)}
              >
                {strategyCopy[id]}
              </button>
            ))}
          </div>

          <button
            type="button"
            className="axo-disclosure"
            onClick={() => setEngineOpen((open) => !open)}
            aria-expanded={engineOpen}
          >
            <span>{engineOpen ? "Hide provider details" : "Show provider details"}</span>
            <ChevronRight
              size={14}
              strokeWidth={1.9}
              style={{ transform: engineOpen ? "rotate(90deg)" : "none", transition: "transform 160ms ease" }}
            />
          </button>

          {engineOpen ? (
            <>
              <ul className="axo-provider-list">
                {(status?.providers ?? []).slice(0, 8).map((provider) => (
                  <li key={provider.id}>
                    <span className="axo-provider-dot" data-status={provider.status} />
                    <div>
                      <strong>{provider.label}</strong>
                      <small>
                        {provider.models} {ui.models} ·{" "}
                        {provider.keyless ? "keyless" : `${provider.keys} keys`}
                      </small>
                    </div>
                    <span className="axo-provider-state">{provider.status.replace("-", " ")}</span>
                  </li>
                ))}
              </ul>

              <div className="axo-key-form">
                <span className="axo-key-form-icon">
                  <KeyRound size={15} strokeWidth={1.9} />
                </span>
                <Select
                  value={platform}
                  options={PLATFORMS}
                  onChange={setPlatform}
                  ariaLabel={ui.provider}
                  className="axo-key-select"
                />
                {platform === "custom" ? (
                  <>
                    <input
                      value={customBaseUrl}
                      type="text"
                      placeholder="https://api.example.com/v1/chat/completions"
                      aria-label="Custom base URL"
                      autoComplete="off"
                      onChange={(event) => setCustomBaseUrl(event.target.value)}
                    />
                    <input
                      value={customModelId}
                      type="text"
                      placeholder="model id"
                      aria-label="Custom model id"
                      autoComplete="off"
                      onChange={(event) => setCustomModelId(event.target.value)}
                    />
                  </>
                ) : null}
                <input
                  value={secret}
                  type="password"
                  placeholder={ui.pasteKey}
                  aria-label={ui.pasteKey}
                  autoComplete="off"
                  onChange={(event) => setSecret(event.target.value)}
                />
                <button
                  type="button"
                  className="axo-send"
                  aria-label={ui.addKey}
                  disabled={busy || !secret.trim() || (platform === "custom" && !customModelId.trim())}
                  onClick={() => void addKey()}
                >
                  <Plus size={16} strokeWidth={2.2} />
                </button>
              </div>

              {keys.length ? (
                <ul className="axo-key-list">
                  {keys.map((key) => (
                    <li key={key.id}>
                      <KeyRound size={13} strokeWidth={1.8} />
                      <strong>{key.platform}</strong>
                      <span>{key.label || `key ${key.id}`}</span>
                      <button
                        type="button"
                        className="axo-icon-btn"
                        aria-label={`Remove ${key.platform} key`}
                        onClick={async () => {
                          await api.removeKey(key.id).catch(() => undefined);
                          await load();
                        }}
                      >
                        <Trash2 size={13} strokeWidth={1.8} />
                      </button>
                    </li>
                  ))}
                </ul>
              ) : (
                <p className="axo-settings-hint">{ui.keysEncrypted}</p>
              )}
            </>
          ) : null}

          {error ? <p className="axo-settings-error">{error}</p> : null}
        </div>
      </div>

      <div className="axo-section">
        <div className="axo-section-head">
          <p className="axo-kicker">{ui.voiceKicker}</p>
        </div>
        <div className="axo-card axo-settings-card axo-voice-block">
          <div className="axo-voice-row">
            <label className="axo-voice-label">{ui.voiceLabel}</label>
            <div className="axo-segmented axo-voice-voices" role="radiogroup" aria-label={ui.voiceAria}>
              {(["gadis", "ardi", "ava"] as const).map((v) => (
                <button
                  key={v}
                  type="button"
                  role="radio"
                  aria-checked={settings.voice === v}
                  data-active={settings.voice === v}
                  onClick={() => onChange({ voice: v })}
                >
                  {v === "gadis" ? "Gadis" : v === "ardi" ? "Ardi" : "Ava"}
                </button>
              ))}
            </div>
          </div>

          <div className="axo-voice-url">
            <input
              className="axo-voice-input"
              value={settings.pipecatUrl}
              placeholder={ui.pipecatUrlPlaceholder}
              aria-label={ui.pipecatStatus}
              spellCheck={false}
              autoComplete="off"
              onChange={(event) => onChange({ pipecatUrl: event.target.value })}
            />
          </div>
          <div className="axo-voice-actions">
            <button
              type="button"
              className="axo-btn axo-btn-small axo-voice-check"
              disabled={checkingVoice}
              onClick={() => void checkVoice()}
            >
              {checkingVoice ? "…" : ui.checkStatus}
            </button>
            <button
              type="button"
              className="axo-btn axo-btn-primary axo-btn-small axo-voice-test"
              onClick={() => void testVoice()}
            >
              {ui.testVoice}
            </button>
          </div>
          {voiceNote ? <p className="axo-settings-hint axo-voice-note">{voiceNote}</p> : null}
          {voiceError ? <p className="axo-settings-error">{voiceError}</p> : null}

          <div className="axo-voice-ringtone-head">
            <span className="axo-voice-label">{ui.ringtone}</span>
          </div>
          <div className="axo-ringtones" role="radiogroup" aria-label={ui.ringtoneAria}>
            {RINGTONES.map((tone) => (
              <div
                key={tone.id}
                className="axo-ringtone"
                data-active={settings.ringtone === tone.id}
              >
                <button
                  type="button"
                  className="axo-ringtone-play"
                  aria-label={`${ui.listen} ${tone.name}`}
                  onClick={() => previewRingtone(tone.id)}
                >
                  <Play size={12} />
                </button>
                <button
                  type="button"
                  role="radio"
                  aria-checked={settings.ringtone === tone.id}
                  className="axo-ringtone-name"
                  onClick={() => onChange({ ringtone: tone.id })}
                >
                  {tone.name}
                </button>
                <span className="axo-ringtone-lic">
                  {tone.credit ? `${tone.credit} · ${tone.licence}` : tone.licence}
                </span>
              </div>
            ))}
          </div>
          <div className="axo-voice-switches">
            <label>
              <input
                type="checkbox"
                checked={settings.autoIncoming}
                onChange={(e) => onChange({ autoIncoming: e.target.checked })}
              />
              <span>{ui.autoIncoming}</span>
            </label>
            <label>
              <input
                type="checkbox"
                checked={settings.bargeIn}
                onChange={(e) => onChange({ bargeIn: e.target.checked })}
              />
              <span>{ui.bargeIn}</span>
            </label>
          </div>
        </div>
      </div>

      <div className="axo-section">
        <div className="axo-section-head">
          <p className="axo-kicker">Saved skills (local)</p>
        </div>
        <div className="axo-card axo-settings-card">
          <div className="axo-key-form">
            <input
              value={skillName}
              placeholder="skill name"
              aria-label="skill name"
              onChange={(e) => setSkillName(e.target.value)}
            />
            <button
              type="button"
              className="axo-send"
              aria-label="Add skill"
              disabled={!skillName.trim() || !skillContent.trim()}
              onClick={() => {
                setSkills((prev) => [
                  ...prev.filter((s) => s.name !== skillName.trim()),
                  { name: skillName.trim(), content: skillContent.trim() },
                ]);
                setSkillName("");
                setSkillContent("");
              }}
            >
              <Plus size={16} strokeWidth={2.2} />
            </button>
          </div>
          <textarea
            className="axo-input"
            rows={3}
            placeholder="skill instructions…"
            value={skillContent}
            onChange={(e) => setSkillContent(e.target.value)}
          />
          {skills.length ? (
            <ul className="axo-key-list">
              {skills.map((s) => (
                <li key={s.name}>
                  <strong>{s.name}</strong>
                  <span>{s.content.slice(0, 60)}</span>
                  <button
                    type="button"
                    className="axo-icon-btn"
                    aria-label={`Remove ${s.name}`}
                    onClick={() => setSkills((prev) => prev.filter((x) => x.name !== s.name))}
                  >
                    <Trash2 size={13} strokeWidth={1.8} />
                  </button>
                </li>
              ))}
            </ul>
          ) : (
            <p className="axo-settings-hint">No saved skills yet.</p>
          )}
        </div>
      </div>

      <div className="axo-section">
        <div className="axo-section-head">
          <p className="axo-kicker">{ui.updatesKicker}</p>
        </div>
        <UpdateCard tier={subscription?.tier ?? "free"} language={language} />
      </div>

      <div className="axo-section">
        <div className="axo-section-head">
          <p className="axo-kicker">Backup & restore</p>
        </div>
        <div className="axo-card axo-settings-card">
          <p className="axo-settings-hint">
            Export all local data (settings, sessions, goals, skills) to a file, or restore from one.
          </p>
          <div className="axo-voice-actions">
            <button
              type="button"
              className="axo-btn axo-btn-small"
              onClick={() => {
                const dump: Record<string, string | null> = {};
                for (let i = 0; i < localStorage.length; i++) {
                  const k = localStorage.key(i);
                  if (k) dump[k] = localStorage.getItem(k);
                }
                const blob = new Blob([JSON.stringify(dump, null, 2)], { type: "application/json" });
                const url = URL.createObjectURL(blob);
                const a = document.createElement("a");
                a.href = url;
                a.download = `axo-backup-${Date.now()}.json`;
                a.click();
                URL.revokeObjectURL(url);
              }}
            >
              <Download size={14} /> Export
            </button>
            <label className="axo-btn axo-btn-small axo-backup-import">
              <Upload size={14} /> Import
              <input
                type="file"
                accept="application/json"
                onChange={(e) => {
                  const file = e.target.files?.[0];
                  if (!file) return;
                  const reader = new FileReader();
                  reader.onload = () => {
                    try {
                      const dump = JSON.parse(String(reader.result)) as Record<string, string | null>;
                      for (const [k, v] of Object.entries(dump)) {
                        if (v === null) localStorage.removeItem(k);
                        else localStorage.setItem(k, v);
                      }
                      window.location.reload();
                    } catch {
                      setError("Invalid backup file.");
                    }
                  };
                  reader.readAsText(file);
                }}
              />
            </label>
          </div>
        </div>
      </div>

      <div className="axo-section">
        <div className="axo-section-head">
          <p className="axo-kicker">{ui.aboutKicker}</p>
        </div>
        <button type="button" className="axo-card axo-settings-link" onClick={onOpenAbout}>
          <span>
            <strong>{ui.aboutLine}</strong>
            <small>{ui.aboutSmall.replace("{v}", APP_VERSION)}</small>
          </span>
          <ChevronRight size={16} strokeWidth={1.9} />
        </button>
      </div>
    </section>
  );
}