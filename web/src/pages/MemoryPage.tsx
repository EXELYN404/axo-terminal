import { useCallback, useEffect, useState } from "react";
import { api, type MemoryFile } from "../lib/api";

type Target = "memory" | "user";

const LABELS: Record<Target, { title: string; file: string; blurb: string }> = {
  memory: {
    title: "Memori agen",
    file: "MEMORY.md",
    blurb: "Fakta yang dibawa agen ke setiap percakapan, lewat tool memory.",
  },
  user: {
    title: "Profil pengguna",
    file: "USER.md",
    blurb: "Siapa kamu, cara kerja, dan preferensi yang dibaca system prompt.",
  },
};

/** The two persistent memory files, opened for reading and editing. */
export function MemoryPage() {
  const [target, setTarget] = useState<Target>("memory");
  const [file, setFile] = useState<MemoryFile | null>(null);
  const [draft, setDraft] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const load = useCallback(async (which: Target) => {
    setBusy(true);
    setError(null);
    try {
      const data = await api.memoryFile(which);
      setFile(data);
      setDraft(data.content);
    } catch (err) {
      setError((err as Error).message);
    } finally {
      setBusy(false);
    }
  }, []);

  useEffect(() => {
    void load(target);
  }, [load, target]);

  async function save() {
    setBusy(true);
    setNotice(null);
    try {
      await api.saveMemoryFile(target, draft);
      setNotice(`${LABELS[target].file} tersimpan`);
      await load(target);
    } catch (err) {
      setError((err as Error).message);
    } finally {
      setBusy(false);
    }
  }

  const bytes = new Blob([draft]).size;
  const over = file ? bytes > file.limit : false;

  return (
    <div className="axo-page hx-page">
      <header className="axo-page-head">
        <h1>Memory &amp; Identity</h1>
        <p className="axo-muted">{LABELS[target].blurb}</p>
      </header>

      <div className="hx-chip-row">
        {(Object.keys(LABELS) as Target[]).map((key) => (
          <button
            key={key}
            type="button"
            className={`hx-chip${target === key ? " on" : ""}`}
            onClick={() => setTarget(key)}
          >
            {LABELS[key].file}
          </button>
        ))}
      </div>

      {error ? <p className="hx-error">{error}</p> : null}
      {notice ? <p className="hx-hint">{notice}</p> : null}

      <div className="hx-form">
        <div className="hx-actions" style={{ justifyContent: "space-between" }}>
          <strong>{LABELS[target].title}</strong>
          <span className={`hx-badge${over ? " bad" : ""}`}>
            {bytes} / {file?.limit ?? 0} B
          </span>
        </div>
        <textarea
          className="hx-textarea"
          value={draft}
          spellCheck={false}
          placeholder={target === "memory" ? "- fakta penting tentang proyek" : "- nama, bahasa, preferensi"}
          onChange={(event) => setDraft(event.target.value)}
        />
        <div className="hx-actions">
          <button className="hx-btn primary" disabled={busy} onClick={() => void save()}>
            Simpan
          </button>
          <button className="hx-btn" disabled={busy} onClick={() => void load(target)}>
            Muat ulang
          </button>
          <span className="hx-hint">{file?.path}</span>
        </div>
      </div>
    </div>
  );
}
