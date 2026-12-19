//! Provider adapters. Credentials and response bodies are never included in errors.
use super::{Provider, UsageErrorKind, UsageWindow};
use serde_json::Value;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;
use wait_timeout::ChildExt;

type UsageResult = Result<Vec<UsageWindow>, (UsageErrorKind, String)>;
const TIMEOUT: Duration = Duration::from_secs(10);

pub fn fetch_provider(provider: Provider) -> UsageResult {
    match provider {
        Provider::Agy => fetch_agy(),
        Provider::Codex => super::codex::fetch(),
        Provider::Claude => {
            let home = std::env::var_os("HOME")
                .filter(|s| !s.is_empty())
                .map(std::path::PathBuf::from)
                .ok_or((UsageErrorKind::NoAuth, "Home directory unavailable".into()))?;
            try_credentials(
                resolve_credentials(&home, &provider.profile(), keychain_credentials),
                fetch_with_credential,
            )
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Credential {
    token: String,
    expires_at: Option<i64>,
}

fn try_credentials(
    credentials: impl IntoIterator<Item = Credential>,
    mut fetch: impl FnMut(&Credential) -> UsageResult,
) -> UsageResult {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let mut error = (UsageErrorKind::NoAuth, "No OAuth credentials found".into());
    for credential in credentials {
        if credential.expires_at.is_some_and(|expires| expires <= now) {
            error = (UsageErrorKind::Expired, "OAuth credentials expired".into());
            continue;
        }
        match fetch(&credential) {
            Err((UsageErrorKind::Expired, message)) => {
                error = (UsageErrorKind::Expired, message);
            }
            result => return result,
        }
    }
    Err(error)
}

fn fetch_with_credential(credential: &Credential) -> UsageResult {
    let url = "https://api.anthropic.com/api/oauth/usage";
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .http_status_as_error(false)
        .build()
        .into();
    let request = agent
        .get(url)
        .header("Authorization", format!("Bearer {}", credential.token))
        .header("Accept", "application/json")
        .header("anthropic-beta", "oauth-2025-04-20");
    let mut response = request
        .call()
        .map_err(|_| (UsageErrorKind::Network, "Usage request failed".into()))?;
    let status = response.status().as_u16();
    if status == 429 {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        let until = response
            .headers()
            .get("retry-after")
            .and_then(|h| h.to_str().ok())
            .and_then(|raw| retry_after(raw, now));
        return Err((
            UsageErrorKind::RateLimited(until),
            "Usage rate limited".into(),
        ));
    }
    if let Some(kind) = classify_status(status) {
        return Err((kind, format!("Usage endpoint returned HTTP {status}")));
    }
    let raw = response.body_mut().read_to_string().map_err(|_| {
        (
            UsageErrorKind::Network,
            "Could not read usage response".into(),
        )
    })?;
    parse_claude_usage_json(&raw)
}

fn retry_after(raw: &str, now: i64) -> Option<i64> {
    let raw = raw.trim();
    if let Ok(seconds) = raw.parse::<u64>() {
        return Some(now.saturating_add(i64::try_from(seconds).unwrap_or(i64::MAX)));
    }
    let date = httpdate::parse_http_date(raw).ok()?;
    Some(date.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64)
}

fn classify_status(status: u16) -> Option<UsageErrorKind> {
    match status {
        200..=299 => None,
        401 | 403 => Some(UsageErrorKind::Expired),
        _ => Some(UsageErrorKind::HttpError),
    }
}

fn credential_from_json(value: &Value) -> Option<Credential> {
    let node = value.get("claudeAiOauth")?;
    let token = node.get("accessToken")?.as_str()?.trim();
    if token.is_empty() {
        return None;
    }
    let expires_at = [node, value].into_iter().find_map(|node| {
        ["expires", "expiresAt"].into_iter().find_map(|key| {
            node.get(key).and_then(timestamp).map(|expires| {
                if expires >= 100_000_000_000 {
                    expires / 1000
                } else {
                    expires
                }
            })
        })
    });
    Some(Credential {
        token: token.to_owned(),
        expires_at,
    })
}

fn resolve_credentials<'a>(
    home: &Path,
    profile: &'a Path,
    keychain: impl FnOnce() -> Option<Credential>,
) -> impl Iterator<Item = Credential> + 'a {
    // Never guess a custom profile's Keychain service or borrow another login.
    let primary = if profile == home.join(".claude") {
        keychain()
    } else {
        None
    };
    primary.into_iter().chain(
        std::iter::once_with(move || {
            let raw = std::fs::read(profile.join(".credentials.json")).ok()?;
            credential_from_json(&serde_json::from_slice(&raw).ok()?)
        })
        .flatten(),
    )
}

#[cfg(target_os = "macos")]
fn keychain_credentials() -> Option<Credential> {
    let mut command = Command::new("security");
    command.args([
        "find-generic-password",
        "-s",
        "Claude Code-credentials",
        "-w",
    ]);
    let raw = run_command(&mut command).ok()?;
    let value: Value = serde_json::from_str(&raw).ok()?;
    credential_from_json(&value)
}

#[cfg(not(target_os = "macos"))]
fn keychain_credentials() -> Option<Credential> {
    None
}

// Drain stdout concurrently so a full pipe cannot deadlock the timeout waiter.
fn run_command(command: &mut Command) -> Result<String, (UsageErrorKind, String)> {
    let deadline = std::time::Instant::now() + TIMEOUT;
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| {
            let kind = if error.kind() == std::io::ErrorKind::NotFound {
                UsageErrorKind::Unavailable
            } else {
                UsageErrorKind::Network
            };
            (kind, "Could not start usage command".into())
        })?;
    let mut stdout = child.stdout.take().expect("piped stdout");
    let reader = std::thread::spawn(move || {
        let mut raw = String::new();
        stdout.read_to_string(&mut raw).map(|_| raw)
    });
    let status =
        match child.wait_timeout(deadline.saturating_duration_since(std::time::Instant::now())) {
            Ok(Some(status)) => status,
            result => {
                let _ = child.kill();
                let _ = child.wait();
                // Do not join: a descendant may still hold the pipe open.
                drop(reader);
                return Err((
                    UsageErrorKind::Network,
                    if result.is_ok() {
                        "Usage command timed out"
                    } else {
                        "Could not wait for usage command"
                    }
                    .into(),
                ));
            }
        };
    if !status.success() {
        return Err((UsageErrorKind::Unavailable, "Usage command failed".into()));
    }
    // A descendant retaining stdout must not make a successful command hang either.
    while !reader.is_finished() {
        if std::time::Instant::now() >= deadline {
            return Err((UsageErrorKind::Network, "Usage output timed out".into()));
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    reader.join().ok().and_then(Result::ok).ok_or((
        UsageErrorKind::Unavailable,
        "Could not read usage output".into(),
    ))
}

fn fetch_agy() -> UsageResult {
    parse_agy_usage_json(&run_command(Command::new("agy").args(["usage", "--json"]))?)
}

fn json(raw: &str) -> Result<Value, (UsageErrorKind, String)> {
    serde_json::from_str(raw)
        .map_err(|_| (UsageErrorKind::Unavailable, "Invalid usage JSON".into()))
}

fn checked_windows(windows: Vec<UsageWindow>) -> UsageResult {
    if windows.is_empty() {
        Err((
            UsageErrorKind::Unavailable,
            "No usage windows in response".into(),
        ))
    } else {
        Ok(windows)
    }
}

fn number(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str()?.trim_end_matches('%').parse().ok())
        .filter(|v| v.is_finite())
}

fn timestamp(value: &Value) -> Option<i64> {
    value.as_i64().or_else(|| {
        value
            .as_str()
            .and_then(|s| s.parse().ok().or_else(|| parse_rfc3339(s)))
    })
}

fn window(label: String, percent: f64, value: &Value) -> UsageWindow {
    UsageWindow {
        label,
        percent: percent.clamp(0.0, 100.0),
        resets_at: [
            "resets_at",
            "reset_at",
            "resetAt",
            "resetsAt",
            "reset_time",
            "reset_timestamp",
        ]
        .iter()
        .find_map(|key| value.get(*key).and_then(timestamp)),
    }
}

pub fn parse_claude_usage_json(raw: &str) -> UsageResult {
    let value = json(raw)?;
    let mut windows = Vec::new();
    if let Some(object) = value.as_object() {
        for (key, value) in object {
            let Some(percent) = value.get("utilization").and_then(number) else {
                continue;
            };
            let label = match key.as_str() {
                "five_hour" => "5hr",
                "seven_day" => "1week",
                "seven_day_sonnet" => "sonnet",
                "seven_day_opus" => "opus",
                other => other,
            };
            windows.push(window(label.into(), percent, value));
        }
    }
    checked_windows(windows)
}

pub fn parse_agy_usage_json(raw: &str) -> UsageResult {
    fn collect(value: &Value, label: &str, windows: &mut Vec<UsageWindow>) {
        if let Some(array) = value.as_array() {
            for value in array {
                collect(value, label, windows);
            }
            return;
        }
        let Some(object) = value.as_object() else {
            return;
        };
        let explicit = ["percent", "used_percent", "usage_percent", "utilization"]
            .iter()
            .find_map(|key| value.get(*key).and_then(number));
        let total = ["limit", "total", "capacity"]
            .iter()
            .find_map(|key| value.get(*key).and_then(number));
        let used = value.get("used").and_then(number);
        let remaining = value.get("remaining").and_then(number);
        let percent = explicit.or_else(|| {
            if let Some(total) = total.filter(|t| *t > 0.0) {
                used.map(|u| u / total * 100.0)
                    .or_else(|| remaining.map(|r| (1.0 - r / total) * 100.0))
            } else {
                used.or_else(|| remaining.map(|r| 100.0 - r))
            }
        });
        if let Some(percent) = percent {
            let label = ["label", "name", "model", "id"]
                .iter()
                .find_map(|key| value.get(*key).and_then(Value::as_str))
                .unwrap_or(label);
            windows.push(window(label.into(), percent, value));
            return;
        }
        for (key, child) in object {
            collect(child, key, windows);
        }
    }
    let mut windows = Vec::new();
    let root = json(raw)?;
    if let Some(groups) = root
        .pointer("/command/data/groups")
        .and_then(Value::as_array)
    {
        for group in groups {
            let name = match group.get("name").and_then(Value::as_str).unwrap_or("agy") {
                "Gemini Models" => "Gemini",
                "Claude and GPT models" => "Claude/GPT",
                name => name,
            };
            for bucket in group
                .get("buckets")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let Some(fraction) = bucket
                    .get("remaining_fraction")
                    .and_then(number)
                    .filter(|f| (0.0..=1.0).contains(f))
                else {
                    continue;
                };
                let period = match bucket.get("window").and_then(Value::as_str).unwrap_or("?") {
                    "weekly" => "1week",
                    "5h" => "5hr",
                    other => other,
                };
                windows.push(window(
                    format!("{period} {name}"),
                    (1.0 - fraction) * 100.0,
                    bucket,
                ));
            }
        }
    }
    if windows.is_empty() {
        collect(&root, "usage", &mut windows);
    }
    checked_windows(windows)
}

/// Strict Gregorian RFC3339 parser, including fractional seconds and numeric offsets.
pub fn parse_rfc3339(raw: &str) -> Option<i64> {
    let b = raw.as_bytes();
    if b.len() < 20
        || b[4] != b'-'
        || b[7] != b'-'
        || !matches!(b[10], b'T' | b't')
        || b[13] != b':'
        || b[16] != b':'
    {
        return None;
    }
    let n = |start: usize, end: usize| -> Option<i64> {
        let digits = b.get(start..end)?;
        if !digits.iter().all(u8::is_ascii_digit) {
            return None;
        }
        digits.iter().try_fold(0_i64, |v, d| {
            v.checked_mul(10)?.checked_add(i64::from(d - b'0'))
        })
    };
    let (year, month, day) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    let (hour, minute, second) = (n(11, 13)?, n(14, 16)?, n(17, 19)?);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        _ => return None,
    };
    if day < 1 || day > max_day || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let mut pos = 19;
    if b.get(pos) == Some(&b'.') {
        pos += 1;
        let start = pos;
        while b.get(pos).is_some_and(u8::is_ascii_digit) {
            pos += 1;
        }
        if start == pos {
            return None;
        }
    }
    let offset = match b.get(pos)? {
        b'Z' | b'z' if pos + 1 == b.len() => 0,
        sign @ (b'+' | b'-') if pos + 6 == b.len() && b[pos + 3] == b':' => {
            let h = n(pos + 1, pos + 3)?;
            let m = n(pos + 4, pos + 6)?;
            if h > 23 || m > 59 {
                return None;
            }
            (h * 3600 + m * 60) * if *sign == b'+' { 1 } else { -1 }
        }
        _ => return None,
    };
    // Civil date to days since 1970-01-01 (400-year Gregorian eras).
    let y = year - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let days = era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468;
    Some(days * 86400 + hour * 3600 + minute * 60 + second - offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc3339_dates() {
        assert_eq!(parse_rfc3339("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_rfc3339("1970-01-01T01:30:00.123+01:30"), Some(0));
        assert_eq!(parse_rfc3339("1969-12-31T23:00:00-01:00"), Some(0));
        assert_eq!(parse_rfc3339("2024-02-29T00:00:00Z"), Some(1709164800));
        for raw in [
            "2023-02-29T00:00:00Z",
            "2024-01-01T24:00:00Z",
            "2024-01-01T00:00:00.Z",
            "2024-01-01T00:00:00+24:00",
            "éééééééééé",
        ] {
            assert_eq!(parse_rfc3339(raw), None);
        }
    }

    #[test]
    fn claude_json() {
        let windows = parse_claude_usage_json(r#"{"five_hour":{"utilization":12.345,"resets_at":"1970-01-01T01:00:00Z"},"seven_day":{"utilization":40},"seven_day_sonnet":null,"seven_day_opus":{"utilization":55}}"#).unwrap();
        assert_eq!(windows[0].label, "5hr");
        assert_eq!(windows[0].percent, 12.345);
        assert_eq!(windows[0].resets_at, Some(3600));
        assert!(windows.iter().any(|w| w.label == "1week"));
        assert!(windows.iter().any(|w| w.label == "opus"));
        assert!(parse_claude_usage_json("{}").is_err());
    }

    #[test]
    fn agy_grouped_quotas() {
        let windows = parse_agy_usage_json(r#"{"command":{"data":{"groups":[
            {"name":"Gemini Models","buckets":[{"window":"weekly","remaining_fraction":0.75,"reset_time":"1970-01-01T00:01:00Z"},{"window":"5h","remaining_fraction":0}]},
            {"name":"Claude and GPT models","buckets":[{"window":"weekly","remaining_fraction":1},{"window":"5h","remaining_fraction":-1}]}
        ]}}}"#).unwrap();
        assert_eq!(windows.len(), 3);
        assert_eq!(windows[0].label, "1week Gemini");
        assert_eq!(windows[0].percent, 25.0);
        assert_eq!(windows[0].resets_at, Some(60));
        assert_eq!(windows[1].percent, 100.0);
        assert_eq!(windows[2].label, "1week Claude/GPT");
        assert_eq!(windows[2].percent, 0.0);
        assert_eq!(windows[2].resets_at, None);
    }

    #[test]
    fn agy_json_shapes() {
        for raw in [
            r#"[{"label":"model","percent":25,"resets_at":100}]"#,
            r#"{"windows":[{"name":"model","used":25,"total":100,"reset_at":100}]}"#,
            r#"{"quotas":{"model":{"remaining":75,"limit":100,"resetAt":100}}}"#,
            r#"{"models":[{"model":"model","remaining":75,"resets_at":"1970-01-01T00:01:40Z"}]}"#,
            r#"{"limits":{"model":{"used_percent":"25%","resets_at":100}}}"#,
        ] {
            let windows = parse_agy_usage_json(raw).unwrap();
            assert_eq!(
                windows,
                vec![UsageWindow {
                    label: "model".into(),
                    percent: 25.0,
                    resets_at: Some(100)
                }]
            );
        }
        assert!(parse_agy_usage_json("not json").is_err());
        assert!(parse_agy_usage_json("{}").is_err());
    }

    #[test]
    fn usage_ignores_pi_even_when_native_credentials_are_missing() {
        let dir = std::env::temp_dir().join(format!("pmux-credentials-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(".pi/agent")).unwrap();
        std::fs::write(
            dir.join(".pi/agent/auth.json"),
            r#"{"anthropic":{"access":"pi-claude"},"openai-codex":{"access":"pi-codex"}}"#,
        )
        .unwrap();
        let default = dir.join(".claude");
        let custom = dir.join("custom");
        let candidates = resolve_credentials(&dir, &default, || None);
        assert_eq!(
            try_credentials(candidates, |_| panic!("unexpected request"))
                .unwrap_err()
                .0,
            UsageErrorKind::NoAuth
        );
        std::fs::create_dir_all(&default).unwrap();
        std::fs::write(
            default.join(".credentials.json"),
            r#"{"claudeAiOauth":{"accessToken":"file"}}"#,
        )
        .unwrap();
        let mut candidates = resolve_credentials(&dir, &default, || {
            Some(Credential {
                token: "keychain".into(),
                expires_at: None,
            })
        });
        assert_eq!(candidates.next().unwrap().token, "keychain");
        assert_eq!(candidates.next().unwrap().token, "file");
        assert!(candidates.next().is_none());
        assert!(
            resolve_credentials(&dir, &custom, || panic!("wrong keychain"))
                .next()
                .is_none()
        );
        std::fs::create_dir_all(&custom).unwrap();
        std::fs::write(
            custom.join(".credentials.json"),
            r#"{"claudeAiOauth":{"accessToken":"custom"}}"#,
        )
        .unwrap();
        assert_eq!(
            resolve_credentials(&dir, &custom, || panic!("wrong keychain"))
                .next()
                .unwrap()
                .token,
            "custom"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn expired_or_rejected_credentials_fall_through() {
        for (key, expiry) in [
            ("expires", 1_000_000_000_i64),
            ("expiresAt", 1_000_000_000_000),
        ] {
            let expired = credential_from_json(
                &serde_json::json!({"claudeAiOauth":{"accessToken":"expired",key:expiry}}),
            )
            .unwrap();
            assert_eq!(expired.expires_at, Some(1_000_000_000));
            let candidate = |token: &str| Credential {
                token: token.into(),
                expires_at: None,
            };
            let mut attempts = vec![];
            try_credentials([expired, candidate("rejected"), candidate("valid")], |c| {
                attempts.push(c.token.clone());
                if c.token == "rejected" {
                    Err((UsageErrorKind::Expired, "Rejected".into()))
                } else {
                    Ok(vec![])
                }
            })
            .unwrap();
            assert_eq!(attempts, ["rejected", "valid"]);
        }
        let expired = Credential {
            token: "expired".into(),
            expires_at: Some(0),
        };
        assert_eq!(
            try_credentials([expired], |_| panic!("expired token requested"))
                .unwrap_err()
                .0,
            UsageErrorKind::Expired
        );
        assert_eq!(
            try_credentials([], |_| unreachable!()).unwrap_err().0,
            UsageErrorKind::NoAuth
        );
    }

    #[test]
    fn errors_classified() {
        assert_eq!(classify_status(200), None);
        assert_eq!(classify_status(401), Some(UsageErrorKind::Expired));
        assert_eq!(classify_status(403), Some(UsageErrorKind::Expired));
        assert_eq!(retry_after("120", 100), Some(220));
        assert_eq!(retry_after("Thu, 01 Jan 1970 00:05:00 GMT", 100), Some(300));
        assert_eq!(retry_after("bad", 100), None);
        assert_eq!(classify_status(503), Some(UsageErrorKind::HttpError));
        assert_eq!(
            run_command(&mut Command::new("/nonexistent/pmux-usage-command"))
                .unwrap_err()
                .0,
            UsageErrorKind::Unavailable
        );
    }
}
