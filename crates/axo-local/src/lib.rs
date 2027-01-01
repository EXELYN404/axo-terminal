//! Local models without a second binary.
//!
//! `download` fetches a GGUF from Hugging Face with progress in the terminal,
//! `engine` runs it through candle on the CPU, and `server` puts an
//! OpenAI-compatible `/v1/chat/completions` in front of it so the agent loop
//! does not need to know the model is local.

pub mod download;
pub mod engine;
pub mod server;

pub use engine::{ChatMessage, GenerateOptions, Model, Stats};
pub use server::{start, LocalServer};
