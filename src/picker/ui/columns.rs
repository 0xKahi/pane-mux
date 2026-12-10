//! Three independently scrolling lists with stable-id selections.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Paragraph},
};

use crate::{
    config::{Theme, theme::Icon},
    mux::Level,
    picker::State,
};

struct Row<'a> {
    id: &'a str,
    prefix: String,
    name: &'a str,
    indicator: Option<Span<'static>>,
}

impl<'a> Row<'a> {
    fn at(state: &'a State, theme: &Theme, level: Level, index: usize) -> Self {
        match level {
            Level::Session => {
                let session = &state.sessions()[index];
                Self {
                    id: &session.id,
                    prefix: String::new(),
                    name: &session.name,
                    indicator: None,
                }
            }
            Level::Window => {
                let window = &state.windows()[index];
                let indicator = state
                    .stash_counts
                    .get(&window.id)
                    .filter(|&&count| count > 0)
                    .and_then(|count| {
                        row_indicator(
                            &theme.icons.stashed,
                            theme
                                .icons
                                .stashed
                                .text
                                .replace("$count", &count.to_string()),
                        )
                    });
                Self {
                    id: &window.id,
                    prefix: format!("{}: ", window.index),
                    name: &window.name,
                    indicator,
                }
            }
            Level::Pane => {
                let pane = &state.panes()[index];
                let indicator = pane
                    .in_copy_mode()
                    .then(|| {
                        row_indicator(&theme.icons.copy_mode, theme.icons.copy_mode.text.clone())
                    })
                    .flatten();
                Self {
                    id: &pane.id,
                    prefix: format!("{}: ", pane.index),
                    name: &pane.command,
                    indicator,
                }
            }
        }
    }
}

pub(super) fn render(frame: &mut Frame, areas: [Rect; 3], state: &State, theme: &Theme) {
    for (area, level, icon) in [
        (areas[0], Level::Session, &theme.icons.session),
        (areas[1], Level::Window, &theme.icons.window),
        (areas[2], Level::Pane, &theme.icons.pane),
    ] {
        column(frame, area, state, theme, level, icon);
    }
}

fn row_indicator(icon: &Icon, text: String) -> Option<Span<'static>> {
    (!text.is_empty()).then(|| {
        Span::styled(
            format!("  {text}"),
            Style::default().fg(icon.fg.unwrap_or(Color::Reset)),
        )
    })
}

fn column(frame: &mut Frame, area: Rect, state: &State, theme: &Theme, level: Level, icon: &Icon) {
    let (title, selected) = match level {
        Level::Session => ("Sessions", state.session.as_deref()),
        Level::Window => ("Windows", state.window.as_deref()),
        Level::Pane => ("Panes", state.pane.as_deref()),
    };
    let block = Block::bordered()
        .title(title)
        .border_style(Style::from(&theme.picker.border));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let names: Vec<(&str, &str)> = match level {
        Level::Session => state
            .sessions()
            .iter()
            .map(|s| (s.id.as_str(), s.name.as_str()))
            .collect(),
        Level::Window => state
            .windows()
            .iter()
            .map(|w| (w.id.as_str(), w.name.as_str()))
            .collect(),
        Level::Pane => state
            .panes()
            .iter()
            .map(|p| (p.id.as_str(), p.command.as_str()))
            .collect(),
    };
    let selection = names
        .iter()
        .position(|(id, _)| Some(*id) == selected)
        .unwrap_or(0);
    let offset = selection
        .saturating_add(1)
        .saturating_sub(usize::from(inner.height));
    let finder = state.finder.as_ref().filter(|_| level == state.focus);
    let position = finder.and_then(|finder| selected.and_then(|id| finder.position(&names, id)));
    let column = Column {
        state,
        theme,
        level,
        icon,
    };
    for (row, index) in (offset..names.len())
        .take(usize::from(inner.height))
        .enumerate()
    {
        let data = Row::at(state, theme, level, index);
        let hovered = Some(data.id) == selected;
        let y = inner.y + row as u16;
        let layout = row_style(frame, area, inner, y, &column, data.id, hovered);
        row_label(
            frame,
            data,
            &column,
            finder,
            position.filter(|_| hovered),
            &layout,
        );
        caps(frame, inner, y, &layout);
    }
}

struct Column<'a> {
    state: &'a State,
    theme: &'a Theme,
    level: Level,
    icon: &'a Icon,
}

struct RowStyle<'a> {
    style: Style,
    cap_color: Option<Color>,
    open: &'a str,
    close: &'a str,
    open_width: u16,
    close_width: u16,
    content_area: Rect,
}

fn row_style<'a>(
    frame: &mut Frame,
    area: Rect,
    inner: Rect,
    y: u16,
    column: &Column<'a>,
    id: &str,
    hovered: bool,
) -> RowStyle<'a> {
    let Column {
        state,
        theme,
        level,
        ..
    } = *column;
    let base = match level {
        Level::Session => &theme.picker.session,
        Level::Window => &theme.picker.window,
        Level::Pane => &theme.picker.pane,
    };
    let indicator = if level < state.focus {
        &theme.indicator.parent
    } else if level == state.focus {
        &theme.indicator.current
    } else {
        &theme.indicator.preview
    };
    let mut style = Style::from(base);
    if hovered {
        style = style.patch(Style::from(indicator));
    }
    let cap_color = if hovered {
        highlight_color(style)
    } else {
        None
    };
    // A "filled" row (reversed or with a bg) drops the icon/marker colours so the
    // background is uniform; underline-only rows keep them.
    let filled = cap_color.is_some();
    // Underline rows: one underline colour across the row, matching the entry text
    // colour, even under icons/markers that keep their own fg.
    if hovered && !filled && style.add_modifier.contains(Modifier::UNDERLINED) {
        style = style.underline_color(style.fg.unwrap_or(Color::Reset));
    }
    let (open, close) = if filled {
        (
            theme.indicator.padding.open.as_str(),
            theme.indicator.padding.close.as_str(),
        )
    } else {
        (" ", " ")
    };
    if level == Level::Pane && state.cut.as_deref() == Some(id) && area.width > 0 {
        frame.render_widget(
            Paragraph::new(theme.marker.symbol.as_str()).style(Style::from(&theme.marker.cut)),
            Rect::new(area.x, y, 1, 1),
        );
    }
    // Style the entire row first, including the edge spaces on underline rows.
    frame
        .buffer_mut()
        .set_style(Rect::new(inner.x, y, inner.width, 1), style);
    let open_width = Span::raw(open).width().min(usize::from(inner.width)) as u16;
    let close_width = Span::raw(close)
        .width()
        .min(usize::from(inner.width - open_width)) as u16;
    let content_area = Rect::new(
        inner.x + open_width,
        y,
        inner.width - open_width - close_width,
        1,
    );
    RowStyle {
        style,
        cap_color,
        open,
        close,
        open_width,
        close_width,
        content_area,
    }
}

fn row_label(
    frame: &mut Frame,
    row: Row<'_>,
    column: &Column<'_>,
    finder: Option<&crate::picker::finder::Finder>,
    position: Option<(usize, usize)>,
    layout: &RowStyle<'_>,
) {
    let Column {
        state, theme, icon, ..
    } = *column;
    let Row {
        id,
        prefix,
        name,
        indicator: mut row_indicator,
    } = row;
    let RowStyle {
        style,
        content_area,
        cap_color,
        ..
    } = *layout;
    let filled = cap_color.is_some();
    let y = content_area.y;
    let marker = &theme.indicator.active;
    let marker_text = if state.is_current(id) {
        marker.text.clone()
    } else {
        " ".repeat(Span::raw(&marker.text).width())
    };
    let marker_style = if filled {
        Style::default()
    } else {
        Style::from(&marker.style)
    };
    let mut spans = vec![
        Span::raw(" "),
        Span::styled(marker_text, marker_style),
        Span::raw(" "),
    ];
    if !icon.text.is_empty() {
        let icon_style = if filled {
            Style::default()
        } else {
            Style::default().fg(icon.fg.unwrap_or(Color::Reset))
        };
        spans.push(Span::styled(format!("{} ", icon.text), icon_style));
    }
    spans.push(Span::raw(prefix));
    if let Some(matched) = finder.and_then(|finder| finder.matched(name)) {
        spans.push(Span::raw(&name[..matched.start]));
        spans.push(Span::styled(
            &name[matched.clone()],
            style.patch(Style::from(&theme.picker.find_keyword)),
        ));
        spans.push(Span::raw(&name[matched.end..]));
    } else {
        spans.push(Span::raw(name));
    }
    let line = Line::from(spans);
    let badge = position
        .map(|(index, total)| format!(" [{index}/{total}]"))
        .unwrap_or_default();
    let badge_width = Span::raw(&badge)
        .width()
        .min(usize::from(content_area.width)) as u16;
    if filled && let Some(indicator) = &mut row_indicator {
        indicator.style = Style::default();
    }
    let indicator_width = row_indicator
        .as_ref()
        .map_or(0, Span::width)
        .min(usize::from(content_area.width - badge_width)) as u16;
    let label_width = content_area.width - badge_width - indicator_width;
    let indicator_x = content_area.x + line.width().min(usize::from(label_width)) as u16;
    let badge_x = indicator_x + indicator_width;
    // Reserve indicators, badge and caps before clipping long names, including wide glyphs.
    frame.render_widget(
        Paragraph::new(line).style(style),
        Rect::new(content_area.x, y, label_width, 1),
    );
    if let Some(indicator) = row_indicator {
        frame.render_widget(
            Paragraph::new(indicator).style(style),
            Rect::new(indicator_x, y, indicator_width, 1),
        );
    }
    frame.render_widget(
        Paragraph::new(badge).style(Style::from(&theme.picker.find_position)),
        Rect::new(badge_x, y, badge_width, 1),
    );
}

fn caps(frame: &mut Frame, inner: Rect, y: u16, layout: &RowStyle<'_>) {
    let RowStyle {
        style,
        cap_color,
        open,
        close,
        open_width,
        close_width,
        ..
    } = *layout;
    let cap_style = match cap_color {
        // Reset removes the row's modifiers as well as its background on actual caps.
        Some(color) => Style::reset().fg(color).bg(Color::Reset),
        None => style,
    };
    frame.render_widget(
        Paragraph::new(open).style(cap_style),
        Rect::new(inner.x, y, open_width, 1),
    );
    frame.render_widget(
        Paragraph::new(close).style(cap_style),
        Rect::new(inner.right() - close_width, y, close_width, 1),
    );
}

// Reversal uses the foreground as the visible background; caps must not be reversed.
fn highlight_color(style: Style) -> Option<Color> {
    if style.add_modifier.contains(Modifier::REVERSED) {
        Some(style.fg.unwrap_or(Color::Reset))
    } else {
        style.bg
    }
}
