//! Opt-in live tests. All mutations are scoped to sessions created by these tests.

use std::{
    thread,
    time::{Duration, Instant},
};

use pane_mux::{
    config::settings::{FloatingPaneConfig, FloatingPosition},
    mux::{Level, Mux, Session},
    picker::{PickerOptions, State, action::Action},
    rex::{ProcessRunner, RexCli},
};
use serde_json::Value;

mod common;

#[cfg(unix)]
#[test]
fn rex_process_timeout_exits_two_before_terminal_setup() {
    use std::{fs, os::unix::fs::PermissionsExt};

    let dir = common::TempDir::new();
    // A hung CLI, not a hanging or modified shared Rex server.
    dir.write("rex", "#!/bin/sh\nexec /bin/sleep 30\n");
    fs::set_permissions(dir.0.join("rex"), fs::Permissions::from_mode(0o755)).unwrap();
    let start = Instant::now();
    let mut child = dir
        .command()
        .env("PATH", &dir.0)
        .env("PANE_MUX_BACKEND", "rex")
        .env("REX_SERVER", "fixture")
        .env("REX_BLOCK", "block:fixture")
        .arg("switch-session")
        .spawn()
        .unwrap();
    let output = loop {
        if child.try_wait().unwrap().is_some() {
            break child.wait_with_output().unwrap();
        }
        if start.elapsed() > Duration::from_secs(10) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("Rex timeout failed to bound CLI startup");
        }
        thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("rex timed out after 6s"), "{stderr}");
    assert!(!stderr.contains("\x1b[?1049h"));
    assert!(start.elapsed() < Duration::from_secs(10));
}

const UNSCOPED: &[&str] = &["REX_SESSION", "REX_BLOCK", "REX_CLIENT"];

struct Sessions {
    rex: RexCli,
    ids: Vec<String>,
}

impl Sessions {
    fn create(&mut self, label: &str) -> String {
        let id = self.rex.new_session(Some(label)).unwrap();
        self.ids.push(id.clone());
        id
    }

    fn destroy_all(&mut self) {
        self.ids.retain(|id| match self.rex.kill_session(id) {
            Ok(()) => false,
            Err(err) => {
                eprintln!("failed to destroy Rex test session {id}: {err:#}");
                true
            }
        });
    }
}

impl Drop for Sessions {
    fn drop(&mut self) {
        self.destroy_all();
    }
}

fn json(rex: &RexCli, args: &[&str]) -> Value {
    let output = rex.run(args, UNSCOPED).unwrap();
    serde_json::from_str(&output).unwrap()
}

fn session(rex: &RexCli, id: &str) -> Session {
    rex.tree()
        .unwrap()
        .sessions
        .into_iter()
        .find(|s| s.id == id)
        .unwrap()
}

fn inspect(rex: &RexCli, id: &str) -> Value {
    let mut view = json(rex, &["session", "inspect", id, "--json"]);
    // Each inspection includes its own transient CLI connection.
    view.as_object_mut().unwrap().remove("clients");
    view
}

fn foreground(rex: &RexCli, id: &str, block: &str) -> Value {
    json(rex, &["block", "call", "-s", id, "-b", block, "process"])["foreground"].clone()
}

// Rex uses CSI sequences for styling and cursor positioning in VT captures.
fn strip_csi(text: &str) -> String {
    let mut plain = String::new();
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' && chars.next_if_eq(&'[').is_some() {
            for param in chars.by_ref() {
                if ('\x40'..='\x7e').contains(&param) {
                    break;
                }
            }
        } else {
            plain.push(ch);
        }
    }
    plain
}

#[test]
#[ignore = "needs a running Rex server in REX_SERVER"]
fn live_rex_lua_fixtures_cover_capture_paths() {
    let server = std::env::var("REX_SERVER").expect("set REX_SERVER");
    let rex = RexCli::with_runner(Some(server), None, ProcessRunner);
    let capture_script = format!(
        "local function run_capture(rex)\n{}\nend\n{}",
        include_str!("../src/rex/capture.lua"),
        include_str!("../src/rex/fixtures/capture_paths_test.lua")
    );
    let captures = json(&rex, &["do", "-e", &capture_script, "--json"]);
    assert_eq!(
        captures[0]["capture"],
        serde_json::json!({
            "rows":0,"content":"screen 1\nscreen 2\n","partial":false
        })
    );
    assert_eq!(captures[0]["calls"].as_array().unwrap().len(), 2);
    assert_eq!(
        captures[1]["capture"],
        serde_json::json!({
            "rows":2,"content":"cut line\nscreen 1\nscreen 2\n","partial":true
        })
    );
    assert_eq!(captures[1]["calls"].as_array().unwrap().len(), 5);

    for index in [2, 3] {
        assert_eq!(
            captures[index]["capture"],
            serde_json::json!({
                "rows":2,"content":"history\nscreen 1\nscreen 2\n","partial":false
            })
        );
        assert_eq!(captures[index]["calls"].as_array().unwrap().len(), 3);
    }
}

#[test]
#[ignore = "needs a running Rex server in REX_SERVER"]
fn live_rex_lua_fixtures_cover_bootstrap_fallbacks() {
    let server = std::env::var("REX_SERVER").expect("set REX_SERVER");
    let rex = RexCli::with_runner(Some(server), None, ProcessRunner);
    let snapshot_script = format!(
        "local function run_snapshot(rex)\n{}\nend\n{}",
        include_str!("../src/rex/snapshot.lua"),
        include_str!("../src/rex/fixtures/snapshot_bootstrap_test.lua")
    );
    let snapshots = json(&rex, &["do", "-e", &snapshot_script, "--json"]);
    assert_eq!(snapshots[0]["snapshot"], snapshots[1]["snapshot"]);
    let sessions = snapshots[0]["snapshot"]["sessions"].as_array().unwrap();
    assert_eq!(sessions.len(), 2);
    assert_eq!(sessions[0]["session_id"], "second");
    assert_eq!(sessions[1]["session_id"], "first");
    let blocks = &sessions[0]["windows"][0]["layers"][0]["blocks"];
    assert_eq!(blocks[0]["process_name"], "vim");
    assert_eq!(blocks[1]["creator_name"], "com.superlogical.tunnel");
    assert!(
        sessions[1]["windows"][0]["layers"][0]["blocks"][0]
            .get("process_name")
            .is_none()
    );
    assert_eq!(snapshots[0]["calls"].as_array().unwrap().len(), 4);
    assert_eq!(snapshots[1]["calls"].as_array().unwrap().len(), 7);
    for index in [2, 3] {
        assert_eq!(snapshots[index]["snapshot"], snapshots[0]["snapshot"]);
        assert_eq!(snapshots[index]["calls"].as_array().unwrap().len(), 7);
    }
    assert_eq!(snapshots[4]["snapshot"], serde_json::json!({"sessions":{}}));
    assert_eq!(snapshots[4]["calls"], serde_json::json!(["session.list"]));
}

#[test]
#[ignore = "needs a running Rex server in REX_SERVER"]
fn live_rex_preview_shows_only_visible_screen() {
    let server = std::env::var("REX_SERVER").expect("set REX_SERVER to a running Rex server");
    assert!(!server.trim().is_empty(), "REX_SERVER must not be blank");
    let mut sessions = Sessions {
        rex: RexCli::with_runner(Some(server), None, ProcessRunner),
        ids: Vec::new(),
    };
    sessions.rex.check_api_revision().unwrap();
    let a = sessions.create(&format!("pane-mux-preview-test-{}", std::process::id()));
    let rex = &sessions.rex;
    let initial = session(rex, &a);
    let anchor = &initial.windows[0].panes[0].id;
    let created = json(
        rex,
        &[
            "split",
            "-s",
            &a,
            "-b",
            anchor,
            "--focus=false",
            "--shell=none",
            "--label",
            "Preview",
            "--json",
            "--",
            "sh",
            "-c",
            "seq 1 2000; exec sleep 300",
        ],
    );
    let block = created["block_ids"][0].as_str().unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let preview = loop {
        if foreground(rex, &a, block)["name"] == "sleep" {
            let plain = strip_csi(&rex.capture(block).unwrap());
            if plain.trim_end().lines().last() == Some("2000") {
                break plain;
            }
        }
        assert!(
            Instant::now() < deadline,
            "preview did not reach line 2000 while sleep was running"
        );
        thread::sleep(Duration::from_millis(50));
    };

    let rows = json(rex, &["block", "call", "-s", &a, "-b", block, "size"])["rows"]
        .as_u64()
        .unwrap() as usize;
    let lines: Vec<_> = preview.trim_end().lines().map(str::trim_end).collect();
    assert!(lines.len() <= rows, "preview exceeds {rows} screen rows");
    assert_eq!(lines.last(), Some(&"2000"));
    let first_visible = 2001_usize.saturating_sub(rows);
    for line in lines.into_iter().filter(|line| !line.is_empty()) {
        assert!(
            line.parse::<usize>().is_ok_and(|n| n >= first_visible),
            "unexpected preview line {line:?}; expected a number >= {first_visible}"
        );
    }
}

#[test]
#[ignore = "needs a running Rex server in REX_SERVER"]
fn live_rex_tree_targets_moves_and_cross_session_refusal() {
    let server = std::env::var("REX_SERVER").expect("set REX_SERVER to a running Rex server");
    assert!(!server.trim().is_empty(), "REX_SERVER must not be blank");
    let mut sessions = Sessions {
        rex: RexCli::with_runner(Some(server.clone()), None, ProcessRunner),
        ids: Vec::new(),
    };
    sessions.rex.check_api_revision().unwrap();
    let label = format!("pane-mux-test-{}", std::process::id());
    let a = sessions.create(&label);
    let b = sessions.create(&format!("{label}-b"));
    let rex = &sessions.rex;
    let initial = session(rex, &a);
    let source = &initial.windows[0];
    let anchor = &source.panes[0].id;
    let dest = rex.new_window(&a, Some("Destination")).unwrap();
    let created = json(
        rex,
        &[
            "split",
            "-s",
            &a,
            "-b",
            anchor,
            "--focus=false",
            "--shell=none",
            "--label",
            "Move me",
            "--json",
            "--",
            "sleep",
            "300",
        ],
    );
    let block = created["block_ids"][0].as_str().unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let pid = loop {
        let process = foreground(rex, &a, block);
        if process["name"] == "sleep" {
            break process["pid"].as_u64().unwrap();
        }
        assert!(Instant::now() < deadline, "sleep did not start: {process}");
        thread::sleep(Duration::from_millis(50));
    };

    // The invoking block is in our own session and is not the block being moved.
    // No user history is read or written, and no app actions are issued.
    let rex = RexCli::with_runner(Some(server), Some(anchor.clone()), ProcessRunner);
    rex.check_api_revision().unwrap();
    let tree = rex.tree().unwrap();
    let listed = tree.sessions.iter().find(|s| s.id == a).unwrap();
    assert_eq!(listed.name, label);
    assert_eq!(listed.windows.len(), 2);
    assert_eq!(listed.windows[1].id, dest);
    assert_eq!(listed.windows[1].name, "Destination");
    assert_eq!(listed.windows[0].panes.len(), 2);
    let pane = &listed.windows[0].panes[1];
    assert_eq!(pane.id, block);
    assert_eq!(pane.command, "sleep");
    assert_eq!(rex.current().unwrap().unwrap().pane_id, *anchor);

    let opts = PickerOptions {
        cut: Some(block.into()),
        initial_pane: Some(block.into()),
        ..PickerOptions::default()
    };
    let state = State::new(
        opts.clone(),
        tree.clone(),
        rex.current().unwrap(),
        rex.suppressed_pane(),
    );
    let target = state.cut_target().unwrap();
    for (level, id, display) in [
        (Level::Session, a.as_str(), label.clone()),
        (Level::Window, source.id.as_str(), format!("{label}:1")),
        (Level::Pane, block, format!("{label}:1.2")),
    ] {
        let output = rex.target_string(&target, level);
        assert_eq!(output, id);
        assert_eq!(rex.display_target(&target, level), display);
    }

    let moved_window = rex
        .move_pane_to_new_window(block, &a, Some("Moved"))
        .unwrap();
    let after = session(&rex, &a);
    let moved = after.windows.iter().find(|w| w.id == moved_window).unwrap();
    assert_eq!(moved.name, "Moved");
    assert_eq!(moved.panes.len(), 1, "placeholder must be gone");
    assert_eq!(moved.panes[0].id, block);
    assert_eq!(foreground(&rex, &a, block)["pid"], pid);
    let blocks = json(&rex, &["block", "ls", "-s", &a, "--json"]);
    assert_eq!(blocks["blocks"].as_array().unwrap().len(), 3);

    // Exercise the actual picker paste path, with a deterministic float config.
    let mut state = State::new(
        opts.clone(),
        rex.tree().unwrap(),
        rex.current().unwrap(),
        rex.suppressed_pane(),
    );
    state.focus = Level::Pane;
    state.session = Some(a.clone());
    state.window = Some(dest.clone());
    state.floating_pane = FloatingPaneConfig {
        width: 50,
        height: 50,
        position: FloatingPosition::Centre,
    };
    assert_eq!(state.apply(&Action::Paste, &rex), None);
    assert_eq!(state.message, None);
    assert_eq!(state.cut, None);
    let after = session(&rex, &a);
    assert!(after.windows.iter().all(|w| w.id != moved_window));
    let target_window = after.windows.iter().find(|w| w.id == dest).unwrap();
    assert!(
        target_window
            .panes
            .iter()
            .any(|p| p.id == block && p.floating)
    );
    let after_a = inspect(&rex, &a);
    assert_eq!(after_a["active_window_id"], source.id);
    let win = after_a["windows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["window_id"] == dest)
        .unwrap();
    let layer = win["layers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| {
            l["kind"] == "floating"
                && l["blocks"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|p| p["block_id"] == block)
        })
        .unwrap();
    assert_eq!(layer["bounds"], serde_json::json!([0.25, 0.25, 0.5, 0.5]));
    assert_eq!(foreground(&rex, &a, block)["pid"], pid);

    if !rex.cross_session_moves() {
        let before_b = inspect(&rex, &b);
        let b_window = before_b["windows"][0]["window_id"].as_str().unwrap();
        let mut state = State::new(
            opts,
            rex.tree().unwrap(),
            rex.current().unwrap(),
            rex.suppressed_pane(),
        );
        state.session = Some(b.clone());
        state.window = Some(b_window.into());
        state.focus = Level::Pane;
        assert_eq!(state.apply(&Action::Paste, &rex), None);
        assert_eq!(
            state.message.as_deref(),
            Some("rex does not allow moving panes to different session")
        );
        assert_eq!(state.cut.as_deref(), Some(block));
        assert!(state.popup.is_none());
        assert_eq!(inspect(&rex, &a), after_a);
        assert_eq!(inspect(&rex, &b), before_b);
    }
    sessions.destroy_all();
    assert!(sessions.ids.is_empty(), "test sessions must be destroyed");
}

// Check the opt-in and server revision before creating any throwaway sessions.
fn cross_session_test_sessions() -> Option<Sessions> {
    if std::env::var("PANE_MUX_REX_TESTS").as_deref() != Ok("1") {
        eprintln!("skipping live Rex cross-session test; set PANE_MUX_REX_TESTS=1");
        return None;
    }
    let server = std::env::var("REX_SERVER").expect("set REX_SERVER to a running Rex server");
    assert!(!server.trim().is_empty(), "REX_SERVER must not be blank");
    let rex = RexCli::with_runner(Some(server), None, ProcessRunner);
    rex.check_api_revision().unwrap();
    if !rex.cross_session_moves() {
        eprintln!("skipping live Rex cross-session test; server lacks cross-session moves");
        return None;
    }
    Some(Sessions {
        rex,
        ids: Vec::new(),
    })
}

// Leave a keeper window so source-window cleanup and stray transfer windows can
// be checked independently of how Rex lists an entirely empty session.
fn running_move_source(rex: &RexCli, id: &str) -> (String, String, u64) {
    let initial = session(rex, id);
    let window = initial.windows[0].id.clone();
    let anchor = &initial.windows[0].panes[0].id;
    rex.new_window(id, Some("Keeper")).unwrap();
    let created = json(
        rex,
        &[
            "split",
            "-s",
            id,
            "-b",
            anchor,
            "--focus=false",
            "--shell=none",
            "--label",
            "Cross-session move",
            "--json",
            "--",
            "sleep",
            "300",
        ],
    );
    let block = created["block_ids"][0].as_str().unwrap().to_owned();
    rex.kill_pane(anchor).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let pid = loop {
        let process = foreground(rex, id, &block);
        if process["name"] == "sleep" {
            break process["pid"].as_u64().unwrap();
        }
        assert!(Instant::now() < deadline, "sleep did not start: {process}");
        thread::sleep(Duration::from_millis(50));
    };
    (window, block, pid)
}

fn assert_source_window_closed(rex: &RexCli, id: &str, source_window: &str) {
    let source = session(rex, id);
    assert!(source.windows.iter().all(|w| w.id != source_window));
    assert_eq!(
        source.windows.len(),
        1,
        "only the keeper window must remain"
    );
    assert_eq!(source.windows[0].name, "Keeper");
}

#[test]
#[ignore = "needs PANE_MUX_REX_TESTS=1 and a running Rex API revision 37+ server"]
fn live_rex_move_pane_to_new_session() {
    let Some(mut sessions) = cross_session_test_sessions() else {
        return;
    };
    let label = format!("pane-mux-cross-new-session-{}", std::process::id());
    let source = sessions.create(&label);
    let (source_window, block, pid) = running_move_source(&sessions.rex, &source);
    let destination_label = format!("{label}-destination");
    let (destination, window) = sessions
        .rex
        .move_pane_to_new_session(&block, Some(&destination_label), Some("Transferred"))
        .unwrap();
    // Register before any assertions, so unwinding also destroys this session.
    sessions.ids.push(destination.clone());

    let rex = &sessions.rex;
    let after = session(rex, &destination);
    assert_eq!(after.name, destination_label);
    assert_eq!(after.windows.len(), 1, "no placeholder window may remain");
    assert_eq!(after.windows[0].id, window);
    assert_eq!(after.windows[0].name, "Transferred");
    assert_eq!(
        after.windows[0].panes.len(),
        1,
        "no placeholder block may remain"
    );
    assert_eq!(after.windows[0].panes[0].id, block);
    assert!(!after.windows[0].panes[0].floating);
    assert_eq!(foreground(rex, &destination, &block)["pid"], pid);
    assert_source_window_closed(rex, &source, &source_window);
}

#[test]
#[ignore = "needs PANE_MUX_REX_TESTS=1 and a running Rex API revision 37+ server"]
fn live_rex_move_pane_to_another_session_new_window() {
    let Some(mut sessions) = cross_session_test_sessions() else {
        return;
    };
    let label = format!("pane-mux-cross-new-window-{}", std::process::id());
    let source = sessions.create(&label);
    let destination = sessions.create(&format!("{label}-destination"));
    let rex = &sessions.rex;
    let (source_window, block, pid) = running_move_source(rex, &source);
    let before = session(rex, &destination);
    let before_view = inspect(rex, &destination);
    let window = rex
        .move_pane_to_new_window(&block, &destination, Some("Transferred"))
        .unwrap();

    let after = session(rex, &destination);
    assert_eq!(
        inspect(rex, &destination)["active_window_id"],
        before_view["active_window_id"]
    );
    assert_eq!(after.windows.len(), before.windows.len() + 1);
    for original in &before.windows {
        assert!(after.windows.iter().any(|w| w.id == original.id));
    }
    let moved = after.windows.iter().find(|w| w.id == window).unwrap();
    assert_eq!(moved.name, "Transferred");
    assert_eq!(moved.panes.len(), 1, "no placeholder block may remain");
    assert_eq!(moved.panes[0].id, block);
    assert!(!moved.panes[0].floating);
    assert_eq!(foreground(rex, &destination, &block)["pid"], pid);
    assert_source_window_closed(rex, &source, &source_window);
}

#[test]
#[ignore = "needs PANE_MUX_REX_TESTS=1 and a running Rex API revision 37+ server"]
fn live_rex_float_pane_in_another_session_window() {
    let Some(mut sessions) = cross_session_test_sessions() else {
        return;
    };
    let label = format!("pane-mux-cross-float-{}", std::process::id());
    let source = sessions.create(&label);
    let destination = sessions.create(&format!("{label}-destination"));
    let rex = &sessions.rex;
    let (source_window, block, pid) = running_move_source(rex, &source);
    let before = session(rex, &destination);
    let before_view = inspect(rex, &destination);
    let target = &before.windows[0];
    rex.float_pane_in_window(
        &block,
        &target.id,
        &FloatingPaneConfig {
            width: 50,
            height: 50,
            position: FloatingPosition::Centre,
        },
    )
    .unwrap();

    let after = session(rex, &destination);
    let after_view = inspect(rex, &destination);
    assert_eq!(
        after_view["active_window_id"],
        before_view["active_window_id"]
    );
    let window = after_view["windows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["window_id"] == target.id)
        .unwrap();
    let layer = window["layers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| {
            l["kind"] == "floating"
                && l["blocks"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|p| p["block_id"] == block)
        })
        .unwrap();
    let bounds = layer["bounds"].as_array().unwrap();
    assert_eq!(bounds.len(), 4);
    for (actual, expected) in bounds.iter().zip([0.25, 0.25, 0.5, 0.5]) {
        let actual = actual.as_f64().unwrap();
        assert!(
            (actual - expected).abs() < 1e-6,
            "floating bound {actual} differs from configured {expected}"
        );
    }
    assert_eq!(
        after.windows.len(),
        before.windows.len(),
        "no temporary window may remain"
    );
    for original in &before.windows {
        assert!(after.windows.iter().any(|w| w.id == original.id));
    }
    let moved = after.windows.iter().find(|w| w.id == target.id).unwrap();
    assert_eq!(moved.panes.len(), target.panes.len() + 1);
    assert!(moved.panes.iter().any(|p| p.id == block && p.floating));
    for original in &target.panes {
        assert!(moved.panes.iter().any(|p| p.id == original.id));
    }
    assert_eq!(foreground(rex, &destination, &block)["pid"], pid);
    assert_source_window_closed(rex, &source, &source_window);
}
