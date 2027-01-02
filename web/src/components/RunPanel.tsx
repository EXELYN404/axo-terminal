import { Check, Clock3, LoaderCircle, Save, Square, Terminal, Trash2, X } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { RunChangedFile, RunFile, RunJob, RunRuntime } from "../../shared/types";
import { AxoApiError, api } from "../lib/api";
import { engineUrl } from "../lib/engine";
import { resolveLanguage, uiCopy, type UiCopy } from "../lib/locale";
import { readSettings } from "../lib/settings";
import type { RunEngine } from "../lib/run-core";
import { changedRunFiles, chooseRunEngine, diffRunFiles } from "../lib/run-core";
import { runInBrowser } from "../lib/runner";

const MAX_OUTPUT = 1024 * 1024;

type Phase =
  | "preparing"
  | "loading"
  | "running"
  | "done"
  | "failed"
  | "timeout"
  | "stopped"
  | "saved";

function engineLabel(engine: RunEngine, copy: UiCopy): string {
  switch (engine) {
    case "python-native":
      return copy.runEnginePython;
    case "bun-native":
      return copy.runEngineBun;
    case "pyodide":
      return copy.runEnginePyodide;
    case "webcontainer":
      return copy.runEngineWebContainer;
    default:
      return copy.runEngineQuickJS;
  }
}

function StatusIcon({ phase }: { phase: Phase }) {
  if (phase === "saved" || phase === "done") return <Check size={14} strokeWidth={2.4} />;
  if (phase === "preparing" || phase === "loading" || phase === "running") {
    return <LoaderCircle size={13} strokeWidth={2} className="axo-run-spinner" />;
  }
  if (phase === "timeout") return <Clock3 size={13} strokeWidth={2} />;
  return <X size={13} strokeWidth={2.2} />;
}

export function RunPanel({
  project,
  entry,
  onClose,
  onSaved,
}: {
  project: string;
  entry: string;
  onClose: () => void;
  onSaved: () => void;
}) {
  const copy = useMemo(() => uiCopy(resolveLanguage(readSettings().language)), []);
  const [phase, setPhase] = useState<Phase>("preparing");
  const [engine, setEngine] = useState<RunEngine | null>(null);
  const [stdout, setStdout] = useState("");
  const [stderr, setStderr] = useState("");
  const [changed, setChanged] = useState<RunChangedFile[]>([]);
  const [exitCode, setExitCode] = useState<number | null>(null);
  const [durationMs, setDurationMs] = useState(0);
  const [truncated, setTruncated] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  const startedRef = useRef(false);
  const aliveRef = useRef(true);
  const runIdRef = useRef<string | null>(null);
  const abortRef = useRef<AbortController | null>(null);
  const beforeRef = useRef<RunFile[]>([]);
  const browserChangedRef = useRef<RunFile[]>([]);

  const pushOutput = useCallback((stream: "stdout" | "stderr", text: string) => {
    if (!text) return;
    const append = (previous: string) =>
      previous.length >= MAX_OUTPUT ? previous : (previous + text).slice(0, MAX_OUTPUT);
    if (stream === "stdout") setStdout(append);
    else setStderr(append);
  }, []);

  const pollNative = useCallback(async (runId: string) => {
    let job: RunJob;
    for (;;) {
      job = await api.runStatus(runId);
      if (!aliveRef.current) return;
      setStdout(job.stdout);
      setStderr(job.stderr);
      setDurationMs(job.duration_ms);
      if (job.truncated) setTruncated(true);
      if (job.status !== "running") {
        setChanged(job.changed);
        setExitCode(job.exit_code);
        setPhase(job.status);
        return;
      }
      await new Promise((resolve) => window.setTimeout(resolve, 250));
    }
  }, []);

  const start = useCallback(async () => {
    setPhase("preparing");
    try {
      const runtime: RunRuntime | null = await api.runRuntime().catch(() => null);
      const snapshot = await api.runPrepare(project);
      if (!aliveRef.current) {
        void api.runFinalize(snapshot.run_id, "discard").catch(() => undefined);
        return;
      }
      runIdRef.current = snapshot.run_id;
      beforeRef.current = snapshot.files;
      const hasPackageJson = snapshot.files.some((file) => file.path === "package.json");
      const chosen = chooseRunEngine({
        entry,
        hasPackageJson,
        runtime,
        crossOriginIsolated:
          typeof window !== "undefined" && Boolean(window.crossOriginIsolated),
      });
      setEngine(chosen);
      const startedAt = performance.now();

      if (chosen === "python-native" || chosen === "bun-native") {
        setPhase("running");
        await api.runNative(snapshot.run_id, entry);
        await pollNative(snapshot.run_id);
        setDurationMs((previous) => previous || Math.round(performance.now() - startedAt));
        return;
      }

      setPhase(chosen === "pyodide" ? "loading" : "running");
      const controller = new AbortController();
      abortRef.current = controller;
      const result = await runInBrowser(chosen, snapshot.files, entry, {
        sink: pushOutput,
        onPhase: (next) => setPhase(next === "loading" ? "loading" : "running"),
        timeoutMs: (runtime?.timeout_secs ?? 30) * 1000,
        signal: controller.signal,
      });
      if (!aliveRef.current) return;
      setDurationMs(Math.round(performance.now() - startedAt));
      if (result.truncated) setTruncated(true);
      if (result.files) {
        browserChangedRef.current = changedRunFiles(snapshot.files, result.files);
        setChanged(diffRunFiles(snapshot.files, result.files));
      }
      if (result.terminated === "stopped") setPhase("stopped");
      else if (result.terminated === "timeout") setPhase("timeout");
      else if (result.exitCode === 0) setPhase("done");
      else {
        setExitCode(result.exitCode);
        setPhase("failed");
      }
    } catch (caught) {
      if (!aliveRef.current) return;
      const message =
        caught instanceof AxoApiError && caught.status === 409
          ? copy.runLocked
          : (caught as Error).message;
      setError(message);
      setPhase("failed");
      const id = runIdRef.current;
      runIdRef.current = null;
      if (id) void api.runFinalize(id, "discard").catch(() => undefined);
    }
  }, [copy.runLocked, entry, pollNative, project, pushOutput]);

  useEffect(() => {
    if (startedRef.current) return;
    startedRef.current = true;
    void start();
  }, [start]);

  useEffect(
    () => () => {
      aliveRef.current = false;
      abortRef.current?.abort();
      const id = runIdRef.current;
      runIdRef.current = null;
      // Closing the page or switching projects releases the directory lock.
      if (id) void api.runFinalize(id, "discard").catch(() => undefined);
    },
    [],
  );

  // A reload or tab close does not run React cleanup; keepalive fetch releases
  // the lock and drops the run copy instead of waiting for the stale sweep.
  useEffect(() => {
    const onPageHide = () => {
      const id = runIdRef.current;
      if (!id) return;
      runIdRef.current = null;
      void fetch(engineUrl("/api/run/finalize"), {
        method: "POST",
        keepalive: true,
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ run_id: id, action: "discard" }),
      }).catch(() => undefined);
    };
    window.addEventListener("pagehide", onPageHide);
    return () => window.removeEventListener("pagehide", onPageHide);
  }, []);

  const stop = useCallback(async () => {
    const id = runIdRef.current;
    if (!id) return;
    if (engine === "python-native" || engine === "bun-native") {
      try {
        await api.runStop(id);
      } catch (caught) {
        setError((caught as Error).message);
      }
    } else {
      abortRef.current?.abort();
    }
  }, [engine]);

  const closePanel = useCallback(async () => {
    aliveRef.current = false;
    abortRef.current?.abort();
    const id = runIdRef.current;
    runIdRef.current = null;
    if (id) {
      try {
        await api.runFinalize(id, "discard");
      } catch {
        /* the stale-lock sweep cleans a lock left by a closed panel */
      }
    }
    onClose();
  }, [onClose]);

  const save = useCallback(async () => {
    const id = runIdRef.current;
    if (!id || saving) return;
    setSaving(true);
    setError(null);
    try {
      const browserFiles =
        engine === "pyodide" || engine === "quickjs" || engine === "webcontainer"
          ? browserChangedRef.current
          : undefined;
      await api.runFinalize(id, "save", browserFiles && browserFiles.length ? browserFiles : undefined);
      runIdRef.current = null;
      setPhase("saved");
      onSaved();
    } catch (caught) {
      setError((caught as Error).message);
    } finally {
      setSaving(false);
    }
  }, [engine, onSaved, saving]);

  const busy = phase === "preparing" || phase === "loading" || phase === "running";
  const finished = !busy && phase !== "saved";
  const hasOutput = stdout.length > 0 || stderr.length > 0;
  const statusText =
    phase === "preparing"
      ? copy.runPreparing
      : phase === "loading"
        ? copy.runDownloadingPython
        : phase === "running"
          ? copy.runRunning
          : phase === "done"
            ? copy.runDone
            : phase === "timeout"
              ? copy.runTimeout
              : phase === "stopped"
                ? copy.runStopped
                : phase === "saved"
                  ? copy.runSaved
                  : `${copy.runFailed}${exitCode !== null ? ` · exit ${exitCode}` : ""}`;

  return (
    <section className="axo-run-panel" aria-live="polite" aria-label={copy.runTitle}>
      <header className="axo-run-head">
        <div className="axo-run-heading">
          <span className="axo-run-icon">
            <Terminal size={15} strokeWidth={1.9} />
          </span>
          <div>
            <strong>{copy.runTitle}</strong>
            <small>{copy.runEntry(entry)}</small>
          </div>
        </div>
        <div className="axo-run-head-right">
          {engine ? <span className="axo-run-engine">{engineLabel(engine, copy)}</span> : null}
          <button
            type="button"
            className="axo-icon-btn"
            aria-label={copy.runClose}
            disabled={saving}
            onClick={() => void closePanel()}
          >
            <X size={15} strokeWidth={1.9} />
          </button>
        </div>
      </header>

      <div className="axo-run-status" data-phase={phase}>
        <StatusIcon phase={phase} />
        <span>{statusText}</span>
        {finished && durationMs > 0 ? <small>{durationMs} ms</small> : null}
      </div>

      {hasOutput ? (
        <div className="axo-run-output-wrap">
          {stdout ? <pre className="axo-run-output">{stdout}</pre> : null}
          {stderr ? (
            <pre className="axo-run-output" data-stream="stderr">
              {stderr}
            </pre>
          ) : null}
          {truncated ? (
            <p className="axo-run-truncated">Output was cut at 1 MB.</p>
          ) : null}
        </div>
      ) : !busy && phase !== "saved" ? (
        <p className="axo-run-empty">{copy.runOutputEmpty}</p>
      ) : null}

      {error ? <p className="axo-run-error">{error}</p> : null}

      {changed.length > 0 && !busy ? (
        <div className="axo-run-changes">
          <strong>{copy.runChangedFiles}</strong>
          <ul>
            {changed.map((file) => (
              <li key={file.path} data-status={file.status}>
                <span aria-hidden="true">
                  {file.status === "added" ? "+" : file.status === "deleted" ? "−" : "~"}
                </span>
                {file.path}
              </li>
            ))}
          </ul>
        </div>
      ) : null}

      <footer className="axo-run-actions">
        {busy ? (
          <button type="button" className="axo-btn axo-btn-small axo-btn-ghost" onClick={() => void stop()}>
            <Square size={12} strokeWidth={2.2} />
            {copy.runStop}
          </button>
        ) : phase === "saved" ? (
          <button type="button" className="axo-btn axo-btn-small axo-btn-primary" onClick={onClose}>
            {copy.runClose}
          </button>
        ) : (
          <>
            {changed.length > 0 ? (
              <button
                type="button"
                className="axo-btn axo-btn-small axo-btn-primary"
                disabled={saving}
                onClick={() => void save()}
              >
                <Save size={13} strokeWidth={1.9} />
                {copy.runSave}
              </button>
            ) : null}
            <button
              type="button"
              className="axo-btn axo-btn-small axo-btn-ghost"
              disabled={saving}
              onClick={() => void closePanel()}
            >
              {changed.length > 0 ? <Trash2 size={13} strokeWidth={1.9} /> : null}
              {changed.length > 0 ? copy.runDiscard : copy.runClose}
            </button>
          </>
        )}
      </footer>
    </section>
  );
}
