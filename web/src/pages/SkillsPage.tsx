import { useCallback, useEffect, useState } from "react";
import { api, type SkillInfo } from "../lib/api";

/**
 * Skills Hub: the same SKILL.md files under AXO_HOME/skills that the
 * `skills_list` and `skill_view` tools read, opened for editing here.
 */
export function SkillsPage() {
  const [skills, setSkills] = useState<SkillInfo[]>([]);
  const [dir, setDir] = useState("");
  const [active, setActive] = useState<string | null>(null);
  const [draft, setDraft] = useState("");
  const [newName, setNewName] = useState("");
  const [installUrl, setInstallUrl] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      const data = await api.skillsList();
      setSkills(data.skills);
      setDir(data.dir);
      setError(null);
    } catch (err) {
      setError((err as Error).message);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const open = useCallback(async (name: string) => {
    setBusy(true);
    setError(null);
    try {
      const data = await api.skill(name);
      setActive(name);
      setDraft(data.content);
    } catch (err) {
      setError((err as Error).message);
    } finally {
      setBusy(false);
    }
  }, []);

  async function save() {
    if (!active) return;
    setBusy(true);
    try {
      await api.saveSkill(active, draft);
      setNotice(`Saved ${active}/SKILL.md`);
      await load();
    } catch (err) {
      setError((err as Error).message);
    } finally {
      setBusy(false);
    }
  }

  async function create() {
    const name = newName.trim();
    if (!name) return;
    setBusy(true);
    try {
      const created = await api.createSkill(name);
      setNewName("");
      await load();
      await open(created.name);
    } catch (err) {
      setError((err as Error).message);
    } finally {
      setBusy(false);
    }
  }

  async function install() {
    const url = installUrl.trim();
    if (!url) return;
    setBusy(true);
    setNotice(null);
    try {
      const installed = await api.installSkill(url);
      setInstallUrl("");
      setNotice(`Installed ${installed.name} (${installed.bytes} bytes)`);
      await load();
      await open(installed.name);
    } catch (err) {
      setError((err as Error).message);
    } finally {
      setBusy(false);
    }
  }

  async function remove(name: string) {
    setBusy(true);
    try {
      await api.deleteSkill(name);
      if (active === name) {
        setActive(null);
        setDraft("");
      }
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
        <h1>Skills Hub</h1>
        <p className="axo-muted">
          {skills.length} skill · dibaca langsung oleh tool <code>skills_list</code> /{" "}
          <code>skill_view</code>
        </p>
      </header>

      <div className="hx-form">
        <div className="hx-field">
          <span>Pasang dari URL SKILL.md</span>
          <input
            className="hx-input"
            placeholder="https://raw.githubusercontent.com/…/SKILL.md"
            value={installUrl}
            onChange={(event) => setInstallUrl(event.target.value)}
          />
        </div>
        <div className="hx-actions">
          <button className="hx-btn primary" disabled={busy || !installUrl.trim()} onClick={() => void install()}>
            Install
          </button>
          <span className="hx-hint">{dir}</span>
        </div>
      </div>

      {error ? <p className="hx-error">{error}</p> : null}
      {notice ? <p className="hx-hint">{notice}</p> : null}

      <div className="hx-list">
        {skills.length === 0 ? (
          <div className="hx-empty">Belum ada skill. Buat baru atau pasang dari URL di atas.</div>
        ) : (
          skills.map((skill) => (
            <button
              key={skill.name}
              type="button"
              className={`hx-row${active === skill.name ? " active" : ""}`}
              onClick={() => void open(skill.name)}
            >
              <span className="hx-row-main">
                <span className="hx-row-title">{skill.name}</span>
                <span className="hx-row-meta">{skill.description || "tanpa deskripsi"}</span>
              </span>
              <span className="hx-badge">{skill.bytes} B</span>
            </button>
          ))
        )}
      </div>

      <div className="hx-form">
        <div className="hx-field">
          <span>Skill baru</span>
          <input
            className="hx-input"
            placeholder="nama-skill"
            value={newName}
            onChange={(event) => setNewName(event.target.value)}
          />
        </div>
        <div className="hx-actions">
          <button className="hx-btn" disabled={busy || !newName.trim()} onClick={() => void create()}>
            Buat SKILL.md
          </button>
        </div>
      </div>

      {active ? (
        <div className="hx-form">
          <div className="hx-actions" style={{ justifyContent: "space-between" }}>
            <strong>{active}/SKILL.md</strong>
            <span className="hx-badge">{draft.length} B</span>
          </div>
          <textarea
            className="hx-textarea"
            value={draft}
            spellCheck={false}
            onChange={(event) => setDraft(event.target.value)}
          />
          <div className="hx-actions">
            <button className="hx-btn primary" disabled={busy} onClick={() => void save()}>
              Simpan
            </button>
            <button className="hx-btn danger" disabled={busy} onClick={() => void remove(active)}>
              Hapus skill
            </button>
          </div>
        </div>
      ) : null}
    </div>
  );
}
