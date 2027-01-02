import { readSettings, writeSettings } from "./settings";

export type Ringtone = {
  id: string;
  name: string;
  note: string;
  file: string;
  licence: "Axo" | "Apache-2.0";
  credit?: string;
};

/**
 * Every tone ships in `public/ringtones`. The four Axo tones are synthesised by
 * `scripts/make-ringtones.py`; the two AOSP tones are Apache-2.0. See
 * `public/ringtones/CREDITS.md` before adding anything else.
 */
export const RINGTONES: Ringtone[] = [
  {
    id: "marimba",
    name: "Marimba",
    note: "Arpeggio kayu yang naik, paling dekat dengan nuansa iOS.",
    file: "/ringtones/marimba.wav",
    licence: "Axo",
  },
  {
    id: "opening",
    name: "Opening",
    note: "Lonceng naik yang berhenti di akor panjang.",
    file: "/ringtones/opening.wav",
    licence: "Axo",
  },
  {
    id: "radar",
    name: "Radar",
    note: "Tiga ping sonar lembut di atas nada rendah.",
    file: "/ringtones/radar.wav",
    licence: "Axo",
  },
  {
    id: "crystal",
    name: "Kristal",
    note: "Kilau kaca yang jarang, cocok untuk ruangan sunyi.",
    file: "/ringtones/crystal.wav",
    licence: "Axo",
  },
  {
    id: "solarium",
    name: "Solarium",
    note: "Dering bawaan Android, tenang dan jelas.",
    file: "/ringtones/Solarium.ogg",
    licence: "Apache-2.0",
    credit: "AOSP",
  },
  {
    id: "freeflight",
    name: "FreeFlight",
    note: "Dering bawaan Android, lebih hidup.",
    file: "/ringtones/FreeFlight.ogg",
    licence: "Apache-2.0",
    credit: "AOSP",
  },
];

export const DEFAULT_RINGTONE = "solarium";

export function ringtoneById(id: string | undefined): Ringtone {
  return (
    RINGTONES.find((tone) => tone.id === id) ??
    RINGTONES.find((tone) => tone.id === DEFAULT_RINGTONE) ??
    RINGTONES[0]
  );
}

export function ringtoneChoice(): string {
  return ringtoneById(readSettings().ringtone).id;
}

export function saveRingtoneChoice(id: string) {
  const settings = readSettings();
  writeSettings({ ...settings, ringtone: ringtoneById(id).id });
}

type Playback = { stop: () => void };

let playing: { id: string; audio: HTMLAudioElement } | null = null;

function audioFor(tone: Ringtone, loop: boolean, volume: number) {
  const audio = new Audio(tone.file);
  audio.loop = loop;
  audio.volume = volume;
  audio.preload = "auto";
  return audio;
}

/** Loops a tone until the returned handle is stopped. Autoplay refusals are silent. */
export function startRingtone(id: string = ringtoneChoice()): Playback {
  stopRingtone();
  const tone = ringtoneById(id);
  if (typeof Audio === "undefined") return { stop: () => {} };
  const audio = audioFor(tone, true, 0.7);
  playing = { id: tone.id, audio };
  void audio.play().catch(() => {});
  return { stop: () => stopRingtone(tone.id) };
}

/** Plays one pass, for the picker in Settings and the preview dock. */
export function previewRingtone(id: string, onEnd?: () => void): Playback {
  stopRingtone();
  const tone = ringtoneById(id);
  if (typeof Audio === "undefined") return { stop: () => {} };
  const audio = audioFor(tone, false, 0.8);
  playing = { id: tone.id, audio };
  audio.addEventListener("ended", () => {
    if (playing?.audio === audio) playing = null;
    onEnd?.();
  });
  void audio.play().catch(() => onEnd?.());
  return { stop: () => stopRingtone(tone.id) };
}

export function stopRingtone(id?: string) {
  if (!playing) return;
  if (id && playing.id !== id) return;
  playing.audio.pause();
  playing.audio.currentTime = 0;
  playing = null;
}

export function playingRingtone(): string | null {
  return playing?.id ?? null;
}
