import { create } from "zustand";

export type AxoPresencePhase =
  "idle" | "thinking" | "working" | "waiting" | "error";

export interface AxoPresenceState {
  phase: AxoPresencePhase;
  /** Epoch ms when the current non-idle phase began. */
  since: number | null;
  /** Phase changes observed in this turn, used as a coarse progress count. */
  steps: number;
  setPhase: (phase: AxoPresencePhase, at?: number) => void;
}

const IDLE: Pick<AxoPresenceState, "phase" | "since" | "steps"> = {
  phase: "idle",
  since: null,
  steps: 0,
};

/**
 * One place that knows how busy Axo is, fed by the conversation's agent state
 * and read by the mascot. Repeating the same phase is a no-op so the elapsed
 * timer keeps its start instead of restarting on every render.
 */
export const useAxoPresenceStore = create<AxoPresenceState>()((set, get) => ({
  ...IDLE,
  setPhase: (phase, at = Date.now()) => {
    const current = get();
    if (current.phase === phase) return;
    if (phase === "idle") {
      set(IDLE);
      return;
    }
    set((state) => ({
      phase,
      since: state.phase === "idle" ? at : (state.since ?? at),
      steps: state.phase === "idle" ? 0 : state.steps + 1,
    }));
  },
}));

export function resetAxoPresence() {
  useAxoPresenceStore.setState(IDLE);
}
