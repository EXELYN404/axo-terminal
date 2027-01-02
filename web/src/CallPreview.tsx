import { Play, Square } from "lucide-react";
import { useEffect, useState } from "react";
import { CallOverlay } from "./components/VoiceCall";
import {
  RINGTONES,
  previewRingtone,
  ringtoneChoice,
  saveRingtoneChoice,
  startRingtone,
  stopRingtone,
} from "./lib/ringtones";
import {
  idleCall,
  reduceCall,
  type CallController,
  type CallState,
} from "./lib/voice-call";

const SAMPLE_REPLY =
  "Ini contoh balasan untuk pratinjau antarmuka: saya bisa meringkas agenda, membuat dokumen, atau memeriksa berkas.";

const PHASES: Array<{ key: string; label: string; build: () => CallState }> = [
  {
    key: "memanggil",
    label: "Memanggil",
    build: () => reduceCall({ ...idleCall }, { type: "dial" }),
  },
  {
    key: "berdering",
    label: "Berdering",
    build: () =>
      reduceCall(reduceCall({ ...idleCall }, { type: "dial" }), { type: "ring" }),
  },
  {
    key: "terhubung",
    label: "Terhubung",
    build: () => reduceCall({ ...idleCall, phase: "connected", seconds: 12 }, { type: "activity", activity: "listening" }),
  },
  {
    key: "bicara",
    label: "AXO AGENT bicara",
    build: () => reduceCall({ ...idleCall, phase: "connected", seconds: 24 }, { type: "activity", activity: "speaking" }),
  },
  {
    key: "berpikir",
    label: "AXO AGENT berpikir",
    build: () => reduceCall({ ...idleCall, phase: "connected", seconds: 31 }, { type: "activity", activity: "thinking" }),
  },
  {
    key: "masuk",
    label: "Panggilan masuk",
    build: () =>
      reduceCall(
        { ...idleCall },
        { type: "incoming", reason: "Pengingat Jadwal", title: "Rapat desain 14.00" },
      ),
  },
  {
    key: "kecil",
    label: "Kecilkan",
    build: () => ({ ...idleCall, phase: "connected", seconds: 48, minimized: true }),
  },
  {
    key: "berakhir",
    label: "Berakhir",
    build: () => ({ ...idleCall, phase: "ended", seconds: 95 }),
  },
];

function queryValue(key: string) {
  const query = window.location.hash.split("?")[1] ?? "";
  return new URLSearchParams(query).get(key);
}

function initialPhase(): CallState {
  const wanted = queryValue("state");
  const phase = PHASES.find((entry) => entry.key === wanted) ?? PHASES[2];
  return phase.build();
}

export function CallPreview() {
  const [state, setState] = useState<CallState>(initialPhase);
  const [level, setLevel] = useState(0.2);
  const [open, setOpen] = useState(() => queryValue("dock") !== "0");
  const [theme, setTheme] = useState<"dark" | "light">(() =>
    queryValue("theme") === "light" ? "light" : "dark",
  );
  const [tone, setTone] = useState(ringtoneChoice);
  const [audition, setAudition] = useState<string | null>(null);

  // The incoming screen rings with the chosen tone, exactly like the app does.
  useEffect(() => {
    if (state.phase !== "incoming") return;
    const ring = startRingtone(tone);
    return () => ring.stop();
  }, [state.phase, tone]);

  const auditionTone = (id: string) => {
    if (audition === id) {
      stopRingtone();
      setAudition(null);
      return;
    }
    setAudition(id);
    previewRingtone(id, () => setAudition(null));
  };

  const chooseTone = (id: string) => {
    saveRingtoneChoice(id);
    setTone(id);
  };

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
  }, [theme]);

  // The preview keeps the call timer running so the clock can be judged too.
  useEffect(() => {
    if (state.phase !== "connected") return;
    const timer = window.setInterval(() => patch({ type: "tick" }), 1000);
    return () => window.clearInterval(timer);
  }, [state.phase]);

  // A calm, breathing level so the listening rings can be judged without a mic.
  useEffect(() => {
    let frame = 0;
    const started = performance.now();
    const tick = (now: number) => {
      const t = (now - started) / 1000;
      setLevel(0.24 + Math.abs(Math.sin(t * 1.4)) * 0.42);
      frame = requestAnimationFrame(tick);
    };
    frame = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(frame);
  }, []);

  const patch = (event: Parameters<typeof reduceCall>[1]) =>
    setState((current) => reduceCall(current, event));

  const controller: CallController = {
    state,
    level,
    pulse: 0,
    dictating: false,
    dial: () => patch({ type: "dial" }),
    incoming: (reason, title) => patch({ type: "incoming", reason, title }),
    accept: () => patch({ type: "accept" }),
    reject: () => patch({ type: "reject" }),
    remind: () => patch({ type: "remind" }),
    end: () => patch({ type: "end" }),
    dismiss: () => patch({ type: "dismiss" }),
    minimize: () => patch({ type: "minimize" }),
    restore: () => patch({ type: "restore" }),
    toggleMute: () => patch({ type: "toggleMute" }),
    toggleCaptions: () => patch({ type: "toggleCaptions" }),
    dictate: () => patch({ type: "error", text: "Pratinjau: dikte suara hanya aktif di aplikasi." }),
    replay: () => patch({ type: "reply", text: SAMPLE_REPLY }),
    ask: (text) => {
      patch({ type: "caption", text: `Kamu: ${text}` });
      patch({ type: "activity", activity: "thinking" });
      window.setTimeout(() => patch({ type: "reply", text: SAMPLE_REPLY }), 900);
    },
  };

  return (
    <div className="call-preview">
      <CallOverlay call={controller} />
      <div className={`call-preview-dock${open ? " open" : ""}`}>
        {open ? (
          <>
            <div className="call-preview-head">
              <strong>Pratinjau panggilan</strong>
              <span className="call-preview-state">
                {state.phase} · {state.activity}
                {state.minimized ? " · minimized" : ""}
              </span>
              <button
                type="button"
                className="call-preview-chip"
                onClick={() => setTheme(theme === "dark" ? "light" : "dark")}
              >
                {theme === "dark" ? "Terang" : "Gelap"}
              </button>
              <button type="button" className="call-preview-chip" onClick={() => setOpen(false)}>
                Tutup
              </button>
            </div>
            <div className="call-preview-tones">
              <span className="call-preview-tone-title">Nada dering</span>
              {RINGTONES.map((entry) => (
                <div
                  key={entry.id}
                  className={`call-preview-tone${tone === entry.id ? " on" : ""}`}
                >
                  <button
                    type="button"
                    className="call-preview-tone-play"
                    onClick={() => auditionTone(entry.id)}
                    aria-label={`Dengarkan ${entry.name}`}
                  >
                    {audition === entry.id ? <Square size={12} /> : <Play size={13} />}
                  </button>
                  <span className="call-preview-tone-name">
                    {entry.name}
                    <em>{entry.note}</em>
                  </span>
                  <span className="call-preview-tone-lic">
                    {entry.credit ? `${entry.credit} · ${entry.licence}` : entry.licence}
                  </span>
                  <button
                    type="button"
                    className="call-preview-chip"
                    onClick={() => chooseTone(entry.id)}
                    aria-pressed={tone === entry.id}
                  >
                    {tone === entry.id ? "Dipakai" : "Pakai"}
                  </button>
                </div>
              ))}
            </div>
            <div className="call-preview-grid">
              {PHASES.map((phase) => (
                <button
                  key={phase.key}
                  type="button"
                  className="call-preview-chip"
                  onClick={() => setState(phase.build())}
                >
                  {phase.label}
                </button>
              ))}
            </div>
          </>
        ) : (
          <button type="button" className="call-preview-fab" onClick={() => setOpen(true)}>
            Pratinjau
          </button>
        )}
      </div>
    </div>
  );
}

/** Rendered instead of the app when the dev server is opened on #call-preview. */
export function isCallPreview() {
  if (!import.meta.env.DEV) return false;
  return window.location.hash.replace("#", "").split("?")[0] === "call-preview";
}
