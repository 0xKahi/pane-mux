use super::{Telemetry, TelemetryCache, files, json, newest, string};
use serde_json::Value;
use std::{
    collections::HashMap,
    fs::File,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    time::SystemTime,
};

mod transcript;
use transcript::Transcript;

pub fn parse_pi_transcript(path: &Path) -> Telemetry {
    read_session(path, None, &mut None)
}

pub fn resolve(home: &Path, pid: Option<u32>, cwd: Option<&str>) -> Telemetry {
    resolve_in(home, None, None, pid, cwd, &mut None)
}
pub(super) fn resolve_cached(
    home: &Path,
    pid: Option<u32>,
    cwd: Option<&str>,
    cache: &mut Option<TelemetryCache>,
) -> Telemetry {
    let dir = |key| {
        std::env::var_os(key)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .map(|p| p.strip_prefix("~").map(|rest| home.join(rest)).unwrap_or(p))
    };
    resolve_in(
        home,
        dir("PI_CODING_AGENT_DIR"),
        dir("PI_CODING_AGENT_SESSION_DIR"),
        pid,
        cwd,
        cache,
    )
}

fn resolve_in(
    home: &Path,
    agent_dir: Option<PathBuf>,
    session_dir: Option<PathBuf>,
    pid: Option<u32>,
    cwd: Option<&str>,
    cache: &mut Option<TelemetryCache>,
) -> Telemetry {
    // Quick Terminal may not inherit the shell's Pi profile. Never mix an
    // explicitly selected profile with transcripts from another one.
    let roots = match agent_dir {
        Some(root) => vec![root],
        None => vec![home.join(".pi/agent"), home.join(".config/pi/agent")],
    };
    let by_pid = roots.iter().find_map(|root| {
        let state = json(&root.join(format!("state/rex/{}.json", pid?)))?;
        let path = PathBuf::from(string(&state, &["sessionFile", "session_file", "path"])?);
        path.is_file().then_some((root, path))
    });
    let selected = by_pid.or_else(|| {
        let cwd = Path::new(cwd?);
        if let Some(dir) = session_dir {
            let path =
                newest(files(&dir).into_iter().filter(|p| {
                    p.extension().is_some_and(|e| e == "jsonl") && matches_cwd(p, cwd)
                }))?;
            let root = roots
                .iter()
                .find(|r| r.join("models.json").is_file() || r.join("models-store.json").is_file())
                .unwrap_or(&roots[0]);
            return Some((root, path));
        }
        let encoded = cwd
            .to_str()?
            .trim_matches('/')
            .replace(['/', '\\', ':'], "-");
        roots
            .iter()
            .filter_map(|root| {
                let sessions = root.join("sessions");
                let path = newest(
                    files(&sessions.join(format!("--{encoded}--")))
                        .into_iter()
                        .filter(|p| p.extension().is_some_and(|e| e == "jsonl")),
                )?;
                Some((root, path))
            })
            .max_by_key(|(_, path)| path.metadata().and_then(|m| m.modified()).ok())
    });
    selected.map_or_else(Telemetry::default, |(root, path)| {
        read_session(&path, Some(root), cache)
    })
}

fn matches_cwd(path: &Path, cwd: &Path) -> bool {
    let Ok(file) = File::open(path) else {
        return false;
    };
    let mut header = String::new();
    if BufReader::new(file.take(65536))
        .read_line(&mut header)
        .is_err()
    {
        return false;
    }
    serde_json::from_str::<Value>(&header).is_ok_and(|v| {
        v["type"] == "session" && v["cwd"].as_str().is_some_and(|p| Path::new(p) == cwd)
    })
}

#[derive(Debug, Clone, Default)]
pub(super) struct SessionIndex {
    transcript: Transcript,
    config: Vec<(PathBuf, Option<(u64, SystemTime)>)>,
    windows: HashMap<String, HashMap<String, u64>>,
}

impl SessionIndex {
    fn refresh_windows(&mut self, root: &Path) -> bool {
        let config: Vec<_> = ["models-store.json", "models.json"]
            .map(|name| {
                let path = root.join(name);
                let stamp = path
                    .metadata()
                    .ok()
                    .and_then(|m| Some((m.len(), m.modified().ok()?)));
                (path, stamp)
            })
            .into();
        if self.config == config {
            return false;
        }
        self.config = config;
        self.windows.clear();
        // Keep only limits, never credentials or unrelated provider settings.
        for (i, (path, _)) in self.config.iter().enumerate() {
            let Some(data) = json(path) else { continue };
            let providers = if i == 0 { &data } else { &data["providers"] };
            let Some(providers) = providers.as_object() else {
                continue;
            };
            for (provider, settings) in providers {
                let windows = self.windows.entry(provider.clone()).or_default();
                if let Some(models) = settings["models"].as_array() {
                    for m in models {
                        if let (Some(id), Some(limit)) = (
                            m["id"].as_str(),
                            super::context_window(m).filter(|n| *n > 0),
                        ) {
                            windows.insert(id.into(), limit);
                        }
                    }
                }
                if let Some(overrides) = settings["modelOverrides"].as_object() {
                    for (id, m) in overrides {
                        if let Some(limit) = super::context_window(m).filter(|n| *n > 0) {
                            windows.insert(id.clone(), limit);
                        }
                    }
                }
            }
        }
        true
    }
}

fn read_session(path: &Path, root: Option<&Path>, cache: &mut Option<TelemetryCache>) -> Telemetry {
    let Ok(meta) = path.metadata() else {
        *cache = None;
        return Telemetry::default();
    };
    let modified = meta.modified().ok();
    let mut old = cache.take().filter(|c| c.path == path && c.pi.is_some());
    let mut index = old.as_mut().and_then(|c| c.pi.take()).unwrap_or_default();
    let refreshed = root.is_some_and(|root| index.refresh_windows(root));
    let unchanged = old
        .as_ref()
        .is_some_and(|c| c.len == meta.len() && c.modified == modified);
    if !unchanged {
        let append = old.as_ref().is_some_and(|c| c.len < meta.len());
        if index.transcript.update(path, meta.len(), append).is_err() {
            return Telemetry::default();
        }
    }
    let telemetry = if unchanged && !refreshed {
        old.unwrap().telemetry
    } else {
        index.transcript.telemetry(path, |provider, id| {
            index.windows.get(provider)?.get(id).copied()
        })
    };
    *cache = Some(TelemetryCache {
        path: path.into(),
        len: meta.len(),
        modified,
        telemetry: telemetry.clone(),
        pi: Some(index),
    });
    telemetry
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dashboard::{agents::adapters::tests::Fixture, types::ThinkingLevel};
    #[test]
    fn profile_sessions_use_provider_specific_window_and_explicit_limits_win() {
        let f = Fixture::new();
        let data = r#"{"type":"message","message":{"role":"assistant","model":"custom","provider":"second","thinkingLevel":"medium","usage":{"input":10000,"cacheRead":17000,"cacheWrite":200}}}"#;
        let p = f.file(".config/pi/agent/sessions/--tmp-work--/one.jsonl", data);
        f.file(".config/pi/agent/models-store.json", r#"{"first":{"models":[{"id":"custom","contextWindow":100000}]},"second":{"models":[{"id":"custom","contextWindow":272000}]}}"#);
        let t = resolve(&f.0, None, Some("/tmp/work"));
        assert_eq!(t.transcript_path, Some(p.clone()));
        assert_eq!(t.context_percent, Some(10));
        assert_eq!(t.thinking, Some(ThinkingLevel::Medium));
        let root = f.0.join("other");
        assert!(
            resolve_in(
                &f.0,
                Some(root.clone()),
                None,
                None,
                Some("/tmp/work"),
                &mut None
            )
            .transcript_path
            .is_none()
        );
        let other = f.file("other/sessions/--tmp-work--/two.jsonl", data);
        assert_eq!(
            resolve_in(&f.0, Some(root), None, None, Some("/tmp/work"), &mut None).transcript_path,
            Some(other)
        );
        std::fs::write(
            p,
            data.replace(
                r#""input":10000"#,
                r#""contextWindow":136000,"input":10000"#,
            ),
        )
        .unwrap();
        assert_eq!(
            resolve(&f.0, None, Some("/tmp/work")).context_percent,
            Some(20)
        );
    }

    #[test]
    fn context_tracks_latest_valid_usage_and_trailing_messages() {
        let f = Fixture::new();
        let data = r#"{"type":"session","contextWindow":1000}
{"type":"message","message":{"role":"assistant","usage":{"input":100,"output":50,"cacheRead":20,"cacheWrite":30}}}
"#;
        let pct = |data: &str| parse_pi_transcript(&f.file("usage.jsonl", data)).context_percent;
        assert_eq!(pct(data), Some(20));
        let data = format!(
            "{data}{}",
            r#"{"type":"message","message":{"role":"assistant","usage":{"totalTokens":300,"input":10}}}
{"type":"message","message":{"role":"toolResult","content":[{"type":"text","text":"1234567890123456789012345678901234567890"}]}}
{"type":"message","message":{"role":"assistant","stopReason":"error","usage":{"totalTokens":900}}}
"#
        );
        assert_eq!(pct(&data), Some(31));
        assert_eq!(pct(&format!("{data}{{\"type\":\"compaction\"}}")), None);
    }

    #[test]
    fn custom_directory_filters_cwd_and_refreshes_idle_model_overrides() {
        let f = Fixture::new();
        let p = f.file("shared/right.jsonl", r#"{"type":"session","cwd":"/work","model":"old","contextWindow":1000}
{"type":"model_change","provider":"a","modelId":"new"}
{"type":"message","message":{"role":"assistant","usage":{"totalTokens":0,"cacheRead":200,"output":100}}}"#);
        f.file("shared/wrong.jsonl", r#"{"type":"session","cwd":"/other"}"#);
        f.file(
            ".pi/agent/models-store.json",
            r#"{"a":{"models":[{"id":"new","contextWindow":3000}]}}"#,
        );
        let mut cache = None;
        let mut poll = || {
            resolve_in(
                &f.0,
                None,
                Some(f.0.join("shared")),
                None,
                Some("/work"),
                &mut cache,
            )
        };
        let t = poll();
        assert_eq!(t.transcript_path, Some(p));
        assert_eq!(t.context_percent, Some(10));
        f.file(
            ".pi/agent/models.json",
            r#"{"providers":{"a":{"modelOverrides":{"new":{"contextWindow":1500}}}}}"#,
        );
        assert_eq!(poll().context_percent, Some(20));
        f.file(
            ".pi/agent/models.json",
            r#"{"providers":{"a":{"models":[{"id":"new","contextWindow":6000}]}}}"#,
        );
        assert_eq!(poll().context_percent, Some(5));
    }

    #[test]
    fn large_result_and_branch_switch_keep_only_active_usage() {
        use std::io::Write;
        let f = Fixture::new();
        let p = f.file("tree.jsonl", r#"{"type":"session","contextWindow":10000}
{"type":"thinking_level_change","id":"a","parentId":null,"thinkingLevel":"medium"}
{"type":"message","id":"b","parentId":"a","message":{"role":"assistant","model":"active","usage":{"totalTokens":2000}}}
{"type":"model_change","id":"c","parentId":"b","modelId":"abandoned","contextWindow":10}
{"type":"compaction","id":"d","parentId":"c"}
"#);
        let mut cache = None;
        let mut poll = || read_session(&p, None, &mut cache);
        assert_eq!(poll().context_percent, None);
        let mut file = File::options().append(true).open(&p).unwrap();
        file.write_all(br#"{"type":"message","id":"e","parentId":"b","message":{"role":"toolResult","content":[{"type":"image","data":""#).unwrap();
        assert_eq!(poll().context_percent, None);
        file.write_all(&vec![b'x'; 300_000]).unwrap();
        file.write_all(b"\"}]}}\n").unwrap();
        let t = poll();
        assert_eq!(t.model.as_deref(), Some("active"));
        assert_eq!(t.thinking, Some(ThinkingLevel::Medium));
        assert_eq!(t.context_percent, Some(32));
        assert_eq!(parse_pi_transcript(&p).context_percent, Some(32));
    }

    #[test]
    fn estimates_trailing_content_and_recovers_after_edits_and_compaction() {
        let f = Fixture::new();
        let mut data = String::new();
        let mut check = |line: &str, expected| {
            data.push_str(line);
            data.push('\n');
            assert_eq!(
                parse_pi_transcript(&f.file("events.jsonl", &data)).context_percent,
                expected,
                "{line}"
            );
        };
        check(r#"{"type":"session","contextWindow":100}"#, None);
        check(
            r#"{"type":"message","id":"a","message":{"role":"assistant","usage":{"totalTokens":20},"content":[{"type":"text","text":"test"}]}}"#,
            Some(20),
        );
        check(r#"{"type":"custom_message","content":"😀😀😀"}"#, Some(22));
        check(r#"{"type":"branch_summary","summary":"12345"}"#, Some(24));
        check(
            r#"{"type":"message","message":{"role":"assistant","stopReason":"aborted","usage":{"totalTokens":90},"content":[{"type":"thinking","thinking":"1234"},{"type":"toolCall","name":"ls","arguments":{}}]}}"#,
            Some(26),
        );
        check(
            r#"{"type":"message","message":{"role":"bashExecution","command":"echo","output":"test","excludeFromContext":true}}"#,
            Some(26),
        );
        check(
            r#"{"type":"message","message":{"role":"bashExecution","command":"echo","output":"test"}}"#,
            Some(28),
        );
        check(
            r#"{"type":"context_edit","targetId":"a","replacement":{"content":"12345678"}}"#,
            Some(10),
        );
        check(
            r#"{"type":"message","message":{"role":"assistant","usage":{"totalTokens":45}}}"#,
            Some(45),
        );
        check(r#"{"type":"compaction","summary":"test"}"#, None);
        check(
            r#"{"type":"message","message":{"role":"assistant","usage":{"totalTokens":15}}}"#,
            Some(15),
        );
    }

    #[test]
    fn transcript_and_resolution() {
        let f = Fixture::new();
        let p = f.file(".pi/agent/sessions/--tmp-work--/one.jsonl", "{\"type\":\"model_change\",\"modelId\":\"claude-sonnet\"}\n{\"type\":\"thinking_level_change\",\"thinkingLevel\":\"high\"}\n{\"type\":\"message\",\"message\":{\"role\":\"assistant\",\"usage\":{\"input\":10000,\"cacheRead\":20000,\"cacheWrite\":10000}}}\nmalformed\n");
        let t = parse_pi_transcript(&p);
        assert_eq!(t.context_percent, Some(20));
        assert_eq!(t.thinking, Some(ThinkingLevel::High));
        assert_eq!(
            resolve(&f.0, None, Some("/tmp/work")).transcript_path,
            Some(p.clone())
        );
        f.file(
            ".pi/agent/state/rex/12.json",
            &serde_json::json!({"sessionFile":p}).to_string(),
        );
        assert!(resolve(&f.0, Some(12), None).model.is_some());
        assert!(parse_pi_transcript(&f.0.join("missing")).model.is_none());
        assert!(
            parse_pi_transcript(&f.file("bad", "garbage"))
                .model
                .is_none()
        );
    }
}
