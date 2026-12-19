//! Usage tab UI: rounded provider cards with branded borders and titles,
//! aligned `━`/`─` severity bars, percentages, reset countdowns and freshness.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Padding, Paragraph},
};

use super::theme;
use crate::dashboard::{
    state::DashboardState,
    usage::{Provider, ProviderSnapshot, UsageErrorKind, UsageWindow, format_countdown},
};

const CLAUDE_COLOR: Color = Color::Rgb(217, 119, 6);
const CODEX_COLOR: Color = Color::Rgb(16, 185, 129);
const AGY_COLOR: Color = Color::Rgb(66, 133, 244);

const MAX_LABEL_W: usize = 16;
const PERCENT_W: usize = 4; // "100%"
const MIN_BAR_W: usize = 6;
const MAX_BAR_W: usize = 40;
/// Inner width at or above which a one-column inset is added inside the border.
const INSET_MIN_INNER_W: u16 = 24;

fn provider_color(provider: Provider) -> Color {
    match provider {
        Provider::Claude => CLAUDE_COLOR,
        Provider::Codex => CODEX_COLOR,
        Provider::Agy => AGY_COLOR,
    }
}

fn provider_title(provider: Provider) -> &'static str {
    match provider {
        Provider::Claude => "Claude",
        Provider::Codex => "Codex",
        Provider::Agy => "Antigravity",
    }
}

/// Severity color using the **unrounded** percentage:
/// `<= 60%` green, `> 60% && <= 80%` amber, `> 80%` red.
pub fn usage_bar_color(percent: f64) -> Color {
    if percent <= 60.0 {
        theme::GREEN
    } else if percent <= 80.0 {
        theme::AMBER
    } else {
        theme::RED
    }
}

/// Build a `━` filled / `─` empty bar of exactly `width` cells.
pub fn usage_bar_spans(percent: f64, width: usize) -> Vec<Span<'static>> {
    let clamped = if percent.is_nan() {
        0.0
    } else {
        percent.clamp(0.0, 100.0)
    };
    let filled = (((clamped / 100.0) * width as f64).round() as usize).min(width);
    let empty = width - filled;
    let mut spans = Vec::with_capacity(2);
    if filled > 0 {
        spans.push(Span::styled(
            "━".repeat(filled),
            Style::default().fg(usage_bar_color(clamped)),
        ));
    }
    if empty > 0 {
        spans.push(Span::styled(
            "─".repeat(empty),
            Style::default().fg(theme::BORDER),
        ));
    }
    spans
}

fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    if max == 0 {
        return String::new();
    }
    let mut out: String = text.chars().take(max - 1).collect();
    out.push('…');
    out
}

fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let wl = word.chars().count();
        let cl = cur.chars().count();
        if cl > 0 && cl + 1 + wl <= width {
            cur.push(' ');
            cur.push_str(word);
            continue;
        }
        if cl > 0 {
            lines.push(std::mem::take(&mut cur));
        }
        let mut rest: Vec<char> = word.chars().collect();
        while rest.len() > width {
            lines.push(rest.drain(..width).collect());
        }
        cur = rest.into_iter().collect();
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

fn format_age(secs: i64) -> String {
    let secs = secs.max(0);
    if secs < 60 {
        "just now".into()
    } else if secs < 3600 {
        format!("{}m ago", secs / 60)
    } else if secs < 86_400 {
        format!("{}h ago", secs / 3600)
    } else {
        format!("{}d ago", secs / 86_400)
    }
}

/// Freshness text from timestamps that actually exist; `None` when there are none.
fn freshness_text(snap: &ProviderSnapshot, now: i64, compact: bool) -> Option<String> {
    let (prefix, ts) = if let Some(t) = snap.updated_at {
        ("updated", t)
    } else {
        ("checked", snap.attempt_at?)
    };
    let age = format_age(now - ts);
    let base = if compact {
        age
    } else if age == "just now" {
        format!("{prefix} just now")
    } else {
        format!("{prefix} {age}")
    };
    Some(if snap.stale && !compact {
        format!("stale · {base}")
    } else if snap.stale {
        format!("stale {base}")
    } else {
        base
    })
}

fn error_message(kind: UsageErrorKind) -> &'static str {
    match kind {
        UsageErrorKind::NoAuth => "Not signed in",
        UsageErrorKind::Expired => "Login expired",
        UsageErrorKind::RateLimited(_) => "Rate limited; retry scheduled",
        UsageErrorKind::HttpError => "Usage service error",
        UsageErrorKind::Network => "Network unavailable",
        UsageErrorKind::Unavailable => "Usage unavailable",
    }
}

fn muted() -> Style {
    Style::default().fg(theme::MUTED)
}

fn window_lines(windows: &[UsageWindow], width: usize, now: i64) -> Vec<Line<'static>> {
    let label_w = windows
        .iter()
        .map(|w| w.label.chars().count())
        .max()
        .unwrap_or(0)
        .min(MAX_LABEL_W)
        .min(width.saturating_sub(MIN_BAR_W + PERCENT_W + 2).max(1));
    let resets: Vec<Option<String>> = windows
        .iter()
        .map(|w| w.resets_at.map(|r| format_countdown(r, now)))
        .collect();
    let max_reset = resets
        .iter()
        .flatten()
        .map(|s| s.chars().count())
        .max()
        .unwrap_or(0);
    // Fixed columns: label, space, bar, space, percent.
    let fixed = label_w + 1 + 1 + PERCENT_W;
    let full_extra = if max_reset > 0 { 2 + 7 + max_reset } else { 0 }; // "  resets X"
    let short_extra = if max_reset > 0 { 1 + max_reset } else { 0 };
    #[derive(PartialEq)]
    enum Mode {
        Full,
        Short,
        Wrapped,
    }
    let mode = if width >= fixed + full_extra + MIN_BAR_W {
        Mode::Full
    } else if width >= fixed + short_extra + MIN_BAR_W {
        Mode::Short
    } else {
        Mode::Wrapped
    };
    let extra = match mode {
        Mode::Full => full_extra,
        Mode::Short => short_extra,
        Mode::Wrapped => 0,
    };
    let bar_w = width.saturating_sub(fixed + extra).clamp(1, MAX_BAR_W);

    let mut lines = Vec::new();
    for (win, reset) in windows.iter().zip(resets) {
        let clamped = win.percent.clamp(0.0, 100.0);
        let color = usage_bar_color(clamped);
        let pct = if clamped.is_nan() {
            0
        } else {
            clamped.round() as u32
        };
        let mut spans = vec![Span::styled(
            format!("{:<label_w$} ", truncate(&win.label, label_w)),
            Style::default().fg(theme::TEXT),
        )];
        spans.extend(usage_bar_spans(win.percent, bar_w));
        spans.push(Span::styled(
            format!(" {pct:>3}%"),
            Style::default().fg(color),
        ));
        if let Some(cd) = &reset {
            match mode {
                Mode::Full => spans.push(Span::styled(format!("  resets {cd}"), muted())),
                Mode::Short => spans.push(Span::styled(format!(" {cd}"), muted())),
                Mode::Wrapped => {}
            }
        }
        lines.push(Line::from(spans));
        if mode == Mode::Wrapped
            && let Some(cd) = reset
        {
            lines.push(Line::from(Span::styled(
                if label_w + 8 + cd.len() <= width {
                    format!("{}resets {cd}", " ".repeat(label_w + 1))
                } else {
                    format!("↻ {cd}")
                },
                muted(),
            )));
        }
    }
    lines
}

fn card_lines(snapshot: Option<&ProviderSnapshot>, width: usize, now: i64) -> Vec<Line<'static>> {
    let Some(snap) = snapshot else {
        return vec![Line::styled("Loading usage…", muted())];
    };
    let mut lines = window_lines(&snap.windows, width, now);
    if let Some(kind) = snap.error {
        let color = if kind == UsageErrorKind::NoAuth {
            theme::AMBER
        } else {
            theme::RED
        };
        let mut msg = error_message(kind).to_string();
        if snap.stale && !snap.windows.is_empty() {
            msg.push_str(" · showing last known usage");
        }
        for (i, part) in wrap(&msg, width).into_iter().enumerate() {
            let style = if i == 0 {
                Style::default().fg(color).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(color)
            };
            lines.push(Line::from(Span::styled(part, style)));
        }
        if let Some(detail) = &snap.error_detail {
            for part in wrap(detail, width) {
                lines.push(Line::styled(part, muted()));
            }
        }
    } else if snap.windows.is_empty() {
        lines.push(Line::styled("No usage windows reported", muted()));
    }
    lines
}

fn inset_for(card_width: u16) -> u16 {
    // Border takes 2 columns; inset takes 2 more when there is room.
    if card_width.saturating_sub(2) >= INSET_MIN_INNER_W {
        1
    } else {
        0
    }
}

fn content_width(card_width: u16) -> usize {
    card_width
        .saturating_sub(2)
        .saturating_sub(inset_for(card_width) * 2) as usize
}

/// Render the Usage tab body (one rounded card per provider).
pub fn render(frame: &mut Frame, area: Rect, state: &DashboardState, now_epoch: i64) {
    let cards = Provider::ALL.map(|provider| {
        let snap = state.usage.iter().find(|s| s.provider == provider);
        let lines = card_lines(snap, content_width(area.width), now_epoch);
        (provider, snap, lines)
    });
    let required: usize = cards
        .iter()
        .map(|(_, _, lines)| lines.len().max(1) + 2)
        .sum();
    let spare = usize::from(area.height).saturating_sub(required);
    let gap = u16::from(spare >= cards.len() - 1);
    let padded = spare >= cards.len() * 3 - 1;
    let mut y = area.y;
    for (provider, snap, mut lines) in cards {
        if y >= area.bottom() {
            break;
        }
        if padded {
            lines.insert(0, Line::default());
            lines.push(Line::default());
        }
        let card_h = (lines.len() as u16).saturating_add(2).max(3);
        let h = card_h.min(area.bottom() - y);
        if h < 3 {
            break;
        }
        let card_rect = Rect::new(area.x, y, area.width, h);
        render_provider_card(frame, card_rect, provider, snap, lines, now_epoch);
        y = y.saturating_add(h + gap);
    }
}

fn render_provider_card(
    frame: &mut Frame,
    area: Rect,
    provider: Provider,
    snapshot: Option<&ProviderSnapshot>,
    lines: Vec<Line<'static>>,
    now_epoch: i64,
) {
    let color = provider_color(provider);
    let name = provider_title(provider);
    let title = Line::from(vec![
        Span::styled(" ● ", Style::default().fg(color)),
        Span::styled(
            format!("{name} "),
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        ),
    ]);
    let mut block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(color)
        .padding(Padding::horizontal(inset_for(area.width)))
        .title_top(title);

    // Border corners take 2 columns; keep one cell of breathing room around the title.
    let room = (area.width as usize).saturating_sub(2 + name.chars().count() + 3 + 1);
    if let Some(snap) = snapshot {
        let fresh = [false, true]
            .into_iter()
            .filter_map(|compact| freshness_text(snap, now_epoch, compact))
            .map(|t| format!(" {t} "))
            .find(|t| t.chars().count() <= room);
        // Prefer the full text, which is first in the filter order.
        if let Some(text) = fresh {
            block = block.title_top(Line::from(Span::styled(text, muted())).right_aligned());
        }
    }

    let inner = block.inner(area);
    frame.render_widget(block, area);
    if provider == Provider::Agy && area.width >= 2 {
        paint_gradient(frame, area);
    }
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    frame.render_widget(Paragraph::new(lines), inner);
}

/// Walk clockwise, blending back to blue at the seam. Leave title and age spans alone.
fn paint_gradient(frame: &mut Frame, area: Rect) {
    let right = area.right() - 1;
    let bottom = area.bottom() - 1;
    let perimeter = (area.x..right)
        .map(|x| (x, area.y))
        .chain((area.y..bottom).map(|y| (right, y)))
        .chain((area.x + 1..=right).rev().map(|x| (x, bottom)))
        .chain((area.y + 1..=bottom).rev().map(|y| (area.x, y)));
    let length = 2 * (usize::from(area.width) + usize::from(area.height) - 2);
    let buf = frame.buffer_mut();
    for (i, pos) in perimeter.enumerate() {
        let cell = &mut buf[pos];
        if matches!(cell.symbol(), "─" | "│" | "╭" | "╮" | "╰" | "╯") {
            cell.set_fg(gradient_color(i, length));
        }
    }
}

fn gradient_color(index: usize, length: usize) -> Color {
    const STOPS: [[usize; 3]; 4] = [[66, 133, 244], [234, 67, 53], [251, 188, 5], [52, 168, 83]];
    let scaled = index * STOPS.len();
    let stop = scaled / length;
    let weight = scaled % length;
    let from = STOPS[stop];
    let to = STOPS[(stop + 1) % STOPS.len()];
    let blend =
        |c: usize| ((from[c] * (length - weight) + to[c] * weight + length / 2) / length) as u8;
    Color::Rgb(blend(0), blend(1), blend(2))
}

#[cfg(test)]
mod tests {
    use ratatui::{Terminal, backend::TestBackend};

    use super::*;
    use crate::dashboard::{
        state::{HitTarget, Tab},
        ui,
    };

    const NOW: i64 = 1_700_000_000;

    fn win(label: &str, percent: f64, resets: Option<i64>) -> UsageWindow {
        UsageWindow {
            label: label.into(),
            percent,
            resets_at: resets,
        }
    }

    fn snap(provider: Provider) -> ProviderSnapshot {
        ProviderSnapshot {
            provider,
            windows: Vec::new(),
            error: None,
            error_detail: None,
            updated_at: None,
            attempt_at: None,
            stale: false,
        }
    }

    fn text(line: &Line) -> String {
        line.spans.iter().map(|s| s.content.as_ref()).collect()
    }

    #[test]
    fn severity_thresholds_use_unrounded_percent() {
        assert_eq!(usage_bar_color(60.0), theme::GREEN);
        assert_eq!(usage_bar_color(60.1), theme::AMBER);
        assert_eq!(usage_bar_color(80.0), theme::AMBER);
        assert_eq!(usage_bar_color(80.1), theme::RED);
    }

    #[test]
    fn bar_fills_proportionally_at_requested_width() {
        for width in [1usize, 6, 17, 40] {
            let spans = usage_bar_spans(50.0, width);
            let all: String = spans.iter().map(|s| s.content.as_ref()).collect();
            assert_eq!(all.chars().count(), width);
        }
        let spans = usage_bar_spans(25.0, 8);
        assert_eq!(spans[0].content, "━━");
        assert_eq!(spans[0].style.fg, Some(theme::GREEN));
        assert_eq!(spans[1].content, "──────");
        assert_eq!(spans[1].style.fg, Some(theme::BORDER));
    }

    #[test]
    fn bars_align_across_rows_and_fit_width() {
        let wins = vec![
            win("5hr", 45.0, Some(NOW + 27 * 60)),
            win("1week", 72.4, Some(NOW + 2 * 86_400 + 5 * 3600)),
        ];
        for width in [60usize, 30, 20, 12, 8] {
            let lines = window_lines(&wins, width, NOW);
            for l in &lines {
                assert!(text(l).chars().count() <= width, "{width}: {}", text(l));
            }
            let all: String = lines.iter().map(text).collect::<Vec<_>>().join("\n");
            assert!(all.contains("45%") && all.contains("72%"), "{width}: {all}");
            assert!(
                all.contains("27m") && all.contains("2d5h"),
                "{width}: {all}"
            );
        }
        let lines = window_lines(&wins, 60, NOW);
        assert_eq!(text(&lines[0]).find('%'), text(&lines[1]).find('%'));
    }

    #[test]
    fn freshness_uses_available_timestamps_only() {
        let mut s = snap(Provider::Claude);
        assert_eq!(freshness_text(&s, NOW, false), None);
        s.attempt_at = Some(NOW - 300);
        assert_eq!(freshness_text(&s, NOW, false).unwrap(), "checked 5m ago");
        s.updated_at = Some(NOW - 7200);
        s.stale = true;
        assert_eq!(
            freshness_text(&s, NOW, false).unwrap(),
            "stale · updated 2h ago"
        );
        assert_eq!(freshness_text(&s, NOW, true).unwrap(), "stale 2h ago");
    }

    #[test]
    fn errors_are_human_readable_and_keep_stale_windows() {
        let mut s = snap(Provider::Codex);
        s.windows = vec![win("5hr", 91.0, None)];
        s.error = Some(UsageErrorKind::Network);
        s.error_detail = Some("timed out".into());
        s.stale = true;
        let all: String = card_lines(Some(&s), 40, NOW)
            .iter()
            .map(text)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(all.contains("91%"));
        assert!(all.contains("Network unavailable"));
        assert!(all.contains("last known"));
        assert!(all.contains("timed out"));
        assert!(!all.contains("[network]"));

        let mut n = snap(Provider::Agy);
        n.error = Some(UsageErrorKind::NoAuth);
        let all = text(&card_lines(Some(&n), 30, NOW)[0]);
        assert_eq!(all, "Not signed in");
    }

    #[test]
    fn snapshot_usage_tab_cards_and_refresh_hit() {
        let mut state = DashboardState::new();
        state.active_tab = Tab::Usage;
        let mut c = snap(Provider::Claude);
        c.windows = vec![
            win("5hr", 45.0, Some(NOW + 600)),
            win("1week", 72.0, Some(NOW + 180000)),
        ];
        c.updated_at = Some(NOW - 60);
        let mut a = snap(Provider::Agy);
        a.error = Some(UsageErrorKind::NoAuth);
        state.set_usage(vec![c, a]);

        let mut terminal = Terminal::new(TestBackend::new(60, 24)).unwrap();
        terminal
            .draw(|frame| ui::render(frame, &mut state, None, NOW))
            .unwrap();
        let buf = terminal.backend().buffer();
        let mut rows = Vec::new();
        for y in 0..24 {
            rows.push((0..60).map(|x| buf[(x, y)].symbol()).collect::<String>());
        }
        let all = rows.join("\n");
        insta::assert_snapshot!(all);
        for needle in [
            "Claude",
            "Codex",
            "Antigravity",
            "updated 1m ago",
            "Not signed in",
        ] {
            assert!(all.contains(needle), "missing {needle}\n{all}");
        }
        let corner = rows.iter().position(|r| r.contains('╭')).unwrap() as u16;
        let x = rows[corner as usize]
            .chars()
            .position(|c| c == '╭')
            .unwrap() as u16;
        assert_eq!(buf[(x, corner)].fg, CLAUDE_COLOR);
        let row = |name: &str| rows.iter().position(|r| r.contains(name)).unwrap() as u16;
        assert_eq!(buf[(x, row("Codex"))].fg, CODEX_COLOR);
        let agy = row("Antigravity");
        assert_eq!(buf[(x, agy)].fg, AGY_COLOR);
        assert_ne!(buf[(58, agy)].fg, AGY_COLOR);
        assert_eq!(buf[(x + 4, agy)].fg, AGY_COLOR);

        // Refresh target must exist in the header, wherever it is drawn.
        let hit_x = (0..60u16)
            .find(|x| state.hit_map.hit_test(*x, 0) == Some(HitTarget::UsageRefresh))
            .expect("refresh hit target");
        assert_eq!(
            buf[(hit_x, 0)].symbol().to_lowercase(),
            "r",
            "hit target should start at the 'r' key hint"
        );
    }

    #[test]
    fn gradient_interpolates_between_all_four_stops() {
        assert_eq!(gradient_color(0, 8), AGY_COLOR);
        assert_eq!(gradient_color(1, 8), Color::Rgb(150, 100, 149));
        assert_eq!(gradient_color(2, 8), Color::Rgb(234, 67, 53));
        assert_eq!(gradient_color(4, 8), Color::Rgb(251, 188, 5));
        assert_eq!(gradient_color(6, 8), Color::Rgb(52, 168, 83));
        assert_eq!(gradient_color(7, 8), Color::Rgb(59, 151, 164));
    }

    #[test]
    fn render_handles_tiny_areas_without_panic() {
        let state = DashboardState::new();
        for (w, h) in [(1u16, 1u16), (6, 3), (14, 5), (20, 8)] {
            let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
            terminal.draw(|f| render(f, f.area(), &state, NOW)).unwrap();
        }
    }
}
