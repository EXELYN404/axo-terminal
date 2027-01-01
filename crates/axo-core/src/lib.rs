//! AXO AGENT core.
//!
//! The intelligence of this crate is Hermes Agent's, not ours: the tool JSON
//! Schemas, the system-prompt wording, the persistent-memory files
//! (MEMORY.md / USER.md) and the context-compaction policy are carried
//! verbatim from `NousResearch/hermes-agent` (MIT). See `spec/axo-contract.json`
//! and `docs/INVARIANTS.md` before changing anything in this crate.

pub mod agent;
pub mod cancel;
pub mod compaction;
pub mod contract;
pub mod llm;
pub mod memory;
pub mod message;
pub mod models;
pub mod presence;
pub mod prompt;
pub mod tokens;
pub mod tools;

pub use agent::{Agent, AgentConfig, AgentError, ChatBackend, TurnObserver, TurnOutcome};
pub use cancel::CancelToken;
pub use compaction::{COMPACT_KEEP_MESSAGES, SUMMARY_HEADER};
pub use contract::{contract, tool, tools, Contract, ToolContract};
pub use llm::{LlmClient, LlmConfig};
pub use memory::{MemoryFiles, MessageWindow, Store};
pub use message::{ChatMessage, Role, StreamDelta, ToolCall};
pub use models::{Catalog, ModelEntry, ModelGroup};
pub use presence::{AgentState, Phase};
pub use prompt::{build as build_prompt, PromptInputs, SystemPrompt};
pub use tokens::{Budget, DEFAULT_CONTEXT_WINDOW, RESERVE_OUTPUT_TOKENS};
pub use tools::{coverage, LlmSubAgent, SubAgentRunner, ToolExecutor, ToolResult};
