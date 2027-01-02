import { useCallback, useEffect, useReducer, useRef, useState } from "react";
import type { ModeId } from "../../shared/types";
import { AxoApiError, api } from "./api";
import { createSession, newMessage, saveMessage } from "./history";
import { resolveLanguage } from "./locale";
import { fetchNeuralSpeech } from "./neural-tts";
import { startRingtone, stopRingtone } from "./ringtones";
import { openUpgrade } from "./subscription";
import type { Settings } from "./settings";
import { appendDelta, readSSE } from "./stream";

type AxoTtsBridge = {
  speak(text: string): void;
  cancel(): void;
  isReady(): boolean;
};

declare global {
  interface Window {
    AxoTts?: AxoTtsBridge;
  }
}

function nativeTtsAvailable(): boolean {
  return typeof window !== "undefined" && typeof window.AxoTts?.speak === "function";
}

export type CallPhase = "idle" | "incoming" | "dialing" | "ringing" | "connected" | "ended";
export type CallActivity = "listening" | "thinking" | "speaking";
export type CallDirection = "outgoing" | "incoming";

export type CallState = {
  phase: CallPhase;
  direction: CallDirection;
  activity: CallActivity;
  reason: string;
  title: string;
  seconds: number;
  muted: boolean;
  captions: boolean;
  minimized: boolean;
  caption: string;
  lastReply: string;
  error: string;
};

export type CallEvent =
  | { type: "dial"; reason?: string }
  | { type: "incoming"; reason: string; title?: string }
  | { type: "ring" }
  | { type: "connect" }
  | { type: "accept" }
  | { type: "reject" }
  | { type: "remind" }
  | { type: "activity"; activity: CallActivity }
  | { type: "tick" }
  | { type: "caption"; text: string }
  | { type: "reply"; text: string }
  | { type: "error"; text: string }
  | { type: "toggleMute" }
  | { type: "toggleCaptions" }
  | { type: "minimize" }
  | { type: "restore" }
  | { type: "end" }
  | { type: "dismiss" };

export const idleCall: CallState = {
  phase: "idle",
  direction: "outgoing",
  activity: "listening",
  reason: "",
  title: "",
  seconds: 0,
  muted: false,
  captions: true,
  minimized: false,
  caption: "",
  lastReply: "",
  error: "",
};

const live: CallPhase[] = ["dialing", "ringing", "connected"];

export function reduceCall(state: CallState, event: CallEvent): CallState {
  switch (event.type) {
    case "dial":
      if (state.phase !== "idle" && state.phase !== "ended") return state;
      return { ...idleCall, phase: "dialing", direction: "outgoing", reason: event.reason ?? "" };
    case "incoming":
      if (state.phase !== "idle" && state.phase !== "ended") return state;
      return {
        ...idleCall,
        phase: "incoming",
        direction: "incoming",
        reason: event.reason,
        title: event.title ?? "",
      };
    case "ring":
      return state.phase === "dialing" ? { ...state, phase: "ringing" } : state;
    case "connect":
    case "accept":
      if (!["dialing", "ringing", "incoming"].includes(state.phase)) return state;
      return { ...state, phase: "connected", seconds: 0, activity: "listening", minimized: false };
    case "reject":
    case "remind":
      return state.phase === "incoming" ? { ...idleCall } : state;
    case "activity":
      return state.phase === "connected" ? { ...state, activity: event.activity } : state;
    case "tick":
      return state.phase === "connected" ? { ...state, seconds: state.seconds + 1 } : state;
    case "caption":
      return { ...state, caption: event.text };
    case "reply":
      return { ...state, lastReply: event.text, caption: event.text };
    case "error":
      return { ...state, error: event.text };
    case "toggleMute":
      return state.phase === "connected" ? { ...state, muted: !state.muted } : state;
    case "toggleCaptions":
      return { ...state, captions: !state.captions };
    case "minimize":
      return state.phase === "connected" ? { ...state, minimized: true } : state;
    case "restore":
      return { ...state, minimized: false };
    case "end":
      return live.includes(state.phase)
        ? { ...state, phase: "ended", activity: "listening", minimized: false, caption: "" }
        : state;
    case "dismiss":
      return state.phase === "ended" ? { ...idleCall } : state;
    default:
      return state;
  }
}

type RecognitionLike = {
  lang: string;
  interimResults: boolean;
  continuous: boolean;
  start(): void;
  stop(): void;
  abort(): void;
  onresult: ((event: { results: ArrayLike<ArrayLike<{ transcript: string }>> }) => void) | null;
  onerror: (() => void) | null;
  onend: (() => void) | null;
};

type RecognitionCtor = new () => RecognitionLike;

function recognitionCtor(): RecognitionCtor | null {
  const scope = window as unknown as {
    SpeechRecognition?: RecognitionCtor;
    webkitSpeechRecognition?: RecognitionCtor;
  };
  return scope.SpeechRecognition ?? scope.webkitSpeechRecognition ?? null;
}

export type CallController = {
  state: CallState;
  level: number;
  pulse: number;
  dictating: boolean;
  dial: () => void;
  incoming: (reason: string, title?: string) => void;
  accept: () => void;
  reject: () => void;
  remind: () => void;
  end: () => void;
  dismiss: () => void;
  minimize: () => void;
  restore: () => void;
  toggleMute: () => void;
  toggleCaptions: () => void;
  dictate: () => void;
  replay: () => void;
  ask: (text: string) => void;
};

export function useVoiceCall({ settings, mode }: { settings: Settings; mode: ModeId }): CallController {
  const [state, dispatch] = useReducer(reduceCall, idleCall);
  const [level, setLevel] = useState(0);
  const [pulse, setPulse] = useState(0);
  const [dictating, setDictating] = useState(false);
  const sessionRef = useRef<string | null>(null);
  const historyRef = useRef<Array<{ role: "user" | "assistant"; content: string }>>([]);
  const abortRef = useRef<AbortController | null>(null);
  const recognitionRef = useRef<RecognitionLike | null>(null);
  const greetedRef = useRef(false);
  const speakRef = useRef<(text: string) => void>(() => undefined);
  const stateRef = useRef(state);
  stateRef.current = state;
  const audioRef = useRef<HTMLAudioElement | null>(null);
  const audioUrlRef = useRef<string | null>(null);
  const speechAbortRef = useRef<AbortController | null>(null);

  // Stops every voice path: the neural audio, the device voice and the web
  // speech engine, so a barge-in never leaves two voices talking.
  const stopSpeech = useCallback(() => {
    speechAbortRef.current?.abort();
    speechAbortRef.current = null;
    const audio = audioRef.current;
    audioRef.current = null;
    if (audio) {
      audio.onplay = null;
      audio.onended = null;
      audio.onerror = null;
      try {
        audio.pause();
      } catch {
        /* already stopped */
      }
    }
    if (audioUrlRef.current) {
      URL.revokeObjectURL(audioUrlRef.current);
      audioUrlRef.current = null;
    }
    window.speechSynthesis?.cancel();
    window.AxoTts?.cancel();
  }, []);

  const speak = useCallback(
    (text: string) => {
      const line = text.trim();
      if (!line) return;
      dispatch({ type: "reply", text: line });
      const spoken = line.slice(0, 900);

      // Offline paths: the Android native bridge first, then the browser
      // speech engine. They run when the neural voice cannot be reached.
      const speakFallback = () => {
        if (nativeTtsAvailable()) {
          dispatch({ type: "activity", activity: "speaking" });
          try {
            window.AxoTts!.speak(spoken);
          } catch (error) {
            dispatch({ type: "activity", activity: "listening" });
          }
          return;
        }
        const synth = window.speechSynthesis;
        if (!synth) {
          dispatch({ type: "activity", activity: "listening" });
          return;
        }
        synth.cancel();
        const utterance = new SpeechSynthesisUtterance(spoken);
        utterance.lang = "id-ID";
        utterance.rate = 1.03;
        let voice = synth.getVoices().find((v) => v.lang?.toLowerCase().startsWith("id"));
        if (!voice) voice = synth.getVoices()[0];
        if (voice) utterance.voice = voice;
        utterance.onstart = () => dispatch({ type: "activity", activity: "speaking" });
        utterance.onboundary = () => setPulse((value) => value + 1);
        utterance.onend = () => {
          setPulse(0);
          dispatch({ type: "activity", activity: "listening" });
        };
        utterance.onerror = () => dispatch({ type: "activity", activity: "listening" });
        synth.speak(utterance);
      };

      // Neural voice first: the engine returns MP3 from Edge TTS so Axo
      // sounds like Gadis/Ardi/Ava instead of the flat device voice.
      const speakNeural = async (): Promise<boolean> => {
        stopSpeech();
        const controller = new AbortController();
        speechAbortRef.current = controller;
        try {
          const blob = await fetchNeuralSpeech(spoken, settings.voice, controller.signal);
          if (controller.signal.aborted) return true;
          const url = URL.createObjectURL(blob);
          audioUrlRef.current = url;
          const audio = new Audio(url);
          audioRef.current = audio;
          audio.onplay = () => dispatch({ type: "activity", activity: "speaking" });
          audio.onended = () => {
            if (audioRef.current !== audio) return;
            audioRef.current = null;
            if (audioUrlRef.current === url) {
              URL.revokeObjectURL(url);
              audioUrlRef.current = null;
            }
            setPulse(0);
            dispatch({ type: "activity", activity: "listening" });
          };
          audio.onerror = () => {
            if (audioRef.current === audio) {
              audioRef.current = null;
              dispatch({ type: "activity", activity: "listening" });
            }
          };
          await audio.play();
          dispatch({ type: "activity", activity: "speaking" });
          return true;
        } catch {
          return controller.signal.aborted;
        }
      };

      void speakNeural().then((handled) => {
        if (!handled) speakFallback();
      });
    },
    [settings.voice, stopSpeech],
  );

  speakRef.current = speak;

  // Listen for native Android TTS start/end events so the call UI reflects
  // speaking state when running inside the Android WebView.
  useEffect(() => {
    const onStart = () => dispatch({ type: "activity", activity: "speaking" });
    const onEnd = () => {
      setPulse(0);
      dispatch({ type: "activity", activity: "listening" });
    };
    window.addEventListener("axo-tts-start", onStart);
    window.addEventListener("axo-tts-end", onEnd);
    return () => {
      window.removeEventListener("axo-tts-start", onStart);
      window.removeEventListener("axo-tts-end", onEnd);
    };
  }, []);

  const ask = useCallback(
    async (text: string) => {
      const value = text.trim();
      if (!value) return;
      dispatch({ type: "caption", text: value });
      // Barge-in: the person speaking cuts Axo off mid-sentence.
      if (settings.bargeIn) {
        stopSpeech();
        setPulse(0);
      }
      dispatch({ type: "activity", activity: "thinking" });
      abortRef.current?.abort();
      const controller = new AbortController();
      abortRef.current = controller;
      try {
        if (!sessionRef.current) {
          const session = await createSession(mode, "Voice call");
          sessionRef.current = session.id;
        }
        const sessionId = sessionRef.current;
        void saveMessage(newMessage(sessionId, "user", mode, value));
        const turns: Array<{ role: "user" | "assistant"; content: string }> = [
          ...historyRef.current,
          { role: "user", content: value },
        ];
        historyRef.current = turns.slice(-12);
        const response = await api.openChat(
          {
            session_id: sessionId,
            mode,
            execution: settings.execution,
            strategy: settings.strategy,
            messages: historyRef.current,
          },
          controller.signal,
        );
        if (!response.ok) throw new Error(`Mesin AXO AGENT menolak permintaan (${response.status}).`);
        let content = "";
        for await (const event of readSSE(response, controller.signal)) {
          if (!event.data || event.data === "[DONE]") continue;
          let payload: {
            text?: string;
            error?: { message?: string };
            choices?: Array<{ delta?: { content?: string } }>;
          };
          try {
            payload = JSON.parse(event.data);
          } catch {
            continue;
          }
          if (event.event === "error" || payload.error?.message) {
            throw new Error(payload.error?.message ?? "Axo menghentikan jawaban.");
          }
          const delta = payload.text ?? payload.choices?.[0]?.delta?.content;
          if (delta) content = appendDelta(content, delta);
          if (event.event === "done") break;
        }
        const reply = content.trim();
        if (!reply) throw new Error("Axo tidak mengirim jawaban.");
        const withReply: Array<{ role: "user" | "assistant"; content: string }> = [
          ...historyRef.current,
          { role: "assistant", content: reply },
        ];
        historyRef.current = withReply.slice(-12);
        void saveMessage(newMessage(sessionId, "assistant", mode, reply));
        speakRef.current(reply);
      } catch (error) {
        if (controller.signal.aborted) return;
        const message = error instanceof Error ? error.message : "Axo tidak bisa dihubungi.";
        dispatch({ type: "error", text: message });
        dispatch({ type: "activity", activity: "listening" });
      }
    },
    [mode, settings.execution, settings.strategy, settings.bargeIn, stopSpeech],
  );

  const dictate = useCallback(() => {
    const existing = recognitionRef.current;
    if (existing) {
      existing.stop();
      return;
    }
    const Recognition = recognitionCtor();
    if (!Recognition) {
      dispatch({ type: "error", text: "Dikte suara tidak tersedia di perangkat ini. Gunakan Ketik." });
      return;
    }
    if (settings.bargeIn && stateRef.current.activity === "speaking") {
      stopSpeech();
      setPulse(0);
      dispatch({ type: "activity", activity: "listening" });
    }
    const recognition = new Recognition();
    recognition.lang = settings.language === "en" ? "en-US" : "id-ID";
    recognition.interimResults = false;
    recognition.continuous = false;
    recognition.onresult = (event) => {
      const transcript = Array.from({ length: event.results.length }, (_, index) => event.results[index])
        .map((result) => result[0]?.transcript ?? "")
        .join(" ")
        .trim();
      if (transcript) void ask(transcript);
    };
    recognition.onerror = () => {
      dispatch({ type: "error", text: "Suara tidak tertangkap. Coba lagi atau pakai Ketik." });
    };
    recognition.onend = () => {
      recognitionRef.current = null;
      setDictating(false);
    };
    recognitionRef.current = recognition;
    setDictating(true);
    try {
      recognition.start();
    } catch {
      recognitionRef.current = null;
      setDictating(false);
    }
  }, [ask, settings.bargeIn, settings.language, stopSpeech]);

  // Dialling reaches the ringing stage after a short, believable pause.
  useEffect(() => {
    if (state.phase !== "dialing") return;
    void api.voiceStatus(settings.pipecatUrl || undefined).catch(() => undefined);
    const timer = window.setTimeout(() => dispatch({ type: "ring" }), 1500);
    return () => window.clearTimeout(timer);
  }, [state.phase, settings.pipecatUrl]);

  useEffect(() => {
    if (state.phase !== "ringing") return;
    const timer = window.setTimeout(() => dispatch({ type: "connect" }), 1700);
    return () => window.clearTimeout(timer);
  }, [state.phase]);

  useEffect(() => {
    if (state.phase !== "connected") return;
    const timer = window.setInterval(() => dispatch({ type: "tick" }), 1000);
    return () => window.clearInterval(timer);
  }, [state.phase]);

  // Every call opens with a real line from the engine: it reads what Axo
  // remembers and the call reason, and avoids openers it used recently. An
  // incoming call opens after the person answers. If the model cannot write
  // it, the call still connects and shows the failure honestly.
  useEffect(() => {
    if (state.phase !== "connected") {
      greetedRef.current = false;
      return;
    }
    if (greetedRef.current) return;
    greetedRef.current = true;
    let cancelled = false;
    const timer = window.setTimeout(() => {
      dispatch({ type: "activity", activity: "thinking" });
      void api
        .voiceOpening({
          direction: state.direction,
          reason: state.reason,
          title: state.title,
          language: resolveLanguage(settings.language),
        })
        .then((result) => {
          if (cancelled) return;
          speakRef.current(result.opening);
        })
        .catch((caught: unknown) => {
          if (cancelled) return;
          const detail = caught instanceof Error ? caught.message : "unknown error";
          dispatch({
            type: "error",
            text: `Pembuka panggilan gagal dibuat oleh mesin Axo (${detail}). Bicara atau ketik untuk memulai.`,
          });
          dispatch({ type: "activity", activity: "listening" });
        });
    }, 320);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [state.phase, state.direction, state.reason, state.title, settings.language]);

  useEffect(() => {
    if (state.phase !== "ended") return;
    const timer = window.setTimeout(() => dispatch({ type: "dismiss" }), 2400);
    return () => window.clearTimeout(timer);
  }, [state.phase]);

  // An incoming call rings and buzzes like a phone on the desk.
  useEffect(() => {
    if (state.phase !== "incoming") return;
    const ring = startRingtone(settings.ringtone);
    const buzz = () => navigator.vibrate?.([0, 420, 240, 420]);
    buzz();
    const timer = window.setInterval(buzz, 2800);
    return () => {
      window.clearInterval(timer);
      navigator.vibrate?.(0);
      ring.stop();
      stopRingtone();
    };
  }, [state.phase, settings.ringtone]);

  // The ring around the mascot follows the microphone, so the person can see
  // that Axo hears them. Without a microphone the UI keeps its idle breathing.
  useEffect(() => {
    if (state.phase !== "connected" || state.muted) {
      setLevel(0);
      return;
    }
    let cancelled = false;
    let frame = 0;
    let stream: MediaStream | null = null;
    let context: AudioContext | null = null;
    const start = async () => {
      try {
        stream = await navigator.mediaDevices.getUserMedia({ audio: true });
        if (cancelled) return;
        context = new AudioContext();
        const analyser = context.createAnalyser();
        analyser.fftSize = 512;
        context.createMediaStreamSource(stream).connect(analyser);
        const data = new Uint8Array(analyser.frequencyBinCount);
        const tick = () => {
          analyser.getByteTimeDomainData(data);
          let sum = 0;
          for (const sample of data) {
            const value = (sample - 128) / 128;
            sum += value * value;
          }
          setLevel(Math.min(1, Math.sqrt(sum / data.length) * 4.5));
          frame = requestAnimationFrame(tick);
        };
        tick();
      } catch {
        setLevel(0);
      }
    };
    void start();
    return () => {
      cancelled = true;
      cancelAnimationFrame(frame);
      stream?.getTracks().forEach((track) => track.stop());
      void context?.close().catch(() => undefined);
      setLevel(0);
    };
  }, [state.phase, state.muted]);

  // Leaving a call stops every side effect it owns.
  useEffect(() => {
    if (state.phase === "connected" || state.phase === "dialing" || state.phase === "ringing") return;
    stopSpeech();
    abortRef.current?.abort();
    recognitionRef.current?.abort();
    recognitionRef.current = null;
    setDictating(false);
    setPulse(0);
  }, [state.phase, stopSpeech]);

  const actions = {
    dial: () => {
      // Free installs get three calls a day; the engine answers 402 once they
      // are gone, and the plan card is one tap away.
      void api
        .voiceSession()
        .then(() => dispatch({ type: "dial" }))
        .catch((caught: unknown) => {
          if (caught instanceof AxoApiError && caught.status === 402) {
            openUpgrade("voice-quota");
            return;
          }
          dispatch({ type: "dial" });
        });
    },
    incoming: (reason: string, title?: string) => dispatch({ type: "incoming", reason, title }),
    accept: () => dispatch({ type: "accept" }),
    reject: () => dispatch({ type: "reject" }),
    remind: () => dispatch({ type: "remind" }),
    end: () => dispatch({ type: "end" }),
    dismiss: () => dispatch({ type: "dismiss" }),
    minimize: () => dispatch({ type: "minimize" }),
    restore: () => dispatch({ type: "restore" }),
    toggleMute: () => dispatch({ type: "toggleMute" }),
    toggleCaptions: () => dispatch({ type: "toggleCaptions" }),
    replay: () => speakRef.current(stateRef.current.lastReply),
    ask: (text: string) => void ask(text),
  };

  return { state, level, pulse, dictating, dictate, ...actions };
}
