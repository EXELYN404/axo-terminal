import { useRef, useState } from "react";
import { Check, Pause, Play } from "lucide-react";
import { RINGTONES, ringtoneChoice, saveRingtoneChoice } from "./lib/ringtones";

/** Dev-only page at `#tone-preview` for auditioning every ringtone. */
export function RingtonePreview() {
  const [chosen, setChosen] = useState(ringtoneChoice);
  const [playing, setPlaying] = useState<string | null>(null);
  const players = useRef(new Map<string, HTMLAudioElement>());

  const choose = (id: string) => {
    saveRingtoneChoice(id);
    setChosen(id);
  };

  // One row plays at a time; the round button drives that row's own player so
  // the native scrub bar always shows what is sounding.
  const toggle = (id: string) => {
    const audio = players.current.get(id);
    if (!audio) return;
    for (const [otherId, other] of players.current) {
      if (otherId !== id) {
        other.pause();
        other.currentTime = 0;
      }
    }
    if (playing === id) {
      audio.pause();
      audio.currentTime = 0;
      setPlaying(null);
      return;
    }
    audio.currentTime = 0;
    void audio.play().catch(() => setPlaying(null));
    setPlaying(id);
  };

  return (
    <div className="tone-preview">
      <header className="tone-preview-head">
        <span className="tone-preview-eyebrow">Axo · Exelyn Research</span>
        <h1>Nada dering</h1>
        <p>
          Tekan tombol putar di tiap nada untuk mendengarnya, lalu “Pakai” untuk memilih nada
          panggilan masuk.
        </p>
        <div className="tone-preview-links">
          <a href="#call-preview">Lihat layar panggilan →</a>
          <a href="#chat">Buka aplikasi →</a>
        </div>
      </header>
      <ul className="tone-preview-list">
        {RINGTONES.map((tone) => (
          <li key={tone.id} className={chosen === tone.id ? "on" : ""}>
            <div className="tone-preview-row">
              <button
                type="button"
                className="tone-preview-play"
                onClick={() => toggle(tone.id)}
                aria-label={`${playing === tone.id ? "Hentikan" : "Dengarkan"} ${tone.name}`}
              >
                {playing === tone.id ? <Pause size={15} /> : <Play size={16} />}
              </button>
              <div className="tone-preview-name">
                <strong>{tone.name}</strong>
                <span>{tone.note}</span>
              </div>
              <span className="tone-preview-lic">
                {tone.credit ? `${tone.credit} · ${tone.licence}` : tone.licence}
              </span>
              <button
                type="button"
                className="tone-preview-choose"
                onClick={() => choose(tone.id)}
                aria-pressed={chosen === tone.id}
              >
                {chosen === tone.id ? <Check size={13} /> : null}
                {chosen === tone.id ? "Dipakai" : "Pakai"}
              </button>
            </div>
            <audio
              ref={(node) => {
                if (node) players.current.set(tone.id, node);
                else players.current.delete(tone.id);
              }}
              controls
              preload="metadata"
              src={tone.file}
              onPlay={() => {
                for (const [id, audio] of players.current) {
                  if (id !== tone.id) {
                    audio.pause();
                    audio.currentTime = 0;
                  }
                }
                setPlaying(tone.id);
              }}
              onPause={() => setPlaying((current) => (current === tone.id ? null : current))}
              onEnded={() => setPlaying(null)}
            />
          </li>
        ))}
      </ul>
    </div>
  );
}

export function isTonePreview() {
  if (!import.meta.env.DEV) return false;
  return window.location.hash.replace("#", "").split("?")[0] === "tone-preview";
}
