//! Resolve a source pane before opening the locked move picker.

use super::Outcome;
use crate::{
    config::Loaded,
    mux::Mux,
    picker::{self, Exit, PickerOptions},
};
use anyhow::{Result, ensure};

/// Resolve the source and construct options without touching the terminal.
pub fn options(target: Option<&str>, tmux: &dyn Mux, inside_tmux: bool) -> Result<PickerOptions> {
    ensure!(
        target.is_some() || inside_tmux,
        "move-pane requires a target outside tmux or Rex"
    );
    let pane_id = tmux.resolve_or_current(target, inside_tmux)?;
    Ok(PickerOptions {
        header: "[Move]".into(),
        initial_pane: Some(pane_id.clone()),
        cut: Some(pane_id),
        cut_locked: true,
        ..PickerOptions::default()
    })
}

/// Only a completed paste is successful; cancelling never moves anything.
pub fn run(target: Option<&str>, tmux: &dyn Mux, loaded: &Loaded) -> Result<Outcome> {
    let options = options(target, tmux, tmux.in_client())?;
    Ok(match picker::run(options, tmux, loaded)? {
        Exit::Moved => Outcome::Done,
        Exit::Cancel | Exit::Pick { .. } => Outcome::Cancelled,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        mux::Current,
        tmux::{FakeTmux, sample_tree},
    };

    #[test]
    fn rex_unknown_target_message_appears_once() {
        let runner = crate::rex::FixtureRunner::default();
        runner.reply(
            &[
                "--autostart=false",
                "block",
                "inspect",
                "--json",
                "--",
                "missing",
            ],
            Err(crate::rex::RunnerError::Exit(
                "Error: block target missing not found".into(),
            )),
        );
        let rex = crate::rex::RexCli::with_runner(None, None, runner);
        let error = options(Some("missing"), &rex, false).unwrap_err();
        let message = format!("{error:#}");
        assert_eq!(message, "pane not found: missing");
        assert_eq!(message.matches("pane not found").count(), 1);
    }

    #[test]
    fn resolves_explicit_or_current_pane_before_opening_picker() {
        let fake = FakeTmux::new(sample_tree(&["work"])).with_current(Current {
            session_id: "$0".into(),
            window_id: "@0".into(),
            pane_id: "%0".into(),
        });
        let explicit = options(Some("work:0.0"), &fake, false).unwrap();
        assert_eq!(explicit.cut.as_deref(), Some("%0"));
        assert_eq!(explicit.initial_pane.as_deref(), Some("%0"));
        assert!(explicit.cut_locked);
        assert_eq!(explicit.header, "[Move]");
        assert_eq!(explicit.order, picker::SessionOrder::Name);
        assert_eq!(options(None, &fake, true).unwrap(), explicit);
        assert!(
            options(None, &fake, false)
                .unwrap_err()
                .to_string()
                .contains("target outside tmux")
        );
        assert!(
            options(Some("missing:9.9"), &fake, false)
                .unwrap_err()
                .to_string()
                .contains("pane not found")
        );
    }
}
