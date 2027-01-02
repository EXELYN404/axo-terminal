import { ArrowDownToLine, Loader2, RefreshCw } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import type { SubscriptionTier, UpdateCheck, UpdateInstalled } from "../../shared/types";
import { uiCopy, type Language } from "../lib/locale";
import { APP_VERSION } from "../lib/version";
import {
  applyUpdate,
  changelogLines,
  channelFor,
  checkUpdate,
  reloadIntoUpdate,
} from "../lib/updater";

const SILENT_KEY = "axo.update.silent";

/**
 * Pro applies the newest bundle on its own and reports it quietly; Free sees a
 * banner and presses the button. Both finish with a reload, which is the whole
 * point: no uninstall, no store, no GitHub tab.
 */
export function UpdateCard({ tier, language = "en" }: { tier: SubscriptionTier; language?: Language }) {
  const ui = uiCopy(language);
  const channel = channelFor(tier);
  const [check, setCheck] = useState<UpdateCheck | null>(null);
  const [busy, setBusy] = useState(false);
  const [installed, setInstalled] = useState<UpdateInstalled | null>(null);
  const [error, setError] = useState<string | null>(null);

  const run = useCallback(
    async (silent: boolean) => {
      setBusy(true);
      setError(null);
      try {
        const result = await checkUpdate(channel);
        setCheck(result);
        setInstalled(result.installed);
        const alreadyStaged = result.installed?.version === result.latest;
        if (silent && result.silent && result.update_available && result.bundle && !alreadyStaged) {
          const applied = await applyUpdate(channel);
          setInstalled(applied.installed);
        }
      } catch (caught) {
        setError((caught as Error).message);
      } finally {
        setBusy(false);
      }
    },
    [channel],
  );

  useEffect(() => {
    const silent = sessionStorage.getItem(SILENT_KEY) !== "done";
    sessionStorage.setItem(SILENT_KEY, "done");
    void run(silent);
  }, [run]);

  const latest = check?.latest ?? null;
  const staged = installed?.version ?? null;
  const available = Boolean(check?.update_available);
  const ready = staged !== null && staged === latest;
  const notes = changelogLines(check?.release?.notes ?? "");

  return (
    <div className="axo-card axo-update-card">
      <div className="axo-update-head">
        <div>
          <strong>AXO AGENT {APP_VERSION}</strong>
          <small>
            {check?.silent ? "Auto-update in the background" : "Notify and update on demand"}
          </small>
        </div>
        <span className="axo-update-channel" data-channel={channel}>
          {channel === "pro" ? "Pro Priority" : "Free Standard"}
        </span>
      </div>

      {available && latest ? (
        <div className="axo-update-banner" data-ready={ready ? "true" : undefined}>
          <div>
            <strong>
              {ready ? `Version ${latest} is installed` : `Version ${latest} is available`}
            </strong>
            <small>
              {ready
                ? "Reload to finish the update. Nothing was uninstalled."
                : check?.bundle
                  ? `Bundle ${check.bundle.name} · ${Math.max(1, Math.round(check.bundle.size / 1024))} KB`
                  : "This release ships a native build only."}
            </small>
          </div>
          {ready ? (
            <button
              type="button"
              className="axo-update-action"
              onClick={() => void reloadIntoUpdate()}
            >
              <RefreshCw size={13} strokeWidth={1.6} aria-hidden="true" />
              Reload
            </button>
          ) : check?.bundle ? (
            <button
              type="button"
              className="axo-update-action"
              disabled={busy}
              onClick={async () => {
                setBusy(true);
                setError(null);
                try {
                  const applied = await applyUpdate(channel);
                  setInstalled(applied.installed);
                } catch (caught) {
                  setError((caught as Error).message);
                } finally {
                  setBusy(false);
                }
              }}
            >
              {busy ? (
                <Loader2 size={13} strokeWidth={1.6} className="axo-spin" aria-hidden="true" />
              ) : (
                <ArrowDownToLine size={13} strokeWidth={1.6} aria-hidden="true" />
              )}
              {tier === "pro" ? "Update now" : "Perbarui Sekarang"}
            </button>
          ) : null}
        </div>
      ) : (
        <p className="axo-settings-hint">
          {check ? "AXO AGENT is on the newest build for this channel." : "Checking the release feed…"}
        </p>
      )}

      {notes.length && available ? (
        <ul className="axo-update-notes">
          {notes.map((line) => (
            <li key={line}>{line}</li>
          ))}
        </ul>
      ) : null}

      {installed ? (
        <p className="axo-settings-hint">
          Staged {installed.version} · {installed.files} files ·{" "}
          {Math.max(1, Math.round(installed.bytes / 1024))} KB
        </p>
      ) : null}

      <button
        type="button"
        className="axo-filter-pill axo-update-check"
        disabled={busy}
        onClick={() => void run(false)}
      >
        {busy ? (
          <Loader2 size={12} strokeWidth={1.6} className="axo-spin" aria-hidden="true" />
        ) : (
          <RefreshCw size={12} strokeWidth={1.6} aria-hidden="true" />
        )}
        {ui.checkUpdates}
      </button>

      {error ? <p className="axo-settings-error">{error}</p> : null}
    </div>
  );
}
