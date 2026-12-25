//! Shared dashboard navigation and responsive chrome.
pub mod agents;
mod theme;
pub mod usage;

use super::state::{DashboardState, Focus, HitTarget, Tab};
use ratatui::{
    Frame,
    layout::Rect,
    style::Stylize,
    text::{Line, Span},
};
use std::collections::HashMap;
use theme::{ACCENT, AMBER, MUTED, SECONDARY, SELECTED, TEXT};

pub fn render(
    frame: &mut Frame,
    state: &mut DashboardState,
    sprite_ids: Option<&HashMap<String, u32>>,
    now_epoch: i64,
) {
    state.hit_map.clear();
    let area = frame.area();
    if area.width < 10 || area.height < 4 {
        return;
    }
    let inset = u16::from(area.width >= 32);
    let x = area.x + inset;
    let w = area.width - 2 * inset;
    render_header(frame, Rect::new(x, area.y, w, 1), state);
    let gap = u16::from(area.height >= 18);
    let body = Rect::new(x, area.y + 1 + gap, w, area.height - 2 - 2 * gap);
    match state.active_tab {
        Tab::Agents => agents::render(frame, body, state, sprite_ids),
        Tab::Usage => usage::render(frame, body, state, now_epoch),
    }
    render_footer(frame, Rect::new(x, area.bottom() - 1, w, 1), state);
}

fn render_header(frame: &mut Frame, area: Rect, state: &mut DashboardState) {
    let mut x = area.x;
    if area.width >= 38 {
        let brand = Line::from(vec!["◈ ".fg(ACCENT), "pane-mux".fg(SECONDARY).bold()]);
        x += brand.width() as u16 + 3;
        frame.render_widget(brand, area);
    }
    let count: usize = state.groups.iter().map(|g| g.agents.len()).sum();
    let labels = if area.width >= 34 {
        [format!(" Agents {count} "), " Usage ".into()]
    } else if area.width >= 16 {
        [" Agents ".into(), " Usage ".into()]
    } else {
        [" A ".into(), " U ".into()]
    };
    for (tab, label) in [Tab::Agents, Tab::Usage].into_iter().zip(labels) {
        let rect = Rect::new(x, area.y, label.len() as u16, 1);
        let span = if state.active_tab == tab {
            label.fg(ACCENT).bg(SELECTED).bold()
        } else {
            label.fg(MUTED)
        };
        frame.render_widget(span, rect);
        state.hit_map.push(rect, HitTarget::Tab(tab));
        x = rect.right() + 1;
    }
    if state.active_tab == Tab::Usage && x < area.right() {
        let label = if area.right() - x >= 9 {
            "r Refresh"
        } else {
            "r"
        };
        let w = label.len() as u16;
        let rect = Rect::new(area.right() - w, area.y, w, 1);
        state.hit_map.push(rect, HitTarget::UsageRefresh);
        frame.render_widget(label.fg(ACCENT).bold(), rect);
    }
}

fn quit_warning(before: &'static str, after: &'static str) -> Line<'static> {
    Line::from(vec![
        before.fg(TEXT),
        "q".fg(AMBER).bg(SELECTED).bold(),
        after.fg(TEXT),
    ])
}

fn render_footer(frame: &mut Frame, area: Rect, state: &DashboardState) {
    if state.quit_armed() {
        let line = [("Press ", " again to exit"), ("", " again to exit")]
            .map(|(before, after)| quit_warning(before, after))
            .into_iter()
            .find(|line| line.width() <= usize::from(area.width))
            .unwrap_or_else(|| quit_warning("", " again"));
        frame.render_widget(line, area);
        return;
    }
    if let Some(msg) = state.active_status() {
        frame.render_widget(Line::from(format!("! {msg}")).fg(AMBER), area);
        return;
    }
    let hints: &[(&str, &str)] = match (state.active_tab, state.focus) {
        (Tab::Usage, _) => &[("r", "Refresh"), ("Tab", "Agents"), ("q", "Quit")],
        (_, Focus::Agent { .. }) => &[
            ("↵", "Jump"),
            ("Esc", "Back"),
            ("j/k", "Agents"),
            ("Tab", "Usage"),
        ],
        _ if state.groups.is_empty() => &[("Tab", "Usage"), ("q", "Quit")],
        _ => &[
            ("↵", "Enter"),
            ("j/k", "Groups"),
            ("q", "Quit"),
            ("Tab", "Usage"),
            ("e/c", "Expand/collapse"),
        ],
    };
    let mut line = Line::default();
    for &(key, action) in hints {
        let gap = if line.width() == 0 { "" } else { "   " };
        if line.width() + gap.len() + Span::raw(key).width() + 1 + action.len()
            <= usize::from(area.width)
        {
            line.push_span(gap);
            line.push_span(key.fg(ACCENT).bold());
            line.push_span(format!(" {action}").fg(SECONDARY));
        }
    }
    frame.render_widget(line, area);
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use ratatui::{Terminal, backend::TestBackend, buffer::Buffer};

    use super::{agents::tests::sample_agent, *};
    use crate::dashboard::types::{AgentState, Harness};

    fn state() -> DashboardState {
        let mut state = DashboardState::new();
        state.set_agents(vec![sample_agent(
            "b1",
            "work",
            "dev",
            Harness::Pi,
            AgentState::Working,
        )]);
        state
    }

    fn footer_buffer(state: &DashboardState, width: u16) -> Buffer {
        let mut terminal = Terminal::new(TestBackend::new(width, 1)).unwrap();
        terminal
            .draw(|frame| render_footer(frame, frame.area(), state))
            .unwrap();
        terminal.backend().buffer().clone()
    }

    fn footer(state: &DashboardState, width: u16) -> String {
        let buf = footer_buffer(state, width);
        let text: String = (0..width).map(|x| buf[(x, 0)].symbol()).collect();
        text.trim_end().into()
    }

    #[test]
    fn quit_warning_uses_the_longest_wording_that_fits() {
        let mut state = state();
        state.quit_armed_at = Some(Instant::now());
        for tab in [Tab::Agents, Tab::Usage] {
            state.active_tab = tab;
            for (width, expected) in [
                (80, "Press q again to exit"),
                (21, "Press q again to exit"),
                (20, "q again to exit"),
                (15, "q again to exit"),
                (14, "q again"),
                (10, "q again"),
            ] {
                assert_eq!(footer(&state, width), expected, "width={width}");
            }
        }
        let buf = footer_buffer(&state, 80);
        let q = &buf[(6, 0)];
        assert_eq!((q.symbol(), q.fg, q.bg), ("q", AMBER, SELECTED));
        assert_eq!(buf[(0, 0)].fg, TEXT);
        assert_eq!(buf[(8, 0)].fg, TEXT);
    }

    #[test]
    fn status_message_waits_for_the_quit_warning() {
        let mut state = state();
        state.quit_armed_at = Some(Instant::now());
        state.set_status("Rex poll error");
        assert_eq!(footer(&state, 80), "Press q again to exit");
        state.quit_armed_at = Some(Instant::now() - Duration::from_secs(2));
        assert_eq!(footer(&state, 80), "! Rex poll error");
        state.status_banner = None;
        assert!(footer(&state, 80).starts_with("↵ Enter"));
    }

    #[test]
    fn hints_name_the_focus_level_and_are_never_cut_off() {
        let mut state = state();
        let group = "↵ Enter   j/k Groups   q Quit   Tab Usage   e/c Expand/collapse";
        let agent = "↵ Jump   Esc Back   j/k Agents   Tab Usage";
        for (focus, full) in [
            (Focus::Group(0), group),
            (Focus::Agent { group: 0, agent: 0 }, agent),
        ] {
            state.focus = focus;
            assert_eq!(footer(&state, 80), full);
            let hints: Vec<_> = full.split("   ").collect();
            for width in 10..80 {
                let shown = footer(&state, width);
                assert!(shown.starts_with(hints[0]), "width={width}: {shown}");
                assert!(
                    shown.split("   ").all(|hint| hints.contains(&hint)),
                    "width={width}: {shown}"
                );
            }
        }
    }
}
