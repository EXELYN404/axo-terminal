//! Axo's presence: the five phases the mascot animates.
//!
//! Ported from the axo repo's `src/axo/presence/presence-store.ts` and
//! `use-axo-presence.ts` so the terminal banner and the web mascot react to the
//! same state transitions as Axo on the phone.

use serde::{Deserialize, Serialize};

/// The agent states Hermes reports, in the TUI and over the gateway.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentState {
    Loading,
    Init,
    Running,
    AwaitingUserInput,
    AwaitingUserConfirmation,
    Paused,
    Stopped,
    Finished,
    Rejected,
    Error,
    RateLimited,
    UserConfirmed,
    UserRejected,
}

/// Axo's animation phase. `Idle` is the only resting state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Idle,
    Thinking,
    Working,
    Waiting,
    Error,
}

impl Phase {
    /// Hermes agent state → Axo phase, the same table axo ships.
    pub fn from_agent_state(state: AgentState) -> Self {
        match state {
            AgentState::Loading | AgentState::Init => Phase::Thinking,
            AgentState::Running | AgentState::UserConfirmed => Phase::Working,
            AgentState::AwaitingUserConfirmation
            | AgentState::Paused
            | AgentState::UserRejected => Phase::Waiting,
            AgentState::Error | AgentState::RateLimited => Phase::Error,
            AgentState::AwaitingUserInput
            | AgentState::Stopped
            | AgentState::Finished
            | AgentState::Rejected => Phase::Idle,
        }
    }

    /// The CSS class Axo's `companion-avatar.css` animates.
    pub fn css_state(self) -> &'static str {
        match self {
            Phase::Idle => "idle",
            Phase::Thinking => "thinking",
            Phase::Working => "working",
            Phase::Waiting => "waiting",
            Phase::Error => "error",
        }
    }

    /// `true` while the companion wears headphones and types: Axo's own
    /// `.companion-avatar.working` class.
    pub fn is_working(self) -> bool {
        matches!(self, Phase::Working)
    }

    /// The one wording per phase, from axo's `presence/labels.ts`.
    pub fn label(self) -> &'static str {
        match self {
            Phase::Idle => "",
            Phase::Thinking => "Thinking…",
            Phase::Working => "Working on it…",
            Phase::Waiting => "Waiting for you…",
            Phase::Error => "Something went wrong",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phase_table_matches_axo() {
        assert_eq!(Phase::from_agent_state(AgentState::Init), Phase::Thinking);
        assert_eq!(Phase::from_agent_state(AgentState::Running), Phase::Working);
        assert_eq!(
            Phase::from_agent_state(AgentState::AwaitingUserInput),
            Phase::Idle
        );
        assert_eq!(
            Phase::from_agent_state(AgentState::AwaitingUserConfirmation),
            Phase::Waiting
        );
        assert_eq!(
            Phase::from_agent_state(AgentState::RateLimited),
            Phase::Error
        );
        assert_eq!(Phase::from_agent_state(AgentState::Finished), Phase::Idle);
    }

    #[test]
    fn only_working_wears_headphones() {
        assert!(Phase::Working.is_working());
        assert!(!Phase::Thinking.is_working());
    }
}
