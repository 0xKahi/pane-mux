//! Read-only local telemetry readers. Missing and malformed data is optional.
pub mod antigravity;
pub mod claude;
pub mod codex;
pub mod pi;

use super::discovery::DiscoveredAgent;
use crate::dashboard::types::{AgentState, Harness, ThinkingLevel};
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Debug, Default, Clone)]
pub struct Telemetry {
    pub model: Option<String>,
    pub thinking: Option<ThinkingLevel>,
    pub context_percent: Option<u8>,
    pub transcript_path: Option<PathBuf>,
    pub inferred_state: Option<AgentState>,
}

pub fn known_context_window(model: &str) -> Option<u64> {
    let model = model.to_ascii_lowercase();
    if model.starts_with("gemini-") {
        Some(1_048_576)
    } else if model.starts_with("claude-") {
        Some(if model.contains("1m") {
            1_000_000
        } else {
            200_000
        })
    } else if model.starts_with("gpt-5") || model.starts_with("codex") {
        Some(400_000)
    } else if model.starts_with("o3") || model.starts_with("o4") {
        Some(200_000)
    } else {
        None
    }
}

/// Cached transcript telemetry, scoped to one dashboard block by AgentTracker.
#[derive(Debug, Clone)]
pub(crate) struct TelemetryCache {
    path: PathBuf,
    len: u64,
    modified: Option<std::time::SystemTime>,
    telemetry: Telemetry,
    pi: Option<Box<pi::SessionIndex>>,
}
pub fn read_agent(agent: &DiscoveredAgent) -> Telemetry {
    read_agent_cached(agent, &mut None)
}
pub(crate) fn read_agent_cached(
    agent: &DiscoveredAgent,
    cache: &mut Option<TelemetryCache>,
) -> Telemetry {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return Telemetry::default();
    };
    match agent.harness {
        Harness::Pi => pi::resolve_cached(&home, agent.pid, agent.cwd.as_deref(), cache),
        Harness::Claude => claude::resolve_cached(&home, agent.pid, agent.cwd.as_deref(), cache),
        Harness::Codex => codex::resolve_cached(&home, agent.cwd.as_deref(), cache),
        Harness::Antigravity => {
            antigravity::resolve_cached(&home, agent.pid, agent.cwd.as_deref(), cache)
        }
    }
}
pub(super) fn cached_parse(
    path: &Path,
    harness: Harness,
    window: Option<u64>,
    cache: &mut Option<TelemetryCache>,
) -> Telemetry {
    cached_read(path, cache, || parse(path, harness, window))
}

fn cached_read(
    path: &Path,
    cache: &mut Option<TelemetryCache>,
    read: impl FnOnce() -> Telemetry,
) -> Telemetry {
    let Ok(meta) = path.metadata() else {
        *cache = None;
        return Telemetry::default();
    };
    let modified = meta.modified().ok();
    if let Some(cached) = cache
        .as_ref()
        .filter(|c| c.path == path && c.len == meta.len() && c.modified == modified)
    {
        return cached.telemetry.clone();
    }
    let telemetry = read();
    *cache = Some(TelemetryCache {
        path: path.to_owned(),
        len: meta.len(),
        modified,
        telemetry: telemetry.clone(),
        pi: None,
    });
    telemetry
}

pub(super) fn json(path: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}
pub(super) fn files(path: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(path)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .collect()
}
pub(super) fn newest(paths: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    paths
        .into_iter()
        .filter(|p| p.is_file())
        .max_by_key(|p| p.metadata().and_then(|m| m.modified()).ok())
}
pub(super) fn string(value: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|k| value.get(k)?.as_str().map(str::to_owned))
}
pub(super) fn number(value: &Value, keys: &[&str]) -> Option<u64> {
    keys.iter().find_map(|k| value.get(k)?.as_u64())
}
pub(super) fn percentage(used: u64, window: u64) -> Option<u8> {
    (window > 0).then(|| {
        ((used as f64 / window as f64) * 100.0)
            .round()
            .clamp(0.0, 100.0) as u8
    })
}

/// Bound startup and polling reads even for multi-megabyte transcripts.
fn tail(path: &Path) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let start = len.saturating_sub(256 * 1024);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = Vec::new();
    file.take(256 * 1024).read_to_end(&mut bytes).ok()?;
    let start = if start > 0 {
        bytes
            .iter()
            .position(|b| *b == b'\n')
            .map_or(bytes.len(), |n| n + 1)
    } else {
        0
    };
    Some(String::from_utf8_lossy(&bytes[start..]).into_owned())
}

fn model(v: &Value) -> Option<String> {
    string(v, &["model", "modelId", "model_id"]).filter(|m| m != "<synthetic>")
}
fn effort(v: &Value) -> Option<ThinkingLevel> {
    string(
        v,
        &[
            "thinkingLevel",
            "thinking_level",
            "reasoning_effort",
            "effort",
        ],
    )
    .as_deref()
    .and_then(ThinkingLevel::parse)
}
fn context_window(v: &Value) -> Option<u64> {
    number(
        v,
        &[
            "contextWindow",
            "context_window",
            "model_context_window",
            "context_window_size",
        ],
    )
}
fn sum_usage(v: &Value, inputs: &[&str], caches: &[&str]) -> Option<u64> {
    number(v, inputs).map(|n| {
        caches
            .iter()
            .filter_map(|k| v.get(k).and_then(Value::as_u64))
            .fold(n, u64::saturating_add)
    })
}

/// Extract only documented telemetry locations, never arbitrary tool payloads.
pub(super) fn parse(path: &Path, harness: Harness, default_window: Option<u64>) -> Telemetry {
    if harness == Harness::Pi {
        return pi::parse_pi_transcript(path);
    }
    let Some(contents) = tail(path) else {
        return Telemetry::default();
    };
    let mut t = Telemetry {
        transcript_path: Some(path.to_owned()),
        ..Telemetry::default()
    };
    let mut used = None;
    let mut window = default_window;
    for line in contents.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let kind = v["type"].as_str().unwrap_or_default();
        match harness {
            Harness::Pi => unreachable!(),
            Harness::Claude => {
                if matches!(
                    kind,
                    "session" | "model_change" | "thinking_level_change" | "thinking_change"
                ) {
                    if let Some(id) = model(&v) {
                        t.model = Some(id);
                    }
                    t.thinking = effort(&v).or(t.thinking);
                    window = context_window(&v).or(window);
                }
                let message = &v["message"];
                if message["role"] == "assistant" || kind == "assistant" {
                    if let Some(id) = model(message) {
                        t.model = Some(id);
                    }
                    t.thinking = effort(message).or(t.thinking);
                    let usage = &message["usage"];
                    let n = sum_usage(
                        usage,
                        &["input_tokens"],
                        &["cache_read_input_tokens", "cache_creation_input_tokens"],
                    );
                    used = n.or(used);
                    window = context_window(usage)
                        .or_else(|| context_window(message))
                        .or(window);
                }
            }
            Harness::Codex => {
                let payload = v.get("payload").unwrap_or(&v);
                if matches!(kind, "session_meta" | "turn_context") {
                    t.model = model(payload).or(t.model);
                    t.thinking = effort(payload).or(t.thinking);
                    window = context_window(payload).or(window);
                }
                let info = payload
                    .get("info")
                    .or_else(|| v.get("info"))
                    .unwrap_or(&Value::Null);
                used = number(&info["last_token_usage"], &["input_tokens"]).or(used);
                window = context_window(info).or(window);
                if kind == "event_msg" {
                    t.inferred_state = match payload["type"].as_str().unwrap_or_default() {
                        "task_complete" | "turn_aborted" => Some(AgentState::Done),
                        "task_started" | "turn_started" => Some(AgentState::Working),
                        _ => t.inferred_state,
                    };
                }
            }
            Harness::Antigravity => {
                if !matches!(kind, "tool_call" | "tool_result") && v["role"] != "tool" {
                    t.model = model(&v).or(t.model);
                    t.thinking = effort(&v).or(t.thinking);
                    let usage = v
                        .get("usageMetadata")
                        .or_else(|| v.get("usage"))
                        .unwrap_or(&Value::Null);
                    used = sum_usage(
                        usage,
                        &["input_tokens", "inputTokens", "promptTokenCount", "input"],
                        &["cacheRead", "cacheWrite"],
                    )
                    .or(used);
                    window = context_window(usage)
                        .or_else(|| context_window(&v))
                        .or(window);
                }
            }
        }
    }
    t.context_percent = used.and_then(|n| {
        percentage(
            n,
            window.or_else(|| t.model.as_deref().and_then(known_context_window))?,
        )
    });
    if harness == Harness::Antigravity && t.thinking.is_none() {
        t.thinking = t
            .model
            .as_deref()
            .and_then(|m| m.rsplit('-').next())
            .and_then(ThinkingLevel::parse);
    }
    t
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    pub struct Fixture(pub PathBuf);
    impl Fixture {
        pub fn new() -> Self {
            let p = std::env::temp_dir().join(format!(
                "pmux-agents-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&p).unwrap();
            Self(p)
        }
        pub fn file(&self, name: &str, data: &str) -> PathBuf {
            let p = self.0.join(name);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, data).unwrap();
            p
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn rounded_percentages() {
        assert_eq!(percentage(335, 1000), Some(34));
        assert_eq!(percentage(1, 3), Some(33));
        assert_eq!(percentage(2, 3), Some(67));
        assert_eq!(percentage(u64::MAX, 1), Some(100));
        assert_eq!(percentage(1, 0), None);
    }
    #[test]
    fn bounded_lossy_tail_and_cache_invalidation() {
        use std::io::Write;
        let f = Fixture::new();
        let data = "x".repeat(1024 * 1024)
            + "\n"
            + r#"{"type":"assistant","message":{"model":"claude-sonnet","usage":{"input_tokens":67000}}}"#
            + "\n";
        let p = f.file("large", &data);
        let mut file = std::fs::OpenOptions::new().append(true).open(&p).unwrap();
        file.write_all(b"\xff\n").unwrap();
        let t = parse(&p, Harness::Claude, None);
        assert_eq!(t.transcript_path.as_deref(), Some(p.as_path()));
        assert_eq!(t.context_percent, Some(34));
        assert!(tail(&p).unwrap().len() <= 256 * 1024);
        let mut cache = None;
        cached_parse(&p, Harness::Claude, None, &mut cache);
        cache.as_mut().unwrap().telemetry.model = Some("cached sentinel".into());
        assert_eq!(
            cached_parse(&p, Harness::Claude, None, &mut cache)
                .model
                .as_deref(),
            Some("cached sentinel")
        );
        file.write_all(b"{}\n").unwrap();
        assert_eq!(
            cached_parse(&p, Harness::Claude, None, &mut cache)
                .model
                .as_deref(),
            Some("claude-sonnet")
        );
        // A changed mtime invalidates even when length is unchanged.
        cache.as_mut().unwrap().modified = Some(std::time::UNIX_EPOCH);
        cache.as_mut().unwrap().telemetry.model = Some("stale".into());
        assert_eq!(
            cached_parse(&p, Harness::Claude, None, &mut cache)
                .model
                .as_deref(),
            Some("claude-sonnet")
        );
        let other = f.file("other", "{}\n");
        assert!(
            cached_parse(&other, Harness::Claude, None, &mut cache)
                .model
                .is_none()
        );
    }
    #[test]
    fn telemetry_ignores_tool_arguments_costs_and_synthetic_models() {
        use serde_json::json;
        let f = Fixture::new();
        for harness in [Harness::Pi, Harness::Claude] {
            let usage = if harness == Harness::Pi {
                json!({"input":10000,"cacheRead":20000,"cacheWrite":10000,"cost":{"input":999999}})
            } else {
                json!({"input_tokens":10000,"cache_read_input_tokens":20000,"cache_creation_input_tokens":10000,"cost":{"input_tokens":999999}})
            };
            let data = [
                json!({"type":"assistant","message":{"role":"assistant","model":"claude-sonnet","usage":usage,"content":[{"type":"tool_use","input":{"model":"evil","usage":{"input":999999,"input_tokens":999999},"contextWindow":1}}]}}),
                json!({"type":"user","message":{"role":"user","model":"evil","usage":{"input":999999,"input_tokens":999999}},"toolUseResult":{"model":"evil","usage":{"input_tokens":999999}}}),
                json!({"type":"assistant","message":{"role":"assistant","model":"<synthetic>"}}),
            ].into_iter().map(|v| format!("{v}\n")).collect::<String>();
            let t = parse(&f.file(harness.as_str(), &data), harness, None);
            assert_eq!(t.model.as_deref(), Some("claude-sonnet"));
            assert_eq!(t.context_percent, Some(20));
        }
        let data = [
            json!({"type":"turn_context","payload":{"model":"gpt-5"}}),
            json!({"type":"event_msg","payload":{"info":{"last_token_usage":{"input_tokens":100000},"total_token_usage":{"input_tokens":900000},"model_context_window":400000}}}),
            json!({"type":"response_item","payload":{"type":"function_call","arguments":{"model":"evil","input_tokens":999999}}}),
        ].into_iter().map(|v| format!("{v}\n")).collect::<String>();
        let t = parse(&f.file("codex", &data), Harness::Codex, None);
        assert_eq!(t.model.as_deref(), Some("gpt-5"));
        assert_eq!(t.context_percent, Some(25));
        let data = "{\"model\":\"gemini-2.5-pro\",\"usageMetadata\":{\"promptTokenCount\":524288,\"cost\":{\"input_tokens\":999999}},\"tool_use\":{\"input\":{\"model\":\"evil\",\"usage\":{\"input_tokens\":999999}}}}\n";
        let t = parse(&f.file("agy", data), Harness::Antigravity, None);
        assert_eq!(t.model.as_deref(), Some("gemini-2.5-pro"));
        assert_eq!(t.context_percent, Some(50));
    }
    #[test]
    fn windows() {
        assert_eq!(known_context_window("gemini-2.5-pro"), Some(1_048_576));
        assert_eq!(known_context_window("claude-sonnet-1m"), Some(1_000_000));
        assert_eq!(known_context_window("gpt-5"), Some(400_000));
        assert_eq!(known_context_window("unknown"), None);
    }
}
