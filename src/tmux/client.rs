//! All real tmux access goes through this synchronous interface.

use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};

use crate::mux::{
    Current, Level, Mux, Target, Tree,
    process::{self, ProcessError},
};

use super::format;

/// Target scope for batched tmux user options.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionScope {
    Session,
    Window,
    Pane,
}

impl OptionScope {
    /// Existing tmux scope spelling; session scope needs no command flag.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Session => "session",
            Self::Window => "-w",
            Self::Pane => "-p",
        }
    }
}

/// Tmux-specific primitives for managing floating panes.
///
/// The pinned stable toolchain (Rust 1.86+) supports trait upcasting, so
/// `&dyn FloatMux` coerces directly to `&dyn Mux` when passed to core helpers.
pub trait FloatMux: Mux {
    fn float_window(&self, window: &str) -> Result<super::model::FloatWindow>;
    fn window_layout(&self, window: &str) -> Result<String>;
    /// Sizes accept cells or percentages; positions are border-inclusive.
    fn new_dummy_float(
        &self,
        window: &str,
        width: &str,
        height: &str,
        x: Option<i32>,
        y: Option<i32>,
    ) -> Result<String>;
    fn swap_and_kill(&self, pane: &str, dummy: &str) -> Result<()>;
    /// Scope is "session", "-w" (window), or "-p" (pane).
    fn set_option(&self, scope: &str, target: &str, name: &str, value: &str) -> Result<()>;
    /// Set all options in one chained invocation, preserving input order.
    fn set_options(&self, scope: OptionScope, target: &str, options: &[(&str, &str)])
    -> Result<()>;
    fn option(&self, scope: &str, target: &str, name: &str) -> Result<String>;
    fn resize_window(&self, window: &str, width: i32, height: i32) -> Result<()>;
    fn toggle_zoom(&self, pane: &str) -> Result<()>;
    fn select_pane(&self, pane: &str) -> Result<()>;
    fn display_message(&self, target: &str, message: &str) -> Result<()>;
    fn stash_window(
        &self,
        session: Option<&str>,
        name: &str,
        command: &str,
        width: i32,
        height: i32,
    ) -> Result<String>;
    fn socket_path(&self) -> Result<String>;
}

/// Command-based client. A named socket isolates tests from the user's server.
#[derive(Debug, Clone, Default)]
pub struct TmuxCli {
    socket: Option<String>,
}

impl TmuxCli {
    /// Use the invoking client's server, or an isolated named socket.
    pub fn new(socket: Option<&str>) -> Self {
        Self {
            socket: socket.map(String::from),
        }
    }

    /// Execute arguments directly, never through a shell.
    pub fn run(&self, args: &[&str]) -> Result<String> {
        let mut argv = Vec::new();
        let env_remove = if let Some(socket) = &self.socket {
            argv.extend(["-L", socket, "-f", "/dev/null"]);
            &["TMUX", "TMUX_PANE"][..]
        } else {
            &[][..]
        };
        argv.extend_from_slice(args);
        let timeout = command_timeout();
        match process::run("tmux", &argv, env_remove, timeout) {
            Ok(output) => Ok(output.stdout),
            Err(ProcessError::Spawn(error)) => {
                Err(error).context("could not run tmux; ensure tmux is installed and on PATH")
            }
            Err(ProcessError::Exit { stderr, .. }) => {
                bail!("tmux {}: {}", args.first().unwrap_or(&""), stderr.trim())
            }
            Err(ProcessError::Timeout(duration)) => {
                bail!(
                    "tmux {}: timed out after {}s",
                    args.first().unwrap_or(&""),
                    duration.as_secs_f64()
                )
            }
        }
    }

    /// Execute a command whose output is unused.
    fn run_unit(&self, args: &[&str]) -> Result<()> {
        self.run(args).map(|_| ())
    }

    /// Execute a command returning one id/value, removing surrounding whitespace.
    fn run_line(&self, args: &[&str]) -> Result<String> {
        Ok(self.run(args)?.trim().to_owned())
    }

    /// Query current ids with an injected environment value for deterministic tests.
    pub fn current_with_env(&self, tmux: Option<&str>) -> Result<Option<Current>> {
        if tmux.is_none() {
            return Ok(None);
        }
        let output = self.run(&[
            "display-message",
            "-p",
            "#{session_id}\t#{window_id}\t#{pane_id}",
        ])?;
        let fields: Vec<&str> = output.trim_end().split('\t').collect();
        ensure!(
            fields.len() == 3,
            "tmux display-message: expected three current ids"
        );
        Ok(Some(Current {
            session_id: fields[0].into(),
            window_id: fields[1].into(),
            pane_id: fields[2].into(),
        }))
    }
}

impl FloatMux for TmuxCli {
    fn float_window(&self, window: &str) -> Result<super::model::FloatWindow> {
        let mut snapshot = format::parse_float_window(&self.run(&[
            "list-panes",
            "-t",
            window,
            "-F",
            &format::float_format(),
        ])?)?;
        if snapshot.zoomed {
            format::apply_layout_floats(&mut snapshot, &self.window_layout(window)?)?;
        }
        Ok(snapshot)
    }

    fn window_layout(&self, window: &str) -> Result<String> {
        self.run(&["display-message", "-p", "-t", window, "#{window_layout}"])
    }

    fn new_dummy_float(
        &self,
        window: &str,
        width: &str,
        height: &str,
        x: Option<i32>,
        y: Option<i32>,
    ) -> Result<String> {
        let mut args = vec![
            "new-pane",
            "-d",
            "-A",
            "-E",
            "-T",
            "pane-mux-dummy",
            "-t",
            window,
            "-x",
            width,
            "-y",
            height,
        ];
        let x = x.map(|v| v.to_string());
        let y = y.map(|v| v.to_string());
        if let Some(x) = &x {
            args.extend(["-X", x]);
        }
        if let Some(y) = &y {
            args.extend(["-Y", y]);
        }
        args.extend(["-P", "-F", "#{pane_id}"]);
        self.run_line(&args)
    }

    fn swap_and_kill(&self, pane: &str, dummy: &str) -> Result<()> {
        self.run_unit(&[
            "swap-pane",
            "-d",
            "-Z",
            "-s",
            pane,
            "-t",
            dummy,
            ";",
            "kill-pane",
            "-t",
            dummy,
        ])
    }

    fn set_option(&self, scope: &str, target: &str, name: &str, value: &str) -> Result<()> {
        let mut args = vec!["set-option"];
        if scope != "session" {
            args.push(scope);
        }
        args.extend(["-t", target, name, value]);
        self.run_unit(&args)
    }

    fn set_options(
        &self,
        scope: OptionScope,
        target: &str,
        options: &[(&str, &str)],
    ) -> Result<()> {
        if options.is_empty() {
            return Ok(());
        }
        let mut args = Vec::new();
        for (key, value) in options {
            if !args.is_empty() {
                args.push(";");
            }
            args.push("set-option");
            if scope != OptionScope::Session {
                args.push(scope.as_str());
            }
            args.extend(["-t", target, key, value]);
        }
        self.run_unit(&args)
    }

    fn option(&self, scope: &str, target: &str, name: &str) -> Result<String> {
        let mut args = vec!["show-options"];
        if scope != "session" {
            args.push(scope);
        }
        args.extend(["-qv", "-t", target, name]);
        // User option values may intentionally start with whitespace.
        Ok(self.run(&args)?.trim_end().into())
    }

    fn resize_window(&self, window: &str, width: i32, height: i32) -> Result<()> {
        self.run_unit(&[
            "resize-window",
            "-t",
            window,
            "-x",
            &width.to_string(),
            "-y",
            &height.to_string(),
        ])
    }

    fn toggle_zoom(&self, pane: &str) -> Result<()> {
        self.run_unit(&["resize-pane", "-Z", "-t", pane])
    }

    fn select_pane(&self, pane: &str) -> Result<()> {
        self.run_unit(&["select-pane", "-t", pane])
    }

    fn display_message(&self, target: &str, message: &str) -> Result<()> {
        self.run_unit(&["display-message", "-t", target, message])
    }

    fn stash_window(
        &self,
        session: Option<&str>,
        name: &str,
        command: &str,
        width: i32,
        height: i32,
    ) -> Result<String> {
        let output = if let Some(session) = session {
            self.run(&[
                "new-window",
                "-d",
                "-P",
                "-F",
                "#{window_id}",
                "-t",
                &format!("{session}:"),
                "-n",
                name,
                command,
            ])?
        } else {
            self.run(&[
                "new-session",
                "-d",
                "-P",
                "-F",
                "#{window_id}",
                "-s",
                "pmux",
                "-x",
                &width.to_string(),
                "-y",
                &height.to_string(),
                "-n",
                name,
                command,
            ])?
        };
        let window = output.trim().to_owned();
        self.resize_window(&window, width, height)?;
        Ok(window)
    }

    fn socket_path(&self) -> Result<String> {
        Ok(self
            .run(&["display-message", "-p", "#{socket_path}"])?
            .trim()
            .into())
    }
}

impl Mux for TmuxCli {
    fn target_string(&self, target: &Target, level: Level) -> String {
        target.label(level)
    }

    fn kind(&self) -> crate::mux::BackendKind {
        crate::mux::BackendKind::Tmux
    }

    fn in_client(&self) -> bool {
        std::env::var_os("TMUX").is_some()
    }

    fn suppressed_pane(&self) -> Option<String> {
        suppressed_pane(
            std::env::var("TMUX").ok().as_deref(),
            std::env::var("TMUX_PANE").ok().as_deref(),
        )
    }

    fn tree(&self) -> Result<Tree> {
        format::parse_tree(&self.run(&["list-panes", "-a", "-F", format::PANE_FORMAT])?)
    }

    fn capture(&self, pane_id: &str) -> Result<String> {
        self.run(&["capture-pane", "-e", "-p", "-J", "-t", pane_id])
    }

    fn current(&self) -> Result<Option<Current>> {
        self.current_with_env(std::env::var("TMUX").ok().as_deref())
    }

    fn resolve_pane(&self, target: &str) -> Result<String> {
        let id = self
            .run(&["display-message", "-p", "-t", target, "#{pane_id}"])
            .with_context(|| format!("pane not found: {target}"))?;
        let id = id.trim();
        ensure!(id.starts_with('%'), "pane not found: {target}");
        Ok(id.into())
    }

    fn move_pane_to_new_session(
        &self,
        pane_id: &str,
        session_name: Option<&str>,
        window_name: Option<&str>,
    ) -> Result<(String, String)> {
        let mut args = vec![
            "new-session",
            "-d",
            "-P",
            "-F",
            "#{session_id} #{window_id}",
        ];
        if let Some(name) = session_name {
            args.extend(["-s", name]);
        }
        let output = self.run(&args)?;
        let ids: Vec<_> = output.split_whitespace().collect();
        ensure!(
            ids.len() == 2,
            "tmux new-session: expected session and window ids"
        );
        let (session, placeholder) = (ids[0], ids[1]);
        let window = match self.move_pane_to_new_window(pane_id, session, window_name) {
            Ok(window) => window,
            Err(error) => {
                let _ = self.kill_session(session);
                return Err(error);
            }
        };
        self.kill_window(placeholder)?;
        self.run_unit(&["move-window", "-r", "-t", session])?;
        Ok((session.into(), window))
    }

    fn move_pane_to_new_window(
        &self,
        pane_id: &str,
        session_id: &str,
        name: Option<&str>,
    ) -> Result<String> {
        let target = format!("{session_id}:");
        let mut args = vec!["break-pane", "-d", "-s", pane_id, "-t", &target];
        if let Some(name) = name {
            args.extend(["-n", name]);
        }
        self.run(&args)?;
        // Ask for the window afterwards: tmux before 3.8 prints nothing for
        // `break-pane -P` when the pane was alone in its window.
        self.run_line(&["display-message", "-p", "-t", pane_id, "#{window_id}"])
    }

    fn float_pane_in_window(
        &self,
        pane_id: &str,
        window_id: &str,
        floating: &crate::config::settings::FloatingPaneConfig,
    ) -> Result<()> {
        let dummy = self.new_dummy_float(
            window_id,
            &format!("{}%", floating.width),
            &format!("{}%", floating.height),
            None,
            None,
        )?;
        let result = (|| {
            self.run(&[
                "move-pane",
                "-P",
                &floating.position.to_string(),
                "-t",
                &dummy,
            ])?;
            self.swap_and_kill(pane_id, &dummy)
        })();
        if result.is_err() {
            let _ = self.kill_pane(&dummy);
        }
        result
    }

    fn new_session(&self, name: Option<&str>) -> Result<String> {
        let mut args = vec!["new-session", "-d", "-P", "-F", "#{session_id}"];
        if let Some(name) = name {
            args.extend(["-s", name]);
        }
        self.run_line(&args)
    }

    fn new_window(&self, session_id: &str, name: Option<&str>) -> Result<String> {
        // A trailing colon makes the target a session, not a window name.
        let target = format!("{session_id}:");
        let mut args = vec![
            "new-window",
            "-d",
            "-P",
            "-F",
            "#{window_id}",
            "-t",
            &target,
        ];
        if let Some(name) = name {
            args.extend(["-n", name]);
        }
        self.run_line(&args)
    }

    fn rename_session(&self, session_id: &str, name: &str) -> Result<()> {
        self.run_unit(&["rename-session", "-t", session_id, name])
    }

    fn rename_window(&self, window_id: &str, name: &str) -> Result<()> {
        self.run_unit(&["rename-window", "-t", window_id, name])
    }

    fn kill_session(&self, session_id: &str) -> Result<()> {
        self.run_unit(&["kill-session", "-t", session_id])
    }

    fn kill_window(&self, window_id: &str) -> Result<()> {
        self.run_unit(&["kill-window", "-t", window_id])
    }

    fn kill_pane(&self, pane_id: &str) -> Result<()> {
        self.run_unit(&["kill-pane", "-t", pane_id])
    }

    fn switch_client(&self, target: &str) -> Result<()> {
        self.run_unit(&["switch-client", "-t", target])
    }
}

/// Debug-build-only integration-test hook; release commands always use TIMEOUT.
/// The hidden PANE_MUX_TEST_TMUX_TIMEOUT_MS variable is not user configuration.
fn command_timeout() -> Duration {
    #[cfg(debug_assertions)]
    if let Ok(value) = std::env::var("PANE_MUX_TEST_TMUX_TIMEOUT_MS")
        && let Ok(milliseconds) = value.parse::<u64>()
        && milliseconds > 0
    {
        return Duration::from_millis(milliseconds);
    }
    process::TIMEOUT
}

/// Suppress only the invoking regular pane, never a popup or an outside process.
pub fn suppressed_pane(tmux: Option<&str>, tmux_pane: Option<&str>) -> Option<String> {
    tmux.and(tmux_pane).map(String::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_formatting() {
        let tree = super::super::sample_tree(&["work"]);
        let real = TmuxCli::default();
        let fake = super::super::FakeTmux::new(tree.clone());
        let target = Target {
            session_id: "$0".into(),
            window_id: Some("@0".into()),
            pane_id: Some("%0".into()),
            session: "work".into(),
            window_index: 1,
            pane_index: 0,
        };
        for mux in [&real as &dyn Mux, &fake] {
            for (level, expected) in [
                (Level::Session, "work"),
                (Level::Window, "work:1"),
                (Level::Pane, "work:1.0"),
            ] {
                assert_eq!(mux.target_string(&target, level), expected);
                assert_eq!(mux.display_target(&target, level), expected);
            }
        }
    }

    #[test]
    fn suppression_regular_pane_popup_and_outside() {
        assert_eq!(
            suppressed_pane(Some("socket"), Some("%12")),
            Some("%12".into())
        );
        assert_eq!(suppressed_pane(Some("socket"), None), None);
        assert_eq!(suppressed_pane(None, Some("%12")), None);
        assert_eq!(suppressed_pane(None, None), None);
    }

    #[test]
    fn current_outside_tmux_needs_no_command() {
        assert_eq!(
            TmuxCli::new(Some("unused")).current_with_env(None).unwrap(),
            None
        );
    }
}
