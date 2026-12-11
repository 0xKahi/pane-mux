use super::*;
use crate::{
    config::{self, FloatingPaneConfig},
    mux::{BackendKind, Current, Level, Target, Tree},
    picker::{
        PREVIEW_DEBOUNCE,
        action::{Action, Case},
    },
    tmux::{FakeTmux, sample_tree},
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::{cell::Cell, collections::VecDeque};

struct QueuedEvents {
    queue: VecDeque<Event>,
}

impl Events for QueuedEvents {
    fn poll(&mut self, _: Duration) -> Result<bool> {
        Ok(!self.queue.is_empty())
    }

    fn read(&mut self) -> Result<Event> {
        Ok(self.queue.pop_front().expect("queued event"))
    }
}

fn key(code: KeyCode) -> Event {
    Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
}

#[test]
fn three_queued_keys_produce_one_draw() {
    let fake = FakeTmux::new(sample_tree(&["a", "b", "c", "d"]));
    let mut state = State::load(PickerOptions::default(), &fake, None).unwrap();
    let loaded = config::load_from(None).unwrap();
    struct UntilDrawn<'a> {
        queue: QueuedEvents,
        draws: &'a Cell<usize>,
    }
    impl Events for UntilDrawn<'_> {
        fn poll(&mut self, timeout: Duration) -> Result<bool> {
            Ok(self.queue.poll(timeout)? || self.draws.get() >= 2)
        }
        fn read(&mut self) -> Result<Event> {
            if self.queue.queue.is_empty() {
                Ok(key(KeyCode::Char('q')))
            } else {
                self.queue.read()
            }
        }
    }
    let draws = Cell::new(0);
    let mut events = UntilDrawn {
        queue: QueuedEvents {
            queue: vec![key(KeyCode::Char('j')); 3].into(),
        },
        draws: &draws,
    };
    let mut selections = Vec::new();
    assert_eq!(
        run_loop(&mut state, &fake, &loaded, &mut events, |state| {
            draws.set(draws.get() + 1);
            selections.push(state.hovered_session().unwrap().name.clone());
            Ok(())
        })
        .unwrap(),
        Exit::Cancel
    );
    assert_eq!(selections, ["a", "d"]);
    assert_eq!(draws.get() - 1, 1, "one redraw after the initial frame");
    assert!(
        !fake
            .calls()
            .iter()
            .any(|call| call.starts_with("capture-pane"))
    );
}

#[test]
fn queued_exit_returns_before_remaining_events_or_capture() {
    let fake = FakeTmux::new(sample_tree(&["a", "b", "c"]));
    let mut state = State::load(PickerOptions::default(), &fake, None).unwrap();
    let loaded = config::load_from(None).unwrap();
    let mut events = QueuedEvents {
        queue: vec![
            key(KeyCode::Char('j')),
            key(KeyCode::Enter),
            key(KeyCode::Char('j')),
        ]
        .into(),
    };
    let mut dirty = false;
    let exit = drain_events(&mut events, &mut state, &fake, &loaded, &mut dirty).unwrap();
    assert!(matches!(exit, Some(Exit::Pick { .. })));
    assert_eq!(events.queue.len(), 1);
    assert_eq!(state.hovered_session().unwrap().name, "b");
    assert!(
        !fake
            .calls()
            .iter()
            .any(|call| call.starts_with("capture-pane"))
    );
}

#[test]
fn non_navigation_input_postpones_only_already_pending_previews() {
    let fake = FakeTmux::new(sample_tree(&["a", "b"]));
    let mut state = State::load(PickerOptions::default(), &fake, None).unwrap();
    let loaded = config::load_from(None).unwrap();
    let initial_due = state.preview_due.unwrap();
    let mut events = QueuedEvents {
        queue: vec![key(KeyCode::Char('?'))].into(),
    };
    drain_events(&mut events, &mut state, &fake, &loaded, &mut false).unwrap();
    assert!(state.preview_due.unwrap() > initial_due);
    state.capture_due(&fake, state.preview_due.unwrap());
    let preview = state.preview.clone();
    let calls = fake.calls();
    let mut events = QueuedEvents {
        queue: vec![key(KeyCode::Esc)].into(),
    };
    drain_events(&mut events, &mut state, &fake, &loaded, &mut false).unwrap();
    assert_eq!(state.preview_due, None);
    assert_eq!(state.preview, preview);
    assert_eq!(fake.calls(), calls);
}

#[test]
fn refresh_deferred_while_typing_and_timeout_waits_for_preview() {
    let fake = FakeTmux::new(sample_tree(&["logs", "api"]));
    let mut state = State::load(PickerOptions::default(), &fake, None).unwrap();
    let loaded = config::load_from(None).unwrap();
    let now = Instant::now();
    state.capture_due(&fake, now);
    state.apply(
        &Action::Find {
            previous: false,
            case: Case::Smart,
        },
        &fake,
    );
    let mut events = QueuedEvents {
        queue: "api".chars().map(|c| key(KeyCode::Char(c))).collect(),
    };
    let before = fake.calls().len();
    assert!(!refresh_due(&state, now, now, true));
    drain_events(&mut events, &mut state, &fake, &loaded, &mut false).unwrap();
    assert_eq!(fake.calls().len(), before);
    let due = state.preview_due.unwrap();
    assert!(!refresh_due(&state, now, due, false));
    assert_eq!(poll_timeout(&state, now, now), due.duration_since(now));
    assert_eq!(
        poll_timeout(&state, now + Duration::from_millis(1), now),
        due.duration_since(now),
        "pending preview takes priority even over a future refresh deadline"
    );
    assert!(due.duration_since(now) >= PREVIEW_DEBOUNCE);
    state.capture_due(&fake, due);
    assert!(refresh_due(&state, now, due, false));
    assert!(!refresh_due(&state, now, due, true));
    assert_eq!(
        poll_timeout(&state, due + Duration::from_secs(1), due),
        Duration::from_secs(1)
    );
}

// Only capture is slow; all unrelated operations delegate to the existing fake.
struct SlowCapture {
    fake: FakeTmux,
    drawn: Cell<bool>,
    captured: Cell<bool>,
}

macro_rules! delegate {
    ($(fn $name:ident(&self $(, $arg:ident: $ty:ty)*) -> $ret:ty;)*) => {
        $(fn $name(&self $(, $arg: $ty)*) -> $ret {
            self.fake.$name($($arg),*)
        })*
    };
}

impl Mux for SlowCapture {
    fn refresh_interval(&self) -> Duration {
        // Make refresh overdue during the initial capture to check paint priority.
        Duration::ZERO
    }

    fn capture(&self, pane_id: &str) -> Result<String> {
        assert!(self.drawn.get(), "capture must start after first paint");
        std::thread::sleep(Duration::from_millis(200));
        self.captured.set(true);
        self.fake.capture(pane_id)
    }

    delegate! {
        fn tree(&self) -> Result<Tree>;
        fn target_string(&self, target: &Target, level: Level) -> String;
        fn kind(&self) -> BackendKind;
        fn in_client(&self) -> bool;
        fn suppressed_pane(&self) -> Option<String>;
        fn current(&self) -> Result<Option<Current>>;
        fn resolve_pane(&self, target: &str) -> Result<String>;
        fn move_pane_to_new_session(&self, pane_id: &str, session_name: Option<&str>, window_name: Option<&str>) -> Result<(String, String)>;
        fn move_pane_to_new_window(&self, pane_id: &str, session_id: &str, name: Option<&str>) -> Result<String>;
        fn float_pane_in_window(&self, pane_id: &str, window_id: &str, floating: &FloatingPaneConfig) -> Result<()>;
        fn new_session(&self, name: Option<&str>) -> Result<String>;
        fn new_window(&self, session_id: &str, name: Option<&str>) -> Result<String>;
        fn rename_session(&self, session_id: &str, name: &str) -> Result<()>;
        fn rename_window(&self, window_id: &str, name: &str) -> Result<()>;
        fn kill_session(&self, session_id: &str) -> Result<()>;
        fn kill_window(&self, window_id: &str) -> Result<()>;
        fn kill_pane(&self, pane_id: &str) -> Result<()>;
        fn switch_client(&self, target: &str) -> Result<()>;
    }
}

struct CaptureThenQuit<'a>(&'a Cell<bool>);

impl Events for CaptureThenQuit<'_> {
    fn poll(&mut self, _: Duration) -> Result<bool> {
        Ok(self.0.get())
    }

    fn read(&mut self) -> Result<Event> {
        Ok(key(KeyCode::Char('q')))
    }
}

#[test]
fn first_frame_precedes_slow_initial_capture() {
    let mux = SlowCapture {
        fake: FakeTmux::new(sample_tree(&["work"])).with_capture("%0", "ready"),
        drawn: Cell::new(false),
        captured: Cell::new(false),
    };
    let mut state = State::load(PickerOptions::default(), &mux, None).unwrap();
    assert!(!mux.captured.get());
    let loaded = config::load_from(None).unwrap();
    let preview_drawn = Cell::new(false);
    let mut events = CaptureThenQuit(&preview_drawn);
    let mut draws = 0;
    assert_eq!(
        run_loop(&mut state, &mux, &loaded, &mut events, |state| {
            draws += 1;
            if !mux.drawn.replace(true) {
                assert!(state.preview_due.is_some());
                assert!(!mux.captured.get());
            } else {
                assert!(mux.captured.get());
                assert_eq!(state.preview_due, None);
                assert_eq!(state.preview.text().to_string(), "ready");
                assert_eq!(
                    mux.fake
                        .calls()
                        .iter()
                        .filter(|call| *call == "tree")
                        .count(),
                    1,
                    "preview must paint before the overdue refresh"
                );
                preview_drawn.set(true);
            }
            Ok(())
        })
        .unwrap(),
        Exit::Cancel
    );
    assert!(mux.captured.get());
    assert_eq!(draws, 2);
}
