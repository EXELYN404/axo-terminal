import { useEffect } from "react";

import { useAgentState } from "#/hooks/use-agent-state";
import { useOptionalConversationId } from "#/hooks/use-conversation-id";
import { AgentState } from "#/types/agent-state";
import { useAxoPresenceStore, type AxoPresencePhase } from "./presence-store";

const PHASE_BY_AGENT_STATE: Record<AgentState, AxoPresencePhase> = {
  [AgentState.LOADING]: "thinking",
  [AgentState.INIT]: "thinking",
  [AgentState.RUNNING]: "working",
  [AgentState.AWAITING_USER_INPUT]: "idle",
  [AgentState.AWAITING_USER_CONFIRMATION]: "waiting",
  [AgentState.PAUSED]: "waiting",
  [AgentState.STOPPED]: "idle",
  [AgentState.FINISHED]: "idle",
  [AgentState.REJECTED]: "idle",
  [AgentState.ERROR]: "error",
  [AgentState.RATE_LIMITED]: "error",
  [AgentState.USER_CONFIRMED]: "working",
  [AgentState.USER_REJECTED]: "waiting",
};

export function resolvePresencePhase(
  conversationId: string | null,
  agentState: AgentState,
  hasKnownStatus = true,
): AxoPresencePhase {
  // Outside a conversation the execution status defaults to LOADING, which
  // would otherwise pin Axo to "thinking" on every non-chat screen. The same
  // default applies while the conversation is still loading: a refresh is not
  // a busy turn, so the companion must not announce one.
  if (!conversationId || !hasKnownStatus) return "idle";
  return PHASE_BY_AGENT_STATE[agentState] ?? "idle";
}

/** Keeps the presence store in sync with the active conversation. */
export function useAxoPresenceSync(): void {
  const { conversationId } = useOptionalConversationId();
  const { curAgentState, executionStatus } = useAgentState();
  const phase = resolvePresencePhase(
    conversationId,
    curAgentState,
    executionStatus != null,
  );
  const setPhase = useAxoPresenceStore((state) => state.setPhase);

  useEffect(() => {
    setPhase(phase);
  }, [phase, setPhase]);
}
