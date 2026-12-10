//! Owned snapshots of multiplexer sessions, windows, and panes.

use std::collections::HashMap;

/// A consistent snapshot of the multiplexer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tree {
    pub sessions: Vec<Session>,
}

impl Tree {
    /// Find a session by stable id, preserving snapshot order.
    pub fn find_session(&self, id: &str) -> Option<&Session> {
        self.sessions.iter().find(|session| session.id == id)
    }

    /// Find a window by stable id, returning its owning session too.
    pub fn find_window(&self, id: &str) -> Option<(&Session, &Window)> {
        self.sessions.iter().find_map(|session| {
            session
                .windows
                .iter()
                .find(|window| window.id == id)
                .map(|window| (session, window))
        })
    }

    /// Find a pane by stable id, returning its owning session and window too.
    pub fn find_pane(&self, id: &str) -> Option<(&Session, &Window, &Pane)> {
        self.sessions.iter().find_map(|session| {
            session.windows.iter().find_map(|window| {
                window
                    .panes
                    .iter()
                    .find(|pane| pane.id == id)
                    .map(|pane| (session, window, pane))
            })
        })
    }

    /// Count floating stash contents by the stable id of their source window.
    pub fn stash_counts(&self) -> HashMap<String, usize> {
        let mut counts = HashMap::new();
        for session in &self.sessions {
            if session.name != "pmux" || !session.stash {
                continue;
            }
            for window in &session.windows {
                if let Some(source) = &window.stash_source {
                    let count = window.panes.iter().filter(|pane| pane.floating).count();
                    if count > 0 {
                        *counts.entry(source.clone()).or_default() += count;
                    }
                }
            }
        }
        counts
    }
}

/// A session, addressed internally by its stable id.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Session {
    pub id: String,
    pub name: String,
    pub last_attached: u64,
    pub stash: bool,
    pub windows: Vec<Window>,
}

impl Session {
    /// Return the active window, falling back to the first window.
    pub fn active_window(&self) -> Option<&Window> {
        self.windows
            .iter()
            .find(|window| window.active)
            .or(self.windows.first())
    }
}

/// A window within a session.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Window {
    pub id: String,
    pub index: u32,
    pub name: String,
    pub active: bool,
    pub zoomed: bool,
    pub stash_source: Option<String>,
    pub panes: Vec<Pane>,
}

impl Window {
    /// Return the active pane, falling back to the first pane.
    pub fn active_pane(&self) -> Option<&Pane> {
        self.panes
            .iter()
            .find(|pane| pane.active)
            .or(self.panes.first())
    }
}

/// A pane and its foreground command.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pane {
    pub id: String,
    pub index: u32,
    pub active: bool,
    pub command: String,
    pub floating: bool,
    pub mode: String,
}

impl Pane {
    /// Copy and read-only view modes share the picker's copy-mode indicator.
    pub fn in_copy_mode(&self) -> bool {
        matches!(self.mode.as_str(), "copy-mode" | "view-mode")
    }
}

/// The specificity of a printed target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd)]
pub enum Level {
    Session,
    Window,
    Pane,
}

/// A target identified by stable ids, with display fields from the snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub session_id: String,
    pub window_id: Option<String>,
    pub pane_id: Option<String>,
    pub session: String,
    pub window_index: u32,
    pub pane_index: u32,
}

impl Target {
    /// Human-readable session, window or pane label, independent of backend ids.
    pub fn label(&self, level: Level) -> String {
        match level {
            Level::Session => self.session.clone(),
            Level::Window => format!("{}:{}", self.session, self.window_index),
            Level::Pane => format!("{}:{}.{}", self.session, self.window_index, self.pane_index),
        }
    }
}

/// Stable ids of the invoking client's current items.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Current {
    pub session_id: String,
    pub window_id: String,
    pub pane_id: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookups_return_owners_and_reject_missing_ids() {
        let mut tree = crate::tmux::sample_tree(&["work", "notes"]);
        tree.sessions[1].windows.insert(
            0,
            Window {
                id: "@empty".into(),
                ..Default::default()
            },
        );
        tree.sessions[1].windows[1].panes.insert(
            0,
            Pane {
                id: "%other".into(),
                ..Default::default()
            },
        );
        let session = &tree.sessions[1];
        let window = &session.windows[1];
        let pane = &window.panes[1];
        assert_eq!(tree.find_session("$1"), Some(session));
        assert_eq!(tree.find_window("@1"), Some((session, window)));
        assert_eq!(tree.find_pane("%1"), Some((session, window, pane)));
        assert!(tree.find_session("notes").is_none());
        assert!(tree.find_window("@missing").is_none());
        assert!(tree.find_pane("%missing").is_none());
        let empty = Tree::default();
        assert!(empty.find_session("$1").is_none());
        assert!(empty.find_window("@1").is_none());
        assert!(empty.find_pane("%1").is_none());
    }

    #[test]
    fn copy_and_view_modes_only() {
        for (mode, expected) in [
            ("copy-mode", true),
            ("view-mode", true),
            ("clock-mode", false),
            ("", false),
        ] {
            let pane = Pane {
                mode: mode.into(),
                ..Default::default()
            };
            assert_eq!(pane.in_copy_mode(), expected, "{mode}");
        }
    }

    #[test]
    fn stash_counts_only_owned_stash_floats() {
        let float = Pane {
            floating: true,
            ..Default::default()
        };
        let window = Window {
            stash_source: Some("@3".into()),
            panes: vec![Pane::default(), float.clone(), float],
            ..Default::default()
        };
        let mut tree = Tree {
            sessions: vec![Session {
                name: "pmux".into(),
                stash: true,
                windows: vec![window.clone()],
                ..Default::default()
            }],
        };
        assert_eq!(tree.stash_counts().get("@3"), Some(&2));
        tree.sessions[0].windows[0].panes.remove(0);
        assert_eq!(tree.stash_counts().get("@3"), Some(&2));
        tree.sessions[0].windows.push(window);
        assert_eq!(tree.stash_counts().get("@3"), Some(&4));
        tree.sessions[0].stash = false;
        assert!(tree.stash_counts().is_empty());
        tree.sessions[0].stash = true;
        tree.sessions[0].name = "work".into();
        assert!(tree.stash_counts().is_empty());
    }
}
