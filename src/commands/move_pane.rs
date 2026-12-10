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

fn options_with_tree(target: Option<&str>, tmux: &dyn Mux) -> Result<PickerOptions> {
    // Rex's current() fills its cache by fetching a tree if needed. Prefetch
    // first for implicit targets, so resolution and picker startup share it.
    let tree = if target.is_none() && tmux.in_client() {
        Some(tmux.tree()?)
    } else {
        None
    };
    let mut options = options(target, tmux, tmux.in_client())?;
    options.prefetched_tree = Some(match tree {
        Some(tree) => tree,
        None => tmux.tree()?,
    });
    Ok(options)
}

/// Only a completed paste is successful; cancelling never moves anything.
pub fn run(target: Option<&str>, tmux: &dyn Mux, loaded: &Loaded) -> Result<Outcome> {
    let options = options_with_tree(target, tmux)?;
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
                "--timeout",
                "5s",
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
    fn implicit_rex_move_fetches_one_tree_including_picker_startup() {
        let runner = crate::rex::FixtureRunner::default();
        let script = include_str!("../rex/snapshot.lua");
        let args = [
            "--autostart=false",
            "--timeout",
            "5s",
            "do",
            "-e",
            script,
            "--json",
        ];
        for _ in 0..2 {
            runner.reply(
                &args,
                Ok(include_str!("../rex/fixtures/snapshot_self_tiled.json").into()),
            );
        }
        let rex =
            crate::rex::RexCli::with_runner(None, Some("block:picker".into()), runner.clone());
        let options = options_with_tree(None, &rex).unwrap();
        assert_eq!(options.cut.as_deref(), Some("block:picker"));
        let state = crate::picker::State::load(options, &rex, rex.suppressed_pane()).unwrap();
        assert_eq!(state.current.unwrap().pane_id, "block:picker");
        assert_eq!(
            runner.calls().len(),
            1,
            "current resolution and picker startup must reuse the prefetch"
        );
    }

    #[test]
    fn move_pane_prefetch_is_consumed_without_another_tree_call() {
        let fake = FakeTmux::new(sample_tree(&["work"]));
        let options = options_with_tree(Some("work:0.0"), &fake).unwrap();
        let tree_calls = || fake.calls().iter().filter(|call| *call == "tree").count();
        assert_eq!(tree_calls(), 1);
        assert!(options.prefetched_tree.is_some());
        let state = crate::picker::State::load(options, &fake, None).unwrap();
        assert_eq!(tree_calls(), 1);
        assert!(state.options.prefetched_tree.is_none());
        assert_eq!(state.cut.as_deref(), Some("%0"));
        assert_eq!(state.session.as_deref(), Some("$0"));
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
