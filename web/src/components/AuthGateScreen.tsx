import { Eye, EyeOff, Loader2, ShieldCheck } from "lucide-react";
import { useState } from "react";
import { AxoApiError } from "../lib/api";
import type { Language } from "../lib/locale";
import { authCopy } from "../lib/locale";
import { Mascot } from "./Mascot";

type Mode = "login" | "register";

/**
 * The first screen of a fresh install. Nothing else renders until the engine
 * reports a session, so chat, projects and settings stay behind this gate.
 */
export function AuthGateScreen({
  language,
  onLanguageChange,
  onSignIn,
  onSignUp,
  checking = false,
}: {
  language: Language;
  onLanguageChange: (language: Language) => void;
  onSignIn: (
    email: string,
    password: string,
    replaceOldestDevice?: boolean,
  ) => Promise<unknown>;
  onSignUp: (name: string, email: string, password: string) => Promise<unknown>;
  checking?: boolean;
}) {
  const copy = authCopy(language);
  const [mode, setMode] = useState<Mode>("login");
  const [name, setName] = useState("");
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [reveal, setReveal] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [deviceLimit, setDeviceLimit] = useState(false);

  const submit = async (replaceOldest = false) => {
    if (busy) return;
    setError(null);
    if (mode === "register" && name.trim().length < 2) {
      setError(language === "id" ? "Tulis nama kamu dulu." : "Add your name first.");
      return;
    }
    if (!email.includes("@")) {
      setError(
        language === "id" ? "Email belum benar." : "That email does not look right.",
      );
      return;
    }
    if (password.length < 6) {
      setError(
        language === "id"
          ? "Kata sandi minimal 6 karakter."
          : "Use a password of at least 6 characters.",
      );
      return;
    }
    setBusy(true);
    try {
      if (mode === "register") {
        await onSignUp(name.trim(), email.trim(), password);
      } else {
        await onSignIn(email.trim(), password, replaceOldest);
      }
      setDeviceLimit(false);
    } catch (caught) {
      if (caught instanceof AxoApiError && caught.code === "DEVICE_LIMIT_REACHED") {
        setDeviceLimit(true);
      } else {
        setError(caught instanceof Error ? caught.message : String(caught));
      }
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="auth-gate">
      <div className="auth-gate-inner">
        <div className="auth-gate-top">
          <span className="auth-wordmark">AXO AGENT</span>
          <div className="auth-lang" role="group" aria-label="Language">
            {(["id", "en"] as const).map((item) => (
              <button
                key={item}
                type="button"
                aria-pressed={language === item}
                data-active={language === item}
                onClick={() => onLanguageChange(item)}
              >
                {item.toUpperCase()}
              </button>
            ))}
          </div>
        </div>

        <section className="auth-card">
          <div className="auth-hero">
            <Mascot />
            <span className="auth-badge">AXO AGENT</span>
            <h1>{copy.welcome}</h1>
            <p>{copy.subtitle}</p>
          </div>

          <div className="auth-tabs" role="tablist">
            {(["login", "register"] as const).map((item) => (
              <button
                key={item}
                type="button"
                role="tab"
                aria-selected={mode === item}
                data-active={mode === item}
                onClick={() => {
                  setMode(item);
                  setError(null);
                  setDeviceLimit(false);
                }}
              >
                {item === "login" ? copy.loginTab : copy.registerTab}
              </button>
            ))}
          </div>

          <form
            className="auth-form"
            onSubmit={(event) => {
              event.preventDefault();
              void submit();
            }}
          >
            {mode === "register" ? (
              <label className="auth-field">
                <span>{copy.name}</span>
                <input
                  type="text"
                  autoComplete="name"
                  placeholder={copy.namePlaceholder}
                  value={name}
                  onChange={(event) => setName(event.target.value)}
                />
              </label>
            ) : null}

            <label className="auth-field">
              <span>{copy.email}</span>
              <input
                type="email"
                autoComplete="email"
                inputMode="email"
                placeholder={copy.emailPlaceholder}
                value={email}
                onChange={(event) => setEmail(event.target.value)}
              />
            </label>

            <label className="auth-field">
              <span>{copy.password}</span>
              <span className="auth-password">
                <input
                  type={reveal ? "text" : "password"}
                  autoComplete={mode === "register" ? "new-password" : "current-password"}
                  placeholder={copy.passwordPlaceholder}
                  value={password}
                  onChange={(event) => setPassword(event.target.value)}
                />
                <button
                  type="button"
                  className="auth-reveal"
                  aria-label={reveal ? copy.hidePassword : copy.showPassword}
                  aria-pressed={reveal}
                  onClick={() => setReveal((value) => !value)}
                >
                  {reveal ? <EyeOff size={17} strokeWidth={1.7} /> : <Eye size={17} strokeWidth={1.7} />}
                </button>
              </span>
            </label>

            {deviceLimit ? (
              <div className="auth-device-limit" role="alert">
                <ShieldCheck size={18} strokeWidth={1.8} />
                <strong>{copy.deviceLimitTitle}</strong>
                <p>{copy.deviceLimitBody}</p>
                <div className="auth-device-actions">
                  <button
                    type="button"
                    className="auth-submit"
                    disabled={busy}
                    onClick={() => void submit(true)}
                  >
                    {busy ? copy.working : copy.replace}
                  </button>
                  <button
                    type="button"
                    className="auth-secondary"
                    onClick={() => setDeviceLimit(false)}
                  >
                    {copy.cancel}
                  </button>
                </div>
              </div>
            ) : (
              <>
                {error ? (
                  <p className="auth-error" role="alert">
                    {error}
                  </p>
                ) : null}
                <button
                  type="submit"
                  className="auth-submit"
                  disabled={busy || checking}
                >
                  {busy ? (
                    <>
                      <Loader2 size={16} strokeWidth={2} className="auth-spin" />
                      {copy.working}
                    </>
                  ) : mode === "login" ? (
                    copy.submitLogin
                  ) : (
                    copy.submitRegister
                  )}
                </button>
              </>
            )}
          </form>

          <p className="auth-note">{copy.note}</p>
        </section>

        <p className="auth-footer">AXO AGENT · Exelyn Research</p>
      </div>
    </div>
  );
}
