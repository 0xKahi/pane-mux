//! Dashboard UI state, grouping, keyboard navigation, and mouse hit-testing.

use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

use crossterm::event::{
    KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::{Position, Rect};

use super::{
    types::{AgentInfo, AgentState},
    usage::ProviderSnapshot,
};

/// How long a first `q` waits for the second one that exits.
const QUIT_CONFIRM_WINDOW: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Agents,
    Usage,
}

#[derive(Debug, Clone)]
pub struct AgentGroup {
    pub key: (String, String),
    pub session_id: String,
    pub session_label: String,
    pub session_order: usize,
    pub window_id: String,
    pub window_label: String,
    pub window_order: usize,
    pub agents: Vec<AgentInfo>,
}

impl AgentGroup {
    pub fn highest_urgency(&self) -> u8 {
        self.agents
            .iter()
            .map(|agent| agent.state.urgency_rank())
            .min()
            .unwrap_or(u8::MAX)
    }

    pub fn status_summary(&self) -> String {
        AgentState::ALL
            .into_iter()
            .filter_map(|state| {
                let count = self
                    .agents
                    .iter()
                    .filter(|agent| agent.state == state)
                    .count();
                (count > 0).then(|| format!("{count} {}", state.as_str()))
            })
            .collect::<Vec<_>>()
            .join(" • ")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Group(usize),
    Agent { group: usize, agent: usize },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    Tab(Tab),
    GroupChevron(usize),
    GroupCard(usize),
    DetailsBox(usize),
    CollapsedSprite(usize, usize),
    AgentRow(usize, usize),
    UsageRefresh,
}

#[derive(Debug, Default)]
pub struct HitMap {
    entries: Vec<(Rect, HitTarget)>,
}

impl HitMap {
    pub fn clear(&mut self) {
        self.entries.clear();
    }
    pub fn push(&mut self, rect: Rect, target: HitTarget) {
        self.entries.push((rect, target));
    }
    pub fn hit_test(&self, col: u16, row: u16) -> Option<HitTarget> {
        self.entries
            .iter()
            .rev()
            .find(|(rect, _)| rect.contains(Position::new(col, row)))
            .map(|(_, target)| *target)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JumpRequest {
    pub session_id: String,
    pub session_label: String,
    pub window_id: String,
    pub block_id: String,
    pub minimized_layer_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DashboardAction {
    None,
    Quit,
    Jump(JumpRequest),
    ManualUsageRefresh,
}

#[derive(Debug)]
pub struct DashboardState {
    pub active_tab: Tab,
    pub groups: Vec<AgentGroup>,
    pub expanded: HashSet<(String, String)>,
    pub focus: Focus,
    pub scroll_offset: usize,
    pub max_scroll: Option<usize>,
    pub ensure_focus_visible: bool,
    pub usage: Vec<ProviderSnapshot>,
    pub status_banner: Option<(String, Instant)>,
    /// When a first `q` armed the quit confirmation.
    pub quit_armed_at: Option<Instant>,
    pub hit_map: HitMap,
}

impl Default for DashboardState {
    fn default() -> Self {
        Self::new()
    }
}

impl DashboardState {
    pub fn new() -> Self {
        Self {
            active_tab: Tab::Agents,
            groups: Vec::new(),
            expanded: HashSet::new(),
            focus: Focus::Group(0),
            scroll_offset: 0,
            max_scroll: None,
            ensure_focus_visible: false,
            usage: Vec::new(),
            status_banner: None,
            quit_armed_at: None,
            hit_map: HitMap::default(),
        }
    }

    pub fn set_agents(&mut self, agents: Vec<AgentInfo>) {
        let old_group = self.focus_group();
        let old_key = self.groups.get(old_group).map(|group| group.key.clone());
        let old_agent = match self.focus {
            Focus::Agent { group, agent } => self
                .groups
                .get(group)
                .and_then(|g| g.agents.get(agent))
                .map(|a| a.block_id.clone()),
            Focus::Group(_) => None,
        };
        let mut groups: HashMap<(String, String), AgentGroup> = HashMap::new();
        for agent in agents {
            let key = (agent.session_id.clone(), agent.window_id.clone());
            groups
                .entry(key.clone())
                .or_insert_with(|| AgentGroup {
                    key,
                    session_id: agent.session_id.clone(),
                    session_label: agent.session_label.clone(),
                    session_order: agent.session_order,
                    window_id: agent.window_id.clone(),
                    window_label: agent.window_label.clone(),
                    window_order: agent.window_order,
                    agents: Vec::new(),
                })
                .agents
                .push(agent);
        }
        self.groups = groups.into_values().collect();
        for group in &mut self.groups {
            group.agents.sort_by(|a, b| {
                (a.state.urgency_rank(), &a.block_id).cmp(&(b.state.urgency_rank(), &b.block_id))
            });
        }
        self.groups.sort_by(|a, b| {
            (
                a.highest_urgency(),
                a.session_order,
                a.window_order,
                &a.session_label,
                &a.window_label,
                &a.key,
            )
                .cmp(&(
                    b.highest_urgency(),
                    b.session_order,
                    b.window_order,
                    &b.session_label,
                    &b.window_label,
                    &b.key,
                ))
        });
        let same_group = old_key.and_then(|key| self.groups.iter().position(|g| g.key == key));
        let group =
            same_group.unwrap_or_else(|| old_group.min(self.groups.len().saturating_sub(1)));
        self.focus = match (same_group, old_agent) {
            (Some(g), Some(id)) => self.groups[g]
                .agents
                .iter()
                .position(|a| a.block_id == id)
                .map(|agent| Focus::Agent { group: g, agent })
                .unwrap_or(Focus::Group(g)),
            _ => Focus::Group(group),
        };
        // Coordinates belong to the previous render and must not target reordered groups.
        self.hit_map.clear();
    }

    pub fn set_usage(&mut self, snapshots: Vec<ProviderSnapshot>) {
        self.usage = snapshots;
    }
    pub fn set_status(&mut self, msg: impl Into<String>) {
        self.status_banner = Some((msg.into(), Instant::now()));
    }
    pub fn active_status(&self) -> Option<&str> {
        self.status_banner
            .as_ref()
            .filter(|(_, time)| time.elapsed() < Duration::from_secs(6))
            .map(|(msg, _)| msg.as_str())
    }
    /// Whether the next `q` exits, and so whether the quit warning is showing.
    pub fn quit_armed(&self) -> bool {
        self.quit_armed_at
            .is_some_and(|time| time.elapsed() < QUIT_CONFIRM_WINDOW)
    }
    fn confirm_quit(&mut self, armed: bool) -> DashboardAction {
        if armed {
            return DashboardAction::Quit;
        }
        self.quit_armed_at = Some(Instant::now());
        DashboardAction::None
    }
    pub fn is_expanded(&self, group_idx: usize) -> bool {
        self.groups
            .get(group_idx)
            .is_some_and(|group| self.expanded.contains(&group.key))
    }
    pub fn focused_agent(&self, group_idx: usize) -> Option<&AgentInfo> {
        let group = self.groups.get(group_idx)?;
        if let Focus::Agent { group: g, agent } = self.focus
            && g == group_idx
        {
            return group.agents.get(agent).or_else(|| group.agents.first());
        }
        group.agents.first()
    }
    fn focus_group(&self) -> usize {
        match self.focus {
            Focus::Group(g) | Focus::Agent { group: g, .. } => g,
        }
    }
    fn expand(&mut self, group: usize) {
        if let Some(group) = self.groups.get(group) {
            self.expanded.insert(group.key.clone());
        }
    }
    fn collapse(&mut self, group: usize) {
        if let Some(g) = self.groups.get(group) {
            self.expanded.remove(&g.key);
        }
        if matches!(self.focus, Focus::Agent { group: g, .. } if g == group) {
            self.focus = Focus::Group(group);
        }
    }
    fn jump(&self, group: usize, agent: usize) -> DashboardAction {
        let Some(agent) = self.groups.get(group).and_then(|g| g.agents.get(agent)) else {
            return DashboardAction::None;
        };
        DashboardAction::Jump(JumpRequest {
            session_id: agent.session_id.clone(),
            session_label: agent.session_label.clone(),
            window_id: agent.window_id.clone(),
            block_id: agent.block_id.clone(),
            minimized_layer_id: agent.minimized_layer_id.clone(),
        })
    }
    fn move_focus(&mut self, down: bool) {
        let next = |index: usize, len: usize| {
            if down {
                index.saturating_add(1).min(len.saturating_sub(1))
            } else {
                index.saturating_sub(1)
            }
        };
        self.focus = match self.focus {
            Focus::Group(g) => Focus::Group(next(g, self.groups.len())),
            Focus::Agent { group, agent } => match self.groups.get(group) {
                Some(g) if !g.agents.is_empty() => Focus::Agent {
                    group,
                    agent: next(agent, g.agents.len()),
                },
                _ => Focus::Group(group.min(self.groups.len().saturating_sub(1))),
            },
        };
        self.ensure_focus_visible = true;
    }

    fn scroll_down(&mut self, rows: usize) {
        let next = self.scroll_offset.saturating_add(rows);
        self.scroll_offset = match self.max_scroll {
            Some(max) => next.min(max),
            None => next,
        };
    }

    fn scroll_up(&mut self, rows: usize) {
        self.scroll_offset = self.scroll_offset.saturating_sub(rows);
    }

    pub fn handle_key(&mut self, key: KeyEvent, viewport_rows: usize) -> DashboardAction {
        if key.kind == KeyEventKind::Release {
            return DashboardAction::None;
        }
        // Every key cancels the warning; only `q` can confirm it or arm it again.
        let quit_armed = self.quit_armed();
        self.quit_armed_at = None;
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl && key.code == KeyCode::Char('c') {
            return DashboardAction::Quit;
        }
        if matches!(key.code, KeyCode::Tab | KeyCode::BackTab) {
            self.active_tab = match self.active_tab {
                Tab::Agents => Tab::Usage,
                Tab::Usage => Tab::Agents,
            };
            return DashboardAction::None;
        }
        if self.active_tab == Tab::Usage {
            return match key.code {
                KeyCode::Char('r') => DashboardAction::ManualUsageRefresh,
                KeyCode::Char('q') => self.confirm_quit(quit_armed),
                _ => DashboardAction::None,
            };
        }
        match key.code {
            KeyCode::Char('d') if ctrl => self.scroll_down((viewport_rows / 2).max(1)),
            KeyCode::Char('u') if ctrl => self.scroll_up((viewport_rows / 2).max(1)),
            KeyCode::Char('j') | KeyCode::Down => self.move_focus(true),
            KeyCode::Char('k') | KeyCode::Up => self.move_focus(false),
            KeyCode::Char('e') => {
                self.expand(self.focus_group());
                self.ensure_focus_visible = true;
            }
            KeyCode::Char('c') => {
                self.collapse(self.focus_group());
                self.ensure_focus_visible = true;
            }
            KeyCode::Enter => match self.focus {
                Focus::Group(g) => {
                    self.expand(g);
                    if self.groups.get(g).is_some_and(|g| !g.agents.is_empty()) {
                        self.focus = Focus::Agent { group: g, agent: 0 };
                    }
                    self.ensure_focus_visible = true;
                }
                Focus::Agent { group, agent } => return self.jump(group, agent),
            },
            KeyCode::Esc | KeyCode::Char('q') => match self.focus {
                Focus::Agent { group, .. } => {
                    self.focus = Focus::Group(group);
                    self.ensure_focus_visible = true;
                }
                Focus::Group(_) if key.code == KeyCode::Char('q') => {
                    return self.confirm_quit(quit_armed);
                }
                _ => {}
            },
            _ => {}
        }
        DashboardAction::None
    }

    pub fn handle_mouse(&mut self, mouse: MouseEvent) -> DashboardAction {
        if matches!(mouse.kind, MouseEventKind::Down(_)) {
            self.quit_armed_at = None;
        }
        match mouse.kind {
            MouseEventKind::ScrollDown if self.active_tab == Tab::Agents => self.scroll_down(1),
            MouseEventKind::ScrollUp if self.active_tab == Tab::Agents => self.scroll_up(1),
            MouseEventKind::Down(MouseButton::Left) => {
                match self.hit_map.hit_test(mouse.column, mouse.row) {
                    Some(HitTarget::Tab(tab)) => self.active_tab = tab,
                    Some(HitTarget::UsageRefresh) => return DashboardAction::ManualUsageRefresh,
                    Some(HitTarget::DetailsBox(_)) => {}
                    Some(HitTarget::GroupChevron(g)) if g < self.groups.len() => {
                        if self.is_expanded(g) {
                            self.collapse(g);
                        } else {
                            self.expand(g);
                        }
                    }
                    Some(HitTarget::GroupCard(g)) if g < self.groups.len() => {
                        self.focus = Focus::Group(g);
                        self.ensure_focus_visible = true;
                    }
                    Some(HitTarget::CollapsedSprite(g, a) | HitTarget::AgentRow(g, a))
                        if self.groups.get(g).is_some_and(|g| a < g.agents.len()) =>
                    {
                        let focus = Focus::Agent { group: g, agent: a };
                        if matches!(
                            self.hit_map.hit_test(mouse.column, mouse.row),
                            Some(HitTarget::AgentRow(..))
                        ) && self.focus == focus
                        {
                            return self.jump(g, a);
                        }
                        self.expand(g);
                        self.focus = focus;
                        self.ensure_focus_visible = true;
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        DashboardAction::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dashboard::types::Harness;

    fn agent(session: &str, window: &str, block: &str, state: AgentState) -> AgentInfo {
        AgentInfo {
            block_id: block.into(),
            session_id: session.into(),
            session_label: session.into(),
            session_order: 0,
            window_id: window.into(),
            window_label: window.into(),
            window_order: 0,
            pane_label: block.into(),
            minimized_layer_id: Some("layer".into()),
            harness: Harness::Pi,
            state,
            blocked_kind: None,
            status_msg: None,
            long_idle: false,
            model: None,
            thinking: None,
            context_percent: None,
            log_entries: Vec::new(),
        }
    }
    fn fixture() -> DashboardState {
        let mut state = DashboardState::new();
        state.set_agents(vec![
            agent("s", "w", "b", AgentState::Working),
            agent("s", "w", "a", AgentState::Blocked),
            agent("s", "other", "c", AgentState::Idle),
        ]);
        state
    }
    fn key(state: &mut DashboardState, code: KeyCode) -> DashboardAction {
        state.handle_key(KeyEvent::new(code, KeyModifiers::NONE), 10)
    }
    fn click(state: &mut DashboardState, target: HitTarget) -> DashboardAction {
        state.hit_map.clear();
        state.hit_map.push(Rect::new(0, 0, 4, 4), target);
        state.handle_mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 1,
            row: 1,
            modifiers: KeyModifiers::NONE,
        })
    }

    #[test]
    fn grouping_order_and_summary() {
        let mut state = fixture();
        assert_eq!(state.groups.len(), 2);
        assert_eq!(
            state.groups[0]
                .agents
                .iter()
                .map(|a| a.block_id.as_str())
                .collect::<Vec<_>>(),
            ["a", "b"]
        );
        assert_eq!(state.groups[0].status_summary(), "1 blocked • 1 working");
        let mut agents = Vec::new();
        for (i, status) in AgentState::ALL.into_iter().enumerate() {
            agents.push(agent("s", &i.to_string(), "a", status));
        }
        state.set_agents(agents);
        assert_eq!(
            state
                .groups
                .iter()
                .map(AgentGroup::highest_urgency)
                .collect::<Vec<_>>(),
            [0, 1, 2, 3, 4]
        );
        let mut a = agent("z", "w", "z", AgentState::Idle);
        a.session_order = 1;
        let mut b = agent("a", "w", "a", AgentState::Idle);
        b.window_order = 1;
        state.set_agents(vec![
            a,
            b,
            agent("b", "w", "b", AgentState::Idle),
            agent("a", "v", "v", AgentState::Idle),
        ]);
        assert_eq!(
            state
                .groups
                .iter()
                .map(|g| g.session_id.as_str())
                .collect::<Vec<_>>(),
            ["a", "b", "a", "z"]
        );
    }

    #[test]
    fn refresh_preserves_identity_and_clamps_missing_focus() {
        let mut state = fixture();
        key(&mut state, KeyCode::Enter);
        let mut a = agent("s", "w", "a", AgentState::Idle);
        let b = agent("s", "w", "b", AgentState::Working);
        let c = agent("s", "other", "c", AgentState::Blocked);
        state.set_agents(vec![a.clone(), b.clone(), c.clone()]);
        assert_eq!(state.focus, Focus::Agent { group: 1, agent: 1 });
        assert!(state.is_expanded(1));
        assert_eq!(state.focused_agent(1).unwrap().block_id, "a");
        assert_eq!(state.focused_agent(0).unwrap().block_id, "c");
        a.state = AgentState::Error;
        state.set_agents(vec![b, c]);
        assert_eq!(state.focus, Focus::Group(1));
        state.set_agents(vec![a]);
        assert_eq!(state.focus, Focus::Group(0));
        state.set_agents(vec![]);
        assert_eq!(state.focus, Focus::Group(0));
        assert_eq!(key(&mut state, KeyCode::Enter), DashboardAction::None);
        assert!(state.focused_agent(0).is_none());
    }

    #[test]
    fn keyboard_navigation_and_group_lifetime() {
        let mut state = fixture();
        key(&mut state, KeyCode::Char('k'));
        assert_eq!(state.focus, Focus::Group(0));
        key(&mut state, KeyCode::Down);
        key(&mut state, KeyCode::Char('j'));
        assert_eq!(state.focus, Focus::Group(1));
        key(&mut state, KeyCode::Up);
        assert_eq!(state.focus, Focus::Group(0));
        key(&mut state, KeyCode::Char('e'));
        assert!(state.is_expanded(0));
        key(&mut state, KeyCode::Char('c'));
        assert!(!state.is_expanded(0));
        key(&mut state, KeyCode::Enter);
        assert_eq!(state.focus, Focus::Agent { group: 0, agent: 0 });
        key(&mut state, KeyCode::Char('k'));
        assert_eq!(state.focus, Focus::Agent { group: 0, agent: 0 });
        key(&mut state, KeyCode::Char('j'));
        key(&mut state, KeyCode::Down);
        assert_eq!(state.focus, Focus::Agent { group: 0, agent: 1 });
        key(&mut state, KeyCode::Up);
        assert_eq!(state.focus, Focus::Agent { group: 0, agent: 0 });
        let DashboardAction::Jump(jump) = key(&mut state, KeyCode::Enter) else {
            panic!("expected jump");
        };
        assert_eq!(jump.block_id, "a");
        assert_eq!(jump.minimized_layer_id.as_deref(), Some("layer"));
        for leave in [KeyCode::Esc, KeyCode::Char('q')] {
            assert_eq!(key(&mut state, leave), DashboardAction::None);
            assert_eq!(state.focus, Focus::Group(0));
            assert!(state.is_expanded(0));
            key(&mut state, KeyCode::Enter);
        }
        key(&mut state, KeyCode::Char('c'));
        assert_eq!(state.focus, Focus::Group(0));
        assert!(!state.is_expanded(0));
        assert_eq!(key(&mut state, KeyCode::Esc), DashboardAction::None);
        assert_eq!(key(&mut state, KeyCode::Char('q')), DashboardAction::None);
        assert_eq!(key(&mut state, KeyCode::Char('q')), DashboardAction::Quit);
        for (code, expected) in [('d', 5), ('d', 10), ('u', 5), ('u', 0), ('u', 0)] {
            state.handle_key(
                KeyEvent::new(KeyCode::Char(code), KeyModifiers::CONTROL),
                10,
            );
            assert_eq!(state.scroll_offset, expected);
        }
        state.handle_key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::CONTROL), 0);
        assert_eq!(state.scroll_offset, 1);
        assert_eq!(
            state.handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL), 10),
            DashboardAction::Quit
        );
    }

    #[test]
    fn tab_switches_preserve_cursor_expansion_and_scroll() {
        let mut state = fixture();
        key(&mut state, KeyCode::Enter);
        state.scroll_offset = 7;
        let focus = state.focus;
        key(&mut state, KeyCode::Tab);
        assert_eq!(state.active_tab, Tab::Usage);
        assert_eq!(
            key(&mut state, KeyCode::Char('r')),
            DashboardAction::ManualUsageRefresh
        );
        assert_eq!(key(&mut state, KeyCode::Esc), DashboardAction::None);
        assert_eq!(key(&mut state, KeyCode::Char('q')), DashboardAction::None);
        assert_eq!(key(&mut state, KeyCode::Char('q')), DashboardAction::Quit);
        key(&mut state, KeyCode::Char('j'));
        assert_eq!(state.focus, focus);
        key(&mut state, KeyCode::BackTab);
        assert_eq!(state.active_tab, Tab::Agents);
        assert_eq!(state.focus, focus);
        assert!(state.is_expanded(0));
        assert_eq!(state.scroll_offset, 7);
        click(&mut state, HitTarget::Tab(Tab::Usage));
        click(&mut state, HitTarget::Tab(Tab::Agents));
        assert_eq!(state.focus, focus);
        assert!(state.is_expanded(0));
        assert_eq!(
            click(&mut state, HitTarget::UsageRefresh),
            DashboardAction::ManualUsageRefresh
        );
    }

    #[test]
    fn mouse_focus_jump_chevron_sprite_and_hover() {
        let mut state = fixture();
        click(&mut state, HitTarget::GroupChevron(0));
        assert!(state.is_expanded(0));
        assert_eq!(
            click(&mut state, HitTarget::AgentRow(0, 1)),
            DashboardAction::None
        );
        assert_eq!(state.focus, Focus::Agent { group: 0, agent: 1 });
        assert!(matches!(
            click(&mut state, HitTarget::AgentRow(0, 1)),
            DashboardAction::Jump(_)
        ));
        click(&mut state, HitTarget::GroupChevron(0));
        assert!(!state.is_expanded(0));
        assert_eq!(state.focus, Focus::Group(0));
        click(&mut state, HitTarget::CollapsedSprite(0, 1));
        assert!(state.is_expanded(0));
        assert_eq!(state.focus, Focus::Agent { group: 0, agent: 1 });
        state.handle_mouse(MouseEvent {
            kind: MouseEventKind::Moved,
            column: 1,
            row: 1,
            modifiers: KeyModifiers::NONE,
        });
        assert_eq!(state.focus, Focus::Agent { group: 0, agent: 1 });
        click(&mut state, HitTarget::GroupCard(1));
        assert_eq!(state.focus, Focus::Group(1));
        for (kind, expected) in [
            (MouseEventKind::ScrollUp, 0),
            (MouseEventKind::ScrollDown, 1),
            (MouseEventKind::ScrollUp, 0),
        ] {
            state.handle_mouse(MouseEvent {
                kind,
                column: 0,
                row: 0,
                modifiers: KeyModifiers::NONE,
            });
            assert_eq!(state.scroll_offset, expected);
        }
        click(&mut state, HitTarget::AgentRow(99, 99));
        assert_eq!(state.focus, Focus::Group(1));
    }

    #[test]
    fn quit_needs_a_second_q_in_time() {
        for tab in [Tab::Agents, Tab::Usage] {
            let mut state = fixture();
            state.active_tab = tab;
            let q = KeyCode::Char('q');
            assert!(!state.quit_armed());
            assert_eq!(key(&mut state, q), DashboardAction::None);
            assert!(state.quit_armed());

            // Releasing the first `q` neither confirms nor cancels.
            let release = KeyEvent::new_with_kind(q, KeyModifiers::NONE, KeyEventKind::Release);
            assert_eq!(state.handle_key(release, 10), DashboardAction::None);
            assert!(state.quit_armed());
            assert_eq!(key(&mut state, q), DashboardAction::Quit);

            state.quit_armed_at = Some(Instant::now() - QUIT_CONFIRM_WINDOW);
            assert!(!state.quit_armed());
            assert_eq!(key(&mut state, q), DashboardAction::None);
            assert!(state.quit_armed());

            // Pointer movement and scrolling leave the warning alone.
            for kind in [MouseEventKind::Moved, MouseEventKind::ScrollDown] {
                state.handle_mouse(MouseEvent {
                    kind,
                    column: 0,
                    row: 0,
                    modifiers: KeyModifiers::NONE,
                });
                assert!(state.quit_armed());
            }
        }
    }

    #[test]
    fn other_input_cancels_quit_and_still_acts() {
        let q = KeyCode::Char('q');
        let mut state = fixture();
        key(&mut state, q);
        key(&mut state, KeyCode::Char('j'));
        assert_eq!(state.focus, Focus::Group(1));
        assert!(!state.quit_armed());
        assert_eq!(key(&mut state, q), DashboardAction::None);
        click(&mut state, HitTarget::GroupCard(0));
        assert_eq!(state.focus, Focus::Group(0));
        assert!(!state.quit_armed());
        assert_eq!(key(&mut state, q), DashboardAction::None);
        key(&mut state, KeyCode::Tab);
        assert_eq!(state.active_tab, Tab::Usage);
        assert!(!state.quit_armed());

        assert_eq!(key(&mut state, q), DashboardAction::None);
        assert_eq!(
            key(&mut state, KeyCode::Char('r')),
            DashboardAction::ManualUsageRefresh
        );
        assert_eq!(key(&mut state, q), DashboardAction::None);
        assert_eq!(
            click(&mut state, HitTarget::UsageRefresh),
            DashboardAction::ManualUsageRefresh
        );
        assert!(!state.quit_armed());
    }

    #[test]
    fn leaving_a_group_does_not_arm_quit_and_ctrl_c_is_immediate() {
        let mut state = fixture();
        key(&mut state, KeyCode::Enter);
        assert_eq!(key(&mut state, KeyCode::Char('q')), DashboardAction::None);
        assert_eq!(state.focus, Focus::Group(0));
        assert!(!state.quit_armed());
        assert_eq!(key(&mut state, KeyCode::Char('q')), DashboardAction::None);
        assert!(state.quit_armed());

        let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        for tab in [Tab::Agents, Tab::Usage] {
            let mut state = fixture();
            state.active_tab = tab;
            assert_eq!(state.handle_key(ctrl_c, 10), DashboardAction::Quit);
        }
    }

    #[test]
    fn hit_map_topmost_and_bounds() {
        let mut map = HitMap::default();
        map.push(Rect::new(0, 0, 10, 10), HitTarget::GroupCard(0));
        map.push(Rect::new(1, 1, 2, 2), HitTarget::GroupChevron(0));
        assert_eq!(map.hit_test(1, 1), Some(HitTarget::GroupChevron(0)));
        assert_eq!(map.hit_test(3, 3), Some(HitTarget::GroupCard(0)));
        assert_eq!(map.hit_test(10, 0), None);
        map.push(Rect::new(1, 1, 2, 2), HitTarget::CollapsedSprite(0, 1));
        assert_eq!(map.hit_test(1, 1), Some(HitTarget::CollapsedSprite(0, 1)));
        map.clear();
        assert_eq!(map.hit_test(1, 1), None);
    }

    #[test]
    fn status_expires_and_usage_is_replaced() {
        let mut state = DashboardState::default();
        assert_eq!(state.active_status(), None);
        state.set_status("hello");
        assert_eq!(state.active_status(), Some("hello"));
        state.status_banner.as_mut().unwrap().1 = Instant::now() - Duration::from_secs(6);
        assert_eq!(state.active_status(), None);
        let snapshot = ProviderSnapshot {
            provider: super::super::usage::Provider::Claude,
            windows: vec![],
            error: None,
            error_detail: None,
            updated_at: None,
            attempt_at: None,
            stale: false,
        };
        state.set_usage(vec![snapshot.clone()]);
        assert_eq!(state.usage, vec![snapshot]);
        state.set_usage(vec![]);
        assert!(state.usage.is_empty());
    }
}
