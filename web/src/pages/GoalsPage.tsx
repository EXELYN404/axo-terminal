import { Bell, Check, Circle, Phone, Plus, Trash2 } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import type { Goal } from "../../shared/types";
import { deleteGoal, listGoals, newGoal, saveGoal } from "../lib/history";
import { api } from "../lib/api";

export function GoalsPage({ onCall }: { onCall?: (reason: string, title: string) => void }) {
  const [goals, setGoals] = useState<Goal[]>([]);
  const [draft, setDraft] = useState("");

  const load = useCallback(async () => setGoals(await listGoals()), []);

  useEffect(() => {
    void load();
    if ("Notification" in window && Notification.permission === "default") {
      void Notification.requestPermission();
    }
  }, [load]);

  const remind = useCallback((title: string) => {
    if (!("Notification" in window)) return;
    if (Notification.permission !== "granted") {
      void Notification.requestPermission().then((p) => {
        if (p === "granted") remind(title);
      });
      return;
    }
    const delay = 60 * 60 * 1000; // 1 hour
    window.setTimeout(() => {
      new Notification("Axo reminder", { body: title });
    }, delay);
  }, []);

  const add = useCallback(async () => {
    const title = draft.trim();
    if (!title) return;
    setDraft("");
    await saveGoal(newGoal(title));
    await load();
  }, [draft, load]);

  const open = goals.filter((goal) => !goal.done).length;

  return (
    <section className="axo-page axo-goals">
      <div className="axo-page-head">
        <div>
          <h1>Goals</h1>
          <p>
            {open === 0 ? "Nothing open. Add the next outcome." : `${open} open`}
          </p>
        </div>
      </div>

      <form
        className="axo-goal-form"
        onSubmit={(event) => {
          event.preventDefault();
          void add();
        }}
      >
        <input
          value={draft}
          onChange={(event) => setDraft(event.target.value)}
          placeholder="Add a goal"
          aria-label="Add a goal"
        />
        <button type="submit" className="axo-send" aria-label="Add goal" disabled={!draft.trim()}>
          <Plus size={17} strokeWidth={2.2} />
        </button>
      </form>

      {goals.length === 0 ? (
        <div className="axo-empty">
          <Circle size={20} strokeWidth={1.6} />
          <p>Goals you add stay on this device and guide what Axo suggests next.</p>
        </div>
      ) : (
        <ul className="axo-goal-list">
          {goals.map((goal) => (
            <li key={goal.id} data-done={goal.done}>
              <button
                type="button"
                className="axo-goal-check"
                aria-label={goal.done ? `Reopen ${goal.title}` : `Complete ${goal.title}`}
                onClick={async () => {
                  await saveGoal({ ...goal, done: !goal.done, updatedAt: Date.now() });
                  await load();
                }}
              >
                {goal.done ? <Check size={13} strokeWidth={2.6} /> : null}
              </button>
              <div className="axo-goal-copy">
                <strong>{goal.title}</strong>
                <small>
                  {goal.done ? "Done" : "Open"} ·{" "}
                  {new Date(goal.createdAt).toLocaleDateString(undefined, {
                    month: "short",
                    day: "numeric",
                  })}
                </small>
              </div>
              <button
                type="button"
                className="axo-icon-btn"
                aria-label={`Suruh Axo telepon saya: ${goal.title}`}
                onClick={() => {
                  onCall?.("Pengingat Jadwal", goal.title);
                  void api
                    .triggerIncoming("Pengingat Jadwal", goal.title)
                    .catch(() => undefined);
                }}
              >
                <Phone size={14} strokeWidth={1.8} />
              </button>
              <button
                type="button"
                className="axo-icon-btn"
                aria-label={`Remind me: ${goal.title}`}
                onClick={() => remind(goal.title)}
                title="Remind in 1 hour"
              >
                <Bell size={14} strokeWidth={1.8} />
              </button>
              <button
                type="button"
                className="axo-icon-btn"
                aria-label={`Delete ${goal.title}`}
                onClick={async () => {
                  await deleteGoal(goal.id);
                  await load();
                }}
              >
                <Trash2 size={14} strokeWidth={1.8} />
              </button>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
