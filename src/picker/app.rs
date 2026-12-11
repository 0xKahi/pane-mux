//! Synchronous input and refresh loop; state and rendering stay separate.

use std::time::{Duration, Instant};

use anyhow::Result;
use crossterm::event::{self, Event, KeyEventKind};

use super::{Exit, PickerOptions, State, terminal, ui};
use crate::{
    config::{Loaded, keymap::Key},
    mux::Mux,
};

/// Run the picker, restoring the terminal before returning a target or cancellation.
pub fn run(options: PickerOptions, tmux: &dyn Mux, loaded: &Loaded) -> Result<Exit> {
    // Server/startup errors must not enter raw mode or the alternate screen.
    let mut state = State::load(options, tmux, tmux.suppressed_pane())?;
    state.floating_pane = loaded.config.floating_pane.clone();
    let mut session = terminal::setup()?;
    run_loop(&mut state, tmux, loaded, &mut TerminalEvents, |state| {
        let heights = ui::heights(session.terminal.size()?.into(), &loaded.config.picker);
        state.list_height = heights.list;
        state.preview_height = heights.preview;
        session.terminal.draw(|frame| {
            ui::render(frame, state, tmux, &loaded.theme, &loaded.config.picker);
        })?;
        Ok(())
    })
}

trait Events {
    fn poll(&mut self, timeout: Duration) -> Result<bool>;
    fn read(&mut self) -> Result<Event>;
}

struct TerminalEvents;

impl Events for TerminalEvents {
    fn poll(&mut self, timeout: Duration) -> Result<bool> {
        Ok(event::poll(timeout)?)
    }

    fn read(&mut self) -> Result<Event> {
        Ok(event::read()?)
    }
}

/// Called with at least one ready event; never paint an intermediate selection.
fn drain_events(
    events: &mut impl Events,
    state: &mut State,
    tmux: &dyn Mux,
    loaded: &Loaded,
    dirty: &mut bool,
) -> Result<Option<Exit>> {
    loop {
        match events.read()? {
            Event::Key(key) if key.kind == KeyEventKind::Press => {
                if let Some(exit) = state.handle_key(Key::from(key), &loaded.keymap, tmux) {
                    return Ok(Some(exit));
                }
                // Even non-navigation input postpones an already pending capture.
                if state.preview_due.is_some() {
                    state.mark_preview_pending(Instant::now());
                }
                *dirty = true;
            }
            Event::Resize(_, _) => *dirty = true,
            _ => {}
        }
        if !events.poll(Duration::ZERO)? {
            return Ok(None);
        }
    }
}

fn poll_timeout(state: &State, next_refresh: Instant, now: Instant) -> Duration {
    // An overdue refresh must not busy-spin while waiting for the preview.
    state
        .preview_due
        .unwrap_or(next_refresh)
        .saturating_duration_since(now)
}

fn refresh_due(state: &State, next_refresh: Instant, now: Instant, input_pending: bool) -> bool {
    now >= next_refresh && !input_pending && state.preview_due.is_none()
}

fn run_loop(
    state: &mut State,
    tmux: &dyn Mux,
    loaded: &Loaded,
    events: &mut impl Events,
    mut draw: impl FnMut(&mut State) -> Result<()>,
) -> Result<Exit> {
    let mut next_refresh = Instant::now() + tmux.refresh_interval();
    // State::load has not captured anything yet.
    draw(state)?;
    let mut dirty = false;
    loop {
        // Also drain keys that arrived during a blocking capture or refresh.
        if events.poll(Duration::ZERO)?
            && let Some(exit) = drain_events(events, state, tmux, loaded, &mut dirty)?
        {
            return Ok(exit);
        }
        if dirty {
            draw(state)?;
            dirty = false;
        }
        if events.poll(poll_timeout(state, next_refresh, Instant::now()))? {
            if let Some(exit) = drain_events(events, state, tmux, loaded, &mut dirty)? {
                return Ok(exit);
            }
            continue;
        }
        // Input arriving at the deadline takes priority over backend work.
        if events.poll(Duration::ZERO)? {
            continue;
        }
        if state.capture_due(tmux, Instant::now()) {
            dirty = true;
            continue;
        }
        let input_pending = events.poll(Duration::ZERO)?;
        if refresh_due(state, next_refresh, Instant::now(), input_pending) {
            match state.refresh(tmux) {
                Ok(changed) => dirty |= changed,
                Err(error) => {
                    state.message = Some(format!("{error:#}"));
                    dirty = true;
                }
            }
            next_refresh = Instant::now() + tmux.refresh_interval();
        }
    }
}

#[cfg(test)]
mod tests;
