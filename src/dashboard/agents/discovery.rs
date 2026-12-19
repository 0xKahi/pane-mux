//! Discover agents across every Rex layer.
use crate::dashboard::types::{AgentState, Harness};
use crate::rex::{AgentSnapshot, ProcessInfo};

#[derive(Debug, Clone)]
pub struct DiscoveredAgent {
    pub block_id: String,
    pub session_id: String,
    pub session_label: String,
    pub session_order: usize,
    pub window_id: String,
    pub window_label: String,
    pub window_order: usize,
    pub pane_label: String,
    pub minimized_layer_id: Option<String>,
    pub harness: Harness,
    pub state: AgentState,
    pub has_osc_status: bool,
    pub blocked_kind: Option<String>,
    pub status_msg: Option<String>,
    pub updated_at: Option<String>,
    pub pid: Option<u32>,
    pub cwd: Option<String>,
}

fn app_name(raw: &str) -> Option<Harness> {
    match raw.to_ascii_lowercase().as_str() {
        "pi" => Some(Harness::Pi),
        "claude" | "claude-code" => Some(Harness::Claude),
        "codex" => Some(Harness::Codex),
        "agy" | "antigravity" => Some(Harness::Antigravity),
        _ => None,
    }
}
fn harness(raw: &str) -> Option<Harness> {
    raw.split(['/', '\\', ' ']).find_map(app_name)
}

fn process_harness(p: &ProcessInfo) -> Option<Harness> {
    [
        p.script.as_deref(),
        p.invoked_path.as_deref(),
        p.argv0.as_deref(),
        p.path.as_deref(),
        Some(p.name.as_str()),
    ]
    .into_iter()
    .flatten()
    .find_map(|raw| app_name(raw.rsplit(['/', '\\']).next()?))
}

fn state(s: &str) -> AgentState {
    match s {
        "blocked" => AgentState::Blocked,
        "error" => AgentState::Error,
        "working" => AgentState::Working,
        "done" => AgentState::Done,
        _ => AgentState::Idle,
    }
}

pub fn discover_agents(snapshot: &AgentSnapshot) -> Vec<DiscoveredAgent> {
    let mut found = Vec::new();
    for (session_order, session) in snapshot.sessions.iter().enumerate() {
        for (window_order, window) in session.windows.iter().enumerate() {
            for layer in &window.layers {
                for block in &layer.blocks {
                    let records = block
                        .program_status
                        .as_ref()
                        .map(|s| s.records.as_slice())
                        .unwrap_or_default();
                    let processes: Vec<_> = block
                        .process
                        .iter()
                        .flat_map(|p| {
                            p.foreground
                                .iter()
                                .chain(&p.ancestors)
                                .chain(p.child.iter())
                        })
                        .collect();
                    let Some(harness) = records
                        .iter()
                        .find_map(|r| r.effective_app.as_deref().and_then(harness))
                        .or_else(|| {
                            records
                                .iter()
                                .find_map(|r| r.app.as_deref().and_then(harness))
                        })
                        .or_else(|| processes.iter().find_map(|p| process_harness(p)))
                    else {
                        continue;
                    };
                    let matching = processes
                        .iter()
                        .find(|p| process_harness(p) == Some(harness))
                        .copied();
                    let record = records.iter().min_by(|a, b| {
                        state(&a.state)
                            .urgency_rank()
                            .cmp(&state(&b.state).urgency_rank())
                            .then_with(|| a.id.is_some().cmp(&b.id.is_some()))
                            .then_with(|| b.updated_at.cmp(&a.updated_at))
                    });
                    let resolved = record.map_or(AgentState::Idle, |r| state(&r.state));
                    let foreground = block.process.as_ref().and_then(|p| p.foreground.as_ref());
                    found.push(DiscoveredAgent {
                        block_id: block.block_id.clone(),
                        session_id: session.session_id.clone(),
                        session_label: session.label.clone(),
                        session_order,
                        window_id: window.window_id.clone(),
                        window_label: window.label.clone(),
                        window_order,
                        pane_label: block.label.clone(),
                        minimized_layer_id: if layer.is_minimized() {
                            layer.layer_id.clone()
                        } else {
                            None
                        },
                        harness,
                        state: resolved,
                        has_osc_status: !records.is_empty(),
                        blocked_kind: record
                            .filter(|_| resolved == AgentState::Blocked)
                            .and_then(|r| r.kind.clone()),
                        status_msg: record.and_then(|r| r.msg.clone()),
                        updated_at: record.and_then(|r| r.updated_at.clone()),
                        pid: matching
                            .and_then(|p| p.pid)
                            .or_else(|| record.and_then(|r| r.owner.as_ref()?.pid))
                            .or_else(|| foreground.and_then(|p| p.pid)),
                        cwd: matching
                            .and_then(|p| p.cwd.clone())
                            .or_else(|| foreground.and_then(|p| p.cwd.clone())),
                    });
                }
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    fn discover(block: Value) -> Vec<DiscoveredAgent> {
        discover_agents(&serde_json::from_value(json!({"sessions":[{"session_id":"s","windows":[{"window_id":"w","layers":[{"kind":"floating","state":"minimized","layer_id":"l","blocks":[block]}]}]}]})).unwrap())
    }
    #[test]
    fn harnesses_and_layers() {
        for (name, expected) in [
            ("pi", Harness::Pi),
            ("claude-code", Harness::Claude),
            ("codex", Harness::Codex),
            ("agy", Harness::Antigravity),
        ] {
            let a = discover(json!({"block_id":"b","process":{"foreground":{"name":name}}}));
            assert_eq!(a[0].harness, expected);
            assert_eq!(a[0].minimized_layer_id.as_deref(), Some("l"));
            assert_eq!(a[0].state, AgentState::Idle);
        }
        assert!(
            discover(json!({"block_id":"b","process":{"foreground":{"name":"vim"}}})).is_empty()
        );
    }
    #[test]
    fn parent_directory_is_not_an_executable() {
        assert!(discover(json!({"block_id":"b","process":{"foreground":{"name":"myapp","path":"/Users/me/code/codex/target/debug/myapp"}}})).is_empty());
    }
    #[test]
    fn node_and_ancestry() {
        for process in [
            json!({"foreground":{"name":"node","script":"/bin/PI"}}),
            json!({"foreground":{"name":"bash"},"ancestors":[{"name":"pi","pid":42}],"child":{"name":"sleep"}}),
        ] {
            assert_eq!(
                discover(json!({"block_id":"b","process":process}))[0].harness,
                Harness::Pi
            );
        }
        let a = discover(
            json!({"block_id":"b","process":{"foreground":{"name":"node"}},"program_status":{"records":[{"effective_app":"pi","state":"working"}]}}),
        );
        assert_eq!(a[0].harness, Harness::Pi);
    }
    #[test]
    fn process_metadata_and_unknown_state() {
        let a = discover(
            json!({"block_id":"b","process":{"foreground":{"name":"bash","pid":99,"cwd":"/fallback"},"ancestors":[{"name":"pi","pid":42,"cwd":"/agent"}]},"program_status":{"records":[{"state":"unknown","app":"pi","owner":{"pid":77}}]}}),
        );
        assert_eq!(a[0].pid, Some(42));
        assert_eq!(a[0].cwd.as_deref(), Some("/agent"));
        assert_eq!(a[0].state, AgentState::Idle);
        assert!(a[0].has_osc_status);
        let a = discover(
            json!({"block_id":"b","process":{"foreground":{"name":"node","pid":99,"cwd":"/fallback"}},"program_status":{"records":[{"state":"idle","effective_app":"pi","owner":{"pid":77}}]}}),
        );
        assert_eq!(a[0].pid, Some(77));
        assert_eq!(a[0].cwd.as_deref(), Some("/fallback"));
    }
    #[test]
    fn priority_and_ties() {
        let mut records = vec![];
        for s in ["idle", "done", "working", "error", "blocked"] {
            records.push(json!({"app":"pi","state":s}));
            assert_eq!(
                discover(json!({"block_id":"b","program_status":{"records":records}}))[0].state,
                state(s)
            );
        }
        let a = discover(json!({"block_id":"b","program_status":{"records":[
            {"app":"pi","state":"blocked","id":"sub","msg":"sub","updated_at":"2026-01-03"},
            {"state":"blocked","msg":"old","updated_at":"2026-01-01"},
            {"state":"blocked","msg":"new","updated_at":"2026-01-02","kind":"permission"}]}}));
        assert_eq!(a[0].status_msg.as_deref(), Some("new"));
        assert_eq!(a[0].blocked_kind.as_deref(), Some("permission"));
    }
}
