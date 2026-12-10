//! Draw on stderr when it is a terminal, otherwise on /dev/tty; never stdout.

use std::{
    fs::OpenOptions,
    io::{self, IsTerminal, Write},
    sync::{Mutex, Once, OnceLock},
};

use anyhow::Result;
use crossterm::{
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{Terminal, backend::CrosstermBackend};

pub type Term = Terminal<CrosstermBackend<Box<dyn Write>>>;

/// Own the terminal and restore its mode even when drawing or input returns an error.
pub struct Session {
    pub terminal: Term,
    _restore: RestoreGuard,
}

// Serialize setup and restoration so a late signal cannot write after drop.
static ACTIVE: Mutex<bool> = Mutex::new(false);

struct RestoreGuard;

impl Drop for RestoreGuard {
    fn drop(&mut self) {
        restore();
    }
}

fn output() -> Result<Box<dyn Write>> {
    if io::stderr().is_terminal() {
        Ok(Box::new(io::stderr()))
    } else {
        Ok(Box::new(OpenOptions::new().write(true).open("/dev/tty")?))
    }
}

/// Enter raw mode and the alternate screen, with cleanup on every return path.
pub fn setup() -> Result<Session> {
    install_panic_hook();
    install_signal_handlers()?;
    let mut writer = output()?;
    let guard = RestoreGuard;
    let mut active = ACTIVE.lock().unwrap_or_else(|error| error.into_inner());
    *active = true;
    enable_raw_mode()?;
    execute!(writer, EnterAlternateScreen)?;
    let mut terminal = Terminal::new(CrosstermBackend::new(writer))?;
    terminal.hide_cursor()?;
    drop(active);
    Ok(Session {
        terminal,
        _restore: guard,
    })
}

/// Best-effort restoration, also used before printing a panic message.
pub fn restore() {
    restore_if_active(&ACTIVE, restore_terminal);
}

fn restore_terminal() {
    let _ = disable_raw_mode();
    if let Ok(mut writer) = output() {
        let _ = execute!(writer, LeaveAlternateScreen, crossterm::cursor::Show);
    }
}

fn restore_if_active(active: &Mutex<bool>, restore: impl FnOnce()) {
    let mut active = active.lock().unwrap_or_else(|error| error.into_inner());
    if std::mem::take(&mut *active) {
        restore();
    }
}

fn spawn_signal_handler(active: &'static Mutex<bool>, restore: fn()) -> io::Result<()> {
    let mut signals = signal_hook::iterator::Signals::new([
        signal_hook::consts::SIGTERM,
        signal_hook::consts::SIGHUP,
    ])?;
    std::thread::Builder::new()
        .name("terminal-signals".into())
        .spawn(move || {
            if let Some(signal) = signals.forever().next() {
                restore_if_active(active, restore);
                std::process::exit(128 + signal);
            }
        })?;
    Ok(())
}

fn install_signal_handlers() -> Result<()> {
    static INSTALLED: OnceLock<io::Result<()>> = OnceLock::new();
    let result = INSTALLED.get_or_init(|| spawn_signal_handler(&ACTIVE, restore_terminal));
    result
        .as_ref()
        .copied()
        .map_err(|error| anyhow::anyhow!("{error}"))
}

fn install_panic_hook() {
    static INSTALLED: Once = Once::new();
    INSTALLED.call_once(|| {
        let default_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            // A setup panic may own this lock. Its RestoreGuard will clean up
            // during unwinding; the hook must not wait on its own thread.
            if let Ok(mut active) = ACTIVE.try_lock()
                && std::mem::take(&mut *active)
            {
                restore_terminal();
            }
            default_hook(info);
        }));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{process::Command, time::Duration};

    #[test]
    fn signal_thread_obeys_session_lifetime() {
        const CHILD: &str = "PANE_MUX_SIGNAL_LIFETIME_TEST";
        if let Ok(mode) = std::env::var(CHILD) {
            static ACTIVE: Mutex<bool> = Mutex::new(false);
            let restore = || println!("RESTORED_PICKER");
            spawn_signal_handler(&ACTIVE, restore).unwrap();
            if mode != "inactive" {
                *ACTIVE.lock().unwrap() = true;
            }
            if mode == "dropped" {
                restore_if_active(&ACTIVE, restore);
            }
            let signal = std::env::var("PANE_MUX_TEST_SIGNAL")
                .unwrap()
                .parse()
                .unwrap();
            signal_hook::low_level::raise(signal).unwrap();
            std::thread::sleep(Duration::from_secs(5));
            panic!("signal thread did not exit");
        }
        for signal in [signal_hook::consts::SIGTERM, signal_hook::consts::SIGHUP] {
            for mode in ["inactive", "active", "dropped"] {
                let output = Command::new(std::env::current_exe().unwrap())
                    .args([
                        "--exact",
                        "picker::terminal::tests::signal_thread_obeys_session_lifetime",
                        "--nocapture",
                    ])
                    .env(CHILD, mode)
                    .env("PANE_MUX_TEST_SIGNAL", signal.to_string())
                    .output()
                    .unwrap();
                assert_eq!(output.status.code(), Some(128 + signal), "{output:?}");
                let stdout = String::from_utf8_lossy(&output.stdout);
                assert_eq!(
                    stdout.matches("RESTORED_PICKER").count(),
                    usize::from(mode != "inactive"),
                    "{mode}: {stdout}"
                );
                assert!(output.stderr.is_empty(), "{output:?}");
            }
        }
    }
}
