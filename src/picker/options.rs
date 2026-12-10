//! Options shared by picker commands and state.

use crate::mux::{Level, Tree};

/// Session ordering chosen by the command.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SessionOrder {
    #[default]
    Name,
    Recent,
}

/// Output specificity and the label displayed above the picker.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PickerOptions {
    pub level: Option<Level>,
    pub header: String,
    pub order: SessionOrder,
    pub recency_exclude: Vec<String>,
    pub cut: Option<String>,
    pub cut_locked: bool,
    /// Start on the session containing this pane, without changing column focus.
    pub initial_pane: Option<String>,
    /// Snapshot already fetched by the caller; consumed during startup.
    pub prefetched_tree: Option<Tree>,
}
