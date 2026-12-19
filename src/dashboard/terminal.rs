//! Dashboard terminal setup and teardown with mouse capture and Kitty cleanup.

use std::{
    fs::OpenOptions,
    io::{self, IsTerminal, Write},
    sync::{Mutex, Once, OnceLock},
};

use anyhow::Result;
use crossterm::{
    event::{DisableMouseCapture, EnableMouseCapture},
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{Terminal, backend::CrosstermBackend};

pub type Term = Terminal<CrosstermBackend<Box<dyn Write>>>;

/// Own the terminal and restore its mode even when drawing or input returns an error.
pub struct DashboardTerminal {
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

pub fn output() -> Result<Box<dyn Write>> {
    if io::stderr().is_terminal() {
        Ok(Box::new(io::stderr()))
    } else {
        Ok(Box::new(OpenOptions::new().write(true).open("/dev/tty")?))
    }
}

/// Enter raw mode and the alternate screen, with cleanup on every return path.
pub fn setup() -> Result<DashboardTerminal> {
    install_panic_hook();
    install_signal_handlers()?;
    let mut writer = output()?;
    let guard = RestoreGuard;
    let mut active = ACTIVE.lock().unwrap_or_else(|error| error.into_inner());
    *active = true;
    enable_raw_mode()?;
    execute!(writer, EnterAlternateScreen, EnableMouseCapture)?;
    let mut terminal = Terminal::new(CrosstermBackend::new(writer))?;
    terminal.hide_cursor()?;
    drop(active);
    Ok(DashboardTerminal {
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
        restore_terminal_with(&mut writer);
    }
}

/// Best-effort cleanup, with graphics deleted before leaving the alternate screen.
pub fn restore_terminal_with(mut writer: &mut dyn Write) {
    let _ = disable_raw_mode();
    let _ = writer.write_all(crate::dashboard::sprites::kitty::DELETE_ALL_SEQ.as_bytes());
    let _ = execute!(
        &mut writer,
        DisableMouseCapture,
        LeaveAlternateScreen,
        crossterm::cursor::Show
    );
    let _ = writer.flush();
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
    use std::cell::Cell;

    #[test]
    fn restore_emits_graphics_mouse_screen_and_cursor_cleanup() {
        let mut bytes = Vec::new();
        restore_terminal_with(&mut bytes);
        let output = String::from_utf8(bytes).unwrap();
        for sequence in [
            crate::dashboard::sprites::kitty::DELETE_ALL_SEQ,
            "\x1b[?1000l",
            "\x1b[?1049l",
            "\x1b[?25h",
        ] {
            assert!(
                output.contains(sequence),
                "missing {sequence:?}: {output:?}"
            );
        }
        assert!(output.starts_with(crate::dashboard::sprites::kitty::DELETE_ALL_SEQ));
    }

    #[test]
    fn restore_if_active_is_idempotent() {
        let active = Mutex::new(false);
        let calls = Cell::new(0);
        let cleanup = || calls.set(calls.get() + 1);
        restore_if_active(&active, cleanup);
        assert_eq!(calls.get(), 0);
        *active.lock().unwrap() = true;
        restore_if_active(&active, cleanup);
        restore_if_active(&active, cleanup);
        assert_eq!(calls.get(), 1);
        assert!(!*active.lock().unwrap());
    }
}
