import {
  AudioLines,
  Captions,
  Check,
  ChevronDown,
  Clock,
  Keyboard,
  MessageSquare,
  Mic,
  MicOff,
  Phone,
  RotateCcw,
  Send,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import type { CallActivity, CallController, CallState } from "../lib/voice-call";
import { CompanionAvatar } from "./Mascot";

export function formatDuration(seconds: number) {
  const minutes = Math.floor(seconds / 60);
  const rest = seconds % 60;
  return `${String(minutes).padStart(2, "0")}:${String(rest).padStart(2, "0")}`;
}

const ACTIVITY_LABEL: Record<CallActivity, string> = {
  listening: "Mendengarkan",
  thinking: "AXO AGENT sedang berpikir",
  speaking: "AXO AGENT berbicara",
};

function statusLine(state: CallState) {
  if (state.phase === "dialing") return "Memanggil…";
  if (state.phase === "ringing") return "Menyambungkan…";
  return formatDuration(state.seconds);
}

function CallAvatar({ state, level }: { state: CallState; level: number }) {
  const ringing = state.phase === "dialing" || state.phase === "ringing";
  return (
    <div
      className={`call-avatar${ringing ? " ringing" : ""}`}
      style={{ ["--level" as string]: String(level) }}
    >
      <span className="call-ring" aria-hidden="true" />
      <span className="call-ring" aria-hidden="true" />
      <span className="call-ring" aria-hidden="true" />
      <span className="call-mic-ring" aria-hidden="true" />
      <span className="call-aura" aria-hidden="true" />
      <span className="call-avatar-disc">
        <CompanionAvatar alive />
      </span>
    </div>
  );
}

function CallWave({ state, level }: { state: CallState; level: number }) {
  const speaking = state.activity === "speaking";
  const listening = state.phase === "connected" && state.activity === "listening";
  return (
    <div
      className={`call-wave${speaking ? " on" : ""}${listening ? " listening" : ""}`}
      style={{ ["--level" as string]: String(level) }}
      aria-hidden="true"
    >
      {[0, 1, 2, 3, 4].map((index) => (
        <span key={index} />
      ))}
    </div>
  );
}

function TypingPanel({ call, onClose }: { call: CallController; onClose: () => void }) {
  const [draft, setDraft] = useState("");
  const input = useRef<HTMLInputElement | null>(null);
  useEffect(() => {
    input.current?.focus();
  }, []);
  return (
    <form
      className="call-type"
      onSubmit={(event) => {
        event.preventDefault();
        const text = draft.trim();
        if (!text) return;
        call.ask(text);
        setDraft("");
        onClose();
      }}
    >
      <input
        ref={input}
        value={draft}
        onChange={(event) => setDraft(event.target.value)}
        placeholder="Ketik untuk AXO AGENT…"
        aria-label="Ketik pesan untuk AXO AGENT"
        enterKeyHint="send"
      />
      <button type="submit" aria-label="Kirim">
        <Send size={18} strokeWidth={2} />
      </button>
    </form>
  );
}

function ActiveCall({ call }: { call: CallController }) {
  const { state } = call;
  const [typing, setTyping] = useState(false);
  const live = state.phase === "connected";
  const ringing = state.phase === "dialing" || state.phase === "ringing";
  return (
    <div
      className={`call${ringing ? " ringing" : ""}${state.activity === "speaking" && live ? " is-speaking" : ""}${
        state.activity === "thinking" && live ? " is-thinking" : ""
      }${state.activity === "listening" && live ? " is-listening" : ""}`}
      role="dialog"
      aria-modal="true"
      aria-label="Panggilan suara dengan AXO AGENT"
    >
      <div className="call-top">
        <button
          type="button"
          className="call-hide"
          onClick={call.minimize}
          aria-label="Sembunyikan panggilan"
        >
          <ChevronDown size={20} strokeWidth={2.2} />
        </button>
      </div>

      <div className="call-stage">
        <CallAvatar state={state} level={call.level} />
        <h1 className="call-name">Axo</h1>
        <p className="call-status">{statusLine(state)}</p>
        {live ? <p className="call-activity">{ACTIVITY_LABEL[state.activity]}</p> : null}
        {live ? <CallWave state={state} level={call.level} /> : null}
        {state.captions && state.caption ? <p className="call-caption">{state.caption}</p> : null}
        {state.error ? <p className="call-error">{state.error}</p> : null}
        {typing ? <TypingPanel call={call} onClose={() => setTyping(false)} /> : null}
      </div>

      {live ? (
        <div className="call-controls">
          <button
            type="button"
            className="call-ctrl"
            aria-pressed={state.muted}
            onClick={call.toggleMute}
          >
            <span className="call-ctrl-circle">
              {state.muted ? (
                <MicOff size={24} strokeWidth={1.9} />
              ) : (
                <Mic size={24} strokeWidth={1.9} />
              )}
            </span>
            {state.muted ? "Bisu" : "Bicara"}
          </button>
          <button
            type="button"
            className="call-ctrl"
            onClick={call.dictate}
            aria-pressed={call.dictating}
          >
            <span className="call-ctrl-circle">
              <AudioLines size={24} strokeWidth={1.9} />
            </span>
            {call.dictating ? "Merekam…" : "Dikte"}
          </button>
          <button type="button" className="call-ctrl" onClick={() => setTyping((value) => !value)}>
            <span className="call-ctrl-circle">
              <Keyboard size={24} strokeWidth={1.9} />
            </span>
            Ketik
          </button>
          <button
            type="button"
            className="call-ctrl"
            aria-pressed={state.captions}
            onClick={call.toggleCaptions}
          >
            <span className="call-ctrl-circle">
              <Captions size={24} strokeWidth={1.9} />
            </span>
            Teks
          </button>
          <button type="button" className="call-ctrl" onClick={call.replay} disabled={!state.lastReply}>
            <span className="call-ctrl-circle">
              <RotateCcw size={23} strokeWidth={1.9} />
            </span>
            Ulangi
          </button>
          <button type="button" className="call-ctrl" onClick={call.minimize}>
            <span className="call-ctrl-circle">
              <ChevronDown size={24} strokeWidth={1.9} />
            </span>
            Kecilkan
          </button>
        </div>
      ) : null}

      <div className="call-end-row">
        <button
          type="button"
          className="call-end"
          onClick={call.end}
          aria-label={live ? "Akhiri panggilan" : "Batalkan panggilan"}
        >
          <Phone size={26} strokeWidth={2} className="call-handset-down" />
        </button>
      </div>
    </div>
  );
}

function IncomingCall({ call, onMessage }: { call: CallController; onMessage?: () => void }) {
  const { state } = call;
  return (
    <div
      className="call ringing call-incoming"
      role="dialog"
      aria-modal="true"
      aria-label="Panggilan masuk dari Axo"
    >
      <div className="call-stage">
        <p className="call-eyebrow">Panggilan masuk</p>
        <CallAvatar state={state} level={0} />
        <h1 className="call-name">Axo</h1>
        <p className="call-status">{state.reason || "Panggilan dari Axo"}</p>
        {state.title ? <p className="call-reason">{state.title}</p> : null}
      </div>
      <div className="call-incoming-actions">
        <div className="call-incoming-minor">
          <button type="button" className="call-minor" onClick={call.remind}>
            <Clock size={15} strokeWidth={2} />
            Ingatkan 5m
          </button>
          <button
            type="button"
            className="call-minor"
            onClick={() => {
              onMessage?.();
              call.reject();
            }}
          >
            <MessageSquare size={15} strokeWidth={2} />
            Pesan
          </button>
        </div>
        <div className="call-incoming-main">
          <button type="button" className="call-answer decline" onClick={call.reject}>
            <span className="call-answer-circle">
              <Phone size={26} strokeWidth={2} className="call-handset-down" />
            </span>
            Tolak
          </button>
          <button type="button" className="call-answer accept" onClick={call.accept}>
            <span className="call-answer-circle">
              <Phone size={26} strokeWidth={2} />
            </span>
            Terima
          </button>
        </div>
      </div>
    </div>
  );
}

function CallEnded({ call }: { call: CallController }) {
  const { state } = call;
  return (
    <div className="call call-ended" role="dialog" aria-modal="true" aria-label="Panggilan berakhir">
      <div className="call-stage">
        <span className="call-ended-badge">
          <Check size={38} strokeWidth={2.2} />
        </span>
        <h1 className="call-name">Panggilan berakhir</h1>
        <p className="call-status">{formatDuration(state.seconds)}</p>
      </div>
      <button type="button" className="call-done" onClick={call.dismiss}>
        Selesai
      </button>
    </div>
  );
}

function CallPill({ call }: { call: CallController }) {
  return (
    <button
      type="button"
      className="call-pill"
      onClick={call.restore}
      aria-label="Kembali ke panggilan"
    >
      <span className="call-pill-disc">
        <CompanionAvatar alive />
      </span>
      <span className="call-pill-text">Axo</span>
      <span className="call-pill-timer">{formatDuration(call.state.seconds)}</span>
      <span className="call-pill-dot" aria-hidden="true" />
    </button>
  );
}

/** One overlay for every call state: incoming, dialling, in call, minimised, ended. */
export function CallOverlay({ call, onMessage }: { call: CallController; onMessage?: () => void }) {
  const { state } = call;
  if (state.phase === "idle") return null;
  if (state.phase === "incoming") return <IncomingCall call={call} onMessage={onMessage} />;
  if (state.phase === "ended") return <CallEnded call={call} />;
  if (state.minimized) return <CallPill call={call} />;
  return <ActiveCall call={call} />;
}
