//! Picker state and synchronous action handling, independent of terminal rendering.

use std::{cmp::Reverse, collections::HashMap, time::Instant};

use ansi_to_tui::IntoText;
use anyhow::Result;
use crossterm::event::KeyCode;
use ratatui::text::Text;

use super::{
    PREVIEW_DEBOUNCE, REFRESH_TICK,
    action::{Action, Case, Direction, Step},
    finder::Finder,
    options::{PickerOptions, SessionOrder},
    popup::{InputPurpose, Popup},
    which::Which,
};
use crate::{
    config::{
        FloatingPaneConfig, FloatingPosition,
        keymap::{Key, Keymap},
    },
    mux::{BackendKind, Current, Level, Mux, Pane, Session, Target, Tree, Window},
};

/// Outcome consumed by the command after restoring the terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Exit {
    Pick { target: Target, level: Level },
    Cancel,
    Moved,
}

/// Raw preview, cached ANSI text, and the top-line offset.
#[derive(Debug, Clone, Default)]
pub struct Preview {
    pub pane_id: Option<String>,
    content: String,
    pub scroll: u16,
    parsed: Text<'static>,
}

impl Preview {
    pub fn text(&self) -> &Text<'static> {
        &self.parsed
    }

    fn set_content(&mut self, content: String) -> bool {
        if self.content == content {
            return false;
        }
        self.parsed = content
            .as_bytes()
            .into_text()
            .unwrap_or_else(|_| Text::raw("(unable to decode pane preview)"));
        self.content = content;
        true
    }
}

impl PartialEq for Preview {
    fn eq(&self, other: &Self) -> bool {
        self.pane_id == other.pane_id
            && self.content == other.content
            && self.scroll == other.scroll
    }
}

impl Eq for Preview {}

/// Owned UI state. Rendering only needs an immutable reference.
#[derive(Debug, PartialEq, Eq)]
// Cloning is only available for test assertions, never for production refreshes.
#[cfg_attr(test, derive(Clone))]
pub struct State {
    pub options: PickerOptions,
    pub cut: Option<String>,
    pub floating_pane: FloatingPaneConfig,
    pub tree: Tree,
    pub stash_counts: HashMap<String, usize>,
    pub current: Option<Current>,
    pub suppressed_pane: Option<String>,
    pub focus: Level,
    pub session: Option<String>,
    pub window: Option<String>,
    pub pane: Option<String>,
    pub preview: Preview,
    pub preview_due: Option<Instant>,
    last_capture: Option<Instant>,
    pub popup: Option<Popup>,
    pub finder: Option<Finder>,
    pub which: Option<Which>,
    pub message: Option<String>,
    pub list_height: u16,
    pub preview_height: u16,
}

impl State {
    /// Initialize the session cursor and select its active children.
    pub fn new(
        options: PickerOptions,
        tree: Tree,
        current: Option<Current>,
        suppressed_pane: Option<String>,
    ) -> Self {
        let mut state = Self {
            cut: options.cut.clone(),
            floating_pane: FloatingPaneConfig {
                width: 50,
                height: 50,
                position: FloatingPosition::Centre,
            },
            options,
            stash_counts: tree.stash_counts(),
            tree,
            current,
            suppressed_pane,
            focus: Level::Session,
            session: None,
            window: None,
            pane: None,
            preview: Preview::default(),
            preview_due: None,
            last_capture: None,
            popup: None,
            finder: None,
            which: None,
            message: None,
            list_height: 10,
            preview_height: 10,
        };
        state.sort_sessions();
        state.session = state.initial_session();
        state.reset_window();
        state
    }

    /// An explicit startup pane selects its session, falling back to the top.
    /// Otherwise preserve normal name/recency startup selection.
    fn initial_session(&self) -> Option<String> {
        let sessions = &self.tree.sessions;
        if let Some(pane_id) = &self.options.initial_pane {
            return self
                .tree
                .find_pane(pane_id)
                .map(|(s, _, _)| s)
                .or_else(|| sessions.first())
                .map(|s| s.id.clone());
        }
        let previous = match (self.options.order, &self.current) {
            (SessionOrder::Recent, Some(current)) => {
                sessions.iter().find(|s| s.id != current.session_id)
            }
            _ => None,
        };
        previous.or_else(|| sessions.first()).map(|s| s.id.clone())
    }

    /// Load server data, leaving the first preview pending until after first paint.
    pub fn load(
        mut options: PickerOptions,
        tmux: &dyn Mux,
        suppressed_pane: Option<String>,
    ) -> Result<Self> {
        let mut tree = match options.prefetched_tree.take() {
            Some(tree) => tree,
            None => tmux.tree()?,
        };
        sort_backend_names(&mut tree, options.order, tmux.kind());
        let mut state = Self::new(options, tree, tmux.current()?, suppressed_pane);
        let now = Instant::now();
        state.mark_preview_pending(now);
        state.preview_due = state.preview_due.map(|_| now);
        Ok(state)
    }

    fn sort_sessions(&mut self) {
        if self.options.order == SessionOrder::Recent {
            let current = self.current.as_ref().map(|c| c.session_id.as_str());
            self.tree.sessions.sort_by_key(|s| {
                let excluded = self.options.recency_exclude.contains(&s.name);
                (
                    Some(s.id.as_str()) != current,
                    excluded,
                    Reverse(if excluded { 0 } else { s.last_attached }),
                    s.name.clone(),
                )
            });
        }
    }

    pub fn sessions(&self) -> &[Session] {
        &self.tree.sessions
    }
    pub fn windows(&self) -> &[Window] {
        self.hovered_session().map_or(&[], |s| s.windows.as_slice())
    }
    pub fn panes(&self) -> &[Pane] {
        self.hovered_window().map_or(&[], |w| w.panes.as_slice())
    }
    pub fn hovered_session(&self) -> Option<&Session> {
        self.sessions()
            .iter()
            .find(|s| Some(&s.id) == self.session.as_ref())
    }
    pub fn hovered_window(&self) -> Option<&Window> {
        self.windows()
            .iter()
            .find(|w| Some(&w.id) == self.window.as_ref())
    }
    pub fn hovered_pane(&self) -> Option<&Pane> {
        self.panes()
            .iter()
            .find(|p| Some(&p.id) == self.pane.as_ref())
    }

    /// Return the id at the focused column.
    pub fn hovered_id(&self) -> Option<&str> {
        match self.focus {
            Level::Session => self.session.as_deref(),
            Level::Window => self.window.as_deref(),
            Level::Pane => self.pane.as_deref(),
        }
    }

    fn selected_window(&self) -> Option<&Window> {
        if self.focus == Level::Session {
            self.hovered_session()?.active_window()
        } else {
            self.hovered_window()
        }
    }

    fn selected_pane(&self) -> Option<&Pane> {
        if self.focus == Level::Pane {
            self.hovered_pane()
        } else {
            self.selected_window()?.active_pane()
        }
    }

    /// Resolve a target; absent children are allowed for session/window picks.
    pub fn hovered(&self) -> Option<Target> {
        let session = self.hovered_session()?;
        if self.focus == Level::Window {
            self.hovered_window()?;
        }
        if self.focus == Level::Pane {
            self.hovered_pane()?;
        }
        let window = self.selected_window();
        let pane = self.selected_pane();
        Some(Target {
            session_id: session.id.clone(),
            window_id: window.map(|w| w.id.clone()),
            pane_id: pane.map(|p| p.id.clone()),
            session: session.name.clone(),
            window_index: window.map_or(0, |w| w.index),
            pane_index: pane.map_or(0, |p| p.index),
        })
    }

    /// Session/window focus previews active descendants; pane focus previews the cursor.
    pub fn preview_target(&self) -> Option<Target> {
        self.selected_pane()?;
        self.hovered()
    }

    /// Check stable ids for current-item markers and deletion protection.
    pub fn is_current(&self, id: &str) -> bool {
        self.current
            .as_ref()
            .is_some_and(|c| c.session_id == id || c.window_id == id || c.pane_id == id)
    }

    pub fn preview_suppressed(&self) -> bool {
        self.selected_pane()
            .is_some_and(|p| self.suppressed_pane.as_deref() == Some(&p.id))
    }

    fn reset_window(&mut self) {
        self.window = self
            .hovered_session()
            .and_then(Session::active_window)
            .map(|w| w.id.clone());
        self.reset_pane();
    }

    fn reset_pane(&mut self) {
        self.pane = self
            .hovered_window()
            .and_then(Window::active_pane)
            .map(|p| p.id.clone());
    }

    fn ids(&self, level: Level) -> Vec<String> {
        match level {
            Level::Session => self.sessions().iter().map(|s| s.id.clone()).collect(),
            Level::Window => self.windows().iter().map(|w| w.id.clone()).collect(),
            Level::Pane => self.panes().iter().map(|p| p.id.clone()).collect(),
        }
    }

    /// Visible ids and names only (no indexes, icons or markers), in row order.
    pub fn names(&self, level: Level) -> Vec<(String, &str)> {
        match level {
            Level::Session => self
                .sessions()
                .iter()
                .map(|s| (s.id.clone(), s.name.as_str()))
                .collect(),
            Level::Window => self
                .windows()
                .iter()
                .map(|w| (w.id.clone(), w.name.as_str()))
                .collect(),
            Level::Pane => self
                .panes()
                .iter()
                .map(|p| (p.id.clone(), p.command.as_str()))
                .collect(),
        }
    }

    fn cursor(&self, level: Level) -> &Option<String> {
        match level {
            Level::Session => &self.session,
            Level::Window => &self.window,
            Level::Pane => &self.pane,
        }
    }

    fn select(&mut self, level: Level, id: Option<String>) {
        if self.cursor(level) == &id {
            return;
        }
        match level {
            Level::Session => {
                self.session = id;
                self.reset_window();
            }
            Level::Window => {
                self.window = id;
                self.reset_pane();
            }
            Level::Pane => self.pane = id,
        }
    }

    /// Refresh snapshots and preview, retaining ids or clamping vanished cursors.
    pub fn refresh(&mut self, tmux: &dyn Mux) -> Result<bool> {
        self.refresh_at(tmux, Instant::now())
    }

    fn refresh_at(&mut self, tmux: &dyn Mux, now: Instant) -> Result<bool> {
        let before = (
            self.session.clone(),
            self.window.clone(),
            self.pane.clone(),
            self.cut.clone(),
            self.message.clone(),
            self.preview.pane_id.clone(),
            self.preview.scroll,
        );
        let levels = [Level::Session, Level::Window, Level::Pane];
        let positions = levels.map(|level| {
            self.ids(level)
                .iter()
                .position(|id| Some(id) == self.cursor(level).as_ref())
                .unwrap_or(0)
        });
        let tree = tmux.tree()?;
        let current = tmux.current()?;
        let mut changed = self.current != current;
        self.current = current;
        let old_tree = std::mem::replace(&mut self.tree, tree);
        sort_backend_names(&mut self.tree, self.options.order, tmux.kind());
        self.stash_counts = self.tree.stash_counts();
        if self.cut.is_some() && self.cut_target().is_none() {
            self.cut = None;
            self.message = Some("Cut pane no longer exists".into());
        }
        self.sort_sessions();
        for (level, position) in levels.into_iter().zip(positions) {
            let ids = self.ids(level);
            if !ids.iter().any(|id| Some(id) == self.cursor(level).as_ref()) {
                let id = ids.get(position.min(ids.len().saturating_sub(1))).cloned();
                self.select(level, id);
            }
        }
        changed |= self.tree != old_tree;
        changed |= self.update_preview_at(tmux, now)?;
        let after = (
            self.session.clone(),
            self.window.clone(),
            self.pane.clone(),
            self.cut.clone(),
            self.message.clone(),
            self.preview.pane_id.clone(),
            self.preview.scroll,
        );
        Ok(changed || before != after)
    }

    fn update_preview(&mut self, tmux: &dyn Mux) -> Result<bool> {
        self.update_preview_at(tmux, Instant::now())
    }

    fn update_preview_at(&mut self, tmux: &dyn Mux, now: Instant) -> Result<bool> {
        self.preview_due = None;
        let mut changed = false;
        let pane_id = self.selected_pane().map(|p| p.id.clone());
        if self.preview.pane_id != pane_id {
            self.preview.scroll = 0;
            changed |= self.preview.set_content(String::new());
            self.preview.pane_id = pane_id.clone();
            self.last_capture = None;
        }
        let interval = tmux.preview_interval();
        match pane_id {
            Some(id) if !self.preview_suppressed() => {
                // Preserve the existing action and tick captures for tmux.
                if interval <= REFRESH_TICK
                    || self
                        .last_capture
                        .is_none_or(|last| now.duration_since(last) >= interval)
                {
                    let content = match tmux.capture(&id) {
                        Ok(content) => content,
                        Err(error) => {
                            self.preview.set_content(format!("Error: {error:#}"));
                            self.preview.scroll = 0;
                            return Err(error);
                        }
                    };
                    changed |= self.preview.set_content(content);
                    self.last_capture = Some(now);
                }
            }
            _ => {
                changed |= self.preview.set_content(String::new());
                self.last_capture = None;
            }
        }
        self.clamp_scroll();
        Ok(changed)
    }

    /// Reset stale preview state immediately, but defer backend work until input settles.
    pub fn mark_preview_pending(&mut self, now: Instant) {
        let pane_id = self.selected_pane().map(|p| p.id.clone());
        if pane_id.is_none() || self.preview_suppressed() {
            self.preview.pane_id = pane_id;
            self.preview.scroll = 0;
            self.preview.set_content(String::new());
            self.last_capture = None;
            self.preview_due = None;
            return;
        }
        if self.preview.pane_id == pane_id
            && self.last_capture.is_some()
            && self.preview_due.is_none()
        {
            return;
        }
        if self.preview.pane_id != pane_id {
            self.preview.pane_id = pane_id;
            self.preview.scroll = 0;
            self.preview.set_content(String::new());
            self.last_capture = None;
        }
        self.preview_due = Some(now + PREVIEW_DEBOUNCE);
    }

    /// Capture a pending preview once due; failures remain visible and nonfatal.
    pub fn capture_due(&mut self, tmux: &dyn Mux, now: Instant) -> bool {
        if !self.preview_due.is_some_and(|due| due <= now) {
            return false;
        }
        self.last_capture = None;
        if let Err(error) = self.update_preview_at(tmux, now) {
            self.message = Some(error.to_string());
        }
        true
    }

    fn clamp_scroll(&mut self) {
        let max = self
            .preview
            .content
            .lines()
            .count()
            .saturating_sub(usize::from(self.preview_height))
            .min(usize::from(u16::MAX)) as u16;
        self.preview.scroll = self.preview.scroll.min(max);
    }

    /// Resolve the active modal layer, swallowing invalid which-key continuations.
    pub fn handle_key(&mut self, key: Key, keymap: &Keymap, tmux: &dyn Mux) -> Option<Exit> {
        if let Some(which) = &mut self.which {
            let actions = which.advance(key);
            if which.candidates.is_empty() {
                self.which = None;
            }
            return self.dispatch(actions.unwrap_or_default(), keymap, tmux);
        }
        let chords = match &self.popup {
            Some(Popup::Help { .. }) => &keymap.help,
            Some(Popup::Confirm { .. }) => &keymap.confirm,
            Some(Popup::Input { .. }) => &keymap.input,
            None => &keymap.picker,
        };
        // A full single-key binding wins over a multi-key prefix, as in yazi.
        if let Some(chord) = chords.iter().find(|c| c.on.as_slice() == [key]) {
            return self.dispatch(chord.run.clone(), keymap, tmux);
        }
        self.which = Which::start(key, chords);
        if self.which.is_none()
            && !key.ctrl
            && !key.alt
            && let KeyCode::Char(c) = key.code
            && !c.is_control()
            && let Some(Popup::Input { value, .. }) = &mut self.popup
        {
            value.push(c);
            self.input_changed();
        }
        None
    }

    fn dispatch(&mut self, actions: Vec<Action>, keymap: &Keymap, tmux: &dyn Mux) -> Option<Exit> {
        for action in actions {
            if let Some(exit) = self.apply(&action, tmux) {
                return Some(exit);
            }
        }
        if let Some(Popup::Help { chords, .. }) = &mut self.popup {
            *chords = keymap.picker.clone();
        }
        None
    }

    /// Apply one action. Operation errors become messages rather than exiting.
    pub fn apply(&mut self, action: &Action, tmux: &dyn Mux) -> Option<Exit> {
        match action {
            Action::Quit => return Some(Exit::Cancel),
            Action::Pick if self.options.cut_locked => {
                self.message = Some("Paste the cut pane to complete the move".into());
            }
            Action::Pick => {
                return self.hovered().map(|target| Exit::Pick {
                    target,
                    level: self.options.level.unwrap_or(self.focus),
                });
            }
            Action::Escape => {
                if self.which.take().is_none()
                    && self.popup.take().is_none()
                    && self.finder.take().is_none()
                {
                    self.message = None;
                }
            }
            Action::Arrow(_) | Action::Focus(_) | Action::Seek(_) => self.apply_focus(action),
            Action::Find { .. } | Action::FindArrow { .. } => self.apply_find(action),
            Action::Cut if self.popup.is_none() => self.cut_pane(),
            Action::Paste if self.popup.is_none() => match self.paste(tmux) {
                Ok(exit) => return exit,
                Err(error) => self.message = Some(error.to_string()),
            },
            Action::Create
            | Action::Rename
            | Action::Remove
            | Action::Help
            | Action::Close { .. }
            | Action::Backspace
            | Action::KillWord
            | Action::KillBol => {
                return self.apply_edit(action, tmux);
            }
            Action::Cut | Action::Paste => {}
        }
        None
    }

    fn apply_focus(&mut self, action: &Action) {
        match action {
            Action::Arrow(step) => {
                if let Some(Popup::Help { cursor, chords }) = &mut self.popup {
                    *cursor = moved(*cursor, chords.len(), *step, self.list_height);
                } else if self.popup.is_none() {
                    let ids = self.ids(self.focus);
                    let index = ids
                        .iter()
                        .position(|id| Some(id) == self.cursor(self.focus).as_ref())
                        .unwrap_or(0);
                    let next = moved(index, ids.len(), *step, self.list_height);
                    self.select(self.focus, ids.get(next).cloned());
                    self.mark_preview_pending(Instant::now());
                }
            }
            Action::Focus(direction) if self.popup.is_none() => {
                if *direction == Direction::Next {
                    match self.focus {
                        Level::Session => self.reset_window(),
                        Level::Window => self.reset_pane(),
                        Level::Pane => {}
                    }
                }
                self.focus = match (self.focus, direction) {
                    (Level::Session, Direction::Next) | (Level::Pane, Direction::Prev) => {
                        Level::Window
                    }
                    (Level::Window, Direction::Next) => Level::Pane,
                    (Level::Window, Direction::Prev) => Level::Session,
                    (level, _) => level,
                };
                self.mark_preview_pending(Instant::now());
            }
            Action::Seek(percent) => {
                let delta = i32::from(self.preview_height) * i32::from(*percent) / 100;
                self.preview.scroll =
                    (i32::from(self.preview.scroll) + delta).clamp(0, i32::from(u16::MAX)) as u16;
                self.clamp_scroll();
            }
            _ => {}
        }
    }

    fn apply_find(&mut self, action: &Action) {
        match action {
            Action::Find { previous, case } => {
                self.popup = Some(Popup::Input {
                    value: String::new(),
                    purpose: InputPurpose::Find {
                        previous: *previous,
                        case: *case,
                    },
                });
            }
            Action::FindArrow { previous } => {
                if let Some(finder) = &self.finder {
                    self.find_jump(finder.clone(), *previous, false);
                }
            }
            _ => {}
        }
    }

    fn apply_edit(&mut self, action: &Action, tmux: &dyn Mux) -> Option<Exit> {
        match action {
            Action::Create => self.open_input(false),
            Action::Rename => self.open_input(true),
            Action::Remove => self.open_confirm(tmux),
            Action::Help => {
                self.popup = Some(Popup::Help {
                    cursor: 0,
                    chords: Vec::new(),
                })
            }
            Action::Close { submit } => {
                if let Some(popup) = self.popup.take()
                    && *submit
                {
                    match self.submit(popup, tmux) {
                        Ok(exit) => return exit,
                        Err(error) => self.message = Some(error.to_string()),
                    }
                }
            }
            Action::Backspace | Action::KillWord | Action::KillBol => {
                if let Some(Popup::Input { value, .. }) = &mut self.popup {
                    match action {
                        Action::Backspace => {
                            value.pop();
                        }
                        Action::KillBol => value.clear(),
                        Action::KillWord => {
                            let end = value.trim_end().len();
                            let start =
                                value[..end].rfind(char::is_whitespace).map_or(0, |index| {
                                    index + value[index..].chars().next().unwrap().len_utf8()
                                });
                            value.truncate(start);
                        }
                        _ => {}
                    }
                    self.input_changed();
                }
            }
            _ => {}
        }
        None
    }

    fn input_changed(&mut self) {
        if let Some(Popup::Input {
            value,
            purpose: InputPurpose::Find { previous, case },
            ..
        }) = &self.popup
        {
            self.find_do(value.clone(), *previous, *case);
        }
    }

    fn find_do(&mut self, query: String, previous: bool, case: Case) {
        if query.is_empty() {
            self.finder = None;
            return;
        }
        if self
            .finder
            .as_ref()
            .is_some_and(|f| f.query == query && f.case == case)
        {
            return;
        }
        let Ok(finder) = Finder::new(query, case) else {
            return;
        };
        self.find_jump(finder.clone(), previous, true);
        self.finder = Some(finder);
    }

    fn find_jump(&mut self, finder: Finder, previous: bool, include: bool) {
        let names = self.names(self.focus);
        let cursor = names
            .iter()
            .position(|(id, _)| Some(id.as_str()) == self.hovered_id())
            .unwrap_or(0);
        let id = if previous {
            finder.prev(&names, cursor, include)
        } else {
            finder.next(&names, cursor, include)
        };
        if let Some(id) = id {
            self.select(self.focus, Some(id));
            self.mark_preview_pending(Instant::now());
        }
    }

    fn preview_or_message(&mut self, tmux: &dyn Mux) {
        if let Err(error) = self.update_preview(tmux) {
            self.message = Some(error.to_string());
        }
    }

    fn open_input(&mut self, rename: bool) {
        let (purpose, value) = match (self.focus, rename) {
            (Level::Session, false) => (InputPurpose::CreateSession, String::new()),
            (Level::Window, false) => {
                let Some(session) = self.hovered_session() else {
                    return;
                };
                (
                    InputPurpose::CreateWindow {
                        session_id: session.id.clone(),
                    },
                    String::new(),
                )
            }
            (Level::Session, true) => {
                let Some(session) = self.hovered_session() else {
                    return;
                };
                (
                    InputPurpose::RenameSession {
                        id: session.id.clone(),
                    },
                    session.name.clone(),
                )
            }
            (Level::Window, true) => {
                let Some(window) = self.hovered_window() else {
                    return;
                };
                (
                    InputPurpose::RenameWindow {
                        id: window.id.clone(),
                    },
                    window.name.clone(),
                )
            }
            (Level::Pane, _) => return,
        };
        self.popup = Some(Popup::Input { value, purpose });
    }

    /// The cut target is derived from stable ids every frame, not cached indexes.
    pub fn cut_target(&self) -> Option<Target> {
        let id = self.cut.as_deref()?;
        self.tree
            .find_pane(id)
            .map(|(session, window, pane)| Target {
                session_id: session.id.clone(),
                window_id: Some(window.id.clone()),
                pane_id: Some(pane.id.clone()),
                session: session.name.clone(),
                window_index: window.index,
                pane_index: pane.index,
            })
    }

    fn cut_pane(&mut self) {
        let refusal = if self.options.cut_locked {
            Some("Cut is locked in move-pane mode")
        } else if self.focus != Level::Pane || self.hovered_pane().is_none() {
            Some("Only panes can be cut")
        } else {
            None
        };
        if let Some(message) = refusal {
            self.message = Some(message.into());
            return;
        }
        let id = self.pane.clone();
        self.cut = if self.cut == id { None } else { id };
        self.message = None;
    }

    fn require_pane(&mut self, pane_id: &str, tmux: &dyn Mux) -> Result<()> {
        self.refresh(tmux)?;
        anyhow::ensure!(
            self.tree.find_pane(pane_id).is_some(),
            "Cut pane no longer exists"
        );
        Ok(())
    }

    fn paste(&mut self, tmux: &dyn Mux) -> Result<Option<Exit>> {
        let Some(pane_id) = self.cut.clone() else {
            self.message = Some("Nothing is cut".into());
            return Ok(None);
        };
        self.require_pane(&pane_id, tmux)?;
        if !tmux.cross_session_moves()
            && (self.focus == Level::Session
                || self.cut_target().is_some_and(|source| {
                    self.hovered_session()
                        .is_some_and(|target| target.id != source.session_id)
                }))
        {
            self.message = Some("rex does not allow moving panes to different session".into());
            return Ok(None);
        }
        let purpose = match self.focus {
            Level::Session => InputPurpose::PasteSession { pane_id },
            Level::Window => {
                let Some(session_id) = self.session.clone() else {
                    return Ok(None);
                };
                InputPurpose::PasteWindow {
                    pane_id,
                    session_id,
                }
            }
            Level::Pane => {
                let Some(window) = self.hovered_window() else {
                    return Ok(None);
                };
                if window.panes.iter().any(|p| p.id == pane_id) {
                    return Ok(None);
                }
                anyhow::ensure!(!window.zoomed, "Target window is zoomed");
                tmux.float_pane_in_window(&pane_id, &window.id, &self.floating_pane)?;
                return self.pasted(tmux, Level::Pane, pane_id);
            }
        };
        self.message = None;
        self.popup = Some(Popup::Input {
            value: String::new(),
            purpose,
        });
        Ok(None)
    }

    fn pasted(&mut self, tmux: &dyn Mux, level: Level, id: String) -> Result<Option<Exit>> {
        self.cut = None;
        self.message = None;
        if self.options.cut_locked {
            return Ok(Some(Exit::Moved));
        }
        self.refresh(tmux)?;
        // Select ancestors as well: refresh may have clamped a deleted source.
        let location = match level {
            Level::Session => self.tree.find_session(&id).map(|s| (s.id.clone(), None)),
            Level::Window => self
                .tree
                .find_window(&id)
                .map(|(s, w)| (s.id.clone(), Some(w.id.clone()))),
            Level::Pane => self
                .tree
                .find_pane(&id)
                .map(|(s, w, _)| (s.id.clone(), Some(w.id.clone()))),
        };
        if let Some((session, window)) = location {
            self.select(Level::Session, Some(session));
            if let Some(window) = window {
                self.select(Level::Window, Some(window));
            }
            if level == Level::Pane {
                self.select(Level::Pane, Some(id));
            }
        }
        self.preview_or_message(tmux);
        Ok(None)
    }

    fn open_confirm(&mut self, tmux: &dyn Mux) {
        let Some(id) = self.hovered_id().map(String::from) else {
            return;
        };
        if self.is_current(&id) {
            self.message = Some("Cannot delete the current item".into());
            return;
        }
        self.popup = Some(Popup::Confirm {
            title: "Delete?".into(),
            body: format!(
                "Delete {}?",
                self.hovered()
                    .map(|t| tmux.display_target(&t, self.focus))
                    .unwrap_or_else(|| id.clone())
            ),
            level: self.focus,
            id,
        });
    }

    fn submit(&mut self, popup: Popup, tmux: &dyn Mux) -> Result<Option<Exit>> {
        let mut created = None;
        match popup {
            Popup::Input { value, purpose, .. } => {
                let name = if value.is_empty() {
                    None
                } else {
                    Some(value.as_str())
                };
                match purpose {
                    InputPurpose::Find { .. } => return Ok(None),
                    InputPurpose::PasteSession { pane_id } => {
                        self.require_pane(&pane_id, tmux)?;
                        self.popup = Some(Popup::Input {
                            value: String::new(),
                            purpose: InputPurpose::PasteSessionWindow {
                                pane_id,
                                session_name: value,
                            },
                        });
                        return Ok(None);
                    }
                    InputPurpose::PasteSessionWindow {
                        pane_id,
                        session_name,
                    } => {
                        self.require_pane(&pane_id, tmux)?;
                        let (session, _) = tmux.move_pane_to_new_session(
                            &pane_id,
                            (!session_name.is_empty()).then_some(session_name.as_str()),
                            name,
                        )?;
                        return self.pasted(tmux, Level::Session, session);
                    }
                    InputPurpose::PasteWindow {
                        pane_id,
                        session_id,
                    } => {
                        self.require_pane(&pane_id, tmux)?;
                        let window = tmux.move_pane_to_new_window(&pane_id, &session_id, name)?;
                        return self.pasted(tmux, Level::Window, window);
                    }
                    InputPurpose::CreateSession => {
                        created = Some((Level::Session, tmux.new_session(name)?))
                    }
                    InputPurpose::CreateWindow { session_id } => {
                        created = Some((Level::Window, tmux.new_window(&session_id, name)?))
                    }
                    InputPurpose::RenameSession { id } => tmux.rename_session(&id, &value)?,
                    InputPurpose::RenameWindow { id } => tmux.rename_window(&id, &value)?,
                }
            }
            Popup::Confirm { level, id, .. } => {
                // Re-check on submission in case current ids were updated while prompting.
                anyhow::ensure!(!self.is_current(&id), "Cannot delete the current item");
                match level {
                    Level::Session => tmux.kill_session(&id)?,
                    Level::Window => tmux.kill_window(&id)?,
                    Level::Pane => tmux.kill_pane(&id)?,
                }
            }
            Popup::Help { .. } => return Ok(None),
        }
        self.refresh(tmux)?;
        if let Some((level, id)) = created {
            self.select(level, Some(id));
            self.update_preview(tmux)?;
        }
        Ok(None)
    }
}

// Saturating arithmetic keeps navigation safe at empty lists and numeric extremes.
fn moved(index: usize, len: usize, step: Step, height: u16) -> usize {
    let delta = match step {
        Step::Top => return 0,
        Step::Bot => return len.saturating_sub(1),
        Step::Next => 1,
        Step::Prev => -1,
        Step::Offset(n) => n,
        Step::Percent(n) => (i32::from(n) * i32::from(height) / 100) as isize,
    };
    index
        .saturating_add_signed(delta)
        .min(len.saturating_sub(1))
}

// Tmux already supplies name order. Rex supplies server order, which breaks label ties.
fn sort_backend_names(tree: &mut Tree, order: SessionOrder, kind: BackendKind) {
    if order == SessionOrder::Name && kind == BackendKind::Rex {
        tree.sessions.sort_by(|a, b| a.name.cmp(&b.name));
    }
}

#[cfg(test)]
mod moving_tests;
#[cfg(test)]
mod tests;
