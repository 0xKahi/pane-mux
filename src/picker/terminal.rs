//! Draw on stderr when it is a terminal, otherwise on /dev/tty; never stdout.

use std::{
    fs::OpenOptions,
    io::{self, IsTerminal, Write},
    sync::{Once, OnceLock},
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
    enable_raw_mode()?;
    execute!(writer, EnterAlternateScreen)?;
    let mut terminal = Terminal::new(CrosstermBackend::new(writer))?;
    terminal.hide_cursor()?;
    Ok(Session {
        terminal,
        _restore: guard,
    })
}

/// Best-effort restoration, also used before printing a panic message.
pub fn restore() {
    let _ = disable_raw_mode();
    if let Ok(mut writer) = output() {
        let _ = execute!(writer, LeaveAlternateScreen, crossterm::cursor::Show);
    }
}

fn handle_signal(signal: i32, restore: impl FnOnce()) -> i32 {
    restore();
    128 + signal
}

fn install_signal_handlers() -> Result<()> {
    static INSTALLED: OnceLock<io::Result<()>> = OnceLock::new();
    let result = INSTALLED.get_or_init(|| {
        let mut signals = signal_hook::iterator::Signals::new([
            signal_hook::consts::SIGTERM,
            signal_hook::consts::SIGHUP,
        ])?;
        std::thread::Builder::new()
            .name("terminal-signals".into())
            .spawn(move || {
                if let Some(signal) = signals.forever().next() {
                    std::process::exit(handle_signal(signal, restore));
                }
            })?;
        Ok(())
    });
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
            restore();
            default_hook(info);
        }));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn termination_signals_restore_before_returning_exit_code() {
        for signal in [signal_hook::consts::SIGTERM, signal_hook::consts::SIGHUP] {
            let restored = Cell::new(false);
            let code = handle_signal(signal, || restored.set(true));
            assert!(restored.get());
            assert_eq!(code, 128 + signal);
        }
    }
}
