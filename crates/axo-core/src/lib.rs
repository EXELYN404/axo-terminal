//! axo-core: the AXO AGENT engine.
//!
//! The agent loop, prompt assembly, tool schemas and memory behaviour are a
//! port of NousResearch/hermes-agent; see `docs/ENGINE-PROVENANCE.md` for the
//! file-by-file mapping and the list of layers this build does not carry yet.

pub mod agent;
pub mod axollm;
pub mod compact;
pub mod config;
pub mod cron;
pub mod gateway;
pub mod llm;
pub mod memory;
pub mod prompt;
pub mod prompt_text;
pub mod runtime;
pub mod store;
pub mod tools;
pub mod websearch;

pub use agent::{Agent, AgentEvent, Phase};
pub use config::Config;
pub use llm::{Message, ToolCall};
