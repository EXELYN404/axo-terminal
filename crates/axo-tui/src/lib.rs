//! AXO AGENT terminal UI.
//!
//! The layout is Hermes' TUI layout; the header is Axo in block art.

pub mod app;
pub mod banner;

pub use app::{run, TuiOptions, UiEvent};
