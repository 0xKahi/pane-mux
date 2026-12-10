//! Owned prompt data; all text editing happens at the end of the input.

use super::action::Case;
use crate::{config::keymap::Chord, mux::Level};

/// Operation to run when a name prompt is submitted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputPurpose {
    Find {
        previous: bool,
        case: Case,
    },
    CreateSession,
    PasteSession {
        pane_id: String,
    },
    PasteSessionWindow {
        pane_id: String,
        session_name: String,
    },
    PasteWindow {
        pane_id: String,
        session_id: String,
    },
    CreateWindow {
        session_id: String,
    },
    RenameSession {
        id: String,
    },
    RenameWindow {
        id: String,
    },
}

impl InputPurpose {
    pub fn title(&self) -> &'static str {
        match self {
            InputPurpose::Find {
                previous: false, ..
            } => "Find next:",
            InputPurpose::Find { previous: true, .. } => "Find previous:",
            InputPurpose::CreateSession => "New session name:",
            InputPurpose::PasteSession { .. } => "Paste into new session:",
            InputPurpose::PasteSessionWindow { .. } | InputPurpose::PasteWindow { .. } => {
                "Paste into new window:"
            }
            InputPurpose::CreateWindow { .. } => "New window name:",
            InputPurpose::RenameSession { .. } => "Rename session:",
            InputPurpose::RenameWindow { .. } => "Rename window:",
        }
    }
}

/// One modal popup. Which-key suggestions are tracked separately.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Popup {
    Input {
        value: String,
        purpose: InputPurpose,
    },
    Confirm {
        title: String,
        body: String,
        level: Level,
        id: String,
    },
    Help {
        cursor: usize,
        chords: Vec<Chord>,
    },
}
