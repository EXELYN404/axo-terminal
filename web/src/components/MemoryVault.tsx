import { Check, Pencil, Plus, Search, Trash2, X } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import type { MemoryFact } from "../../shared/types";
import { api } from "../lib/api";
import { uiCopy, type Language } from "../lib/locale";
import { Select } from "./Select";

const KINDS = ["fact", "preference", "person", "goal"] as const;

/**
 * The memory vault. Everything here lives in memory.db on this device; the
 * person can read, search, edit, add, and delete every fact Axo keeps.
 */
export function MemoryVault({ language = "en" }: { language?: Language }) {
  const ui = uiCopy(language);
  const [facts, setFacts] = useState<MemoryFact[]>([]);
  const [query, setQuery] = useState("");
  const [draft, setDraft] = useState("");
  const [kind, setKind] = useState<(typeof KINDS)[number]>("fact");
  const [editing, setEditing] = useState<{ id: string; body: string } | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const kindLabel: Record<(typeof KINDS)[number], string> = {
    fact: ui.kindFact,
    preference: ui.kindPreference,
    person: ui.kindPerson,
    goal: ui.kindGoal,
  };

  const load = useCallback(async (search: string) => {
    try {
      const result = await api.memory(search);
      setFacts(result.facts);
      setError(null);
    } catch (failure) {
      setError((failure as Error).message);
    }
  }, []);

  useEffect(() => {
    const timer = window.setTimeout(() => void load(query), 220);
    return () => window.clearTimeout(timer);
  }, [query, load]);

  const add = async () => {
    const body = draft.trim();
    if (!body || busy) return;
    setBusy(true);
    try {
      await api.addMemory(body, kind);
      setDraft("");
      await load(query);
    } catch (failure) {
      setError((failure as Error).message);
    } finally {
      setBusy(false);
    }
  };

  const save = async () => {
    if (!editing || busy) return;
    setBusy(true);
    try {
      await api.updateMemory(editing.id, editing.body);
      setEditing(null);
      await load(query);
    } catch (failure) {
      setError((failure as Error).message);
    } finally {
      setBusy(false);
    }
  };

  const remove = async (id: string) => {
    setBusy(true);
    try {
      await api.deleteMemory(id);
      await load(query);
    } catch (failure) {
      setError((failure as Error).message);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="axo-card axo-memory">
      <label className="axo-memory-search">
        <Search size={14} strokeWidth={1.9} />
        <input
          value={query}
          placeholder={ui.memorySearch}
          aria-label={ui.memorySearch}
          onChange={(event) => setQuery(event.target.value)}
        />
      </label>

      {facts.length === 0 ? (
        <p className="axo-settings-hint">{ui.memoryEmpty}</p>
      ) : (
        <ul className="axo-memory-list">
          {facts.map((fact) => (
            <li key={fact.id} className="axo-memory-row">
              {editing?.id === fact.id ? (
                <>
                  <input
                    className="axo-memory-edit"
                    value={editing.body}
                    aria-label={ui.memorySave}
                    onChange={(event) => setEditing({ id: fact.id, body: event.target.value })}
                    onKeyDown={(event) => {
                      if (event.key === "Enter") void save();
                      if (event.key === "Escape") setEditing(null);
                    }}
                  />
                  <button type="button" className="axo-icon-btn" onClick={() => void save()} aria-label={ui.memorySave}>
                    <Check size={14} strokeWidth={1.9} />
                  </button>
                  <button type="button" className="axo-icon-btn" onClick={() => setEditing(null)} aria-label={ui.memoryCancel}>
                    <X size={14} strokeWidth={1.9} />
                  </button>
                </>
              ) : (
                <>
                  <span className="axo-memory-kind">{kindLabel[fact.kind as (typeof KINDS)[number]] ?? fact.kind}</span>
                  <span className="axo-memory-body">{fact.body}</span>
                  <button
                    type="button"
                    className="axo-icon-btn"
                    onClick={() => setEditing({ id: fact.id, body: fact.body })}
                    aria-label={`Edit ${fact.body}`}
                  >
                    <Pencil size={14} strokeWidth={1.9} />
                  </button>
                  <button
                    type="button"
                    className="axo-icon-btn"
                    onClick={() => void remove(fact.id)}
                    aria-label={`Delete ${fact.body}`}
                  >
                    <Trash2 size={14} strokeWidth={1.9} />
                  </button>
                </>
              )}
            </li>
          ))}
        </ul>
      )}

      <div className="axo-memory-add">
        <Select
          value={kind}
          options={KINDS.map((item) => ({ value: item, label: kindLabel[item] }))}
          onChange={(value) => setKind(value as typeof kind)}
          ariaLabel={ui.memoryAdd}
          className="axo-memory-kind-select"
        />
        <input
          value={draft}
          placeholder={ui.memoryAddPlaceholder}
          aria-label={ui.memoryAddPlaceholder}
          onChange={(event) => setDraft(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter") void add();
          }}
        />
        <button type="button" className="axo-memory-add-btn" onClick={() => void add()} disabled={busy}>
          <Plus size={15} strokeWidth={2.2} />
          {ui.memoryAdd}
        </button>
      </div>
      {error ? <p className="axo-msg-error">{error}</p> : null}
    </div>
  );
}

