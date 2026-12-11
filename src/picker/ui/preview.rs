//! ANSI-aware pane preview and self-pane placeholder.

use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::{Modifier, Style},
    text::Line,
    widgets::{Block, BorderType, Paragraph},
};

use crate::{
    config::Theme,
    mux::{Level, Mux},
    picker::State,
};

pub(super) fn render(frame: &mut Frame, area: Rect, state: &State, mux: &dyn Mux, theme: &Theme) {
    let title = state
        .preview_target()
        .map(|t| mux.display_target(&t, Level::Pane))
        .unwrap_or_else(|| "Preview".into());
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::from(&theme.preview.border))
        .title(Line::styled(title, Style::from(&theme.preview.title)));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let placeholder = if state.sessions().is_empty() {
        Some(("no tmux sessions", false))
    } else if state.preview_suppressed() {
        Some(("(this is the picker's own pane)", false))
    } else if state.preview_due.is_some() {
        Some(("...", true))
    } else {
        None
    };
    if let Some((message, pending)) = placeholder {
        let row = Rect::new(
            inner.x,
            inner.y + inner.height.saturating_sub(1) / 2,
            inner.width,
            inner.height.min(1),
        );
        frame.render_widget(
            Paragraph::new(message)
                .alignment(Alignment::Center)
                .style(if pending {
                    Style::default().add_modifier(Modifier::DIM)
                } else {
                    Style::default()
                }),
            row,
        );
    } else {
        let text = state.preview.text();
        frame.render_widget(
            Paragraph::new(text.clone()).scroll((state.preview.scroll, 0)),
            inner,
        );
    }
}
