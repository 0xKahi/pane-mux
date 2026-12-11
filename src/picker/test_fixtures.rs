use crate::{
    config::{keymap::Keymap, preset},
    mux::{BackendKind, Pane, Session, Tree, Window},
    tmux::FakeTmux,
};

/// Settle pending previews without sleeping in state and rendering tests.
pub(super) fn settle_preview(state: &mut super::State, mux: &dyn crate::mux::Mux) {
    state.capture_due(mux, std::time::Instant::now() + super::PREVIEW_DEBOUNCE);
}

pub(super) fn preset_keymap() -> Keymap {
    Keymap::from_toml(&preset::keymap(), None).unwrap()
}

pub(super) fn rex_shaped() -> FakeTmux {
    let pane = |id: &str, index, command: &str, floating| Pane {
        id: format!("block:{id}"),
        index,
        command: command.into(),
        active: index == 1,
        floating,
        ..Pane::default()
    };
    let window = |name: &str, index, panes| Window {
        id: format!("window:{name}"),
        name: name.into(),
        index,
        active: index == 1,
        panes,
        ..Window::default()
    };
    FakeTmux::new(Tree {
        sessions: vec![
            Session {
                id: "session:home".into(),
                name: "home".into(),
                windows: vec![
                    window(
                        "config",
                        1,
                        vec![
                            pane("nvim", 1, "nvim", false),
                            pane("float", 2, "zsh", true),
                        ],
                    ),
                    window("pi", 2, vec![pane("pi", 1, "zsh", false)]),
                ],
                ..Session::default()
            },
            Session {
                id: "session:sidecar".into(),
                name: "sidecar".into(),
                windows: vec![window("shell", 1, vec![pane("shell", 1, "zsh", false)])],
                ..Session::default()
            },
        ],
    })
    .with_kind(BackendKind::Rex)
    .with_cross_session_moves(false)
}
