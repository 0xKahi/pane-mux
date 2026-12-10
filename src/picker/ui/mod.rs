//! Rendering reads picker state and uses the backend to format targets.

mod columns;
mod layout;
mod popup;
mod preview;

use ratatui::{
    Frame,
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::{Block, Paragraph},
};

use super::{popup::Popup, state::State};
use crate::{
    config::{PickerConfig, Theme},
    mux::{Level, Mux},
};

/// Heights the state needs for paging/scrolling, computed from the same layout as `render`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Heights {
    /// Rows available for items in one column (inside borders).
    pub list: u16,
    /// Rows available for preview text (inside borders).
    pub preview: u16,
}

/// Compute `Heights` for a terminal area. The event loop copies these into `State` before drawing.
pub fn heights(area: Rect, config: &PickerConfig) -> Heights {
    let areas = layout::areas(area, config);
    let block = Block::bordered();
    Heights {
        list: block.inner(areas.columns[0]).height,
        preview: block.inner(areas.preview).height,
    }
}

/// Draw the whole picker.
pub fn render(
    frame: &mut Frame,
    state: &State,
    mux: &dyn Mux,
    theme: &Theme,
    config: &PickerConfig,
) {
    let areas = layout::areas(frame.area(), config);
    frame.render_widget(
        Paragraph::new(state.options.header.clone()).style(Style::from(&theme.picker.header)),
        areas.header,
    );
    if let Some(target) = state.cut_target() {
        let badge = format!(" cut {} ", mux.display_target(&target, Level::Pane));
        let width = Span::raw(&badge)
            .width()
            .min(usize::from(areas.header.width)) as u16;
        frame.render_widget(
            Paragraph::new(badge).style(Style::from(&theme.marker.badge_cut)),
            Rect::new(
                areas.header.right() - width,
                areas.header.y,
                width,
                areas.header.height,
            ),
        );
    }
    columns::render(frame, areas.columns, state, theme);
    preview::render(frame, areas.preview, state, mux, theme);
    status(frame, areas.status, state, mux, theme);
    popup::render(frame, areas.main, state, theme);
}

#[derive(Clone, Copy)]
enum Mode {
    Picker,
    Input,
    Confirm,
    Help,
    Which,
}

impl Mode {
    fn of(state: &State) -> Self {
        if state.which.is_some() {
            Self::Which
        } else {
            match state.popup {
                Some(Popup::Input { .. }) => Self::Input,
                Some(Popup::Confirm { .. }) => Self::Confirm,
                Some(Popup::Help { .. }) => Self::Help,
                None => Self::Picker,
            }
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Picker => "picker",
            Self::Input => "input",
            Self::Confirm => "confirm",
            Self::Help => "help",
            Self::Which => "which",
        }
    }

    fn style(self, theme: &Theme) -> Style {
        Style::from(match self {
            Self::Input => &theme.mode.input,
            Self::Confirm => &theme.mode.confirm,
            _ => &theme.mode.normal,
        })
    }

    fn hint(self) -> &'static str {
        match self {
            Self::Input => "Enter submit · Esc cancel",
            Self::Confirm => "y confirm · n cancel",
            Self::Help => "↑/↓ scroll · q close",
            Self::Which => "next key · Esc cancel",
            Self::Picker => "Enter select · q quit · ? help",
        }
    }
}

fn status(frame: &mut Frame, area: Rect, state: &State, mux: &dyn Mux, theme: &Theme) {
    if let Some(message) = &state.message {
        frame.render_widget(
            Paragraph::new(format!("Error: {message}"))
                .style(Style::from(&theme.status.overall).patch(Style::from(&theme.notify.error))),
            area,
        );
        return;
    }
    let mode = Mode::of(state);
    let level = match state.focus {
        Level::Session => "session",
        Level::Window => "window",
        Level::Pane => "pane",
    };
    let target = state
        .hovered()
        .map(|t| mux.display_target(&t, state.focus))
        .unwrap_or_default();
    let line = Line::from(vec![
        Span::styled(format!(" {} ", mode.label()), mode.style(theme)),
        Span::styled(format!(" {level} "), Style::from(&theme.status.label)),
        Span::styled(format!("{target}  "), Style::from(&theme.status.message)),
        Span::raw(mode.hint()),
    ]);
    frame.render_widget(
        Paragraph::new(line).style(Style::from(&theme.status.overall)),
        area,
    );
}

#[cfg(test)]
mod tests;
