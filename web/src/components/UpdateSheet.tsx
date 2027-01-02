import { ArrowDownToLine, Check, Loader2, Sparkles, X } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import {
  canInstall,
  formatBytes,
  installedVersion,
  openInstallSettings,
  startInstall,
  type ReleaseInfo,
  type UpdateProgress,
} from "../lib/update";

/**
 * The update prompt: the app's own sheet, not a system dialog. It shows what is
 * new, the download as it streams, and two ways out (update now, later).
 */
export function UpdateSheet({
  release,
  current,
  open,
  onClose,
}: {
  release: ReleaseInfo | null;
  current: string;
  open: boolean;
  onClose: () => void;
}) {
  const [progress, setProgress] = useState<UpdateProgress | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [waiting, setWaiting] = useState(false);
  const installable = canInstall();
  const installed = installedVersion();

  const handleProgress = useCallback((next: UpdateProgress) => {
    setProgress(next);
    setWaiting(false);
    if (next.phase === "error") setError(next.message ?? "unduhan gagal");
  }, []);

  useEffect(() => {
    if (!open) {
      setProgress(null);
      setError(null);
      setWaiting(false);
    }
  }, [open]);

  if (!open || !release) return null;

  const running = progress?.phase === "download" || progress?.phase === "install";
  const percent = progress?.percent ?? 0;

  function update() {
    setError(null);
    if (!installable) {
      openInstallSettings();
      return;
    }
    setWaiting(true);
    const started = startInstall(release as ReleaseInfo, handleProgress);
    if (!started) {
      setWaiting(false);
      setError("jembatan unduhan Android tidak tersedia di tampilan ini");
    }
  }

  return (
    <div className="axo-sheet-scrim" role="presentation" onClick={onClose}>
      <div
        className="axo-update-sheet"
        role="dialog"
        aria-modal="true"
        aria-label="Pembaruan AXO AGENT"
        onClick={(event) => event.stopPropagation()}
      >
        <div className="axo-sheet-grip" aria-hidden="true" />
        <button type="button" className="axo-sheet-close" aria-label="Tutup" onClick={onClose}>
          <X size={17} strokeWidth={2} />
        </button>

        <div className="axo-update-head">
          <span className="axo-update-badge">
            <Sparkles size={14} strokeWidth={2} />
            Versi baru
          </span>
          <h2>AXO AGENT {release.versionName}</h2>
          <p className="axo-update-meta">
            terpasang {current} · {formatBytes(release.size_bytes)}
          </p>
        </div>

        <div className="axo-update-changelog">
          {release.changelog
            .split("\n")
            .filter((line) => line.trim())
            .slice(0, 8)
            .map((line, index) => (
              <p key={index}>
                <Check size={13} strokeWidth={2.4} aria-hidden="true" />
                <span>{line.replace(/^[-*]\s*/, "")}</span>
              </p>
            ))}
        </div>

        {running || waiting ? (
          <div className="axo-update-progress" role="status" aria-live="polite">
            <div className="axo-update-bar">
              <span style={{ width: `${Math.max(4, percent)}%` }} />
            </div>
            <span className="axo-update-percent">
              <Loader2 size={13} className="axo-spin" aria-hidden="true" />
              {progress?.message ?? "menyiapkan unduhan…"} {running ? `${percent}%` : ""}
            </span>
          </div>
        ) : null}

        {error ? <p className="hx-error">{error}</p> : null}
        {!installable && !installed ? (
          <p className="axo-update-hint">
            Kamu membuka versi web. Unduh APK-nya untuk memasang pembaruan di perangkat.
          </p>
        ) : null}
        {installed && !installable ? (
          <p className="axo-update-hint">
            Izinkan pemasangan aplikasi dari AXO AGENT dulu, lalu tekan Perbarui Sekarang.
          </p>
        ) : null}

        <div className="axo-update-actions">
          <button type="button" className="hx-btn" onClick={onClose} disabled={running}>
            Nanti
          </button>
          <button type="button" className="hx-btn primary" onClick={update} disabled={running}>
            <ArrowDownToLine size={15} strokeWidth={2} />
            {running ? "Mengunduh…" : "Perbarui Sekarang"}
          </button>
        </div>
      </div>
    </div>
  );
}
