//! Rex agent-snapshot schema and deserialization types.

use serde::Deserialize;

use super::snapshot::list;

pub(crate) const AGENT_SCRIPT: &str = include_str!("agent_snapshot.lua");

/// Full host-wide Rex snapshot including process ancestry and OSC 7501 status records.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct AgentSnapshot {
    #[serde(default, deserialize_with = "list")]
    pub sessions: Vec<AgentSession>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AgentSession {
    pub session_id: String,
    #[serde(default)]
    pub label: String,
    pub active_window_id: Option<String>,
    #[serde(default, deserialize_with = "list")]
    pub windows: Vec<AgentWindow>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AgentWindow {
    pub window_id: String,
    #[serde(default)]
    pub label: String,
    pub focused_block_id: Option<String>,
    #[serde(default, deserialize_with = "list")]
    pub layers: Vec<AgentLayer>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AgentLayer {
    pub layer_id: Option<String>,
    #[serde(default)]
    pub kind: String,
    pub state: Option<String>,
    #[serde(default, deserialize_with = "list")]
    pub blocks: Vec<AgentBlock>,
}

impl AgentLayer {
    pub fn is_floating(&self) -> bool {
        self.kind == "floating"
    }

    pub fn is_minimized(&self) -> bool {
        self.state.as_deref() == Some("minimized")
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct AgentBlock {
    pub block_id: String,
    #[serde(default)]
    pub label: String,
    pub flavor: Option<String>,
    pub creator_name: Option<String>,
    pub owner: Option<String>,
    pub process: Option<TerminalProcess>,
    pub program_status: Option<ProgramStatus>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct TerminalProcess {
    pub foreground: Option<ProcessInfo>,
    pub child: Option<ProcessInfo>,
    #[serde(default, deserialize_with = "list")]
    pub ancestors: Vec<ProcessInfo>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProcessInfo {
    pub pid: Option<u32>,
    #[serde(default)]
    pub name: String,
    pub argv0: Option<String>,
    pub path: Option<String>,
    pub invoked_path: Option<String>,
    pub script: Option<String>,
    pub cwd: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ProgramStatus {
    #[serde(default, deserialize_with = "list")]
    pub records: Vec<ProgramStatusRecord>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProgramStatusRecord {
    pub id: Option<String>,
    #[serde(default)]
    pub state: String,
    pub app: Option<String>,
    pub effective_app: Option<String>,
    pub kind: Option<String>,
    pub msg: Option<String>,
    pub title: Option<String>,
    pub progress: Option<u8>,
    pub updated_at: Option<String>,
    pub owner: Option<ProgramStatusOwner>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProgramStatusOwner {
    pub pid: Option<u32>,
    pub name: Option<String>,
}
