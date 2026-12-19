//! Non-interactive CLI checks: all failures must happen before terminal setup.

mod common;

use common::TempDir;
use std::{
    process::{Command, Output},
    time::{Duration, Instant},
};

fn run(command: &mut Command) -> Output {
    let mut child = command.spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if child.try_wait().unwrap().is_some() {
            return child.wait_with_output().unwrap();
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let output = child.wait_with_output().unwrap();
            panic!("CLI hung instead of failing before terminal setup: {output:?}");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn assert_error(output: &Output) -> String {
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(!stderr.is_empty());
    // No alternate-screen escape: failures must not enter the UI.
    assert!(!stderr.contains("\u{1b}[?1049h"));
    stderr
}

#[test]
#[cfg(debug_assertions)]
fn tmux_timeout_names_timeout_and_exits_two() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new();
    dir.write("tmux", "#!/bin/sh\nexec /bin/sleep 10\n");
    std::fs::set_permissions(dir.0.join("tmux"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let start = Instant::now();
    let output = run(dir
        .command()
        .arg("picker")
        .env("PANE_MUX_BACKEND", "tmux")
        .env("PATH", &dir.0)
        .env("PANE_MUX_TEST_TMUX_TIMEOUT_MS", "50"));
    let message = assert_error(&output);
    assert!(
        message.contains("tmux list-panes: timed out after 0.05s"),
        "{message}"
    );
    assert!(start.elapsed() < Duration::from_secs(3));
}

#[test]
fn conflicting_level_flags_are_usage_error() {
    let dir = TempDir::new();
    let output = run(dir.command().args(["picker", "--session", "--pane"]));
    assert!(assert_error(&output).contains("Usage:"));
}

#[test]
fn missing_server_errors_without_opening_terminal() {
    let dir = TempDir::new();
    let output = run(dir.command().arg("picker"));
    assert!(assert_error(&output).contains("tmux"));
}

#[test]
fn switch_session_requires_tmux_or_rex() {
    let dir = TempDir::new();
    let output = run(dir.command().arg("switch-session"));
    assert!(assert_error(&output).contains("switch-session must run inside tmux or Rex"));
}

#[test]
fn move_pane_requires_target_outside_tmux_or_rex() {
    let dir = TempDir::new();
    let output = run(dir.command().arg("move-pane"));
    assert!(assert_error(&output).contains("move-pane requires a target outside tmux or Rex"));
}

#[test]
fn move_pane_unknown_target_fails_before_terminal_setup() {
    let dir = TempDir::new();
    let output = run(dir.command().args(["move-pane", "nosuch:9.9"]));
    assert!(assert_error(&output).contains("pane not found: nosuch:9.9"));
}

#[test]
fn invalid_config_files_exit_two_before_terminal_setup() {
    // Loader tests own diagnostic content; the CLI owns exit status and UI safety.
    for (file, text) in [
        ("config.toml", "[picker]\npreview_ratio = 150"),
        ("theme.toml", "[preview]\nborder = { fg = 'not-a-colour' }"),
        ("keymap.toml", "[picker\n"),
    ] {
        let dir = TempDir::new();
        dir.write(file, text);
        assert_error(&run(dir.command().arg("picker")));
    }
}

#[test]
fn float_toggle_requires_target_outside_tmux() {
    let dir = TempDir::new();
    let output = run(dir.command().args(["float", "toggle"]));
    assert!(assert_error(&output).contains("requires a target outside tmux"));
}

#[test]
fn float_is_tmux_only_even_without_rex_available() {
    let dir = TempDir::new();
    for action in ["stash", "unstash", "toggle"] {
        let output = run(dir
            .command()
            .env("PANE_MUX_BACKEND", "rex")
            .env("PATH", &dir.0)
            .args(["float", action]));
        let stderr = assert_error(&output);
        assert!(stderr.contains("`float` is tmux-only"), "{stderr}");
        assert!(stderr.contains("Rex's built-in minimize"), "{stderr}");
    }
}

#[test]
fn invalid_backend_override_exits_two() {
    let dir = TempDir::new();
    let output = run(dir
        .command()
        .env("PANE_MUX_BACKEND", "zellij")
        .env("TMUX", "")
        .arg("picker"));
    let stderr = assert_error(&output);
    assert!(
        stderr.contains("PANE_MUX_BACKEND must be `tmux` or `rex`"),
        "{stderr}"
    );
}

#[test]
fn rex_missing_cli_errors_without_opening_terminal() {
    let dir = TempDir::new();
    let output = run(dir
        .command()
        .env("PANE_MUX_BACKEND", "rex")
        .env("PATH", &dir.0)
        .arg("picker"));
    assert!(assert_error(&output).contains("`rex` command not found on PATH"));
}

#[test]
fn float_help_lists_actions() {
    let dir = TempDir::new();
    let output = run(dir.command().args(["float", "--help"]));
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    for action in ["stash", "unstash", "toggle"] {
        assert!(stdout.contains(action));
    }
}

#[test]
fn agent_dashboard_is_rex_only_even_without_tmux_available() {
    let dir = TempDir::new();
    let output = run(dir
        .command()
        .env("PANE_MUX_BACKEND", "tmux")
        .env("PATH", &dir.0)
        .arg("agent-dashboard"));
    let stderr = assert_error(&output);
    assert!(stderr.contains("`agent-dashboard` is Rex-only"), "{stderr}");
}

#[test]
fn help_lists_all_commands() {
    let dir = TempDir::new();
    let output = run(dir.command().arg("--help"));
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("picker"));
    assert!(stdout.contains("switch-session"));
    assert!(stdout.contains("move-pane"));
    assert!(stdout.contains("agent-dashboard"));
}
