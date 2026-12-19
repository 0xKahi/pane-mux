//! Codex CLI app-server adapter. Provider messages are never included in errors.
use super::{UsageErrorKind, UsageWindow};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

type UsageResult = Result<Vec<UsageWindow>, (UsageErrorKind, String)>;
const TIMEOUT: Duration = Duration::from_secs(10);
const MAX_OUTPUT: u64 = 1024 * 1024;

fn err<T>(kind: UsageErrorKind, msg: &str) -> Result<T, (UsageErrorKind, String)> {
    Err((kind, msg.into()))
}

pub(super) fn fetch() -> UsageResult {
    let mut command = Command::new("codex");
    command.args(["app-server", "--stdio"]);
    run(command, TIMEOUT)
}

fn run(mut command: Command, timeout: Duration) -> UsageResult {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| {
            let msg = if e.kind() == std::io::ErrorKind::NotFound {
                "codex CLI not found"
            } else {
                "Could not start codex CLI"
            };
            (UsageErrorKind::Unavailable, msg.to_string())
        })?;
    let result = converse(&mut child, Instant::now() + timeout);
    let _ = child.kill();
    let _ = child.wait();
    result
}

fn converse(child: &mut Child, deadline: Instant) -> UsageResult {
    let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        return err(UsageErrorKind::Unavailable, "Codex CLI pipes unavailable");
    };
    let rx = spawn_reader(stdout);
    let mut send = |value: Value| {
        writeln!(stdin, "{value}")
            .and_then(|_| stdin.flush())
            .or_else(|_| err(UsageErrorKind::Unavailable, "Codex CLI closed input"))
    };
    send(json!({"jsonrpc":"2.0","id":1,"method":"initialize",
        "params":{"clientInfo":{"name":"pane-mux","title":"pane-mux","version":env!("CARGO_PKG_VERSION")}}}))?;
    wait_response(&rx, 1, deadline)?;
    send(json!({"jsonrpc":"2.0","method":"initialized"}))?;
    send(
        json!({"jsonrpc":"2.0","id":2,"method":"account/rateLimits/read",
        "params":{"excludeResetCreditDetails":true}}),
    )?;
    let response = wait_response(&rx, 2, deadline)?;
    parse_rate_limits(&response)
}

fn spawn_reader(stdout: impl Read + Send + 'static) -> Receiver<Result<Vec<u8>, ()>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut remaining = MAX_OUTPUT;
        let mut line = Vec::new();
        let mut buf = [0u8; 4096];
        let mut input = stdout;
        loop {
            let Ok(n) = input.read(&mut buf) else { return };
            if n == 0 {
                return;
            }
            if n as u64 > remaining {
                let _ = tx.send(Err(()));
                return;
            }
            remaining -= n as u64;
            for &b in &buf[..n] {
                if b == b'\n' {
                    if tx.send(Ok(std::mem::take(&mut line))).is_err() {
                        return;
                    }
                } else {
                    line.push(b);
                }
            }
        }
    });
    rx
}

fn wait_response(
    rx: &Receiver<Result<Vec<u8>, ()>>,
    id: i64,
    deadline: Instant,
) -> Result<Value, (UsageErrorKind, String)> {
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let line = match rx.recv_timeout(left) {
            Ok(Ok(line)) => line,
            Ok(Err(())) => return err(UsageErrorKind::Unavailable, "Codex CLI output too large"),
            Err(RecvTimeoutError::Timeout) => {
                return err(UsageErrorKind::Network, "Codex CLI timed out");
            }
            Err(RecvTimeoutError::Disconnected) => {
                return err(UsageErrorKind::Unavailable, "Codex CLI exited early");
            }
        };
        let Ok(value) = serde_json::from_slice::<Value>(&line) else {
            continue;
        };
        if value.get("id").and_then(Value::as_i64) != Some(id) {
            continue; // notification or unrelated message
        }
        if let Some(error) = value.get("error") {
            let text = error.to_string().to_lowercase();
            return if ["login", "auth", "sign in", "unauthorized"]
                .iter()
                .any(|w| text.contains(w))
            {
                err(UsageErrorKind::NoAuth, "Codex login required")
            } else {
                err(UsageErrorKind::Unavailable, "Codex CLI returned an error")
            };
        }
        return Ok(value);
    }
}

fn label(mins: Option<i64>, default: &str) -> String {
    match mins {
        Some(300) => "5hr".into(),
        Some(10080) => "1week".into(),
        Some(m) if m > 0 && m % 1440 == 0 => format!("{}d", m / 1440),
        Some(m) if m > 0 && m % 60 == 0 => format!("{}hr", m / 60),
        Some(m) if m > 0 => format!("{m}m"),
        _ => default.into(),
    }
}

fn parse_rate_limits(response: &Value) -> UsageResult {
    let result = response.get("result").unwrap_or(&Value::Null);
    let snapshot = result
        .get("rateLimitsByLimitId")
        .and_then(|m| m.get("codex"))
        .filter(|v| v.is_object())
        .or_else(|| result.get("rateLimits").filter(|v| v.is_object()));
    let Some(snapshot) = snapshot else {
        return err(UsageErrorKind::Unavailable, "No usage windows in response");
    };
    let mut windows = Vec::new();
    for (key, default) in [("primary", "5hr"), ("secondary", "1week")] {
        let Some(w) = snapshot.get(key).filter(|v| v.is_object()) else {
            continue;
        };
        let Some(percent) = w
            .get("usedPercent")
            .and_then(Value::as_f64)
            .filter(|p| p.is_finite())
        else {
            continue;
        };
        windows.push(UsageWindow {
            label: label(w.get("windowDurationMins").and_then(Value::as_i64), default),
            percent: percent.clamp(0.0, 100.0),
            resets_at: w.get("resetsAt").and_then(Value::as_i64),
        });
    }
    if windows.is_empty() {
        err(UsageErrorKind::Unavailable, "No usage windows in response")
    } else {
        Ok(windows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sh(script: &str, timeout: Duration) -> UsageResult {
        let mut c = Command::new("sh");
        c.args(["-c", script]);
        run(c, timeout)
    }

    const OK: &str = r#"read a; echo '{"method":"note"}'; echo '{"id":1,"result":{}}'; read b; read c; echo '{"id":2,"result":{"rateLimits":{"primary":{"usedPercent":12.5,"windowDurationMins":300,"resetsAt":1700},"secondary":null}}}'"#;

    #[test]
    fn fake_process_success() {
        let w = sh(OK, Duration::from_secs(5)).unwrap();
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].label, "5hr");
        assert_eq!(w[0].percent, 12.5);
        assert_eq!(w[0].resets_at, Some(1700));
    }

    #[test]
    fn prefers_by_limit_id_and_labels() {
        let v: Value = serde_json::from_str(
            r#"{"result":{"rateLimits":{"primary":{"usedPercent":1}},"rateLimitsByLimitId":{"codex":{"primary":{"usedPercent":150,"windowDurationMins":1440},"secondary":{"usedPercent":3,"windowDurationMins":10080,"resetsAt":null}}}}}"#,
        )
        .unwrap();
        let w = parse_rate_limits(&v).unwrap();
        assert_eq!(w[0].label, "1d");
        assert_eq!(w[0].percent, 100.0);
        assert_eq!(w[1].label, "1week");
        assert_eq!(w[1].resets_at, None);
    }

    #[test]
    fn empty_is_unavailable() {
        let v: Value =
            serde_json::from_str(r#"{"result":{"rateLimits":{"primary":null}}}"#).unwrap();
        assert_eq!(
            parse_rate_limits(&v).unwrap_err().0,
            UsageErrorKind::Unavailable
        );
    }

    #[test]
    fn login_required_is_no_auth() {
        let e = sh(
            r#"read a; echo '{"id":1,"result":{}}'; read b; read c; echo '{"id":2,"error":{"message":"Login required: tok_secret"}}'"#,
            Duration::from_secs(5),
        )
        .unwrap_err();
        assert_eq!(e.0, UsageErrorKind::NoAuth);
        assert!(!e.1.contains("tok_secret"));
    }

    #[test]
    fn hang_times_out() {
        let start = Instant::now();
        let e = sh("sleep 30", Duration::from_millis(300)).unwrap_err();
        assert_eq!(e.0, UsageErrorKind::Network);
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn oversized_output_bounded() {
        let e = sh(
            "yes xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx | tr -d '\\n'",
            Duration::from_secs(5),
        )
        .unwrap_err();
        assert_eq!(e.0, UsageErrorKind::Unavailable);
    }

    #[test]
    fn missing_binary_is_unavailable() {
        let e = run(
            Command::new("definitely-not-codex-xyz"),
            Duration::from_secs(1),
        )
        .unwrap_err();
        assert_eq!(e.0, UsageErrorKind::Unavailable);
    }
}
