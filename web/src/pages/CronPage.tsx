import { useCallback, useEffect, useState } from "react";
import { api, type CronJob, type CronTask } from "../lib/api";
import { Select } from "../components/Select";

const SCHEDULE_PRESETS = [
  { value: "15", label: "Tiap 15 menit" },
  { value: "30", label: "Tiap 30 menit" },
  { value: "60", label: "Tiap jam" },
  { value: "180", label: "Tiap 3 jam" },
  { value: "360", label: "Tiap 6 jam" },
  { value: "720", label: "Tiap 12 jam" },
  { value: "1440", label: "Tiap hari" },
  { value: "custom", label: "Kustom…" },
];

function when(unix: number | null) {
  if (!unix) return "belum pernah";
  return new Date(unix * 1000).toLocaleString("id-ID", { dateStyle: "short", timeStyle: "short" });
}

function every(minutes: number) {
  if (minutes % 1440 === 0) return `${minutes / 1440} hari`;
  if (minutes % 60 === 0) return `${minutes / 60} jam`;
  return `${minutes} menit`;
}

/** Scheduled turns: a real background agent session per job, kept in SQLite. */
export function CronPage() {
  const [jobs, setJobs] = useState<CronJob[]>([]);
  const [running, setRunning] = useState<CronTask[]>([]);
  const [name, setName] = useState("");
  const [prompt, setPrompt] = useState("");
  const [minutes, setMinutes] = useState("60");
  const [preset, setPreset] = useState("60");
  const [expanded, setExpanded] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      const data = await api.cron();
      setJobs(data.jobs);
      setRunning(data.running);
      setError(null);
    } catch (err) {
      setError((err as Error).message);
    }
  }, []);

  useEffect(() => {
    void load();
    const timer = window.setInterval(() => void load(), 15000);
    return () => window.clearInterval(timer);
  }, [load]);

  async function create() {
    if (!prompt.trim()) return;
    setBusy(true);
    try {
      await api.createCron({
        name: name.trim() || "Scheduled turn",
        prompt: prompt.trim(),
        every_minutes: Math.max(1, Number(minutes) || 60),
      });
      setName("");
      setPrompt("");
      await load();
    } catch (err) {
      setError((err as Error).message);
    } finally {
      setBusy(false);
    }
  }

  async function act(action: () => Promise<unknown>) {
    setBusy(true);
    try {
      await action();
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
        <h1>Cron &amp; Background</h1>
        <p className="axo-muted">
          {jobs.filter((job) => job.enabled).length} aktif · {running.length} berjalan · tiap tugas
          memakai sesi agen sendiri
        </p>
      </header>

      {error ? <p className="hx-error">{error}</p> : null}

      {running.length > 0 ? (
        <div className="hx-form">
          <strong>Sedang berjalan</strong>
          {running.map((task) => (
            <div key={task.id} className="hx-row static">
              <span className="hx-row-main">
                <span className="hx-row-title">{task.name}</span>
                <span className="hx-row-meta">
                  {task.session} · mulai {when(task.started_at)}
                </span>
              </span>
              <span className="hx-badge ok">running</span>
            </div>
          ))}
        </div>
      ) : null}

      <div className="hx-form">
        <strong>Jadwalkan tugas</strong>
        <div className="hx-field">
          <span>Nama</span>
          <input className="hx-input" value={name} onChange={(event) => setName(event.target.value)} placeholder="Ringkasan harian" />
        </div>
        <div className="hx-field">
          <span>Perintah untuk agen</span>
          <textarea
            className="hx-textarea short"
            rows={3}
            value={prompt}
            onChange={(event) => setPrompt(event.target.value)}
            placeholder="Periksa repo ini, rangkum perubahan, dan simpan ringkasannya ke MEMORY.md"
          />
        </div>
        <div className="hx-field">
          <span>Jadwal</span>
          <Select
            ariaLabel="Jadwal"
            value={preset}
            options={SCHEDULE_PRESETS}
            onChange={(next) => {
              setPreset(next);
              if (next !== "custom") setMinutes(next);
            }}
          />
          {preset === "custom" ? (
            <input
              className="hx-input"
              inputMode="numeric"
              aria-label="Setiap berapa menit"
              value={minutes}
              onChange={(event) => setMinutes(event.target.value)}
            />
          ) : null}
        </div>
        <div className="hx-actions">
          <button className="hx-btn primary" disabled={busy || !prompt.trim()} onClick={() => void create()}>
            Tambah jadwal
          </button>
        </div>
      </div>

      <div className="hx-list">
        {jobs.length === 0 ? (
          <div className="hx-empty">Belum ada tugas terjadwal.</div>
        ) : (
          jobs.map((job) => (
            <div key={job.id} className="hx-form" style={{ gap: 8 }}>
              <div className="hx-actions" style={{ justifyContent: "space-between" }}>
                <strong>{job.name}</strong>
                <span className={`hx-badge${job.last_status === "error" ? " bad" : job.last_status === "ok" ? " ok" : ""}`}>
                  {job.last_status ?? "idle"}
                </span>
              </div>
              <p className="hx-hint" style={{ margin: 0 }}>
                tiap {every(job.every_minutes)} · berikutnya {when(job.next_run)} · terakhir{" "}
                {when(job.last_run)} · {job.runs}× jalan
              </p>
              <div className="hx-actions">
                <button
                  className="hx-btn"
                  disabled={busy}
                  onClick={() => void act(() => api.toggleCron(job.id, !job.enabled))}
                >
                  {job.enabled ? "Jeda" : "Aktifkan"}
                </button>
                <button className="hx-btn" disabled={busy} onClick={() => void act(() => api.runCron(job.id))}>
                  Jalankan sekarang
                </button>
                <button
                  className="hx-btn"
                  onClick={() => setExpanded(expanded === job.id ? null : job.id)}
                >
                  {expanded === job.id ? "Sembunyikan output" : "Lihat output"}
                </button>
                <button
                  className="hx-btn danger"
                  disabled={busy}
                  onClick={() => void act(() => api.deleteCron(job.id))}
                >
                  Hapus
                </button>
              </div>
              {expanded === job.id ? (
                <pre className="hx-pre">{job.last_output || "belum ada output"}</pre>
              ) : null}
            </div>
          ))
        )}
      </div>
    </div>
  );
}
