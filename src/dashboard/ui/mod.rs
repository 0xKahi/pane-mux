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
use theme::{ACCENT, AMBER, MUTED, SECONDARY, SELECTED};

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

fn render_footer(frame: &mut Frame, area: Rect, state: &DashboardState) {
    if let Some(msg) = state.active_status() {
        frame.render_widget(Line::from(format!("! {msg}")).fg(AMBER), area);
        return;
    }
    let hints: &[(&str, &str)] = match (state.active_tab, state.focus) {
        (Tab::Usage, _) => &[("r", "Refresh"), ("Tab", "Agents"), ("q", "Quit")],
        (_, Focus::Agent { .. }) => &[
            ("↵", "Jump"),
            ("Esc", "Back"),
            ("Tab", "Usage"),
            ("j/k", "Move"),
        ],
        _ if state.groups.is_empty() => &[("Tab", "Usage"), ("q", "Quit")],
        _ => &[
            ("↵", "Open"),
            ("q", "Quit"),
            ("Tab", "Usage"),
            ("j/k", "Move"),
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
