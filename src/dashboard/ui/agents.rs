//! Agents tab UI: `(session, tab)` rounded cards, responsive inline details, and Log Box.

use std::collections::HashMap;

use ratatui::{
    Frame,
    buffer::Buffer,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style, Stylize},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Paragraph, Widget},
};

use super::theme::*;
use crate::dashboard::{
    sprites::KittySpriteBank,
    state::{AgentGroup, DashboardState, Focus, HitTarget},
    types::{AgentInfo, AgentState, Harness, LogEntryKind, ThinkingLevel},
};

const WIDE_BREAKPOINT: u16 = 80;
const SPRITE_W: u16 = 4;
const SPRITE_H: u16 = 2;

/// Render the Agents tab body into `area`, recording click targets into `state.hit_map`.
pub fn render(
    frame: &mut Frame,
    area: Rect,
    state: &mut DashboardState,
    sprite_ids: Option<&HashMap<String, u32>>,
) {
    if state.groups.is_empty() {
        let lines = vec![
            Line::from("╭─────╮  z").fg(MUTED),
            Line::from("│ – – │   ").fg(ACCENT),
            Line::from("╰─────╯   ").fg(MUTED),
            Line::default(),
            Line::from("No agents running").fg(TEXT).bold(),
            Line::from("Watching Rex for new sessions").fg(MUTED),
        ];
        let h = area.height.min(6);
        let rect = Rect::new(area.x, area.y + (area.height - h) / 2, area.width, h);
        frame.render_widget(Paragraph::new(lines).centered().scroll((6 - h, 0)), rect);
        return;
    }
    let mut area = area;
    if area.height >= 9 && (state.groups.len() > 1 || state.is_expanded(0)) {
        let line = summary(state.groups.iter().flat_map(|g| &g.agents), area.width);
        frame.render_widget(line, area);
        let used = if area.height >= 18 { 2 } else { 1 };
        area.y += used;
        area.height -= used;
    }
    let wide = frame.area().width >= WIDE_BREAKPOINT;
    let roomy = area.height
        >= state
            .groups
            .len()
            .saturating_mul(7)
            .min(usize::from(u16::MAX)) as u16;
    let heights: Vec<_> = state
        .groups
        .iter()
        .enumerate()
        .map(|(i, g)| {
            let list = (g.agents.len().min(10000) as u16) * 3 - 1;
            let h = if !state.is_expanded(i) {
                if roomy { 7 } else { 5 }
            } else if wide {
                list.max(10) + 2
            } else {
                list + 13
            };
            h.min(area.height)
        })
        .collect();
    let viewport = usize::from(area.height);
    let total: usize = heights.iter().map(|&h| usize::from(h)).sum();
    let max_scroll = total.saturating_sub(viewport);
    state.max_scroll = Some(max_scroll);
    let focus = match state.focus {
        Focus::Group(g) => g,
        Focus::Agent { group, .. } => group,
    };
    if state.ensure_focus_visible {
        if let Some(&height) = heights.get(focus) {
            let top: usize = heights[..focus].iter().map(|&h| usize::from(h)).sum();
            state.scroll_offset = state
                .scroll_offset
                .min(top)
                .max((top + usize::from(height)).saturating_sub(viewport));
        }
        state.ensure_focus_visible = false;
    }
    state.scroll_offset = state.scroll_offset.min(max_scroll);
    let mut top = 0;
    for (i, &height) in heights.iter().enumerate() {
        let bottom = top + usize::from(height);
        let start = top.saturating_sub(state.scroll_offset);
        let end = bottom.saturating_sub(state.scroll_offset).min(viewport);
        top = bottom;
        if end.saturating_sub(start) < 3 {
            continue;
        }
        let card = Rect::new(
            area.x,
            area.y + start as u16,
            area.width,
            (end - start) as u16,
        );
        let group = &state.groups[i];
        let expanded = state.is_expanded(i);
        let (left, right) = card_titles(
            group,
            expanded,
            state.focus,
            focus == i,
            card.width.saturating_sub(2),
        );
        let block = Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(if focus == i { ACCENT } else { BORDER })
            .title_top(left)
            .title_top(right.right_aligned());
        let inner = block.inner(card);
        frame.render_widget(block, card);
        state.hit_map.push(card, HitTarget::GroupCard(i));
        state.hit_map.push(
            Rect::new(card.right() - 4, card.y, 3, 1),
            HitTarget::GroupChevron(i),
        );
        if expanded {
            render_expanded(frame, inner, state, i, wide, sprite_ids);
        } else {
            render_overview(frame, inner, state, i, sprite_ids);
        }
    }
}

/// Build a card's left and right titles for `width` columns between its corners.
///
/// When space is short, the agent count goes first, then the chip shrinks, then the name is
/// truncated. The focus cue and the chevron always stay.
fn card_titles(
    group: &AgentGroup,
    expanded: bool,
    focus: Focus,
    focused: bool,
    width: u16,
) -> (Line<'static>, Line<'static>) {
    let entered = focused && matches!(focus, Focus::Agent { .. });
    let hovered = focused && !entered;
    let cursor = if hovered { "› " } else { "" };
    let name = format!(" {cursor}{} · {} ", group.session_label, group.window_label);
    let arrow = if expanded { "▾" } else { "▸" };
    let count = group.agents.len();
    let plural = if count == 1 { "" } else { "s" };
    let mut right = format!(" {count} agent{plural}  {arrow} ");
    let mut chip = if entered { " AGENT " } else { "" };

    let columns = |text: &str| Span::raw(text).width() as u16;
    // The chip is set off from the corner by one column.
    let chip_columns = |chip: &str| if entered { 1 + columns(chip) } else { 0 };
    let fits =
        |chip: &str, right: &str| chip_columns(chip) + columns(&name) + columns(right) <= width;
    if width < 30 || !fits(chip, &right) {
        right = format!(" {arrow} ");
        if entered && !fits(chip, &right) {
            chip = " A ";
        }
    }
    let name = fit(
        &name,
        width.saturating_sub(chip_columns(chip) + columns(&right)),
    );

    let left = if entered {
        Line::from(vec![
            Span::raw(" "),
            chip.fg(SELECTED).bg(ACCENT).bold(),
            name.fg(ACCENT).bold(),
        ])
    } else if hovered {
        Line::from(name.fg(ACCENT).bg(SELECTED).bold())
    } else {
        Line::from(name.fg(TEXT).bold())
    };
    (left, Line::from(right.fg(SECONDARY)))
}

fn fit(text: &str, width: u16) -> String {
    let limit = usize::from(width);
    if Span::raw(text).width() <= limit {
        return text.into();
    }
    if limit == 0 {
        return String::new();
    }
    let mut result = String::new();
    let mut used = 0;
    for c in text.chars() {
        let mut bytes = [0; 4];
        used += Span::raw(&*c.encode_utf8(&mut bytes)).width();
        if used >= limit {
            break;
        }
        result.push(c);
    }
    result.push('…');
    result
}

fn summary<'a>(agents: impl Iterator<Item = &'a AgentInfo>, width: u16) -> Line<'static> {
    let mut counts = [0usize; 5];
    for agent in agents {
        counts[agent.state.urgency_rank() as usize] += 1;
    }
    let mut line = Line::default();
    for kind in AgentState::ALL {
        let count = counts[kind.urgency_rank() as usize];
        if count == 0 {
            continue;
        }
        let label = format!("{count} {}", kind.as_str());
        let gap = if line.width() == 0 { "" } else { "   " };
        if line.width() + gap.len() + 2 + label.len() > usize::from(width) {
            if line.width() + 2 <= usize::from(width) {
                line.push_span(" …".fg(MUTED));
            }
            break;
        }
        line.push_span(gap);
        line.push_span("● ".fg(state_color(kind)));
        line.push_span(label.fg(SECONDARY));
    }
    line
}

const fn name(harness: Harness) -> &'static str {
    match harness {
        Harness::Pi => "Pi",
        Harness::Claude => "Claude",
        Harness::Codex => "Codex",
        Harness::Antigravity => "Agy",
    }
}

fn render_overview(
    frame: &mut Frame,
    area: Rect,
    state: &mut DashboardState,
    i: usize,
    ids: Option<&HashMap<String, u32>>,
) {
    let group = &state.groups[i];
    let labels = area.height >= 5;
    let step = if labels { 10 } else { 6 };
    let mut x = area.x + 1;
    if area.height >= SPRITE_H {
        for (idx, agent) in group.agents.iter().enumerate() {
            if x + SPRITE_W > area.right() {
                break;
            }
            let slot = Rect::new(
                x,
                area.y,
                (step - 1).min(area.right() - x),
                if labels { 3 } else { 2 },
            );
            let sprite = Rect::new(x + (slot.width - SPRITE_W) / 2, area.y, SPRITE_W, SPRITE_H);
            render_sprite(frame.buffer_mut(), sprite, agent, ids);
            if labels {
                frame.render_widget(
                    Line::from(name(agent.harness)).centered().fg(TEXT),
                    Rect::new(x, area.y + 2, slot.width, 1),
                );
            }
            state.hit_map.push(slot, HitTarget::CollapsedSprite(i, idx));
            x += step;
        }
    }
    if area.height >= 3 || area.height == 1 {
        let row = Rect::new(area.x + 1, area.bottom() - 1, area.width - 2, 1);
        frame.render_widget(summary(group.agents.iter(), row.width), row);
    }
}

fn render_expanded(
    frame: &mut Frame,
    area: Rect,
    state: &mut DashboardState,
    i: usize,
    wide: bool,
    ids: Option<&HashMap<String, u32>>,
) {
    let group = &state.groups[i];
    let selected = match state.focus {
        Focus::Agent { group, agent } if group == i => Some(agent),
        _ => None,
    };
    let (list, details) = if wide {
        let [left, rule, right] = Layout::horizontal([
            Constraint::Percentage(46),
            Constraint::Length(1),
            Constraint::Min(0),
        ])
        .areas(area);
        frame.render_widget(
            Block::default().borders(Borders::LEFT).border_style(BORDER),
            rule,
        );
        (left, right)
    } else if area.height >= 6 {
        let desired = (group.agents.len().min(10000) as u16) * 3 - 1;
        let h = desired.min(area.height.saturating_sub(7).max(2));
        let [top, rule, bottom] = Layout::vertical([
            Constraint::Length(h),
            Constraint::Length(1),
            Constraint::Min(0),
        ])
        .areas(area);
        frame.render_widget(
            Block::default().borders(Borders::TOP).border_style(BORDER),
            rule,
        );
        (top, bottom)
    } else {
        (area, Rect::default())
    };
    let stride = if usize::from(list.height) + 1 >= group.agents.len() * 3 {
        3
    } else {
        2
    };
    let capacity = usize::from((list.height + stride - 2) / stride);
    let first = (selected.unwrap_or(0) + 1).saturating_sub(capacity);
    for (row, (idx, agent)) in group
        .agents
        .iter()
        .enumerate()
        .skip(first)
        .take(capacity)
        .enumerate()
    {
        let rect = Rect::new(list.x, list.y + row as u16 * stride, list.width, 2);
        render_row(frame, rect, agent, selected == Some(idx), ids);
        state.hit_map.push(rect, HitTarget::AgentRow(i, idx));
    }
    if !details.is_empty() {
        state.hit_map.push(details, HitTarget::DetailsBox(i));
        if let Some(agent) = state.focused_agent(i) {
            render_details(frame, details, agent, selected.is_none());
        }
    }
}

fn render_row(
    frame: &mut Frame,
    area: Rect,
    agent: &AgentInfo,
    selected: bool,
    ids: Option<&HashMap<String, u32>>,
) {
    if selected {
        frame
            .buffer_mut()
            .set_style(area, Style::default().bg(SELECTED));
        frame.render_widget("›".fg(ACCENT).bold(), area);
    }
    render_sprite(
        frame.buffer_mut(),
        Rect::new(area.x + 1, area.y, 4, 2),
        agent,
        ids,
    );
    let x = area.x + 6;
    let width = area.width.saturating_sub(7);
    let first = Rect::new(x, area.y, width, 1);
    let label = format!("● {}", agent.state.as_str());
    let space = width.saturating_sub(Span::raw(&label).width() as u16 + 1);
    let title = if space >= 12 && agent.status_msg.is_some() {
        format!("{} · {}", name(agent.harness), agent.pane_label)
    } else {
        name(agent.harness).to_string()
    };
    frame.render_widget(Line::from(fit(&title, space)).fg(TEXT).bold(), first);
    frame.render_widget(
        Line::from(label)
            .right_aligned()
            .fg(state_color(agent.state)),
        first,
    );
    let msg = agent.status_msg.as_deref().unwrap_or(&agent.pane_label);
    frame.render_widget(
        Line::from(fit(msg, width)).fg(SECONDARY),
        Rect::new(x, area.y + 1, width, 1),
    );
}

fn render_details(frame: &mut Frame, area: Rect, agent: &AgentInfo, preview: bool) {
    let area = area.inner(ratatui::layout::Margin::new(1, 0));
    let model = agent.model.as_deref().unwrap_or("Model unavailable");
    let mut meter = agent.thinking.map(thinking_meter_spans).unwrap_or_default();
    let meter_width = meter.iter().map(Span::width).sum::<usize>() as u16;
    let model_width = if meter_width > 0 && area.width >= meter_width + 5 {
        area.width - meter_width - 1
    } else {
        meter.clear();
        area.width
    };
    let mut header = vec![fit(model, model_width).fg(SECONDARY)];
    if !meter.is_empty() {
        header.push(Span::raw(" "));
        header.extend(meter);
    }
    let prefix = if preview { "Preview · " } else { "" };
    let mut lines = vec![
        Line::from(fit(&format!("{prefix}{}", agent.pane_label), area.width))
            .fg(TEXT)
            .bold(),
        Line::from(header),
    ];
    let bar = context_bar_spans(agent.context_percent);
    let bar_width = bar.iter().map(Span::width).sum::<usize>() as u16;
    let mut spans = if area.width >= 10 + bar_width {
        vec!["Context   ".fg(MUTED)]
    } else {
        vec!["Ctx ".fg(MUTED)]
    };
    let used = spans[0].width() as u16;
    if area.width >= used + bar_width {
        spans.extend(bar);
    } else {
        // Prefer the percentage over the label on the smallest terminals.
        if area.width < 8 {
            spans.clear();
        }
        spans.push(match agent.context_percent {
            Some(pct) => {
                let pct = pct.min(100);
                Span::styled(
                    format!("{pct}%"),
                    Style::default().fg(context_bar_color(pct)),
                )
            }
            None => Span::styled("--%", Style::default().fg(MUTED)),
        });
    }
    lines.push(Line::from(spans));
    if area.height >= 10 {
        lines.push(Line::default());
    }
    // Activity needs its header plus at least one row; otherwise omit it entirely.
    let show_activity = usize::from(area.height) > lines.len() + 1;
    let mut entries: &[_] = &[];
    if show_activity {
        lines.push(Line::from("Activity").fg(ACCENT).bold());
        let rows = usize::from(area.height).saturating_sub(lines.len());
        entries = &agent.log_entries[agent.log_entries.len().saturating_sub(rows)..];
        if entries.is_empty() {
            lines.push(Line::from("No activity yet").fg(MUTED));
        }
    }
    let mut last = None;
    for entry in entries {
        let time = if last == Some(&entry.minute) {
            "     "
        } else {
            &entry.minute
        };
        last = Some(&entry.minute);
        let (glyph, color) = log_kind_style(entry.kind);
        let repeat = if entry.repeat > 1 {
            format!(" ×{}", entry.repeat)
        } else {
            String::new()
        };
        let available = area
            .width
            .saturating_sub(9 + Span::raw(&repeat).width() as u16);
        lines.push(Line::from(vec![
            format!("{time}  ").fg(MUTED),
            format!("{glyph} ").fg(color),
            fit(&entry.text, available).fg(TEXT),
            repeat.fg(MUTED),
        ]));
    }
    frame.render_widget(Paragraph::new(lines), area);
}

pub fn thinking_meter_spans(level: ThinkingLevel) -> Vec<Span<'static>> {
    let filled = usize::from(level.filled_segments());
    let empty = 6usize.saturating_sub(filled);
    let color = thinking_color(level);
    let mut spans = Vec::with_capacity(3);
    if filled > 0 {
        spans.push(Span::styled("▮".repeat(filled), Style::default().fg(color)));
    }
    if empty > 0 {
        spans.push(Span::styled("▯".repeat(empty), Style::default().fg(MUTED)));
    }
    spans.push(Span::styled(
        format!(" {}", level.as_str()),
        Style::default().fg(color),
    ));
    spans
}

pub const fn thinking_color(level: ThinkingLevel) -> Color {
    match level {
        ThinkingLevel::Off => MUTED,
        ThinkingLevel::Minimal => BLUE,
        ThinkingLevel::Low => BLUE,
        ThinkingLevel::Medium => GREEN,
        ThinkingLevel::High => AMBER,
        ThinkingLevel::Xhigh => Color::Rgb(250, 179, 135),
        ThinkingLevel::Max => RED,
    }
}

/// Determine the context bar fill color: `<= 20%` green, `> 20% && <= 50%` yellow, `> 50%` red.
pub const fn context_bar_color(percent: u8) -> Color {
    if percent <= 20 {
        GREEN
    } else if percent <= 50 {
        AMBER
    } else {
        RED
    }
}

/// Build the 8-segment context bar (`▰`/`▱`) and percentage label.
pub fn context_bar_spans(percent: Option<u8>) -> Vec<Span<'static>> {
    match percent {
        Some(pct) => {
            let clamped = pct.min(100);
            let filled = ((f64::from(clamped) / 100.0) * 8.0).round() as usize;
            let filled = filled.min(8);
            let empty = 8usize.saturating_sub(filled);
            let color = context_bar_color(clamped);
            let mut spans = Vec::with_capacity(3);
            if filled > 0 {
                spans.push(Span::styled("▰".repeat(filled), Style::default().fg(color)));
            }
            if empty > 0 {
                spans.push(Span::styled("▱".repeat(empty), Style::default().fg(MUTED)));
            }
            spans.push(Span::styled(
                format!(" {clamped:>3}%"),
                Style::default().fg(color),
            ));
            spans
        }
        None => vec![
            Span::styled("▱".repeat(8), Style::default().fg(MUTED)),
            Span::styled("  --%", Style::default().fg(MUTED)),
        ],
    }
}

const fn log_kind_style(kind: LogEntryKind) -> (&'static str, Color) {
    match kind {
        LogEntryKind::Prompt => ("›", BLUE),
        LogEntryKind::Create => ("+", GREEN),
        LogEntryKind::Edit => ("~", AMBER),
        LogEntryKind::Delete => ("-", RED),
        LogEntryKind::Shell => ("$", ACCENT),
        LogEntryKind::TestPass => ("✓", GREEN),
        LogEntryKind::TestFail => ("✗", RED),
        LogEntryKind::ReadBurst => ("▸", BLUE),
        LogEntryKind::Info => ("·", MUTED),
    }
}

fn render_sprite(
    buf: &mut Buffer,
    area: Rect,
    agent: &AgentInfo,
    sprite_ids: Option<&HashMap<String, u32>>,
) {
    if let Some(id) = sprite_ids.and_then(|map| map.get(&agent.block_id)).copied() {
        KittySpriteBank::render_placeholder(buf, area, id);
        return;
    }

    // Fallback 4x2 badge for non-Kitty backends and deterministic snapshot tests.
    let color = state_color(agent.state);
    let top = match agent.harness {
        Harness::Pi => "[pi]",
        Harness::Claude => "[cl]",
        Harness::Codex => "[cx]",
        Harness::Antigravity => "[ag]",
    };
    let bot = match agent.state {
        AgentState::Blocked => " !! ",
        AgentState::Error => " xx ",
        AgentState::Working => " .. ",
        AgentState::Done => " ok ",
        AgentState::Idle => " zz ",
    };
    Paragraph::new(Line::styled(
        top,
        Style::default().fg(color).add_modifier(Modifier::BOLD),
    ))
    .render(Rect::new(area.x, area.y, area.width.min(SPRITE_W), 1), buf);
    if area.height >= 2 {
        Paragraph::new(Line::styled(bot, Style::default().fg(color))).render(
            Rect::new(area.x, area.y + 1, area.width.min(SPRITE_W), 1),
            buf,
        );
    }
}

const fn state_color(state: AgentState) -> Color {
    match state {
        AgentState::Blocked => AMBER,
        AgentState::Error => RED,
        AgentState::Working => BLUE,
        AgentState::Done => GREEN,
        AgentState::Idle => MUTED,
    }
}

#[cfg(test)]
pub(super) mod tests {
    use ratatui::{Terminal, backend::TestBackend};

    use super::*;
    use crate::dashboard::{types::LogEntry, ui};

    pub(in crate::dashboard::ui) fn sample_agent(
        block_id: &str,
        session: &str,
        window: &str,
        harness: Harness,
        state: AgentState,
    ) -> AgentInfo {
        AgentInfo {
            block_id: block_id.into(),
            session_id: format!("session:{session}"),
            session_label: session.into(),
            session_order: 0,
            window_id: format!("window:{window}"),
            window_label: window.into(),
            window_order: 0,
            pane_label: format!("{}-pane", harness.display_name()),
            minimized_layer_id: None,
            harness,
            state,
            blocked_kind: (state == AgentState::Blocked).then(|| "permission".into()),
            status_msg: Some("Running tests".into()),
            long_idle: false,
            model: Some("claude-sonnet-4".into()),
            thinking: Some(ThinkingLevel::Medium),
            context_percent: Some(35),
            log_entries: vec![
                LogEntry {
                    minute: "14:02".into(),
                    kind: LogEntryKind::Prompt,
                    text: "Fix unit tests".into(),
                    repeat: 1,
                },
                LogEntry {
                    minute: "14:02".into(),
                    kind: LogEntryKind::ReadBurst,
                    text: "read 4 files".into(),
                    repeat: 1,
                },
                LogEntry {
                    minute: "14:03".into(),
                    kind: LogEntryKind::Edit,
                    text: "src/main.rs".into(),
                    repeat: 2,
                },
            ],
        }
    }

    fn render_to_string(state: &mut DashboardState, width: u16, height: u16) -> String {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| ui::render(frame, state, None, 1_700_000_000))
            .unwrap();
        let buf = terminal.backend().buffer();
        let mut lines = Vec::new();
        for y in 0..height {
            let mut row = String::new();
            for x in 0..width {
                row.push_str(buf[(x, y)].symbol());
            }
            lines.push(row.trim_end().to_string());
        }
        lines.join("\n")
    }

    #[test]
    fn context_bar_and_thinking_meter_thresholds() {
        assert_eq!(context_bar_color(14), GREEN);
        assert_eq!(context_bar_color(20), GREEN);
        assert_eq!(context_bar_color(35), AMBER);
        assert_eq!(context_bar_color(50), AMBER);
        assert_eq!(context_bar_color(65), RED);

        let meter = thinking_meter_spans(ThinkingLevel::Medium);
        let text: String = meter.iter().map(|s| s.content.as_ref()).collect();
        assert_eq!(text, "▮▮▮▯▯▯ medium");
    }

    #[test]
    fn snapshot_empty_agents_tab() {
        let mut state = DashboardState::new();
        let out = render_to_string(&mut state, 80, 12);
        insta::assert_snapshot!(out);
    }

    #[test]
    fn snapshot_collapsed_agents_card_records_hits() {
        let mut state = DashboardState::new();
        state.set_agents(vec![
            sample_agent("b1", "work", "dev", Harness::Pi, AgentState::Blocked),
            sample_agent("b2", "work", "dev", Harness::Claude, AgentState::Working),
        ]);
        let out = render_to_string(&mut state, 80, 12);
        insta::assert_snapshot!(out);
        assert_eq!(
            state.hit_map.hit_test(15, 0),
            Some(HitTarget::Tab(crate::dashboard::state::Tab::Agents))
        );
        assert_eq!(
            state.hit_map.hit_test(5, 3),
            Some(HitTarget::CollapsedSprite(0, 0))
        );
    }

    #[test]
    fn compact_details_fit_five_activity_rows_in_ten_lines() {
        let mut agent = sample_agent("b1", "work", "dev", Harness::Pi, AgentState::Working);
        agent.model = Some("gpt-6.3-astra".into());
        agent.log_entries.extend(agent.log_entries.clone());
        let rows = details_rows(&agent, 32, 10);
        assert_eq!(rows[1].trim(), "gpt-6.3-astra ▮▮▮▯▯▯ medium");
        assert!(rows[2].contains("Context"));
        assert!(rows[5].contains("read 4 files"));
        assert!(rows[9].contains("src/main.rs"));
    }

    fn details_rows(agent: &AgentInfo, width: u16, height: u16) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|frame| render_details(frame, frame.area(), agent, false))
            .unwrap();
        let buf = terminal.backend().buffer();
        (0..height)
            .map(|y| (0..width).map(|x| buf[(x, y)].symbol()).collect::<String>())
            .collect()
    }

    #[test]
    fn details_hide_activity_without_room_for_header_and_row() {
        let agent = sample_agent("b1", "work", "dev", Harness::Pi, AgentState::Working);
        for h in [3, 4] {
            let text = details_rows(&agent, 40, h).join("\n");
            assert!(text.contains("Context"), "h={h}");
            assert!(!text.contains("Activity"), "h={h}");
            assert!(!text.contains("Fix unit tests"), "h={h}");
            assert!(!text.contains("src/main.rs"), "h={h}");
        }
        let rows = details_rows(&agent, 40, 5);
        assert!(rows[3].contains("Activity"));
        assert!(rows[4].contains("src/main.rs") || rows[4].contains("×2"));

        let mut empty = agent.clone();
        empty.log_entries.clear();
        for h in [3, 4] {
            let text = details_rows(&empty, 40, h).join("\n");
            assert!(!text.contains("No activity yet"), "h={h}");
        }
        assert!(details_rows(&empty, 40, 5)[4].contains("No activity yet"));
    }

    #[test]
    fn details_heights_9_and_10_layout() {
        let agent = sample_agent("b1", "work", "dev", Harness::Pi, AgentState::Working);
        let nine = details_rows(&agent, 40, 9);
        assert!(nine[3].contains("Activity"));
        let ten = details_rows(&agent, 40, 10);
        assert!(ten[3].trim().is_empty());
        assert!(ten[4].contains("Activity"));
    }

    #[test]
    fn details_keep_context_percent_and_drop_meter_when_narrow() {
        let mut agent = sample_agent("b1", "work", "dev", Harness::Pi, AgentState::Working);
        agent.model = Some("gpt-6.3-astra".into());
        assert_eq!(details_rows(&agent, 6, 5)[2].trim(), "35%");
        // Full width: long label and bar.
        let wide = details_rows(&agent, 32, 5);
        assert!(wide[2].contains("Context") && wide[2].contains("35%"));
        // Narrow: compact label with bar.
        let mid = details_rows(&agent, 20, 5);
        assert!(mid[2].contains("Ctx") && mid[2].contains('▰') && mid[2].contains("35%"));
        // Very narrow: bar dropped, number kept; meter dropped, model kept.
        let tiny = details_rows(&agent, 12, 5);
        assert!(tiny[2].contains("Ctx 35%"));
        assert!(!tiny[2].contains('▰'));
        assert!(!tiny[1].contains('▮'));
        assert!(tiny[1].contains("gpt-6.3"));
    }

    #[test]
    fn details_missing_model_context_and_thinking() {
        let mut agent = sample_agent("b1", "work", "dev", Harness::Pi, AgentState::Working);
        agent.model = None;
        agent.thinking = None;
        agent.context_percent = None;
        let rows = details_rows(&agent, 30, 5);
        assert!(rows[1].contains("Model unavailable"));
        assert!(!rows[1].contains('▮'));
        assert!(rows[2].contains("--%"));
        let tiny = details_rows(&agent, 10, 5);
        assert!(tiny[2].contains("Ctx --%"));
    }

    #[test]
    fn snapshot_expanded_wide_agents_card() {
        let mut state = DashboardState::new();
        state.set_agents(vec![
            sample_agent("b1", "work", "dev", Harness::Pi, AgentState::Blocked),
            sample_agent("b2", "work", "dev", Harness::Codex, AgentState::Done),
        ]);
        state
            .expanded
            .insert(("session:work".into(), "window:dev".into()));
        state.focus = Focus::Agent { group: 0, agent: 0 };
        let out = render_to_string(&mut state, 96, 16);
        insta::assert_snapshot!(out);
    }

    #[test]
    fn snapshot_hovered_expanded_agents_card() {
        let mut state = expanded_pair();
        let out = render_to_string(&mut state, 96, 16);
        insta::assert_snapshot!(out);
    }

    /// Two groups, the first expanded with two agents, focus at group level.
    fn expanded_pair() -> DashboardState {
        let mut state = DashboardState::new();
        state.set_agents(vec![
            sample_agent("b1", "work", "dev", Harness::Pi, AgentState::Blocked),
            sample_agent("b2", "work", "dev", Harness::Codex, AgentState::Done),
            sample_agent("b3", "home", "etc", Harness::Claude, AgentState::Idle),
        ]);
        state.expanded.insert(state.groups[0].key.clone());
        state
    }

    fn draw(
        state: &mut DashboardState,
        width: u16,
        height: u16,
        ids: Option<&HashMap<String, u32>>,
    ) -> Buffer {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|frame| ui::render(frame, state, ids, 1_700_000_000))
            .unwrap();
        terminal.backend().buffer().clone()
    }

    fn row_text(buf: &Buffer, y: u16) -> String {
        (0..buf.area.width).map(|x| buf[(x, y)].symbol()).collect()
    }

    /// Style of the first cell of `needle` on row `y`.
    fn style_of(buf: &Buffer, y: u16, needle: &str) -> Style {
        let row = row_text(buf, y);
        let at = row
            .find(needle)
            .unwrap_or_else(|| panic!("{needle:?} not in {row:?}"));
        buf[(row[..at].chars().count() as u16, y)].style()
    }

    fn top_rows(buf: &Buffer) -> Vec<u16> {
        (0..buf.area.height)
            .filter(|&y| row_text(buf, y).contains('╭'))
            .collect()
    }

    const ENTERED: Focus = Focus::Agent { group: 0, agent: 0 };

    #[test]
    fn card_titles_and_styles_follow_focus() {
        for width in [60, 96] {
            let mut state = expanded_pair();
            let buf = draw(&mut state, width, 40, None);
            let tops = top_rows(&buf);
            assert!(row_text(&buf, tops[0]).contains("╭ › work · dev ─"));
            for needle in ["› ", "work"] {
                let style = style_of(&buf, tops[0], needle);
                assert_eq!((style.fg, style.bg), (Some(ACCENT), Some(SELECTED)));
                assert!(style.add_modifier.contains(Modifier::BOLD));
            }
            assert_eq!(style_of(&buf, tops[0], "╭").fg, Some(ACCENT));
            assert_eq!(style_of(&buf, tops[0], "▾").fg, Some(SECONDARY));

            state.focus = ENTERED;
            let buf = draw(&mut state, width, 40, None);
            assert_eq!(top_rows(&buf), tops, "entering must not shift cards");
            let title = row_text(&buf, tops[0]);
            assert!(title.contains("╭  AGENT  work · dev ─"), "{title}");
            assert!(!title.contains('›'));
            let chip = style_of(&buf, tops[0], "AGENT");
            assert_eq!((chip.fg, chip.bg), (Some(SELECTED), Some(ACCENT)));
            let name = style_of(&buf, tops[0], "work");
            assert_eq!((name.fg, name.bg), (Some(ACCENT), Some(Color::Reset)));
            assert_eq!(style_of(&buf, tops[0], "▾").fg, Some(SECONDARY));

            // The other card carries no cue in either state.
            assert!(row_text(&buf, tops[1]).contains("╭ home · etc ─"));
            assert_eq!(style_of(&buf, tops[1], "home").fg, Some(TEXT));
            assert_eq!(style_of(&buf, tops[1], "╭").fg, Some(BORDER));
            assert_eq!(style_of(&buf, tops[1], "▸").fg, Some(SECONDARY));
        }
    }

    #[test]
    fn narrow_titles_drop_count_then_chip_then_name() {
        let state = expanded_pair();
        let titles = |focus, width| {
            let (left, right) = card_titles(&state.groups[0], true, focus, true, width);
            assert!(left.width() + right.width() <= usize::from(width));
            format!("{left}|{right}")
        };
        // " work · dev " is 12 columns, the chip 8 and " 2 agents  ▾ " 13.
        assert_eq!(titles(ENTERED, 33), "  AGENT  work · dev | 2 agents  ▾ ");
        assert_eq!(titles(ENTERED, 32), "  AGENT  work · dev | ▾ ");
        assert_eq!(titles(ENTERED, 23), "  AGENT  work · dev | ▾ ");
        assert_eq!(titles(ENTERED, 22), "  A  work · dev | ▾ ");
        assert_eq!(titles(ENTERED, 19), "  A  work · dev | ▾ ");
        assert_eq!(titles(ENTERED, 18), "  A  work · de…| ▾ ");
        assert_eq!(titles(ENTERED, 8), "  A …| ▾ ");
        assert_eq!(titles(Focus::Group(0), 17), " › work · dev | ▾ ");
        assert_eq!(titles(Focus::Group(0), 16), " › work · de…| ▾ ");
        assert_eq!(titles(Focus::Group(0), 8), " › w…| ▾ ");
    }

    #[test]
    fn wide_characters_are_measured_in_columns() {
        let mut state = expanded_pair();
        state.groups[0].session_label = "日本語".into();
        let (left, right) = card_titles(&state.groups[0], true, ENTERED, true, 25);
        assert_eq!(left.to_string(), "  AGENT  日本語 · dev ");
        assert_eq!(left.width() + right.width(), 25);
        let (left, _) = card_titles(&state.groups[0], true, ENTERED, true, 16);
        assert_eq!(left.to_string(), "  A  日本語 …");
    }

    #[test]
    fn focus_cue_survives_tiny_viewports() {
        for (width, height) in [(10, 5), (20, 5), (36, 5), (96, 5), (96, 6)] {
            let mut state = expanded_pair();
            state.ensure_focus_visible = true;
            let buf = draw(&mut state, width, height, None);
            let title = row_text(&buf, top_rows(&buf)[0]);
            assert!(title.contains("› ") && title.contains('▾'), "{title}");

            state.focus = ENTERED;
            let buf = draw(&mut state, width, height, None);
            let y = top_rows(&buf)[0];
            let title = row_text(&buf, y);
            assert!(title.contains(" A") && title.contains('▾'), "{title}");
            assert_eq!(style_of(&buf, y, "A").bg, Some(ACCENT));
        }
    }

    #[test]
    fn only_an_entered_group_marks_a_row_and_drops_the_preview_label() {
        for width in [60, 96] {
            let mut state = expanded_pair();
            let marked = |buf: &Buffer| {
                (0..buf.area.height)
                    .filter(|&y| row_text(buf, y).contains("│›"))
                    .collect::<Vec<_>>()
            };
            let text = |buf: &Buffer| {
                (0..buf.area.height)
                    .map(|y| row_text(buf, y))
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            let hovered = draw(&mut state, width, 40, None);
            assert!(marked(&hovered).is_empty());
            assert!(text(&hovered).contains("Preview · pi-pane"));
            assert!(text(&hovered).contains("Pi · pi-pane"));

            // Expanded, but another group has focus.
            state.focus = Focus::Group(1);
            let unfocused = draw(&mut state, width, 40, None);
            assert!(marked(&unfocused).is_empty());
            assert!(text(&unfocused).contains("Preview · pi-pane"));

            state.focus = ENTERED;
            let entered = draw(&mut state, width, 40, None);
            assert!(!text(&entered).contains("Preview"));
            assert!(text(&entered).contains("Pi · pi-pane"));
            let rows = marked(&entered);
            assert_eq!(rows.len(), 1);
            for y in [rows[0], rows[0] + 1] {
                assert_eq!(entered[(3, y)].bg, SELECTED);
                assert_eq!(hovered[(3, y)].bg, Color::Reset);
            }
        }
    }

    #[test]
    fn selecting_a_row_keeps_sprite_ids() {
        let ids = HashMap::from([("b1".to_owned(), 0x01_02_03), ("b2".to_owned(), 7)]);
        let mut state = expanded_pair();
        let hovered = draw(&mut state, 96, 40, Some(&ids));
        state.focus = ENTERED;
        let entered = draw(&mut state, 96, 40, Some(&ids));
        let y = (0..40)
            .find(|&y| row_text(&entered, y).contains("│›"))
            .unwrap();
        for row in [y, y + 1] {
            // Inset, border and cursor come before the sprite.
            for x in 3..3 + SPRITE_W {
                assert_eq!(entered[(x, row)].fg, hovered[(x, row)].fg);
                assert_eq!(entered[(x, row)].fg, Color::Rgb(1, 2, 3));
                assert_eq!(entered[(x, row)].symbol(), hovered[(x, row)].symbol());
            }
        }
    }

    #[test]
    fn focused_row_stays_clickable_in_a_crowded_sidebar() {
        let mut state = DashboardState::new();
        state.set_agents(
            (0..12)
                .map(|i| {
                    sample_agent(
                        &format!("b{i}"),
                        "work",
                        "dev",
                        Harness::Pi,
                        AgentState::Working,
                    )
                })
                .collect(),
        );
        state.expanded.insert(state.groups[0].key.clone());
        state.focus = Focus::Agent {
            group: 0,
            agent: 11,
        };
        for width in [36, 79, 80, 96] {
            let out = render_to_string(&mut state, width, 18);
            assert!(out.contains("Esc Back"));
            assert!(out.contains("Activity"));
            assert!(
                (0..18).any(|y| state.hit_map.hit_test(4, y) == Some(HitTarget::AgentRow(0, 11)))
            );
            assert!(
                (0..18)
                    .any(|y| state.hit_map.hit_test(width - 4, y)
                        == Some(HitTarget::GroupChevron(0)))
            );
        }
    }

    #[test]
    fn snapshot_expanded_narrow_agents_card() {
        let mut state = DashboardState::new();
        state.set_agents(vec![sample_agent(
            "b1",
            "work",
            "dev",
            Harness::Pi,
            AgentState::Working,
        )]);
        state
            .expanded
            .insert(("session:work".into(), "window:dev".into()));
        state.focus = Focus::Agent { group: 0, agent: 0 };
        let out = render_to_string(&mut state, 60, 18);
        insta::assert_snapshot!(out);
    }
}
