use super::{Telemetry, TelemetryCache, cached_parse, files, json, newest, number, parse, string};
use crate::dashboard::types::Harness;
use std::path::{Path, PathBuf};

pub fn parse_antigravity_transcript(path: &Path) -> Telemetry {
    parse(path, Harness::Antigravity, Some(1_048_576))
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
    let root = home.join(".gemini/antigravity-cli");
    let presence = files(&root.join("presence"));
    let matching = presence
        .iter()
        .filter(|p| {
            json(p).is_some_and(|v| {
                pid.is_some_and(|pid| number(&v, &["pid"]) == Some(u64::from(pid)))
                    || cwd.is_some_and(|cwd| string(&v, &["cwd"]).as_deref() == Some(cwd))
            })
        })
        .cloned();
    let presence = newest(matching);
    let path = presence
        .and_then(|p| json(&p))
        .and_then(|v| {
            string(&v, &["transcript_path", "transcriptPath", "path"])
                .map(PathBuf::from)
                .or_else(|| {
                    string(&v, &["conversation_id", "conversationId", "id"]).map(|id| {
                        root.join("brain")
                            .join(id)
                            .join(".system_generated/logs/transcript_full.jsonl")
                    })
                })
        })
        .filter(|p| p.is_file());
    path.map_or_else(Telemetry::default, |p| {
        cached_parse(&p, Harness::Antigravity, Some(1_048_576), cache)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dashboard::{agents::adapters::tests::Fixture, types::ThinkingLevel};
    #[test]
    fn presence_and_transcript() {
        let f = Fixture::new();
        let p = f.file(
            ".gemini/antigravity-cli/brain/c/.system_generated/logs/transcript_full.jsonl",
            "{\"model\":\"gemini-2.5-pro-high\",\"usageMetadata\":{\"promptTokenCount\":524288}}\n",
        );
        let t = parse_antigravity_transcript(&p);
        assert_eq!(t.context_percent, Some(50));
        assert_eq!(t.thinking, Some(ThinkingLevel::High));
        f.file(
            ".gemini/antigravity-cli/presence/p.json",
            "{\"pid\":42,\"conversationId\":\"c\"}",
        );
        assert!(
            resolve(&f.0, Some(99), Some("/other"))
                .transcript_path
                .is_none()
        );
        assert!(resolve(&f.0, None, None).transcript_path.is_none());
        assert_eq!(resolve(&f.0, Some(42), None).transcript_path, Some(p));
        assert!(
            parse_antigravity_transcript(&f.0.join("missing"))
                .model
                .is_none()
        );
        assert!(
            parse_antigravity_transcript(&f.file("bad", "bad"))
                .model
                .is_none()
        );
    }
}
