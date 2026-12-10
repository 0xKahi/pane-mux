//! Opt-in tests use only a private tmux server, never the invoking server.

mod common;

use common::TempDir;
use std::{
    thread::sleep,
    time::{Duration, Instant},
};

use pane_mux::{
    mux::Mux,
    tmux::{FloatMux, OptionScope, TmuxCli},
};

#[test]
fn capture_invalid_utf8_renders_replacement_characters() {
    use ansi_to_tui::IntoText;
    use std::{os::unix::fs::PermissionsExt, process::Command};
    // A child test process isolates PATH from tests running concurrently.
    if std::env::var_os("PANE_MUX_CAPTURE_STUB").is_some() {
        let capture = TmuxCli::default().capture("%0").unwrap();
        assert_eq!(capture, "before\u{fffd}after\n");
        let rendered = capture.into_text().unwrap();
        assert_eq!(rendered.lines[0].spans[0].content, "before\u{fffd}after");
    } else {
        let dir = TempDir::new();
        dir.write("tmux", "#!/bin/sh\nprintf 'before\\377after\\n'\n");
        std::fs::set_permissions(dir.0.join("tmux"), std::fs::Permissions::from_mode(0o755))
            .unwrap();
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "capture_invalid_utf8_renders_replacement_characters",
                "--nocapture",
            ])
            .env("PANE_MUX_CAPTURE_STUB", "1")
            .env("PATH", &dir.0)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    }
}

struct ServerGuard;

impl Drop for ServerGuard {
    fn drop(&mut self) {
        // Cleanup also runs during an assertion panic.
        let _ = TmuxCli::new(Some("pane-mux-test")).run(&["kill-server"]);
    }
}

fn poll(message: &str, mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !ready() {
        assert!(Instant::now() < deadline, "{message}");
        sleep(Duration::from_millis(20));
    }
}

fn float_pane(
    client: &TmuxCli,
    window: &str,
    g: pane_mux::tmux::model::FloatGeometry,
    command: Option<&str>,
) -> String {
    let mut args = vec![
        "new-pane".to_owned(),
        "-d".into(),
        "-t".into(),
        window.into(),
        "-x".into(),
        g.width.to_string(),
        "-y".into(),
        g.height.to_string(),
        "-X".into(),
        g.x.to_string(),
        "-Y".into(),
        g.y.to_string(),
        "-P".into(),
        "-F".into(),
        "#{pane_id}".into(),
    ];
    if let Some(command) = command {
        args.push(command.to_owned());
    }
    client
        .run(&args.iter().map(String::as_str).collect::<Vec<_>>())
        .unwrap()
        .trim()
        .to_owned()
}

fn stash_window(client: &TmuxCli, source: &str) -> String {
    let tree = client.tree().unwrap();
    let stash = tree.sessions.iter().find(|s| s.name == "pmux").unwrap();
    assert!(stash.stash);
    stash
        .windows
        .iter()
        .find(|w| w.stash_source.as_deref() == Some(source))
        .unwrap()
        .id
        .clone()
}

#[test]
#[ignore = "needs tmux 3.8 (private pane-mux-test server)"]
fn private_server_tree_capture_and_mutations() {
    let client = TmuxCli::new(Some("pane-mux-test"));
    let _guard = ServerGuard;
    let session = client.new_session(Some("work")).unwrap();
    let other = client.new_session(Some("notes")).unwrap();
    let window = client
        .new_window(&session, Some("name with spaces"))
        .unwrap();
    for (scope, target) in [
        (OptionScope::Session, session.as_str()),
        (OptionScope::Window, window.as_str()),
    ] {
        client
            .set_options(
                scope,
                target,
                &[
                    ("@pmux_test_one", "value with spaces; literal"),
                    ("@pmux_test_two", "second"),
                ],
            )
            .unwrap();
        assert_eq!(
            client
                .option(scope.as_str(), target, "@pmux_test_one")
                .unwrap(),
            "value with spaces; literal"
        );
        assert_eq!(
            client
                .option(scope.as_str(), target, "@pmux_test_two")
                .unwrap(),
            "second"
        );
    }
    let tree = client.tree().unwrap();
    assert_eq!(tree.sessions.len(), 2);
    let work = tree.sessions.iter().find(|s| s.id == session).unwrap();
    assert_eq!(work.last_attached, 0);
    let logs = work.windows.iter().find(|w| w.id == window).unwrap();
    assert_eq!(logs.name, "name with spaces");
    // tmux 3.8 rejects control characters rather than escaping them.
    let tab_error = client.rename_window(&window, "tab\tname").unwrap_err();
    assert!(
        tab_error.to_string().contains("invalid window name"),
        "{tab_error:#}"
    );
    assert_eq!(
        client.tree().unwrap().find_window(&window).unwrap().1.name,
        "name with spaces"
    );
    let pane = &logs.panes[0].id;
    // Verify the command's pre-terminal path against the private server.
    let options =
        pane_mux::commands::move_pane::options(Some("work:name with spaces.0"), &client, false)
            .unwrap();
    assert_eq!(options.cut.as_deref(), Some(pane.as_str()));
    assert!(options.cut_locked);
    assert_eq!(options.header, "[Move]");
    let state = pane_mux::picker::State::load(options, &client, None).unwrap();
    assert_eq!(state.cut.as_deref(), Some(pane.as_str()));
    assert_eq!(state.focus, pane_mux::mux::Level::Session);
    assert_eq!(state.session.as_deref(), Some(session.as_str()));
    assert_eq!(state.hovered_session().unwrap().name, "work");
    assert_ne!(
        state.sessions()[0].id,
        session,
        "source is not the top session"
    );
    assert!(state.cut_target().is_some());
    // A display message targets the private pane; capture only needs to succeed.
    client.capture(pane).unwrap();
    assert!(
        client
            .current_with_env(Some("private-server"))
            .unwrap()
            .is_some()
    );
    assert!(client.current_with_env(None).unwrap().is_none());
    let error = client.new_session(Some("work")).unwrap_err().to_string();
    assert!(
        error.contains("tmux new-session: duplicate session: work"),
        "{error}"
    );
    client.rename_session(&other, "renamed").unwrap();
    client.rename_window(&window, "renamed window").unwrap();
    let tree = client.tree().unwrap();
    assert!(tree.sessions.iter().any(|s| s.name == "renamed"));
    assert!(
        tree.sessions
            .iter()
            .flat_map(|s| &s.windows)
            .any(|w| w.id == window && w.name == "renamed window")
    );
    client.kill_pane(pane).unwrap();
    assert!(
        !client
            .tree()
            .unwrap()
            .sessions
            .iter()
            .flat_map(|s| &s.windows)
            .flat_map(|w| &w.panes)
            .any(|p| &p.id == pane)
    );
    let extra = client.new_window(&session, None).unwrap();
    client.kill_window(&extra).unwrap();
    client.kill_session(&other).unwrap();
    assert_eq!(client.tree().unwrap().sessions.len(), 1);
    pane_moves(&client, &session);
    floating_source_moves(&client, &session);
    float_swap_regressions(&client, &session);
    float_stash_round_trip(&client, &session);
    dummy_only_stash_cleanup(&client, &session);
}

fn dummy_only_stash_cleanup(client: &TmuxCli, session: &str) {
    use pane_mux::commands::float::{run_stash, run_toggle, run_unstash};
    for keep_placeholder in [true, false] {
        for operation in [run_unstash, run_toggle] {
            let window = client.new_window(session, Some("dummy cleanup")).unwrap();
            let tiled = client.float_window(&window).unwrap().panes[0].id.clone();
            let float = float_pane(
                client,
                &window,
                pane_mux::tmux::model::FloatGeometry {
                    x: 1,
                    y: 1,
                    width: 20,
                    height: 10,
                },
                None,
            );
            run_stash(Some(&tiled), client).unwrap();
            let stash = stash_window(client, &window);
            let placeholder = client
                .float_window(&stash)
                .unwrap()
                .panes
                .into_iter()
                .find(|p| !p.floating)
                .unwrap()
                .id;
            client
                .new_dummy_float(&stash, "20", "10", None, None)
                .unwrap();
            client.kill_pane(&float).unwrap();
            if !keep_placeholder {
                client.kill_pane(&placeholder).unwrap();
            }
            operation(Some(&tiled), client).unwrap();
            let tree = client.tree().unwrap();
            assert!(tree.find_window(&stash).is_none());
            assert!(!tree.sessions.iter().any(|s| s.name == "pmux"));
            assert_eq!(client.float_window(&window).unwrap().panes.len(), 1);
            client.kill_window(&window).unwrap();
        }
    }
}

fn float_stash_round_trip(client: &TmuxCli, session: &str) {
    use pane_mux::tmux::model::FloatGeometry;
    let window = client.new_window(session, Some("float stash")).unwrap();
    client.resize_window(&window, 200, 50).unwrap();
    let tiled = client.float_window(&window).unwrap().panes[0].id.clone();
    let mut originals = Vec::new();
    for g in [
        FloatGeometry {
            x: 119,
            y: 4,
            width: 62,
            height: 17,
        },
        FloatGeometry {
            x: 20,
            y: 10,
            width: 42,
            height: 12,
        },
    ] {
        let id = float_pane(client, &window, g, None);
        originals.push((id, g));
    }
    client.select_pane(&originals[0].0).unwrap();
    let before = client.float_window(&window).unwrap();
    pane_mux::commands::float::run_stash(Some(&tiled), client).unwrap();
    assert_eq!(client.float_window(&window).unwrap().panes.len(), 1);
    let tree = client.tree().unwrap();
    assert_eq!(tree.stash_counts().get(&window), Some(&2));
    let stash_window = stash_window(client, &window);
    let stashed = client.float_window(&stash_window).unwrap();
    assert_eq!(stashed.panes.len(), 3);
    assert_eq!(stashed.panes.iter().filter(|p| !p.floating).count(), 1);
    for (id, g) in &originals {
        let p = stashed.panes.iter().find(|p| &p.id == id).unwrap();
        assert!(p.floating);
        assert_eq!(FloatGeometry::capture(p), *g);
    }
    client.run(&["copy-mode", "-t", &tiled]).unwrap();
    let tree = client.tree().unwrap();
    let pane = tree
        .sessions
        .iter()
        .flat_map(|s| &s.windows)
        .flat_map(|w| &w.panes)
        .find(|p| p.id == tiled)
        .unwrap();
    assert!(pane.in_copy_mode());
    client
        .run(&["send-keys", "-t", &tiled, "-X", "cancel"])
        .unwrap();
    // Stash resizing must not change the restore metadata.
    client.resize_window(&stash_window, 100, 30).unwrap();
    pane_mux::commands::float::run_unstash(Some(&tiled), client).unwrap();
    let after = client.float_window(&window).unwrap();
    for p in before.panes.iter().filter(|p| p.floating) {
        let restored = after.panes.iter().find(|r| r.id == p.id).unwrap();
        assert_eq!(FloatGeometry::capture(restored), FloatGeometry::capture(p));
        assert_eq!(restored.z, p.z);
        assert_eq!(restored.active, p.active);
    }
    assert!(
        !client
            .tree()
            .unwrap()
            .sessions
            .iter()
            .any(|s| s.name == "pmux")
    );
    pane_mux::commands::float::run_stash(Some(&tiled), client).unwrap();
    client.resize_window(&window, 100, 25).unwrap();
    pane_mux::commands::float::run_unstash(Some(&tiled), client).unwrap();
    let after = client.float_window(&window).unwrap();
    for (id, g) in originals {
        let p = after.panes.iter().find(|p| p.id == id).unwrap();
        let scaled = FloatGeometry::capture(p);
        assert_eq!(scaled, g.scaled((200, 50), (100, 25)));
        assert!(scaled.x >= 0 && scaled.y >= 0);
        assert!(scaled.x + scaled.width <= 100 && scaled.y + scaled.height <= 25);
    }
}

/// Regression coverage for floating panes on tmux 3.8.
fn float_swap_regressions(client: &TmuxCli, session: &str) {
    use pane_mux::commands::float::{run_stash, run_toggle, run_unstash};
    use pane_mux::tmux::model::FloatGeometry;
    use std::fs;

    fn quote(s: &str) -> String {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
    let logs = TempDir::new();
    let logger = |name: &str| {
        let log = quote(logs.0.join(format!("{name}.log")).to_str().unwrap());
        let tick = quote(logs.0.join(format!("{name}.tick")).to_str().unwrap());
        let script = format!(
            "trap {} WINCH; n=0; while :; do n=$((n+1)); echo $n > {tick}; sleep 0.02; done",
            quote(&format!("echo WINCH >> {log}"))
        );
        format!("exec sh -c {}", quote(&script))
    };
    let window = client
        .new_window(session, Some("swap regressions"))
        .unwrap();
    client.resize_window(&window, 200, 50).unwrap();
    let tiled = client.float_window(&window).unwrap().panes[0].id.clone();
    client
        .run(&["respawn-pane", "-k", "-t", &tiled, &logger("main")])
        .unwrap();
    let float = float_pane(
        client,
        &window,
        FloatGeometry {
            x: 119,
            y: 4,
            width: 62,
            height: 17,
        },
        Some(&logger("float")),
    );
    let tick = |name: &str| {
        fs::read_to_string(logs.0.join(format!("{name}.tick")))
            .ok()
            .and_then(|n| n.trim().parse::<u64>().ok())
            .unwrap_or(0)
    };
    // Two shell iterations ensure deferred WINCH traps have run after sleep.
    let settle = || {
        let before = [tick("main"), tick("float")];
        poll("SIGWINCH loggers did not advance", || {
            ["main", "float"]
                .iter()
                .zip(before)
                .all(|(name, n)| tick(name) >= n + 2)
        });
    };
    settle();
    for name in ["main", "float"] {
        fs::write(logs.0.join(format!("{name}.log")), "").unwrap();
    }
    let original = client
        .float_window(&window)
        .unwrap()
        .panes
        .into_iter()
        .find(|p| p.id == float)
        .unwrap();
    run_stash(Some(&tiled), client).unwrap();
    run_unstash(Some(&tiled), client).unwrap();
    settle();
    for name in ["main", "float"] {
        let text = fs::read_to_string(logs.0.join(format!("{name}.log"))).unwrap();
        assert!(
            text.is_empty(),
            "{name} resized during stash/unstash: {text}"
        );
    }
    let restored = client
        .float_window(&window)
        .unwrap()
        .panes
        .into_iter()
        .find(|p| p.id == float)
        .unwrap();
    assert_eq!(
        FloatGeometry::capture(&restored),
        FloatGeometry::capture(&original)
    );

    client
        .run(&[
            "new-pane", "-d", "-t", &window, "-x", "42", "-y", "12", "-X", "30", "-Y", "10",
        ])
        .unwrap();
    let floats_before_zoom = client
        .float_window(&window)
        .unwrap()
        .panes
        .into_iter()
        .filter(|p| p.floating)
        .collect::<Vec<_>>();
    assert_eq!(floats_before_zoom.len(), 2);
    // Two tiled panes make preservation of the same zoomed slot observable.
    client.run(&["split-window", "-d", "-t", &tiled]).unwrap();
    client.select_pane(&tiled).unwrap();
    client.toggle_zoom(&tiled).unwrap();
    let before = client.float_window(&window).unwrap();
    for original in &floats_before_zoom {
        let hidden = before.panes.iter().find(|p| p.id == original.id).unwrap();
        assert!(hidden.floating && !hidden.flags.contains('F'));
        assert_eq!(
            FloatGeometry::capture(hidden),
            FloatGeometry::capture(original)
        );
        assert_eq!(hidden.z, original.z);
    }
    run_toggle(Some(&tiled), client).unwrap();
    let after = client.float_window(&window).unwrap();
    assert!(after.zoomed);
    assert_eq!(after.panes.iter().find(|p| p.active).unwrap().id, tiled);
    assert!(!after.panes.iter().any(|p| p.id == float));
    let stash_window = stash_window(client, &window);
    let stashed = client.float_window(&stash_window).unwrap();
    for original in &floats_before_zoom {
        let pane = stashed.panes.iter().find(|p| p.id == original.id).unwrap();
        assert_eq!(
            FloatGeometry::capture(pane),
            FloatGeometry::capture(original)
        );
        assert_eq!(pane.options["@pmux_z"], original.z.to_string());
    }

    // A stash containing only floats remains reusable after losing its label.
    let placeholder = stashed
        .panes
        .iter()
        .find(|p| !p.floating)
        .unwrap()
        .id
        .clone();
    client.kill_pane(&placeholder).unwrap();
    assert_eq!(client.tree().unwrap().stash_counts().get(&window), Some(&2));
    client.toggle_zoom(&tiled).unwrap();
    let second = float_pane(
        client,
        &window,
        FloatGeometry {
            x: 20,
            y: 10,
            width: 42,
            height: 12,
        },
        None,
    );
    let dummy_source = client
        .new_dummy_float(&window, "20", "10", None, None)
        .unwrap();
    let dummy_stash = client
        .new_dummy_float(&stash_window, "20", "10", None, None)
        .unwrap();
    run_stash(Some(&tiled), client).unwrap();
    let stashed = client.float_window(&stash_window).unwrap();
    assert_eq!(stashed.panes.len(), 3);
    assert!(
        stashed
            .panes
            .iter()
            .all(|p| p.floating && p.title != "pane-mux-dummy")
    );
    assert!(stashed.panes.iter().any(|p| p.id == second));
    let all = client.tree().unwrap();
    assert!(
        !all.sessions
            .iter()
            .flat_map(|s| &s.windows)
            .flat_map(|w| &w.panes)
            .any(|p| p.id == dummy_source || p.id == dummy_stash)
    );
    run_unstash(Some(&tiled), client).unwrap();
    let after = client.float_window(&window).unwrap();
    assert!(after.panes.iter().any(|p| p.id == float && p.floating));
    assert!(after.panes.iter().any(|p| p.id == second && p.floating));
    assert_eq!(after.panes.iter().filter(|p| p.floating).count(), 3);
    assert!(
        !client
            .tree()
            .unwrap()
            .sessions
            .iter()
            .any(|s| s.name == "pmux")
    );
    // Stop loggers before removing their files.
    client.kill_window(&window).unwrap();
}

fn floating_source_moves(client: &TmuxCli, source_session: &str) {
    use pane_mux::config::{FloatingPaneConfig, FloatingPosition};

    let source = client
        .new_window(source_session, Some("floating source"))
        .unwrap();
    let destination = client
        .new_window(source_session, Some("floating destination"))
        .unwrap();
    let floating = FloatingPaneConfig {
        width: 80,
        height: 30,
        position: FloatingPosition::BottomCentre,
    };
    for kind in ["session", "window", "pane"] {
        let before = client.tree().unwrap();
        let remaining = before
            .sessions
            .iter()
            .flat_map(|s| &s.windows)
            .find(|w| w.id == source)
            .unwrap()
            .panes
            .clone();
        let pane = client
            .run(&["new-pane", "-d", "-P", "-F", "#{pane_id}", "-t", &source])
            .unwrap()
            .trim()
            .to_owned();
        let tree = client.tree().unwrap();
        let source_window = tree
            .sessions
            .iter()
            .flat_map(|s| &s.windows)
            .find(|w| w.id == source)
            .unwrap();
        assert!(
            source_window
                .panes
                .iter()
                .find(|p| p.id == pane)
                .unwrap()
                .floating,
            "{kind}: source must be floating"
        );

        let (session, window) = match kind {
            "session" => client
                .move_pane_to_new_session(
                    &pane,
                    Some("floating-session"),
                    Some("floating-to-tiled"),
                )
                .unwrap(),
            "window" => (
                source_session.to_owned(),
                client
                    .move_pane_to_new_window(&pane, source_session, Some("floating-to-tiled"))
                    .unwrap(),
            ),
            "pane" => {
                client
                    .float_pane_in_window(&pane, &destination, &floating)
                    .unwrap();
                (source_session.to_owned(), destination.clone())
            }
            _ => unreachable!(),
        };
        let tree = client.tree().unwrap();
        let target_session = tree.sessions.iter().find(|s| s.id == session).unwrap();
        if kind == "session" {
            assert_eq!(target_session.windows.len(), 1);
        }
        let target = target_session
            .windows
            .iter()
            .find(|w| w.id == window)
            .unwrap();
        let moved = target.panes.iter().find(|p| p.id == pane).unwrap();
        assert_eq!(
            moved.floating,
            kind == "pane",
            "{kind}: resulting floating flag"
        );
        assert_eq!(target.panes.len(), if kind == "pane" { 2 } else { 1 });
        let source_window = tree
            .sessions
            .iter()
            .find(|s| s.id == source_session)
            .unwrap()
            .windows
            .iter()
            .find(|w| w.id == source)
            .unwrap();
        assert_eq!(
            source_window.panes, remaining,
            "{kind}: source keeps its other panes"
        );
    }
}

fn pane_moves(client: &TmuxCli, source_session: &str) {
    use pane_mux::config::settings::{FloatingPaneConfig, FloatingPosition};

    // Keep a separate source window alive throughout detached moves.
    client
        .run(&["set-option", "-g", "base-index", "1"])
        .unwrap();
    let source = client
        .new_window(source_session, Some("move source"))
        .unwrap();
    let pane = client
        .run(&["display-message", "-p", "-t", &source, "#{pane_id}"])
        .unwrap()
        .trim()
        .to_owned();
    assert_eq!(client.resolve_pane(&pane).unwrap(), pane);
    assert!(client.resolve_pane("nosuch:9.9").is_err());

    let before = client.tree().unwrap();
    assert!(
        client
            .move_pane_to_new_session(&pane, Some("work"), None)
            .is_err()
    );
    assert_eq!(client.tree().unwrap(), before);
    // A placeholder created before a failing break-pane must be rolled back.
    assert!(
        client
            .move_pane_to_new_session("%999999", Some("rollback"), None)
            .is_err()
    );
    assert!(
        !client
            .tree()
            .unwrap()
            .sessions
            .iter()
            .any(|s| s.name == "rollback")
    );

    let active = || {
        client
            .run(&[
                "display-message",
                "-p",
                "-t",
                source_session,
                "#{window_id} #{pane_id}",
            ])
            .unwrap()
    };
    let current = active();
    let (session, window) = client
        .move_pane_to_new_session(&pane, Some("moved"), Some("tail"))
        .unwrap();
    let tree = client.tree().unwrap();
    let moved = tree.sessions.iter().find(|s| s.id == session).unwrap();
    assert_eq!(moved.windows.len(), 1);
    assert_eq!(moved.windows[0].id, window);
    assert_eq!(moved.windows[0].index, 1);
    assert_eq!(moved.windows[0].name, "tail");
    assert_eq!(moved.windows[0].panes[0].id, pane);
    assert!(
        !tree
            .sessions
            .iter()
            .filter(|s| s.id == source_session)
            .flat_map(|s| &s.windows)
            .any(|w| w.id == source)
    );
    assert_eq!(active(), current);

    let new_window = client
        .move_pane_to_new_window(&pane, source_session, Some("scratch"))
        .unwrap();
    let tree = client.tree().unwrap();
    assert!(!tree.sessions.iter().any(|s| s.id == session));
    let target = tree
        .sessions
        .iter()
        .find(|s| s.id == source_session)
        .unwrap();
    let moved = target.windows.iter().find(|w| w.id == new_window).unwrap();
    assert_eq!(moved.name, "scratch");
    assert_eq!(moved.panes.len(), 1);
    assert_eq!(moved.panes[0].id, pane);
    let destination = target
        .windows
        .iter()
        .find(|w| w.id != new_window)
        .unwrap()
        .id
        .clone();
    // Make the geometry deterministic, independent of the terminal running tests.
    client
        .run(&[
            "resize-window",
            "-t",
            &destination,
            "-x",
            "200",
            "-y",
            "100",
        ])
        .unwrap();
    let floating = FloatingPaneConfig {
        width: 80,
        height: 30,
        position: FloatingPosition::BottomCentre,
    };
    client
        .float_pane_in_window(&pane, &destination, &floating)
        .unwrap();
    let tree = client.tree().unwrap();
    let windows = &tree
        .sessions
        .iter()
        .find(|s| s.id == source_session)
        .unwrap()
        .windows;
    assert!(!windows.iter().any(|w| w.id == new_window));
    let target = windows.iter().find(|w| w.id == destination).unwrap();
    assert!(target.panes.iter().find(|p| p.id == pane).unwrap().floating);
    {
        let geometry = client
            .run(&[
                "display-message",
                "-p",
                "-t",
                &pane,
                "#{pane_width} #{pane_height} #{pane_left} #{pane_top}",
            ])
            .unwrap();
        let geometry: Vec<u32> = geometry
            .split_whitespace()
            .map(|v| v.parse().unwrap())
            .collect();
        // Requested percentages include the two border cells.
        assert_eq!(geometry[0] + 2, 160);
        assert_eq!(geometry[1] + 2, 30);
        // Floating borders occupy one cell on each side.
        assert!(geometry[2].abs_diff(20) <= 1, "{geometry:?}");
        assert!(geometry[3].abs_diff(70) <= 2, "{geometry:?}");
    }
    assert_eq!(active(), current);

    // Exercise break-pane's split-pane path too (not just whole-window moves).
    let split = client
        .run(&[
            "split-window",
            "-d",
            "-P",
            "-F",
            "#{pane_id}",
            "-t",
            &destination,
        ])
        .unwrap()
        .trim()
        .to_owned();
    let (split_session, split_window) = client
        .move_pane_to_new_session(&split, Some("split-moved"), None)
        .unwrap();
    assert_ne!(split_window, destination);
    let tree = client.tree().unwrap();
    let split_target = tree
        .sessions
        .iter()
        .find(|s| s.id == split_session)
        .unwrap();
    assert_eq!(split_target.windows.len(), 1);
    assert_eq!(split_target.windows[0].panes[0].id, split);
    assert!(
        tree.sessions
            .iter()
            .flat_map(|s| &s.windows)
            .any(|w| w.id == destination)
    );
}
