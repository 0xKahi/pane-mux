//! Bounded subprocess execution with concurrent pipe draining and lossy UTF-8.

use std::{
    fmt, io,
    io::Read,
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver, RecvTimeoutError},
    thread,
    time::{Duration, Instant},
};

use wait_timeout::ChildExt;

/// Default time budget for multiplexer commands.
pub const TIMEOUT: Duration = Duration::from_secs(5);

// Allow reader scheduling after child exit without waiting forever on inherited pipes.
const OUTPUT_GRACE: Duration = Duration::from_secs(1);

/// Captured output from a successfully exited command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    /// Standard output, with invalid UTF-8 replaced by U+FFFD.
    pub stdout: String,
    /// Standard error, with invalid UTF-8 replaced by U+FFFD.
    pub stderr: String,
}

/// Failure to execute a command within its time budget.
#[derive(Debug)]
pub enum ProcessError {
    /// An I/O error starting, waiting for, or collecting output from the child.
    Spawn(io::Error),
    /// An unsuccessful exit; `code` is absent when terminated by a signal.
    Exit { stderr: String, code: Option<i32> },
    /// The direct child was still running when its supplied time budget expired.
    Timeout(Duration),
}

impl fmt::Display for ProcessError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Spawn(error) => write!(f, "{error}"),
            Self::Exit { stderr, code } => write!(f, "exit {code:?}: {stderr}"),
            Self::Timeout(timeout) => write!(f, "timed out after {}s", timeout.as_secs_f64()),
        }
    }
}

impl std::error::Error for ProcessError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Spawn(error) => Some(error),
            _ => None,
        }
    }
}

/// Run a program directly (without a shell), removing the named environment keys.
///
/// Stdin is closed. Both output pipes are drained concurrently, so large output
/// cannot block the child. On timeout the direct child is killed and reaped.
/// After child exit, output readers share a separate one-second grace period.
/// This avoids racing readers at the command deadline while bounding the wait
/// for inherited pipes held by descendants. Exhausted grace is reported as
/// `Spawn` with an I/O `TimedOut` error, not a command `Timeout`. Descendants are
/// not killed; their readers finish in the background when those pipes close.
///
/// Successful output and non-zero-exit stderr are decoded lossily. Backend
/// adapters should map these structured errors to their own command context.
pub fn run(
    program: &str,
    args: &[&str],
    env_remove: &[&str],
    timeout: Duration,
) -> Result<Output, ProcessError> {
    let start = Instant::now();
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for key in env_remove {
        command.env_remove(key);
    }
    let mut child = command.spawn().map_err(ProcessError::Spawn)?;
    let stdout = drain(child.stdout.take().expect("piped stdout"));
    let stderr = drain(child.stderr.take().expect("piped stderr"));
    let status = match child.wait_timeout(timeout.saturating_sub(start.elapsed())) {
        Ok(Some(status)) => status,
        result => {
            // Always reap after killing, including when waiting itself failed.
            let _ = child.kill();
            let _ = child.wait();
            return Err(match result {
                Ok(None) => ProcessError::Timeout(timeout),
                Err(error) => ProcessError::Spawn(error),
                Ok(Some(_)) => unreachable!(),
            });
        }
    };
    let output_deadline = Instant::now() + OUTPUT_GRACE;
    let stdout = collect(stdout, output_deadline)?;
    let stderr = collect(stderr, output_deadline)?;
    if !status.success() {
        return Err(ProcessError::Exit {
            stderr,
            code: status.code(),
        });
    }
    Ok(Output { stdout, stderr })
}

fn drain(mut pipe: impl Read + Send + 'static) -> Receiver<io::Result<Vec<u8>>> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let result = pipe.read_to_end(&mut bytes).map(|_| bytes);
        let _ = sender.send(result);
    });
    receiver
}

fn collect(
    receiver: Receiver<io::Result<Vec<u8>>>,
    deadline: Instant,
) -> Result<String, ProcessError> {
    let bytes = match receiver.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        Ok(result) => result.map_err(ProcessError::Spawn)?,
        Err(RecvTimeoutError::Timeout) => {
            return Err(ProcessError::Spawn(io::Error::new(
                io::ErrorKind::TimedOut,
                "output pipes did not close within the post-exit grace period",
            )));
        }
        Err(RecvTimeoutError::Disconnected) => {
            return Err(ProcessError::Spawn(io::Error::other("pipe reader stopped")));
        }
    };
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exited_child_allows_delayed_pipe_reader() {
        let (sender, receiver) = mpsc::channel();
        let reader = thread::spawn(move || {
            thread::sleep(Duration::from_millis(20));
            let _ = sender.send(Ok(b"finished".to_vec()));
        });
        // The child has exited at its deadline, but its reader is not scheduled yet.
        let result = collect(receiver, Instant::now() + OUTPUT_GRACE);
        reader.join().unwrap();
        assert_eq!(result.unwrap(), "finished");
    }

    #[test]
    fn inherited_pipe_cannot_block_collection_indefinitely() {
        let (_sender, receiver) = mpsc::channel();
        let start = Instant::now();
        let result = collect(receiver, start + Duration::from_millis(30));
        assert!(
            matches!(result, Err(ProcessError::Spawn(error)) if error.kind() == io::ErrorKind::TimedOut)
        );
        assert!(start.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn success_captures_both_streams_and_removes_environment_keys() {
        let output = run(
            "sh",
            &["-c", "printf '%s' \"${HOME-unset}\"; printf warning >&2"],
            &["HOME"],
            TIMEOUT,
        )
        .unwrap();
        assert_eq!(output.stdout, "unset");
        assert_eq!(output.stderr, "warning");
    }

    #[test]
    fn nonzero_exit_preserves_stderr_and_code() {
        let error = run("sh", &["-c", "printf problem >&2; exit 7"], &[], TIMEOUT).unwrap_err();
        assert!(
            matches!(error, ProcessError::Exit { stderr, code: Some(7) } if stderr == "problem")
        );
    }

    #[test]
    fn spawn_failure_preserves_io_error() {
        let error = run("/pane-mux-nonexistent/program", &[], &[], TIMEOUT).unwrap_err();
        assert!(
            matches!(error, ProcessError::Spawn(error) if error.kind() == io::ErrorKind::NotFound)
        );
    }

    #[test]
    fn timeout_kills_and_reaps_child_promptly() {
        let start = Instant::now();
        let path = std::env::temp_dir().join(format!(
            "pane-mux-process-pid-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let timeout = Duration::from_millis(200);
        let result = run(
            "sh",
            &[
                "-c",
                "printf '%s' \"$$\" > \"$1\"; exec sleep 10",
                "sh",
                path.to_str().unwrap(),
            ],
            &[],
            timeout,
        );
        let elapsed = start.elapsed();
        let pid = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        assert!(matches!(result, Err(ProcessError::Timeout(value)) if value == timeout));
        assert!(elapsed < Duration::from_secs(2), "timeout took {elapsed:?}");
        assert!(
            pid.parse::<u32>().is_ok_and(|pid| pid > 0),
            "invalid child PID: {pid:?}"
        );
        // A zombie still responds to kill -0: failure proves the child was reaped.
        assert!(
            !Command::new("kill")
                .args(["-0", &pid])
                .stderr(Stdio::null())
                .status()
                .unwrap()
                .success()
        );
    }

    #[test]
    fn invalid_utf8_is_replaced_in_both_streams() {
        let output = run(
            "sh",
            &["-c", "printf '\\377'; printf '\\376' >&2"],
            &[],
            TIMEOUT,
        )
        .unwrap();
        assert_eq!(output.stdout, "\u{fffd}");
        assert_eq!(output.stderr, "\u{fffd}");
        let error = run("sh", &["-c", "printf '\\377' >&2; exit 2"], &[], TIMEOUT).unwrap_err();
        assert!(matches!(error, ProcessError::Exit { stderr, .. } if stderr == "\u{fffd}"));
    }

    #[test]
    fn large_stdout_and_stderr_do_not_deadlock() {
        let output = run(
            "sh",
            &["-c", "i=0; while [ $i -lt 4096 ]; do printf '0123456789abcdef0123456789abcdef'; printf '0123456789abcdef0123456789abcdef' >&2; i=$((i+1)); done"],
            &[],
            TIMEOUT,
        ).unwrap();
        assert_eq!(output.stdout.len(), 4096 * 32);
        assert_eq!(output.stderr.len(), 4096 * 32);
    }
}
