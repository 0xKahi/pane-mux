//! Isolated temporary files, cleaned up even when a test panics.

use std::{
    path::PathBuf,
    process::{Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};

static NEXT: AtomicUsize = AtomicUsize::new(0);

pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "pane-mux-test-{}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }

    #[allow(dead_code)] // Each integration binary uses a different subset of helpers.
    pub fn write(&self, name: &str, text: &str) {
        std::fs::write(self.0.join(name), text).unwrap();
    }

    #[allow(dead_code)]
    pub fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_pane-mux"));
        command
            .env("PANE_MUX_CONFIG_HOME", &self.0)
            .env("TMUX_TMPDIR", &self.0)
            .env_remove("TMUX")
            .env_remove("TMUX_PANE")
            .env_remove("REX_BLOCK")
            .env_remove("REX_SESSION")
            .env_remove("REX_SERVER")
            .env_remove("REX_CLIENT")
            .env_remove("PANE_MUX_BACKEND")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
