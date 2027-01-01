//! AXO AGENT terminal UI.
//!
//! Header, transcript, composer and footer; the header is Axo in block art.

pub mod app;
pub mod banner;

pub use app::{run, TuiOptions, UiEvent};
