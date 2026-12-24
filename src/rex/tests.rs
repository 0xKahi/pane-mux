use std::{path::PathBuf, time::Duration};

use serde_json::{Value, json};

use super::{
    FixtureRunner, RexCli, RunnerError,
    agent_snapshot::AGENT_SCRIPT,
    client::{agent_poll_interval_for, bounds, refresh_interval_for},
    history,
    snapshot::{CAPTURE, SCRIPT, Snapshot, UNSCOPED},
};
use crate::{
    commands::move_pane,
    config::{
        keymap::Keymap,
        preset,
        settings::{FloatingPaneConfig, FloatingPosition},
    },
    mux::{Current, Level, Mux, Session, Target, Tree},
    picker::{PickerOptions, SessionOrder, State},
};

const SNAPSHOT: &str = include_str!("fixtures/snapshot.json");
const SELF_FLOATING: &str = include_str!("fixtures/snapshot_self_floating.json");
const SELF_MINIMIZED: &str = include_str!("fixtures/snapshot_self_minimized.json");
const SELF_TILED: &str = include_str!("fixtures/snapshot_self_tiled.json");
const HOME: &str = "session:home";
const SIDECAR: &str = "session:sidecar";
const PI: &str = "window:pi";
const PICKER: &str = "block:picker";
const WORK: &str = "session:00000000-0000-7000-8000-000000000001";
const HERE: &str = "block:00000000-0000-7000-8000-0000006e22b7";
const WINDOW: &str = "window:00000000-0000-7000-8000-000000000025";
const APP: &str = "client:00000000-0000-7000-8000-000000000022";
const OWNER: &str = "client:invoking-app";
const TWO_APPS: &str = include_str!("fixtures/client_ls_two_apps.json");

fn setup(snapshot: &str, block: Option<&str>) -> (RexCli, FixtureRunner) {
    let runner = FixtureRunner::default();
    reply(&runner, &["do", "-e", SCRIPT, "--json"], Ok(snapshot));
    (
        RexCli::with_runner(None, block.map(str::to_owned), runner.clone()),
        runner,
    )
}

fn reply(r: &FixtureRunner, args: &[&str], result: Result<&str, &str>) {
    let args = [&["--autostart=false", "--timeout", "5s"][..], args].concat();
    r.reply(
        &args,
        result
            .map(str::to_owned)
            .map_err(|s| RunnerError::Exit(s.into())),
    );
}

fn api(
    r: &FixtureRunner,
    session: Option<&str>,
    method: &str,
    params: Value,
    result: Result<&str, &str>,
) {
    let mut args = vec!["api", "call"];
    if let Some(id) = session {
        args.extend(["-s", id]);
    }
    let params = params.to_string();
    args.extend([method, &params]);
    reply(r, &args, result);
}

fn capture_reply(r: &FixtureRunner, session: &str, block: &str, output: &str) {
    let args =
        json!({"session_id": session, "block_id": block, "budget": 131_072, "visible": false})
            .to_string();
    reply(
        r,
        &["do", "-e", CAPTURE, "--json", "--args", &args],
        Ok(output),
    );
}

fn snapshot(sessions: &[Value]) -> String {
    json!({"sessions":sessions}).to_string()
}

#[test]
fn refresh_interval_bounds_local_and_remote_snapshot_cadence() {
    for (server, last, expected) in [
        (Some("unix:///tmp/rex.sock"), None, 1_000),
        (Some("unix:///tmp/rex.sock"), Some(900), 1_000),
        (Some("https://rex.example"), None, 2_000),
        (Some("https://rex.example"), Some(100), 2_000),
        (Some("https://rex.example"), Some(900), 3_600),
        (None, None, 2_000),
    ] {
        assert_eq!(
            refresh_interval_for(server, last.map(Duration::from_millis)),
            Duration::from_millis(expected)
        );
    }
}

#[test]
fn refresh_interval_prefers_whoami_endpoint_and_falls_back_to_nonempty_server() {
    for (server, endpoint, expected) in [
        (None, Some("unix:///tmp/rex.sock"), 1),
        (Some("https://rex.example"), Some("unix:///tmp/rex.sock"), 1),
        (Some("/tmp/rex.sock"), Some("unix:///tmp/rex.sock"), 1),
        (Some("local-profile"), Some("unix:///tmp/rex.sock"), 1),
        (Some("unix:///tmp/rex.sock"), Some("https://rex.example"), 2),
        (Some("unix:///tmp/rex.sock"), None, 1),
        (Some(""), Some("unix:///tmp/rex.sock"), 1),
        (Some(""), None, 2),
    ] {
        let runner = FixtureRunner::default();
        let mut args = vec!["--autostart=false", "--timeout", "5s"];
        if let Some(server) = server {
            args.extend(["-S", server]);
        }
        args.extend(["whoami", "--json"]);
        runner.reply(
            &args,
            Ok(json!({"api_revision":37,"endpoint":endpoint}).to_string()),
        );
        let rex = RexCli::with_runner(server.map(str::to_owned), None, runner.clone());
        rex.check_api_revision().unwrap();
        assert_eq!(rex.refresh_interval(), Duration::from_secs(expected));
        assert_eq!(runner.calls().len(), 1);
    }
}

#[test]
fn tree_records_snapshot_duration() {
    let (rex, runner) = setup(SNAPSHOT, None);
    assert_eq!(rex.last_snapshot_duration(), None);
    rex.tree().unwrap();
    assert!(rex.last_snapshot_duration().is_some());
    assert_eq!(runner.calls().len(), 1);
}

#[test]
fn mock_tree_preserves_rex_order_and_lists_other_floats() {
    let (rex, runner) = setup(SNAPSHOT, None);
    let tree = rex.tree().unwrap();
    assert_eq!(
        tree.sessions
            .iter()
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>(),
        ["work", "notes", "scratch"]
    );
    let windows = &tree.sessions[0].windows;
    assert_eq!(
        windows
            .iter()
            .take(3)
            .map(|w| (w.index, w.name.as_str()))
            .collect::<Vec<_>>(),
        [(1, "editor"), (2, "logs"), (3, "build")]
    );
    assert_eq!(windows[0].panes[0].command, "vim");
    let w = windows.iter().find(|w| w.active).unwrap();
    assert_eq!(w.id, WINDOW);
    assert_eq!(
        w.panes
            .iter()
            .map(|p| (p.index, p.floating, p.active))
            .collect::<Vec<_>>(),
        [(1, false, true), (2, true, false)]
    );
    assert_eq!(rex.current().unwrap(), None);
    assert!(tree.stash_counts().is_empty());
    assert!(
        windows
            .iter()
            .all(|w| !w.zoomed && w.panes.iter().all(|p| p.mode.is_empty()))
    );
    assert_eq!(runner.calls().len(), 1);
    assert_eq!(runner.calls()[0].env_remove, UNSCOPED);
}

fn picker_current() -> Current {
    Current {
        session_id: HOME.into(),
        window_id: PI.into(),
        pane_id: PICKER.into(),
    }
}

#[test]
fn snapshot_filters_only_the_floating_self_block_before_numbering() {
    for (fixture, tiled) in [
        (SELF_FLOATING, false),
        (SELF_MINIMIZED, false),
        (SELF_TILED, true),
    ] {
        let parse = || serde_json::from_str::<Snapshot>(fixture).unwrap();
        let (tree, self_block) = parse().into_tree(Some(PICKER));
        assert_eq!(self_block.unwrap().current, picker_current());
        let rows = |tree: &Tree| {
            tree.sessions[0].windows[0]
                .panes
                .iter()
                .map(|p| (p.index, p.command.clone(), p.floating))
                .collect::<Vec<_>>()
        };
        let (unfiltered, no_current) = parse().into_tree(None);
        assert!(no_current.is_none());
        assert_eq!(
            rows(&unfiltered),
            [
                (1, "nvim".into(), false),
                (2, "zsh".into(), false),
                (3, "pane-mux".into(), !tiled),
                (4, "htop".into(), true),
            ]
        );
        if tiled {
            assert_eq!(tree, unfiltered);
        } else {
            assert_eq!(
                rows(&tree),
                [
                    (1, "nvim".into(), false),
                    (2, "zsh".into(), false),
                    (3, "htop".into(), true),
                ]
            );
        }
    }
}

#[test]
fn snapshot_finds_self_owner_in_tiled_floating_and_minimized_layers() {
    for fixture in [SELF_TILED, SELF_FLOATING, SELF_MINIMIZED] {
        let snapshot: Snapshot = serde_json::from_str(fixture).unwrap();
        let (_, self_block) = snapshot.into_tree(Some(PICKER));
        assert_eq!(self_block.unwrap().owner.as_deref(), Some(OWNER));
    }
}

#[test]
fn snapshot_has_no_self_owner_when_unowned_unset_or_not_found() {
    for block in [None, Some("block:unknown")] {
        let snapshot: Snapshot = serde_json::from_str(SELF_FLOATING).unwrap();
        assert!(snapshot.into_tree(block).1.is_none());
    }
    let snapshot: Snapshot = serde_json::from_str(SELF_FLOATING).unwrap();
    let (_, self_block) = snapshot.into_tree(Some("block:zsh"));
    assert_eq!(self_block.unwrap().owner, None);
}

#[test]
fn refresh_keeps_self_float_hidden_and_clears_stale_current() {
    let (rex, r) = setup(SELF_FLOATING, Some(PICKER));
    reply(&r, &["do", "-e", SCRIPT, "--json"], Ok(SELF_FLOATING));
    for _ in 0..2 {
        let tree = rex.tree().unwrap();
        let panes = &tree.sessions[0].windows[0].panes;
        assert_eq!(panes.len(), 3);
        assert!(panes.iter().all(|p| p.id != PICKER));
        assert_eq!(rex.current().unwrap(), Some(picker_current()));
    }
    reply(&r, &["do", "-e", SCRIPT, "--json"], Ok(SNAPSHOT));
    rex.tree().unwrap();
    assert_eq!(rex.current().unwrap(), None);
    assert_eq!(r.calls().len(), 3);
}

#[test]
fn current_builds_tree_once_and_marks_only_listed_rows() {
    for (fixture, tiled) in [(SELF_FLOATING, false), (SELF_TILED, true)] {
        let (rex, r) = setup(fixture, Some(PICKER));
        assert_eq!(rex.current().unwrap(), Some(picker_current()));
        reply(&r, &["do", "-e", SCRIPT, "--json"], Ok(fixture));
        let state = State::new(
            PickerOptions::default(),
            rex.tree().unwrap(),
            rex.current().unwrap(),
            rex.suppressed_pane(),
        );
        assert!(state.is_current(&state.sessions()[0].id));
        assert!(state.is_current(&state.windows()[0].id));
        assert_eq!(
            state
                .panes()
                .iter()
                .filter(|p| state.is_current(&p.id))
                .map(|p| p.id.as_str())
                .collect::<Vec<_>>(),
            if tiled { &[PICKER][..] } else { &[] }
        );
        assert_eq!(state.preview_suppressed(), tiled);
        assert_eq!(r.calls().len(), 2);
    }
    let (rex, r) = setup(SELF_FLOATING, Some("block:unknown"));
    assert_eq!(rex.current().unwrap(), None);
    assert_eq!(rex.current().unwrap(), None);
    assert_eq!(r.calls().len(), 1);
    let (rex, r) = setup(SELF_FLOATING, None);
    assert_eq!(rex.current().unwrap(), None);
    assert!(r.calls().is_empty());
}

#[test]
fn handles_lua_empty_lists_missing_focus_and_process_label_fallback() {
    let (rex, _) = setup(r#"{"sessions":{}}"#, None);
    assert!(rex.tree().unwrap().sessions.is_empty());
    let (rex, _) = setup(
        r#"{"sessions":[{"session_id":"s","windows":[{"window_id":"w","layers":[{"kind":"floating","blocks":[{"block_id":"float","label":"log"}]},{"kind":"tiled","blocks":[{"block_id":"tile","label":"shell"}]},{"kind":"floating","blocks":{}}]}]},{"session_id":"empty","windows":{}}]}"#,
        Some("detached"),
    );
    let tree = rex.tree().unwrap();
    assert!(tree.sessions[1].windows.is_empty());
    let window = &tree.sessions[0].windows[0];
    assert!(!window.active);
    assert_eq!(
        window
            .panes
            .iter()
            .map(|p| (p.id.as_str(), p.command.as_str()))
            .collect::<Vec<_>>(),
        [("tile", "shell"), ("float", "log")]
    );
    assert!(window.panes.iter().all(|p| !p.active));
    assert_eq!(rex.current().unwrap(), None);
}

#[test]
fn backend_target_strings_and_move_pane_options() {
    let (rex, r) = setup(SNAPSHOT, Some(HERE));
    rex.tree().unwrap();
    let target = Target {
        session_id: WORK.into(),
        window_id: Some(WINDOW.into()),
        pane_id: Some(HERE.into()),
        session: "work".into(),
        window_index: 4,
        pane_index: 2,
    };
    for (level, id, display) in [
        (Level::Session, WORK, "work"),
        (Level::Window, WINDOW, "work:4"),
        (Level::Pane, HERE, "work:4.2"),
    ] {
        assert_eq!(rex.target_string(&target, level), id);
        assert_eq!(rex.display_target(&target, level), display);
    }
    for arg in [HERE, "6e22b7"] {
        reply(
            &r,
            &["block", "inspect", "--json", "--", arg],
            Ok(include_str!("fixtures/block_inspect.json")),
        );
        let opts = move_pane::options(Some(arg), &rex, true).unwrap();
        assert_eq!(opts.cut.as_deref(), Some(HERE));
        assert_eq!(opts.initial_pane.as_deref(), Some(HERE));
        assert!(opts.cut_locked);
    }
    assert_eq!(
        move_pane::options(None, &rex, true).unwrap().cut.as_deref(),
        Some(HERE)
    );
    reply(
        &r,
        &["block", "inspect", "--json", "--", "nosuchblock"],
        Err(include_str!("fixtures/block_inspect_missing.txt")),
    );
    assert_eq!(
        rex.resolve_pane("nosuchblock").unwrap_err().to_string(),
        "pane not found: nosuchblock"
    );
    assert!(r.calls().iter().all(|call| call.env_remove == UNSCOPED));
}

#[test]
fn move_pane_without_target_from_self_float_cannot_paste() {
    let (rex, r) = setup(SELF_FLOATING, Some(PICKER));
    let options = move_pane::options(None, &rex, rex.in_client()).unwrap();
    assert_eq!(options.cut.as_deref(), Some(PICKER));
    assert_eq!(options.initial_pane.as_deref(), Some(PICKER));
    assert!(options.cut_locked);

    for _ in 0..2 {
        reply(&r, &["do", "-e", SCRIPT, "--json"], Ok(SELF_FLOATING));
    }
    capture_reply(
        &r,
        HOME,
        "block:nvim",
        include_str!("fixtures/capture_alt_screen.json"),
    );
    let mut state = State::load(options, &rex, rex.suppressed_pane()).unwrap();
    let keymap = Keymap::from_toml(&preset::keymap(), None).unwrap();
    assert!(
        state
            .handle_key("p".parse().unwrap(), &keymap, &rex)
            .is_none()
    );
    assert_eq!(state.cut, None);
    assert_eq!(state.message.as_deref(), Some("Cut pane no longer exists"));
}

#[test]
fn capture_uses_one_unscoped_call_and_keeps_colored_screen_rows() {
    let (rex, r) = setup(SNAPSHOT, None);
    capture_reply(
        &r,
        WORK,
        HERE,
        include_str!("fixtures/capture_history.json"),
    );
    assert_eq!(
        rex.capture(HERE).unwrap(),
        "\x1b[31mscreen 1\x1b[0m\nscreen 2\n"
    );

    let calls = r.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].args,
        [
            "--autostart=false",
            "--timeout",
            "5s",
            "do",
            "-e",
            SCRIPT,
            "--json"
        ]
    );
    let capture = &calls[1];
    assert_eq!(capture.env_remove, UNSCOPED);
    assert_eq!(capture.args.len(), 9);
    assert_eq!(
        capture.args[..8],
        [
            "--autostart=false",
            "--timeout",
            "5s",
            "do",
            "-e",
            CAPTURE,
            "--json",
            "--args"
        ]
    );
    assert_eq!(
        serde_json::from_str::<Value>(&capture.args[8]).unwrap(),
        json!({"session_id": WORK, "block_id": HERE, "budget": 131_072, "visible": false})
    );

    assert_eq!(rex.preview_interval(), Duration::from_secs(1));
    assert!(!rex.cross_session_moves());
}

#[test]
fn capture_inline_reply_uses_negotiated_visible_screen_support() {
    for revision in [None, Some(18), Some(36), Some(37), Some(38)] {
        let (rex, runner) = setup(SNAPSHOT, None);
        if let Some(revision) = revision {
            reply(
                &runner,
                &["whoami", "--json"],
                Ok(&json!({"api_revision": revision}).to_string()),
            );
            rex.check_api_revision().unwrap();
        }
        // Negotiated capabilities must survive replacement of the tree cache.
        rex.tree().unwrap();
        reply(&runner, &["do", "-e", SCRIPT, "--json"], Ok(SNAPSHOT));
        rex.tree().unwrap();
        let visible = revision.is_some_and(|revision| revision >= 37);
        let args = json!({"session_id": WORK, "block_id": HERE, "budget": 131_072,
            "visible": visible})
        .to_string();
        let content = "top\nmiddle\nbottom\n";
        let output = json!({"rows": if visible {0} else {2}, "content": content,
            "partial": false})
        .to_string();
        reply(
            &runner,
            &["do", "-e", CAPTURE, "--json", "--args", &args],
            Ok(&output),
        );
        assert_eq!(
            rex.capture(HERE).unwrap(),
            if visible { content } else { "middle\nbottom\n" },
            "revision {revision:?}"
        );
    }
}

#[test]
fn capture_keeps_all_rows_on_a_partly_filled_screen() {
    let (rex, r) = setup(SNAPSHOT, None);
    capture_reply(&r, WORK, HERE, include_str!("fixtures/capture_short.json"));
    assert_eq!(rex.capture(HERE).unwrap(), "first\nsecond");
}

#[test]
fn capture_drops_the_cut_line_from_partial_output() {
    let (rex, r) = setup(SNAPSHOT, None);
    for (output, expected) in [
        (
            include_str!("fixtures/capture_partial.json"),
            "screen 1\nscreen 2",
        ),
        (
            include_str!("fixtures/capture_partial_short.json"),
            "screen\n",
        ),
        (include_str!("fixtures/capture_partial_no_newline.json"), ""),
    ] {
        capture_reply(&r, WORK, HERE, output);
        assert_eq!(rex.capture(HERE).unwrap(), expected);
    }
}

#[test]
fn capture_leaves_alternate_screen_unchanged() {
    let (rex, r) = setup(SNAPSHOT, None);
    capture_reply(
        &r,
        WORK,
        HERE,
        include_str!("fixtures/capture_alt_screen.json"),
    );
    assert_eq!(rex.capture(HERE).unwrap(), "nvim\n~\n");
}

#[test]
fn capture_keeps_all_output_if_row_count_is_zero() {
    let (rex, r) = setup(SNAPSHOT, None);
    capture_reply(
        &r,
        WORK,
        HERE,
        include_str!("fixtures/capture_zero_rows.json"),
    );
    assert_eq!(rex.capture(HERE).unwrap(), "first\nsecond\n");
}

#[test]
fn capture_reports_missing_pane_after_refresh() {
    let (rex, r) = setup(SNAPSHOT, None);
    rex.tree().unwrap();
    reply(&r, &["do", "-e", SCRIPT, "--json"], Ok(SNAPSHOT));
    assert_eq!(
        rex.capture("block:missing").unwrap_err().to_string(),
        "pane not found: block:missing"
    );
    let calls = r.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls.iter().all(|call| {
        call.args
            == [
                "--autostart=false",
                "--timeout",
                "5s",
                "do",
                "-e",
                SCRIPT,
                "--json",
            ]
            && call.env_remove == UNSCOPED
    }));
}

const LAYOUT: &str = "com.superlogical.terminal.shell";

#[test]
fn creates_renames_and_deletes_with_exact_rex_api_calls() {
    let (rex, r) = setup(SNAPSHOT, None);
    rex.tree().unwrap();
    api(
        &r,
        None,
        "session.create",
        json!({"label":"notes","initial_windows":[{"layout":{"block":{"flavor":LAYOUT}}}]}),
        Ok(include_str!("fixtures/api_create.json")),
    );
    assert_eq!(rex.new_session(Some("notes")).unwrap(), SPIKE);
    new_window(&r, WORK, "logs");
    assert_eq!(rex.new_window(WORK, Some("logs")).unwrap(), NEW);
    api(
        &r,
        Some(WORK),
        "session.set_label",
        json!({"label":"new"}),
        Ok(include_str!("fixtures/api_set_label.json")),
    );
    rex.rename_session(WORK, "new").unwrap();
    api(
        &r,
        Some(WORK),
        "session.set_window_label",
        json!({"window_id":WINDOW,"label":"new"}),
        Ok(include_str!("fixtures/api_set_window_label.json")),
    );
    rex.rename_window(WINDOW, "new").unwrap();
    api(
        &r,
        Some(WORK),
        "block.close",
        json!({"block_id":HERE}),
        Ok(include_str!("fixtures/api_block_close.json")),
    );
    rex.kill_pane(HERE).unwrap();
    api(
        &r,
        Some(WORK),
        "session.close_window",
        json!({"window_id":WINDOW}),
        Ok(include_str!("fixtures/api_close_window.json")),
    );
    rex.kill_window(WINDOW).unwrap();
    api(
        &r,
        Some(WORK),
        "session.destroy",
        json!({}),
        Ok(include_str!("fixtures/api_destroy.json")),
    );
    rex.kill_session(WORK).unwrap();
    assert_eq!(r.calls().len(), 8);
}

#[test]
fn failed_rename_is_displayed_without_closing_picker() {
    let (rex, r) = setup(SNAPSHOT, Some(HERE));
    let mut state = State::new(
        PickerOptions::default(),
        rex.tree().unwrap(),
        rex.current().unwrap(),
        Some(HERE.into()),
    );
    let error = "Error: label is not allowed";
    api(
        &r,
        Some(WORK),
        "session.set_label",
        json!({"label":"x"}),
        Err(error),
    );
    let keymap = Keymap::from_toml(&preset::keymap(), None).unwrap();
    for key in ["r", "<C-u>", "x", "<Enter>"] {
        assert!(
            state
                .handle_key(key.parse().unwrap(), &keymap, &rex)
                .is_none()
        );
    }
    assert_eq!(state.message.as_deref(), Some(error));
}

#[test]
fn switching_focuses_block_then_selects_app_attached_to_left_session() {
    let (rex, r) = setup(SNAPSHOT, Some(HERE));
    let tree = rex.tree().unwrap();
    let target = &tree.sessions[1];
    let win = &target.windows[0];
    let pane = &win.panes[0];
    api(
        &r,
        Some(&target.id),
        "session.focus_block",
        json!({"block_id":pane.id}),
        Ok(include_str!("fixtures/api_focus_block.json")),
    );
    let mut clients: Value = serde_json::from_str(include_str!("fixtures/client_ls.json")).unwrap();
    clients["clients"].as_array_mut().unwrap().insert(
        0,
        json!({
            "client_id":"client:unrelated","info":{"kind":"app"},
            "connection_state":"connected","session_ids":[target.id],
        }),
    );
    reply(&r, &["client", "ls", "--json"], Ok(&clients.to_string()));
    reply(
        &r,
        &[
            "-C",
            APP,
            "do",
            "session.select",
            &format!("session_id={}", target.id),
            &format!("window_id={}", win.id),
            "--json",
        ],
        Ok(include_str!("fixtures/select_success.json")),
    );
    assert_eq!(rex.switch(&pane.id).unwrap(), None);
    let calls = r.calls();
    assert_eq!(calls.len(), 4);
    assert_eq!(calls[1].args[7], "session.focus_block");
    assert_eq!(calls[2].args[3..], ["client", "ls", "--json"]);
    assert_eq!(calls[3].args[6], "session.select");
}

fn sidecar_select_reply(r: &FixtureRunner, app: &str) {
    reply(
        r,
        &[
            "-C",
            app,
            "do",
            "session.select",
            "session_id=session:sidecar",
            "--json",
        ],
        Ok(include_str!("fixtures/select_success.json")),
    );
}

#[test]
fn switch_selects_self_block_owner_over_first_attached_app() {
    let (rex, r) = setup(SELF_FLOATING, Some(PICKER));
    reply(&r, &["client", "ls", "--json"], Ok(TWO_APPS));
    sidecar_select_reply(&r, OWNER);
    assert_eq!(rex.switch(SIDECAR).unwrap(), None);
    assert_eq!(r.calls().len(), 3);
}

#[test]
fn switch_prefers_rex_client_to_owner_without_listing_clients() {
    let (rex, r) = setup(SELF_FLOATING, Some(PICKER));
    let rex = rex.with_app_client("other-mac".into());
    sidecar_select_reply(&r, "other-mac");
    assert_eq!(rex.switch(SIDECAR).unwrap(), None);
    let calls = r.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[1].args[3..5], ["-C", "other-mac"]);
}

#[test]
fn switch_falls_back_to_attached_app_when_owner_is_disconnected_or_not_an_app() {
    for (field, value) in [
        ("connection_state", json!("disconnected")),
        ("info", json!({"kind":"cli"})),
    ] {
        let (rex, r) = setup(SELF_FLOATING, Some(PICKER));
        let mut clients: Value = serde_json::from_str(TWO_APPS).unwrap();
        clients["clients"][1][field] = value;
        clients["clients"].as_array_mut().unwrap().push(json!({
            "client_id":"client:unrelated","info":{"kind":"app"},
            "connection_state":"connected","session_ids":[SIDECAR],
        }));
        reply(&r, &["client", "ls", "--json"], Ok(&clients.to_string()));
        sidecar_select_reply(&r, APP);
        assert_eq!(rex.switch(SIDECAR).unwrap(), None);
    }
}

#[test]
fn switch_selects_only_connected_app_without_an_owner_or_attachment() {
    let (rex, r) = setup(SELF_FLOATING, Some("block:zsh"));
    reply(
        &r,
        &["client", "ls", "--json"],
        Ok(include_str!("fixtures/client_ls.json")),
    );
    sidecar_select_reply(&r, APP);
    assert_eq!(rex.switch(SIDECAR).unwrap(), None);
}

#[test]
fn refresh_clears_stale_self_owner() {
    let (rex, r) = setup(SELF_FLOATING, Some(PICKER));
    rex.tree().unwrap();
    let unowned = SELF_FLOATING.replace(r#", "owner": "client:invoking-app""#, "");
    reply(&r, &["do", "-e", SCRIPT, "--json"], Ok(&unowned));
    rex.tree().unwrap();
    assert_eq!(rex.current().unwrap(), Some(picker_current()));
    reply(&r, &["client", "ls", "--json"], Ok(TWO_APPS));
    let hint = rex.switch(SIDECAR).unwrap().unwrap();
    assert!(hint.contains("could not tell which Rex app"));
}

#[test]
fn missing_app_still_focuses_target_window() {
    let (rex, r) = setup(SNAPSHOT, Some(HERE));
    api(
        &r,
        Some(WORK),
        "session.focus_window",
        json!({"window_id":WINDOW}),
        Ok("{}"),
    );
    reply(&r, &["client", "ls", "--json"], Ok(r#"{"clients":{}}"#));
    let hint = rex.switch(WINDOW).unwrap().unwrap();
    assert!(hint.contains("work") && hint.ends_with("no connected Rex app client"));
}

pub(super) struct TempPath(pub(super) PathBuf);
impl TempPath {
    pub(super) fn new() -> Self {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        Self(
            std::env::temp_dir()
                .join(format!(
                    "pane-mux-rex-history-{}-{stamp}-{}",
                    std::process::id(),
                    NEXT.fetch_add(1, Ordering::Relaxed)
                ))
                .join("rex-recent.json"),
        )
    }
}
impl Drop for TempPath {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.0.parent().unwrap());
    }
}

fn recent(tree: Tree, current: &str, excluded: &[&str]) -> State {
    State::new(
        PickerOptions {
            order: SessionOrder::Recent,
            recency_exclude: excluded.iter().map(|s| (*s).into()).collect(),
            ..PickerOptions::default()
        },
        tree,
        Some(Current {
            session_id: current.into(),
            window_id: "w".into(),
            pane_id: "p".into(),
        }),
        None,
    )
}

#[test]
fn app_failure_is_nonfatal_and_records_target_then_left_by_whoami_endpoint() {
    let path = TempPath::new();
    let (rex, r) = setup(SNAPSHOT, Some(HERE));
    let rex = rex
        .with_history_path(path.0.clone())
        .with_app_client(APP.into());
    reply(
        &r,
        &["whoami", "--json"],
        Ok(r#"{"api_revision":18,"endpoint":"endpoint"}"#),
    );
    rex.check_api_revision().unwrap();
    let target = "session:00000000-0000-7000-8000-000000000005";
    reply(
        &r,
        &[
            "-C",
            APP,
            "do",
            "session.select",
            &format!("session_id={target}"),
            "--json",
        ],
        Err("Error: Remote Control is disabled"),
    );
    let hint = rex.switch(target).unwrap().unwrap();
    assert!(
        hint.contains("notes")
            && hint.contains("Turn on Remote Control in Rex settings")
            && hint.ends_with("Error: Remote Control is disabled")
    );
    let stored: Value = serde_json::from_slice(&std::fs::read(&path.0).unwrap()).unwrap();
    assert_eq!(stored, json!({"endpoint":[target,WORK]}));
    let (next, r) = setup(SNAPSHOT, None);
    let next = next.with_history_path(path.0.clone());
    reply(
        &r,
        &["whoami", "--json"],
        Ok(r#"{"api_revision":18,"endpoint":"endpoint"}"#),
    );
    next.check_api_revision().unwrap();
    let state = recent(next.tree().unwrap(), target, &[]);
    assert_eq!(state.sessions()[1].id, WORK);
    assert_eq!(state.session.as_deref(), Some(WORK));
}

#[test]
fn ambiguous_apps_still_focus_and_record_target_then_left_without_selecting() {
    let path = TempPath::new();
    let (rex, r) = setup(SNAPSHOT, Some(HERE));
    let rex = rex.with_history_path(path.0.clone());
    reply(
        &r,
        &["whoami", "--json"],
        Ok(r#"{"api_revision":18,"endpoint":"endpoint"}"#),
    );
    rex.check_api_revision().unwrap();
    let tree = rex.tree().unwrap();
    let target = &tree.sessions[1];
    let window = &target.windows[0].id;
    api(
        &r,
        Some(&target.id),
        "session.focus_window",
        json!({"window_id":window}),
        Ok("{}"),
    );
    let clients = TWO_APPS.replace(HOME, WORK);
    reply(&r, &["client", "ls", "--json"], Ok(&clients));

    assert_eq!(
        rex.switch(window).unwrap().as_deref(),
        Some(
            "pane-mux could not tell which Rex app to switch to session \"notes\": 2 connected apps are candidates. Set REX_CLIENT to an app's label or client ID to choose one."
        )
    );
    let calls = r.calls();
    assert_eq!(calls.len(), 4);
    assert_eq!(calls[2].args[7], "session.focus_window");
    assert_eq!(calls[3].args[3..], ["client", "ls", "--json"]);
    let stored: Value = serde_json::from_slice(&std::fs::read(&path.0).unwrap()).unwrap();
    assert_eq!(stored, json!({"endpoint":[target.id,WORK]}));
}

#[test]
fn switching_from_hidden_float_ranks_and_records_the_session_left() {
    let path = TempPath::new();
    let (rex, r) = setup(SELF_FLOATING, Some(PICKER));
    let rex = rex
        .with_history_path(path.0.clone())
        .with_app_client(APP.into());
    reply(
        &r,
        &["whoami", "--json"],
        Ok(r#"{"api_revision":18,"endpoint":"endpoint"}"#),
    );
    rex.check_api_revision().unwrap();
    history::record(&path.0, "endpoint", None, SIDECAR).unwrap();
    let tree = rex.tree().unwrap();
    assert!(tree.sessions[1].last_attached > tree.sessions[0].last_attached);
    let state = State::new(
        PickerOptions {
            order: SessionOrder::Recent,
            ..PickerOptions::default()
        },
        tree,
        rex.current().unwrap(),
        rex.suppressed_pane(),
    );
    assert_eq!(state.sessions()[0].id, HOME);
    assert_eq!(state.session.as_deref(), Some(SIDECAR));

    reply(
        &r,
        &[
            "-C",
            APP,
            "do",
            "session.select",
            "session_id=session:sidecar",
            "--json",
        ],
        Ok(include_str!("fixtures/select_success.json")),
    );
    assert_eq!(rex.switch(SIDECAR).unwrap(), None);
    let stored: Value = serde_json::from_slice(&std::fs::read(&path.0).unwrap()).unwrap();
    assert_eq!(stored, json!({"endpoint":[SIDECAR,HOME]}));
}

#[test]
fn recent_order_uses_history_then_rex_order_and_existing_exclusions() {
    let path = TempPath::new();
    let mut tree = Tree {
        sessions: ["work", "inbox", "notes", "scratch"]
            .map(|name| Session {
                id: name.into(),
                name: name.into(),
                ..Session::default()
            })
            .into(),
    };
    let check = |tree: &mut Tree, server, current, excluded: &[&str], expected: &[&str]| {
        history::rank(tree, Some(&path.0), Some(server));
        let state = recent(tree.clone(), current, excluded);
        assert_eq!(
            state
                .sessions()
                .iter()
                .map(|s| s.name.as_str())
                .collect::<Vec<_>>(),
            expected
        );
        assert_eq!(state.session.as_deref(), Some(expected[1]));
    };
    check(
        &mut tree,
        "a",
        "inbox",
        &[],
        &["inbox", "work", "notes", "scratch"],
    );
    history::record(&path.0, "a", Some("work"), "notes").unwrap();
    history::record(&path.0, "a", None, "deleted").unwrap();
    check(
        &mut tree,
        "a",
        "work",
        &[],
        &["work", "notes", "inbox", "scratch"],
    );
    history::record(&path.0, "a", None, "scratch").unwrap();
    check(
        &mut tree,
        "a",
        "work",
        &["scratch", "work"],
        &["work", "notes", "inbox", "scratch"],
    );
    check(
        &mut tree,
        "other",
        "work",
        &[],
        &["work", "inbox", "notes", "scratch"],
    );
    for i in 0..55 {
        history::record(&path.0, "cap", None, &i.to_string()).unwrap();
    }
    let all: Value = serde_json::from_slice(&std::fs::read(&path.0).unwrap()).unwrap();
    assert_eq!(all["cap"].as_array().unwrap().len(), 50);
    assert_eq!(all["cap"][0], "54");
    assert_eq!(all["cap"][49], "5");
}

const SPIKE: &str = "session:00000000-0000-7000-8000-000000000041";
const NEW: &str = "window:00000000-0000-7000-8000-000000000048";
const PLACEHOLDER: &str = "block:00000000-0000-7000-8000-000000000047";
const PANE: &str = "block:00000000-0000-7000-8000-000000000045";
const SOURCE: &str = "window:00000000-0000-7000-8000-000000000043";
const FOCUSED: &str = "block:00000000-0000-7000-8000-000000000042";

fn new_window(r: &FixtureRunner, session: &str, name: &str) {
    api(
        r,
        Some(session),
        "session.new_window",
        json!({"focus":false,"window_label":name,"layout":{"block":{"flavor":LAYOUT}}}),
        Ok(include_str!("fixtures/api_new_window.json")),
    );
}
fn inspect(r: &FixtureRunner, view: &str) {
    reply(r, &["session", "inspect", SPIKE, "--json"], Ok(view));
}
fn spike(view: &str) -> (RexCli, FixtureRunner) {
    setup(&snapshot(&[serde_json::from_str(view).unwrap()]), None)
}

#[test]
fn placeholder_move_closes_shell_on_success_and_midflow_failure() {
    const BEFORE: &str = include_str!("fixtures/inspect_focus_before_placeholder_move.json");
    for fail in [false, true] {
        let (rex, r) = spike(BEFORE);
        inspect(&r, BEFORE);
        new_window(&r, SPIKE, "mon");
        api(
            &r,
            Some(SPIKE),
            "session.move_block",
            json!({"block_id":PANE,"anchor_block_id":PLACEHOLDER}),
            if fail {
                Err("move denied")
            } else {
                Ok(include_str!("fixtures/api_move_block.json"))
            },
        );
        api(
            &r,
            Some(SPIKE),
            "block.close",
            json!({"block_id":PLACEHOLDER}),
            Ok(include_str!("fixtures/api_block_close.json")),
        );
        if fail {
            let mut after: Value = serde_json::from_str(BEFORE).unwrap();
            after["windows"]
                .as_array_mut()
                .unwrap()
                .push(json!({"window_id":NEW,"layers":{}}));
            inspect(&r, &after.to_string());
            api(
                &r,
                Some(SPIKE),
                "session.close_window",
                json!({"window_id":NEW}),
                Ok("{}"),
            );
        } else {
            inspect(
                &r,
                include_str!("fixtures/inspect_after_placeholder_close.json"),
            );
        }
        let result = rex.move_pane_to_new_window(PANE, SPIKE, Some("mon"));
        if fail {
            assert_eq!(result.unwrap_err().to_string(), "move denied");
        } else {
            assert_eq!(result.unwrap(), NEW);
        }
        assert_eq!(r.calls().len(), if fail { 7 } else { 6 });
    }
}

#[test]
fn float_move_restores_focus_and_only_closes_source_if_still_empty() {
    const BEFORE: &str = include_str!("fixtures/inspect_window_autoclose_before.json");
    const AFTER: &str = include_str!("fixtures/inspect_window_autoclose_after.json");
    let before: Value = serde_json::from_str(BEFORE).unwrap();
    let after: Value = serde_json::from_str(AFTER).unwrap();
    let dest = after["active_window_id"].as_str().unwrap();
    let target = before["windows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["window_id"] == dest)
        .unwrap();
    let anchor = target["focused_block_id"].as_str().unwrap();
    let source = before["windows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["focused_block_id"] == PANE)
        .unwrap()["window_id"]
        .as_str()
        .unwrap();
    for source_auto_closed in [true, false] {
        let mut before = before.clone();
        before["active_window_id"] = json!(SOURCE);
        let mut after = after.clone();
        // Simulate the alternate server behavior and a changed focus in the previous window.
        if !source_auto_closed {
            after["windows"]
                .as_array_mut()
                .unwrap()
                .push(json!({"window_id":source,"layers":{}}));
        }
        let (rex, r) = spike(&before.to_string());
        inspect(&r, &before.to_string());
        api(
            &r,
            Some(SPIKE),
            "session.move_block",
            json!({"block_id":PANE,"anchor_block_id":anchor}),
            Ok(include_str!("fixtures/api_move_block_float_target.json")),
        );
        api(
            &r,
            Some(SPIKE),
            "session.float_block",
            json!({"block_id":PANE,"bounds":[0.25,0.25,0.5,0.5]}),
            Ok(include_str!("fixtures/api_float_block.json")),
        );
        inspect(&r, &after.to_string());
        if !source_auto_closed {
            api(
                &r,
                Some(SPIKE),
                "session.close_window",
                json!({"window_id":source}),
                Ok(include_str!("fixtures/api_close_window.json")),
            );
        }
        api(
            &r,
            Some(SPIKE),
            "session.focus_window",
            json!({"window_id":SOURCE}),
            Ok(include_str!("fixtures/api_focus_window.json")),
        );
        rex.float_pane_in_window(
            PANE,
            dest,
            &FloatingPaneConfig {
                width: 50,
                height: 50,
                position: FloatingPosition::Centre,
            },
        )
        .unwrap();
        assert_eq!(after["windows"][0]["focused_block_id"], FOCUSED);
        assert_eq!(r.calls().len(), if source_auto_closed { 6 } else { 7 });
    }
}

#[test]
fn float_move_uses_tiled_anchor_if_floating_is_focused_and_restores_block() {
    let before = json!({"session_id":SPIKE,"active_window_id":"source","windows":[
        {"window_id":"source","focused_block_id":"keep","layers":[{"kind":"tiled","blocks":[{"block_id":"keep"},{"block_id":"moving"},{"block_id":"other"}]}]},
        {"window_id":"dest","focused_block_id":"floating","layers":[{"kind":"floating","blocks":[{"block_id":"floating"}]},{"kind":"tiled","blocks":[{"block_id":"anchor"}]}]},
    ]});
    let mut after = before.clone();
    after["active_window_id"] = json!("dest");
    after["windows"][0]["focused_block_id"] = json!("other");
    after["windows"][0]["layers"][0]["blocks"]
        .as_array_mut()
        .unwrap()
        .remove(1);
    let (rex, r) = spike(&before.to_string());
    inspect(&r, &before.to_string());
    api(
        &r,
        Some(SPIKE),
        "session.move_block",
        json!({"block_id":"moving","anchor_block_id":"anchor"}),
        Ok("{}"),
    );
    api(
        &r,
        Some(SPIKE),
        "session.float_block",
        json!({"block_id":"moving","bounds":[0.25,0.25,0.5,0.5]}),
        Ok("{}"),
    );
    inspect(&r, &after.to_string());
    api(
        &r,
        Some(SPIKE),
        "session.focus_block",
        json!({"block_id":"keep"}),
        Ok("{}"),
    );
    let cfg = FloatingPaneConfig {
        width: 50,
        height: 50,
        position: FloatingPosition::Centre,
    };
    rex.float_pane_in_window("moving", "dest", &cfg).unwrap();
    assert_eq!(r.calls().len(), 6);
    rex.float_pane_in_window("anchor", "dest", &cfg).unwrap();
    assert_eq!(r.calls().len(), 6);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MoveFlow {
    Window,
    Session,
    Float,
}

impl MoveFlow {
    const ALL: [Self; 3] = [Self::Window, Self::Session, Self::Float];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MoveStage {
    Success,
    Create,
    IsolateMove,
    Placeholder,
    Transfer,
    TransferNonempty,
    TransferInspect,
    TargetMove,
    Float,
}

impl MoveStage {
    const ALL: [Self; 9] = [
        Self::Success,
        Self::Create,
        Self::IsolateMove,
        Self::Placeholder,
        Self::Transfer,
        Self::TransferNonempty,
        Self::TransferInspect,
        Self::TargetMove,
        Self::Float,
    ];

    fn transfer_failed(self) -> bool {
        matches!(
            self,
            Self::Transfer | Self::TransferNonempty | Self::TransferInspect
        )
    }

    fn applies_to(self, flow: MoveFlow) -> bool {
        match self {
            Self::TargetMove | Self::Float => flow == MoveFlow::Float,
            Self::TransferNonempty | Self::TransferInspect => flow == MoveFlow::Session,
            _ => true,
        }
    }
}

// Exercise the same isolation/transfer safety boundary through all three APIs.
#[test]
fn cross_session_move_rpc_sequences_and_failure_safety() {
    const DST: &str = "session:00000000-0000-7000-8000-000000000061";
    for flow in MoveFlow::ALL {
        for stage in MoveStage::ALL {
            if !stage.applies_to(flow) {
                continue;
            }
            let src = json!({"session_id":SPIKE,"windows":[{"window_id":SOURCE,"layers":[{"kind":"tiled","blocks":[{"block_id":PANE}]}]}]});
            let dst = if flow == MoveFlow::Session {
                json!({"session_id":DST,"windows":[]})
            } else {
                json!({"session_id":DST,"active_window_id":"target","windows":[{"window_id":"target","focused_block_id":"anchor","layers":[{"kind":"tiled","blocks":[{"block_id":"anchor"}]}]}]})
            };
            let (rex, r) = setup(&snapshot(&[src.clone(), dst.clone()]), None);
            reply(&r, &["whoami", "--json"], Ok("{\"api_revision\":37}"));
            rex.check_api_revision().unwrap();
            let mut expected = vec!["whoami", "snapshot"];
            if flow == MoveFlow::Session {
                api(
                    &r,
                    None,
                    "session.create",
                    json!({"label":"ops"}),
                    Ok(include_str!("fixtures/api_create_empty.json")),
                );
                expected.push("session.create");
            }
            // Lookup fills the tree once before session inspections.
            let inspect_view = |id: &str, view: &Value| {
                reply(
                    &r,
                    &["session", "inspect", id, "--json"],
                    Ok(&view.to_string()),
                );
            };
            if flow == MoveFlow::Float {
                inspect_view(DST, &dst);
                inspect_view(SPIKE, &src);
            } else {
                inspect_view(SPIKE, &src);
                inspect_view(DST, &dst);
            }
            expected.extend(["inspect", "inspect"]);
            let mut params = json!({"focus":false,"layout":{"block":{"flavor":LAYOUT}}});
            if flow != MoveFlow::Float {
                params["window_label"] = json!("mon");
            }
            api(
                &r,
                Some(SPIKE),
                "session.new_window",
                params,
                if stage == MoveStage::Create {
                    Err("create denied")
                } else {
                    Ok(include_str!("fixtures/api_new_window.json"))
                },
            );
            expected.push("session.new_window");
            if stage != MoveStage::Create {
                api(
                    &r,
                    Some(SPIKE),
                    "session.move_block",
                    json!({"block_id":PANE,"anchor_block_id":PLACEHOLDER}),
                    if stage == MoveStage::IsolateMove {
                        Err("move denied")
                    } else {
                        Ok("{}")
                    },
                );
                expected.push("session.move_block");
                api(
                    &r,
                    Some(SPIKE),
                    "block.close",
                    json!({"block_id":PLACEHOLDER}),
                    if stage == MoveStage::Placeholder {
                        Err("close denied")
                    } else {
                        Ok("{}")
                    },
                );
                expected.push("block.close");
                if stage == MoveStage::Placeholder {
                    api(
                        &r,
                        Some(SPIKE),
                        "block.close",
                        json!({"block_id":PLACEHOLDER}),
                        Err("close denied again"),
                    );
                    expected.push("block.close");
                }
                let isolated = json!({"session_id":SPIKE,"windows":[{"window_id":NEW,"layers":[{"kind":"tiled","blocks":[{"block_id":PANE}]}]}]});
                if [MoveStage::IsolateMove, MoveStage::Placeholder].contains(&stage) {
                    // Even an errored move may have succeeded: never close NEW.
                    inspect_view(SPIKE, &isolated);
                    expected.push("inspect");
                } else {
                    let failed_transfer = stage.transfer_failed();
                    api(
                        &r,
                        Some(SPIKE),
                        "session.transfer_window",
                        json!({"session_id":SPIKE,"window_id":NEW,"to_session_id":DST,"focus":false}),
                        if failed_transfer {
                            Err("transfer denied")
                        } else {
                            Ok(include_str!("fixtures/api_transfer_window.json"))
                        },
                    );
                    expected.push("session.transfer_window");
                    if flow == MoveFlow::Float && !failed_transfer {
                        api(
                            &r,
                            Some(DST),
                            "session.move_block",
                            json!({"block_id":PANE,"anchor_block_id":"anchor"}),
                            if stage == MoveStage::TargetMove {
                                Err("target move denied")
                            } else {
                                Ok("{}")
                            },
                        );
                        expected.push("session.move_block");
                        if stage != MoveStage::TargetMove {
                            api(
                                &r,
                                Some(DST),
                                "session.float_block",
                                json!({"block_id":PANE,"bounds":[0.25,0.25,0.5,0.5]}),
                                if stage == MoveStage::Float {
                                    Err("float denied")
                                } else {
                                    Ok("{}")
                                },
                            );
                            expected.push("session.float_block");
                        }
                    }
                    inspect_view(
                        SPIKE,
                        &if failed_transfer {
                            isolated
                        } else {
                            json!({"session_id":SPIKE,"windows":[{"window_id":SOURCE,"layers":[]}]})
                        },
                    );
                    expected.push("inspect");
                    if !failed_transfer {
                        api(
                            &r,
                            Some(SPIKE),
                            "session.close_window",
                            json!({"window_id":SOURCE}),
                            Ok("{}"),
                        );
                        expected.push("session.close_window");
                        let mut after = dst.clone();
                        after["active_window_id"] = json!(NEW);
                        if flow == MoveFlow::Float && stage != MoveStage::TargetMove {
                            // The block reached its target. Retain an empty tmp
                            // window to exercise servers that do not auto-close.
                            after["windows"][0]["layers"][0]["blocks"]
                                .as_array_mut()
                                .unwrap()
                                .push(json!({"block_id":PANE}));
                            after["windows"]
                                .as_array_mut()
                                .unwrap()
                                .push(json!({"window_id":NEW,"layers":[]}));
                        } else {
                            after["windows"].as_array_mut().unwrap().push(json!({"window_id":NEW,"layers":[{"kind":"tiled","blocks":[{"block_id":PANE}]}]}));
                        }
                        if flow != MoveFlow::Session {
                            inspect_view(DST, &after);
                            expected.push("inspect");
                        }
                        if flow == MoveFlow::Float && stage != MoveStage::TargetMove {
                            api(
                                &r,
                                Some(DST),
                                "session.close_window",
                                json!({"window_id":NEW}),
                                Ok("{}"),
                            );
                            expected.push("session.close_window");
                        }
                        if flow != MoveFlow::Session {
                            api(
                                &r,
                                Some(DST),
                                "session.focus_window",
                                json!({"window_id":"target"}),
                                Ok("{}"),
                            );
                            expected.push("session.focus_window");
                        }
                    }
                }
            }
            if flow == MoveFlow::Session && stage != MoveStage::Success {
                if stage.transfer_failed() {
                    if stage == MoveStage::TransferInspect {
                        reply(
                            &r,
                            &["session", "inspect", DST, "--json"],
                            Err("inspect denied"),
                        );
                    } else {
                        let mut after = dst.clone();
                        if stage == MoveStage::TransferNonempty {
                            after["windows"] = json!([{"window_id":NEW,"layers":[{"kind":"tiled","blocks":[{"block_id":PANE}]}]}]);
                        }
                        inspect_view(DST, &after);
                    }
                    expected.push("inspect");
                }
                if ![MoveStage::TransferNonempty, MoveStage::TransferInspect].contains(&stage) {
                    api(&r, Some(DST), "session.destroy", json!({}), Ok("{}"));
                    expected.push("session.destroy");
                }
            }
            let cfg = FloatingPaneConfig {
                width: 50,
                height: 50,
                position: FloatingPosition::Centre,
            };
            let result = match flow {
                MoveFlow::Window => rex
                    .move_pane_to_new_window(PANE, DST, Some("mon"))
                    .map(|w| assert_eq!(w, NEW)),
                MoveFlow::Session => rex
                    .move_pane_to_new_session(PANE, Some("ops"), Some("mon"))
                    .map(|pair| assert_eq!(pair, (DST.into(), NEW.into()))),
                _ => rex.float_pane_in_window(PANE, "target", &cfg),
            };
            assert_eq!(
                result.is_ok(),
                stage == MoveStage::Success,
                "{flow:?}/{stage:?}: {result:?}"
            );
            if [
                MoveStage::Placeholder,
                MoveStage::Transfer,
                MoveStage::TransferNonempty,
                MoveStage::TransferInspect,
                MoveStage::TargetMove,
            ]
            .contains(&stage)
            {
                assert!(format!("{:#}", result.as_ref().unwrap_err()).contains(NEW));
                if flow == MoveFlow::Session
                    && [MoveStage::TransferNonempty, MoveStage::TransferInspect].contains(&stage)
                {
                    assert!(format!("{:#}", result.as_ref().unwrap_err()).contains(DST));
                }
            }
            let calls = r.calls();
            let methods: Vec<_> = calls
                .iter()
                .map(|call| {
                    let args = &call.args[3..];
                    match args[0].as_str() {
                        "api" => args[if args[2] == "-s" { 4 } else { 2 }].as_str(),
                        "session" => "inspect",
                        "do" => "snapshot",
                        _ => "whoami",
                    }
                })
                .collect();
            assert_eq!(methods, expected, "{flow:?}/{stage:?}");
            // No window close can touch the block, even after timeout-like
            // errors; only confirmed-empty newly created sessions are destroyed.
            for call in &calls {
                if call.args.iter().any(|arg| arg == "session.close_window") {
                    let params: Value = serde_json::from_str(call.args.last().unwrap()).unwrap();
                    let window = params["window_id"].as_str().unwrap();
                    assert!(
                        window == SOURCE
                            || (window == NEW
                                && flow == MoveFlow::Float
                                && [MoveStage::Success, MoveStage::Float].contains(&stage))
                    );
                    assert!(
                        ![
                            MoveStage::Create,
                            MoveStage::IsolateMove,
                            MoveStage::Placeholder,
                            MoveStage::Transfer,
                            MoveStage::TransferNonempty,
                            MoveStage::TransferInspect
                        ]
                        .contains(&stage)
                    );
                }
            }
            if methods.contains(&"session.destroy") {
                assert_eq!(flow, MoveFlow::Session);
                assert!(
                    ![
                        MoveStage::Success,
                        MoveStage::TransferNonempty,
                        MoveStage::TransferInspect
                    ]
                    .contains(&stage)
                );
            }
        }
    }
}

#[test]
fn new_session_move_missing_pane_never_creates_session() {
    let (rex, runner) = setup(&snapshot(&[]), None);
    reply(&runner, &["whoami", "--json"], Ok("{\"api_revision\":37}"));
    rex.check_api_revision().unwrap();
    assert_eq!(
        rex.move_pane_to_new_session("missing", Some("ops"), None)
            .unwrap_err()
            .to_string(),
        "pane not found: missing"
    );
    assert_eq!(runner.calls().len(), 2);
    assert!(
        runner
            .calls()
            .iter()
            .all(|call| !call.args.iter().any(|arg| arg == "api"))
    );
}

#[test]
fn new_session_move_source_cleanup_failure_keeps_destination_and_names_location() {
    const DST: &str = "session:00000000-0000-7000-8000-000000000061";
    let before = json!({"session_id":SPIKE,"windows":[{"window_id":SOURCE,"layers":[{"kind":"tiled","blocks":[{"block_id":PANE}]}]}]});
    let (rex, runner) = setup(&snapshot(std::slice::from_ref(&before)), None);
    reply(&runner, &["whoami", "--json"], Ok("{\"api_revision\":37}"));
    rex.check_api_revision().unwrap();
    api(
        &runner,
        None,
        "session.create",
        json!({"label":"ops"}),
        Ok(include_str!("fixtures/api_create_empty.json")),
    );
    inspect(&runner, &before.to_string());
    reply(
        &runner,
        &["session", "inspect", DST, "--json"],
        Ok(&json!({"session_id":DST,"windows":[]}).to_string()),
    );
    new_window(&runner, SPIKE, "mon");
    api(
        &runner,
        Some(SPIKE),
        "session.move_block",
        json!({"block_id":PANE,"anchor_block_id":PLACEHOLDER}),
        Ok("{}"),
    );
    api(
        &runner,
        Some(SPIKE),
        "block.close",
        json!({"block_id":PLACEHOLDER}),
        Ok("{}"),
    );
    api(
        &runner,
        Some(SPIKE),
        "session.transfer_window",
        json!({"session_id":SPIKE,"window_id":NEW,"to_session_id":DST,"focus":false}),
        Ok(include_str!("fixtures/api_transfer_window.json")),
    );
    reply(
        &runner,
        &["session", "inspect", SPIKE, "--json"],
        Err("source cleanup inspect denied"),
    );
    let error = rex
        .move_pane_to_new_session(PANE, Some("ops"), Some("mon"))
        .unwrap_err();
    let message = format!("{error:#}");
    assert!(message.contains(DST));
    assert!(message.contains(NEW));
    assert!(message.contains("source cleanup inspect denied"));
    let calls = runner.calls();
    assert_eq!(calls.len(), 10);
    assert!(calls.iter().all(|call| {
        !call
            .args
            .iter()
            .any(|arg| arg == "session.destroy" || arg == "session.close_window")
    }));
    // No destination inspection is needed after a confirmed successful
    // transfer into an empty session, even when source cleanup fails.
    assert_eq!(
        calls
            .iter()
            .filter(|call| call.args.iter().any(|arg| arg == DST)
                && call.args.iter().any(|arg| arg == "inspect"))
            .count(),
        1
    );
}

#[test]
fn isolate_missing_placeholder_preserves_creation_and_cleanup_errors() {
    let before = include_str!("fixtures/inspect_focus_before_placeholder_move.json");
    let (rex, runner) = spike(before);
    inspect(&runner, before);
    api(
        &runner,
        Some(SPIKE),
        "session.new_window",
        json!({"focus":false,"window_label":"mon","layout":{"block":{"flavor":LAYOUT}}}),
        Ok(&json!({"window_id":NEW,"block_ids":[]}).to_string()),
    );
    api(
        &runner,
        Some(SPIKE),
        "session.close_window",
        json!({"window_id":NEW}),
        Err("close denied"),
    );
    let error = rex
        .move_pane_to_new_window(PANE, SPIKE, Some("mon"))
        .unwrap_err();
    let message = format!("{error:#}");
    assert!(message.contains("Rex did not create a placeholder block"));
    assert!(message.contains("close denied"));
    assert_eq!(runner.calls().len(), 4);
    // The only closed window was newly created and the pane was never moved.
    assert!(!runner.calls().iter().any(|call| {
        call.args
            .iter()
            .any(|arg| arg == "session.move_block" || arg == "session.destroy")
    }));
}

#[test]
fn cross_session_float_missing_anchor_does_not_mutate_source() {
    let src = json!({"session_id":SPIKE,"windows":[{"window_id":SOURCE,"layers":[{"kind":"tiled","blocks":[{"block_id":PANE}]}]}]});
    let dst = json!({"session_id":"dst","windows":[{"window_id":"target","layers":[{"kind":"floating","blocks":[{"block_id":"float"}]}]}]});
    let (rex, r) = setup(&snapshot(&[src, dst.clone()]), None);
    reply(&r, &["whoami", "--json"], Ok("{\"api_revision\":37}"));
    rex.check_api_revision().unwrap();
    reply(
        &r,
        &["session", "inspect", "dst", "--json"],
        Ok(&dst.to_string()),
    );
    let cfg = FloatingPaneConfig {
        width: 50,
        height: 50,
        position: FloatingPosition::Centre,
    };
    assert_eq!(
        rex.float_pane_in_window(PANE, "target", &cfg)
            .unwrap_err()
            .to_string(),
        "Rex target window has no tiled block"
    );
    assert_eq!(r.calls().len(), 3);
    assert!(r.calls().iter().all(|c| !c.args.iter().any(|a| a == "api")));
}

#[test]
fn older_revision_refuses_all_cross_session_move_apis_without_mutation() {
    let view = snapshot(&[
        json!({"session_id":"src","windows":[{"window_id":"source","layers":[{"kind":"tiled","blocks":[{"block_id":"pane"}]}]}]}),
        json!({"session_id":"dst","windows":[{"window_id":"target","layers":[{"kind":"tiled","blocks":[{"block_id":"anchor"}]}]}]}),
    ]);
    let (rex, r) = setup(&view, None);
    reply(&r, &["whoami", "--json"], Ok("{\"api_revision\":36}"));
    rex.check_api_revision().unwrap();
    let tree = rex.tree().unwrap();
    let src = &tree.sessions[0].windows[0].panes[0].id;
    let dst = &tree.sessions[1];
    let cfg = FloatingPaneConfig {
        width: 50,
        height: 50,
        position: FloatingPosition::Centre,
    };
    let before = r.calls().len();
    for result in [
        rex.move_pane_to_new_session(src, None, None).map(|_| ()),
        rex.move_pane_to_new_window(src, &dst.id, None).map(|_| ()),
        rex.float_pane_in_window(src, &dst.windows[0].id, &cfg),
    ] {
        assert_eq!(
            result.unwrap_err().to_string(),
            "rex does not allow moving panes to different session"
        );
    }
    assert_eq!(r.calls().len(), before);
}

#[test]
fn non_terminal_capture_uses_cached_snapshot_without_runner_calls() {
    let view = snapshot(&[
        json!({"session_id":"s","windows":[{"window_id":"w","layers":[
            {"kind":"tiled","blocks":[{"block_id":"tunnel","creator_name":"com.superlogical.tunnel"}]}
        ]}]}),
    ]);
    let (rex, runner) = setup(&view, None);
    rex.tree().unwrap();
    let calls = runner.calls();
    assert_eq!(
        rex.capture("tunnel").unwrap(),
        "This block has no terminal preview"
    );
    assert_eq!(
        rex.capture("tunnel").unwrap(),
        "This block has no terminal preview"
    );
    assert_eq!(runner.calls(), calls);
}

#[test]
fn timeouts_are_reported_without_closing_picker() {
    let (rex, runner) = setup(SNAPSHOT, Some(HERE));
    let mut state = State::new(
        PickerOptions::default(),
        rex.tree().unwrap(),
        rex.current().unwrap(),
        Some(HERE.into()),
    );
    runner.reply(
        &[
            "--autostart=false",
            "--timeout",
            "5s",
            "do",
            "-e",
            SCRIPT,
            "--json",
        ],
        Err(RunnerError::Timeout(Duration::from_secs(6))),
    );
    let keymap = Keymap::from_toml(&preset::keymap(), None).unwrap();
    // Tick failures propagate to the app's nonfatal error display.
    assert!(
        state
            .refresh(&rex)
            .unwrap_err()
            .to_string()
            .contains("timed out after 6s")
    );
    runner.reply(
        &[
            "--autostart=false",
            "--timeout",
            "5s",
            "api",
            "call",
            "-s",
            WORK,
            "session.set_label",
            &json!({"label":"x"}).to_string(),
        ],
        Err(RunnerError::Timeout(Duration::from_secs(6))),
    );
    // An interactive operation exercises the picker's error display directly.
    for key in ["r", "<C-u>", "x", "<Enter>"] {
        assert!(
            state
                .handle_key(key.parse().unwrap(), &keymap, &rex)
                .is_none()
        );
    }
    assert!(
        state
            .message
            .as_deref()
            .unwrap()
            .contains("timed out after 6s")
    );
    assert!(
        state
            .handle_key("q".parse().unwrap(), &keymap, &rex)
            .is_some()
    );
}

#[test]
fn bounds_cover_all_thirteen_positions() {
    use FloatingPosition::*;
    for (position, x, y) in [
        (TopLeft, 0., 0.),
        (TopCentre, 0.25, 0.),
        (TopRight, 0.5, 0.),
        (CentreLeft, 0., 0.375),
        (Centre, 0.25, 0.375),
        (CentreRight, 0.5, 0.375),
        (BottomLeft, 0., 0.75),
        (BottomCentre, 0.25, 0.75),
        (BottomRight, 0.5, 0.75),
        (TopLeftCentre, 0.125, 0.),
        (TopRightCentre, 0.375, 0.),
        (BottomLeftCentre, 0.125, 0.75),
        (BottomRightCentre, 0.375, 0.75),
    ] {
        assert_eq!(
            bounds(&FloatingPaneConfig {
                width: 50,
                height: 25,
                position
            }),
            [x, y, 0.5, 0.25]
        );
    }
}

#[test]
fn agent_poll_interval_bounds_local_and_remote_cadence() {
    for (server, last, expected) in [
        (Some("unix:///tmp/rex.sock"), None, 2_000),
        (Some("unix:///tmp/rex.sock"), Some(9_000), 2_000),
        (Some("https://remote:7443"), None, 2_000),
        (Some("https://remote:7443"), Some(300), 2_000),
        (Some("https://remote:7443"), Some(1_500), 6_000),
    ] {
        assert_eq!(
            agent_poll_interval_for(server, last.map(Duration::from_millis)),
            Duration::from_millis(expected),
        );
    }
}

#[test]
fn agent_snapshot_deserializes_processes_program_status_and_vanished_blocks() {
    let payload = json!({
        "sessions": [{
            "session_id": WORK,
            "label": "work",
            "active_window_id": WINDOW,
            "windows": [{
                "window_id": WINDOW,
                "label": "agents",
                "focused_block_id": HERE,
                "layers": [
                    {
                        "layer_id": "layer:tiled",
                        "kind": "tiled",
                        "blocks": [
                            {
                                "block_id": HERE,
                                "label": "pi",
                                "creator_name": "com.superlogical.terminal",
                                "owner": OWNER,
                                "process": {
                                    "foreground": {
                                        "pid": 4242,
                                        "name": "node",
                                        "script": "/opt/bin/pi",
                                        "cwd": "/tmp/repo"
                                    },
                                    "ancestors": [
                                        {"pid": 1000, "name": "zsh"}
                                    ]
                                },
                                "program_status": {
                                    "records": [{
                                        "state": "working",
                                        "app": "pi",
                                        "effective_app": "pi",
                                        "msg": "Running tests",
                                        "updated_at": "2026-12-17T02:00:00Z",
                                        "owner": {"pid": 4242, "name": "node"}
                                    }]
                                }
                            },
                            {
                                "block_id": "block:vanished",
                                "label": "gone",
                                "creator_name": "com.superlogical.terminal"
                            }
                        ]
                    },
                    {
                        "layer_id": "layer:float-1",
                        "kind": "floating",
                        "state": "minimized",
                        "blocks": [{
                            "block_id": "block:claude",
                            "label": "claude",
                            "creator_name": "com.superlogical.terminal",
                            "process": {
                                "foreground": {"pid": 5555, "name": "claude"},
                                "ancestors": {}
                            },
                            "program_status": {"records": {}}
                        }]
                    }
                ]
            }]
        }]
    })
    .to_string();

    let runner = FixtureRunner::default();
    reply(&runner, &["do", "-e", AGENT_SCRIPT, "--json"], Ok(&payload));
    let rex = RexCli::with_runner(None, Some(HERE.into()), runner.clone());
    let snap = rex.agent_snapshot().unwrap();
    assert_eq!(snap.sessions.len(), 1);
    let win = &snap.sessions[0].windows[0];
    assert_eq!(win.layers.len(), 2);
    assert!(!win.layers[0].is_minimized());
    assert!(win.layers[1].is_floating());
    assert!(win.layers[1].is_minimized());

    // First block has process & OSC 7501 status; vanished block has neither.
    let pi = &win.layers[0].blocks[0];
    assert_eq!(
        pi.process
            .as_ref()
            .unwrap()
            .foreground
            .as_ref()
            .unwrap()
            .script
            .as_deref(),
        Some("/opt/bin/pi")
    );
    assert_eq!(
        pi.program_status.as_ref().unwrap().records[0].state,
        "working"
    );
    let vanished = &win.layers[0].blocks[1];
    assert!(vanished.process.is_none());
    assert!(vanished.program_status.is_none());

    // Empty Lua `{}` tables deserialize as empty Vecs.
    let claude = &win.layers[1].blocks[0];
    assert!(claude.process.as_ref().unwrap().ancestors.is_empty());
    assert!(claude.program_status.as_ref().unwrap().records.is_empty());
}

#[test]
fn jump_to_block_unminimizes_focuses_and_selects_without_exiting() {
    let runner = FixtureRunner::default();
    api(
        &runner,
        Some(WORK),
        "session.set_layer_state",
        json!({"layer_id": "layer:float-1", "state": "normal", "focus": true}),
        Ok("{}"),
    );
    api(
        &runner,
        Some(WORK),
        "session.focus_block",
        json!({"block_id": "block:claude"}),
        Ok("{}"),
    );
    reply(
        &runner,
        &["client", "ls", "--json"],
        Ok(include_str!("fixtures/client_ls.json")),
    );
    let session_arg = format!("session_id={WORK}");
    let window_arg = format!("window_id={WINDOW}");
    reply(
        &runner,
        &[
            "-C",
            APP,
            "do",
            "session.select",
            &session_arg,
            &window_arg,
            "--json",
        ],
        Ok(include_str!("fixtures/select_success.json")),
    );

    let rex = RexCli::with_runner(None, None, runner.clone());
    let jump = rex
        .jump_to_block(WORK, "work", WINDOW, "block:claude", Some("layer:float-1"))
        .unwrap();
    assert!(jump.hint.is_none(), "expected no warning, got {jump:?}");
    assert!(!jump.toggled_quick_terminal);
}

#[test]
fn jump_to_block_returns_nonfatal_hint_for_ambiguous_app_and_remote_control() {
    // 1) Ambiguous app clients
    let runner = FixtureRunner::default();
    api(
        &runner,
        Some(WORK),
        "session.focus_block",
        json!({"block_id": HERE}),
        Ok("{}"),
    );
    reply(&runner, &["client", "ls", "--json"], Ok(TWO_APPS));
    let rex = RexCli::with_runner(None, None, runner);
    let hint = rex
        .jump_to_block(WORK, "work", WINDOW, HERE, None)
        .unwrap()
        .hint
        .expect("ambiguous app should return a non-fatal hint");
    assert!(hint.contains("REX_CLIENT"), "{hint}");

    let hint = jump_selection_error("remote control is disabled");
    assert!(hint.contains("enable Remote Control"), "{hint}");
}

#[test]
fn jump_selection_errors_do_not_assume_remote_control_is_disabled() {
    let hint = jump_selection_error("RexShared.Workspace.SessionNotFoundOnServerError error 1.");
    assert!(hint.contains("Pane focused; tab switch failed"), "{hint}");
    assert!(hint.contains("couldn't find \"work\""), "{hint}");
    assert!(!hint.contains("Remote Control"), "{hint}");

    let hint = jump_selection_error("connection lost");
    assert!(hint.contains("connection lost"), "{hint}");
    assert!(!hint.contains("Remote Control"), "{hint}");
}

fn jump_selection_error(error: &'static str) -> String {
    let runner = FixtureRunner::default();
    api(
        &runner,
        Some(WORK),
        "session.focus_block",
        json!({"block_id": HERE}),
        Ok("{}"),
    );
    reply(
        &runner,
        &["client", "ls", "--json"],
        Ok(include_str!("fixtures/client_ls.json")),
    );
    let session_arg = format!("session_id={WORK}");
    let window_arg = format!("window_id={WINDOW}");
    reply(
        &runner,
        &[
            "-C",
            APP,
            "do",
            "session.select",
            &session_arg,
            &window_arg,
            "--json",
        ],
        Err(error),
    );
    RexCli::with_runner(None, None, runner)
        .jump_to_block(WORK, "work", WINDOW, HERE, None)
        .unwrap()
        .hint
        .expect("selection errors should return a non-fatal hint")
}

const QUICK: &str = "session:quick";
const DASHBOARD: &str = "block:dashboard";
const TOGGLE: &[&str] = &["-C", APP, "do", "client.quick_terminal.toggle", "--json"];

/// Queue an agent snapshot with the dashboard's block in `session`, or with no block.
fn dashboard_snapshot(r: &FixtureRunner, session: Option<(&str, &str)>) {
    let sessions: Vec<_> = session
        .iter()
        .map(|(id, label)| {
            json!({
                "session_id": id,
                "label": label,
                "windows": [{
                    "window_id": "window:dashboard",
                    "layers": [{"kind": "tiled", "blocks": [{"block_id": DASHBOARD}]}],
                }],
            })
        })
        .collect();
    reply(
        r,
        &["do", "-e", AGENT_SCRIPT, "--json"],
        Ok(&snapshot(&sessions)),
    );
}

/// A dashboard running in `session`, with replies queued for one focused target.
fn dashboard_in(session: (&str, &str), target: &str) -> (RexCli, FixtureRunner) {
    let runner = FixtureRunner::default();
    dashboard_snapshot(&runner, Some(session));
    api(
        &runner,
        Some(target),
        "session.focus_block",
        json!({"block_id": HERE}),
        Ok("{}"),
    );
    let rex = RexCli::with_runner(None, Some(DASHBOARD.into()), runner.clone());
    rex.agent_snapshot().unwrap();
    (rex, runner)
}

fn select_reply(r: &FixtureRunner, session: &str, result: Result<&str, &str>) {
    let session = format!("session_id={session}");
    let window = format!("window_id={WINDOW}");
    reply(
        r,
        &[
            "-C",
            APP,
            "do",
            "session.select",
            &session,
            &window,
            "--json",
        ],
        result,
    );
}

/// Names of the calls made after the dashboard's snapshot, in order.
fn jump_calls(r: &FixtureRunner) -> Vec<String> {
    r.calls()[1..]
        .iter()
        .map(|call| {
            let args: Vec<_> = call.args[3..].iter().map(String::as_str).collect();
            match args[..] {
                ["api", "call", "-s", _, method, ..] => method,
                ["-C", APP, "do", action, ..] => action,
                ["client", "ls", ..] => "client ls",
                ["app"] => "app",
                _ => panic!("unexpected call {args:?}"),
            }
            .to_owned()
        })
        .collect()
}

const FOCUS: &str = "session.focus_block";
const HIDE: &str = "client.quick_terminal.toggle";
const SHOW: &str = HIDE;
const SELECT: &str = "session.select";

#[test]
fn quick_terminal_jump_resolves_app_then_hides_then_selects() {
    let (rex, runner) = dashboard_in((QUICK, "quick-terminal"), WORK);
    reply(
        &runner,
        &["client", "ls", "--json"],
        Ok(include_str!("fixtures/client_ls.json")),
    );
    reply(&runner, TOGGLE, Ok("null"));
    select_reply(&runner, WORK, Ok("null"));

    let jump = rex.jump_to_block(WORK, "work", WINDOW, HERE, None).unwrap();
    assert!(jump.hint.is_none(), "{jump:?}");
    assert!(jump.toggled_quick_terminal);
    assert_eq!(jump_calls(&runner), [FOCUS, "client ls", HIDE, SELECT]);
}

#[test]
fn jump_leaves_quick_terminal_alone_from_other_sessions_and_within_it() {
    for (own, target) in [
        ((SIDECAR, "sidecar"), WORK),
        ((QUICK, "quick-terminal"), QUICK),
    ] {
        let (rex, runner) = dashboard_in(own, target);
        let rex = rex.with_app_client(APP.into());
        select_reply(&runner, target, Ok("null"));
        let jump = rex
            .jump_to_block(target, "target", WINDOW, HERE, None)
            .unwrap();
        assert!(jump.hint.is_none(), "{jump:?}");
        assert!(!jump.toggled_quick_terminal);
        assert_eq!(jump_calls(&runner), [FOCUS, SELECT]);
    }
}

#[test]
fn jump_does_not_toggle_once_the_dashboard_block_disappears() {
    let (rex, runner) = dashboard_in((QUICK, "quick-terminal"), WORK);
    let rex = rex.with_app_client(APP.into());
    dashboard_snapshot(&runner, None);
    rex.agent_snapshot().unwrap();
    select_reply(&runner, WORK, Ok("null"));
    let jump = rex.jump_to_block(WORK, "work", WINDOW, HERE, None).unwrap();
    assert!(!jump.toggled_quick_terminal);
}

#[test]
fn quick_terminal_stays_visible_without_a_single_app() {
    for (clients, expected) in [
        (TWO_APPS, "REX_CLIENT"),
        (r#"{"clients":[]}"#, "no connected Rex app client"),
    ] {
        let (rex, runner) = dashboard_in((QUICK, "quick-terminal"), WORK);
        reply(&runner, &["client", "ls", "--json"], Ok(clients));
        let jump = rex.jump_to_block(WORK, "work", WINDOW, HERE, None).unwrap();
        let hint = jump.hint.unwrap();
        assert!(hint.contains(expected), "{hint}");
        assert!(!jump.toggled_quick_terminal);
        assert_eq!(jump_calls(&runner), [FOCUS, "client ls"]);
    }
}

#[test]
fn refused_hide_skips_select() {
    let (rex, runner) = dashboard_in((QUICK, "quick-terminal"), WORK);
    let rex = rex.with_app_client(APP.into());
    reply(&runner, TOGGLE, Err("action refused"));
    let jump = rex.jump_to_block(WORK, "work", WINDOW, HERE, None).unwrap();
    assert_eq!(
        jump.hint.unwrap(),
        "Pane focused; tab switch failed for \"work\": could not hide the Quick Terminal: action refused"
    );
    // The toggle may have run anyway, so queued jumps must still be dropped.
    assert!(jump.toggled_quick_terminal);
    assert_eq!(jump_calls(&runner), [FOCUS, HIDE]);
}

#[test]
fn failed_select_shows_the_quick_terminal_again() {
    for (show, expected) in [
        (
            Ok("null"),
            "Pane focused; tab switch failed for \"work\": connection lost",
        ),
        (
            Err("toggle refused"),
            "Pane focused; tab switch failed for \"work\": connection lost; could not show the Quick Terminal again: toggle refused",
        ),
    ] {
        let (rex, runner) = dashboard_in((QUICK, "quick-terminal"), WORK);
        let rex = rex
            .with_app_client(APP.into())
            .with_app_path(&std::env::temp_dir());
        reply(&runner, TOGGLE, Ok("null"));
        select_reply(&runner, WORK, Err("connection lost"));
        reply(&runner, TOGGLE, show);
        let jump = rex.jump_to_block(WORK, "work", WINDOW, HERE, None).unwrap();
        assert_eq!(jump.hint.unwrap(), expected);
        assert!(jump.toggled_quick_terminal);
        assert_eq!(jump_calls(&runner), [FOCUS, HIDE, SELECT, SHOW]);
    }
}

#[test]
fn quick_terminal_jump_opens_the_app_only_where_it_is_installed() {
    let installed = std::env::temp_dir();
    let missing = installed.join("pane-mux-no-such-app");
    for (path, app, expected) in [
        (&installed, Ok(""), &[FOCUS, HIDE, SELECT, "app"][..]),
        (
            &installed,
            Err("launch failed"),
            &[FOCUS, HIDE, SELECT, "app"],
        ),
        (&missing, Ok(""), &[FOCUS, HIDE, SELECT]),
    ] {
        let (rex, runner) = dashboard_in((QUICK, "quick-terminal"), WORK);
        let rex = rex.with_app_client(APP.into()).with_app_path(path);
        reply(&runner, TOGGLE, Ok("null"));
        select_reply(&runner, WORK, Ok("null"));
        reply(&runner, &["app"], app);
        let jump = rex.jump_to_block(WORK, "work", WINDOW, HERE, None).unwrap();
        assert!(jump.hint.is_none(), "{jump:?}");
        assert_eq!(jump_calls(&runner), expected);
    }
}

#[test]
fn normal_jump_never_opens_the_app() {
    let (rex, runner) = dashboard_in((SIDECAR, "sidecar"), WORK);
    let rex = rex
        .with_app_client(APP.into())
        .with_app_path(&std::env::temp_dir());
    select_reply(&runner, WORK, Ok("null"));
    rex.jump_to_block(WORK, "work", WINDOW, HERE, None).unwrap();
    assert_eq!(jump_calls(&runner), [FOCUS, SELECT]);
}
