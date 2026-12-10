//! All tmux access goes through this module.

pub mod client;
#[cfg(test)]
pub mod fake;
pub mod format;
pub mod model;

pub use client::{FloatMux, OptionScope, TmuxCli, suppressed_pane};
#[cfg(test)]
pub use fake::{FakeTmux, sample_tree};
