//! Self-contained Rex agent discovery, transcript adapters, and structured log feed.
pub mod adapters;
pub mod discovery;
pub mod log_feed;

use crate::{
    dashboard::types::{AgentInfo, AgentState},
    rex::AgentSnapshot,
};
use discovery::discover_agents;
use log_feed::IncrementalLogFeed;
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant, SystemTime},
};

#[derive(Debug, Default)]
pub struct AgentTracker {
    feeds: HashMap<String, IncrementalLogFeed>,
    idle_since: HashMap<String, Instant>,
    telemetry_cache: HashMap<String, Option<adapters::TelemetryCache>>,
}

impl AgentTracker {
    pub fn update(&mut self, snapshot: &AgentSnapshot) -> Vec<AgentInfo> {
        let agents = discover_agents(snapshot);
        let live: HashSet<_> = agents.iter().map(|a| a.block_id.as_str()).collect();
        self.feeds.retain(|id, _| live.contains(id.as_str()));
        self.idle_since.retain(|id, _| live.contains(id.as_str()));
        self.telemetry_cache
            .retain(|id, _| live.contains(id.as_str()));
        let now = Instant::now();
        agents
            .into_iter()
            .map(|a| {
                let telemetry = adapters::read_agent_cached(
                    &a,
                    self.telemetry_cache.entry(a.block_id.clone()).or_default(),
                );
                let feed = self.feeds.entry(a.block_id.clone()).or_default();
                if let Some(path) = &telemetry.transcript_path {
                    feed.poll_file(path, a.harness);
                }
                let state = if a.has_osc_status {
                    a.state
                } else {
                    telemetry.inferred_state.unwrap_or_else(|| {
                        let recent = telemetry
                            .transcript_path
                            .as_ref()
                            .and_then(|p| p.metadata().ok()?.modified().ok())
                            .and_then(|t| SystemTime::now().duration_since(t).ok())
                            .is_some_and(|age| age < Duration::from_secs(10));
                        if recent {
                            AgentState::Working
                        } else {
                            AgentState::Idle
                        }
                    })
                };
                let long_idle = if state == AgentState::Idle {
                    now.duration_since(*self.idle_since.entry(a.block_id.clone()).or_insert(now))
                        >= Duration::from_secs(300)
                } else {
                    self.idle_since.remove(&a.block_id);
                    false
                };
                AgentInfo {
                    block_id: a.block_id,
                    session_id: a.session_id,
                    session_label: a.session_label,
                    session_order: a.session_order,
                    window_id: a.window_id,
                    window_label: a.window_label,
                    window_order: a.window_order,
                    pane_label: a.pane_label,
                    minimized_layer_id: a.minimized_layer_id,
                    harness: a.harness,
                    state,
                    blocked_kind: a.blocked_kind,
                    status_msg: a.status_msg,
                    long_idle,
                    model: telemetry.model,
                    thinking: telemetry.thinking,
                    context_percent: telemetry.context_percent,
                    log_entries: feed.entries.iter().cloned().collect(),
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn idle_and_pruning() {
        let snapshot: AgentSnapshot = serde_json::from_value(serde_json::json!({"sessions":[{"session_id":"s","windows":[{"window_id":"w","layers":[{"blocks":[{"block_id":"b","program_status":{"records":[{"app":"pi","state":"idle"}]}}]}]}]}]})).unwrap();
        let mut tracker = AgentTracker::default();
        assert!(!tracker.update(&snapshot)[0].long_idle);
        tracker
            .idle_since
            .insert("b".into(), Instant::now() - Duration::from_secs(301));
        assert!(tracker.update(&snapshot)[0].long_idle);
        tracker.update(&AgentSnapshot::default());
        assert!(tracker.feeds.is_empty());
        assert!(tracker.idle_since.is_empty());
        assert!(tracker.telemetry_cache.is_empty());
    }
}
