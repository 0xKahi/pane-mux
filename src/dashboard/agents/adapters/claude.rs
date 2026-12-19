use super::{
    Telemetry, TelemetryCache, cached_parse, files, json, newest, number, parse, percentage, string,
};
use crate::dashboard::types::Harness;
use crate::dashboard::types::ThinkingLevel;
use std::path::{Path, PathBuf};

pub fn parse_claude_transcript(path: &Path) -> Telemetry {
    parse(path, Harness::Claude, None)
}

pub fn resolve(home: &Path, pid: Option<u32>, cwd: Option<&str>) -> Telemetry {
    resolve_cached(home, pid, cwd, &mut None)
}
pub(super) fn resolve_cached(
    home: &Path,
    pid: Option<u32>,
    cwd: Option<&str>,
    cache: &mut Option<TelemetryCache>,
) -> Telemetry {
    let root = home.join(".claude");
    let state = pid.and_then(|pid| json(&root.join(format!("sessions/{pid}.json"))));
    let session = state
        .as_ref()
        .and_then(|v| string(v, &["sessionId", "session_id", "id"]));
    let cwd = state
        .as_ref()
        .and_then(|v| string(v, &["cwd", "projectPath", "project_path"]))
        .or_else(|| cwd.map(str::to_owned));
    let encoded = state
        .as_ref()
        .and_then(|v| string(v, &["encoded_project", "project"]))
        .or_else(|| {
            cwd.map(|c| {
                c.chars()
                    .map(|c| {
                        if c.is_alphanumeric() || c == '-' {
                            c
                        } else {
                            '-'
                        }
                    })
                    .collect()
            })
        });
    let explicit = state
        .as_ref()
        .and_then(|v| string(v, &["transcript_path", "sessionFile", "path"]))
        .map(PathBuf::from)
        .filter(|p| p.is_file());
    let path = explicit.or_else(|| {
        let dir = root.join("projects").join(encoded?);
        newest(files(&dir).into_iter().filter(|p| {
            p.extension().is_some_and(|e| e == "jsonl")
                && session
                    .as_ref()
                    .is_none_or(|s| p.file_stem().is_some_and(|n| n == s.as_str()))
        }))
    });
    let mut t = path.map_or_else(Telemetry::default, |p| {
        cached_parse(&p, Harness::Claude, None, cache)
    });
    if let Some(v) = session.and_then(|s| json(&root.join(format!("state/statusline/{s}.json")))) {
        if let Some(m) = string(&v, &["model", "model_id"])
            .or_else(|| string(&v["model"], &["id"]))
            .filter(|m| m != "<synthetic>")
        {
            t.model = Some(m);
        }
        if let Some(e) = string(&v, &["effort", "thinkingLevel"]) {
            t.thinking = ThinkingLevel::parse(&e).or(t.thinking);
        }
        let context = v.get("context_window").unwrap_or(&v);
        if let Some(p) = context
            .get("used_percentage")
            .or_else(|| context.get("context_percent"))
            .and_then(serde_json::Value::as_f64)
        {
            t.context_percent = Some(p.round().clamp(0.0, 100.0) as u8);
        } else {
            let usage = context.get("current_usage").unwrap_or(context);
            if let (Some(n), Some(w)) = (
                number(usage, &["input_tokens"]),
                number(context, &["contextWindow", "context_window_size"]),
            ) {
                let n = n
                    .saturating_add(number(usage, &["cache_read_input_tokens"]).unwrap_or(0))
                    .saturating_add(number(usage, &["cache_creation_input_tokens"]).unwrap_or(0));
                t.context_percent = percentage(n, w);
            }
        }
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dashboard::agents::adapters::tests::Fixture;
    #[test]
    fn transcript_and_session() {
        let f = Fixture::new();
        let p = f.file(".claude/projects/-tmp-work/s.jsonl", "{\"type\":\"assistant\",\"message\":{\"role\":\"assistant\",\"model\":\"claude-sonnet\",\"effort\":\"medium\",\"usage\":{\"input_tokens\":10000,\"cache_read_input_tokens\":20000,\"cache_creation_input_tokens\":10000}}}\n");
        assert_eq!(parse_claude_transcript(&p).context_percent, Some(20));
        assert!(resolve(&f.0, None, None).transcript_path.is_none());
        assert!(
            resolve(&f.0, None, Some("/other"))
                .transcript_path
                .is_none()
        );
        f.file(
            ".claude/sessions/42.json",
            "{\"sessionId\":\"s\",\"cwd\":\"/tmp/work\"}",
        );
        f.file(
            ".claude/state/statusline/s.json",
            "{\"used_percentage\":33}",
        );
        assert_eq!(resolve(&f.0, Some(42), None).context_percent, Some(33));
        assert!(
            parse_claude_transcript(&f.0.join("missing"))
                .model
                .is_none()
        );
        assert!(
            parse_claude_transcript(&f.file("bad", "{bad}"))
                .model
                .is_none()
        );
    }
}
