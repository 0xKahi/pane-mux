//! Shared domain types for the Rex agent dashboard.

use serde::{Deserialize, Serialize};

/// Supported coding-agent harnesses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Harness {
    Pi,
    Claude,
    Codex,
    Antigravity,
}

impl Harness {
    pub const ALL: [Self; 4] = [Self::Pi, Self::Claude, Self::Codex, Self::Antigravity];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pi => "pi",
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Antigravity => "antigravity",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Pi => "pi",
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Antigravity => "agy",
        }
    }
}

/// Five-state operational status for a discovered coding agent.
///
/// Ordered by urgency: `Blocked` > `Error` > `Working` > `Done` > `Idle`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentState {
    Blocked,
    Error,
    Working,
    Done,
    Idle,
}

impl AgentState {
    pub const ALL: [Self; 5] = [
        Self::Blocked,
        Self::Error,
        Self::Working,
        Self::Done,
        Self::Idle,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Blocked => "blocked",
            Self::Error => "error",
            Self::Working => "working",
            Self::Done => "done",
            Self::Idle => "idle",
        }
    }

    /// Lower rank = higher urgency (`Blocked` = 0, `Idle` = 4).
    pub const fn urgency_rank(self) -> u8 {
        match self {
            Self::Blocked => 0,
            Self::Error => 1,
            Self::Working => 2,
            Self::Done => 3,
            Self::Idle => 4,
        }
    }
}

/// Thinking / reasoning effort level displayed in the 6-segment meter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThinkingLevel {
    Off,
    Minimal,
    Low,
    Medium,
    High,
    Xhigh,
    Max,
}

impl ThinkingLevel {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Minimal => "minimal",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Xhigh => "xhigh",
            Self::Max => "max",
        }
    }

    /// Number of filled segments in the 6-segment `pi-arsenal` thinking meter.
    pub const fn filled_segments(self) -> u8 {
        match self {
            Self::Off => 0,
            Self::Minimal => 1,
            Self::Low => 2,
            Self::Medium => 3,
            Self::High => 4,
            Self::Xhigh => 5,
            Self::Max => 6,
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "off" | "none" | "disabled" | "0" => Some(Self::Off),
            "minimal" | "min" => Some(Self::Minimal),
            "low" => Some(Self::Low),
            "medium" | "med" => Some(Self::Medium),
            "high" => Some(Self::High),
            "xhigh" | "extra_high" | "extra-high" | "very_high" => Some(Self::Xhigh),
            "max" | "maximum" => Some(Self::Max),
            _ => None,
        }
    }
}

/// Kind of structured activity log entry rendered in the Agent Details Log Box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LogEntryKind {
    Prompt,
    Create,
    Edit,
    Delete,
    Shell,
    TestPass,
    TestFail,
    ReadBurst,
    Info,
}

/// One structured entry in an agent's activity Log Box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEntry {
    /// Local or UTC wall-clock minute header (`HH:MM`).
    pub minute: String,
    pub kind: LogEntryKind,
    pub text: String,
    /// Consecutive duplicate count (`1` = single occurrence, `> 1` renders `×N`).
    pub repeat: u32,
}

/// Fully resolved agent record ready for grouping, rendering, and jumping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentInfo {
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
    pub blocked_kind: Option<String>,
    pub status_msg: Option<String>,
    pub long_idle: bool,
    pub model: Option<String>,
    pub thinking: Option<ThinkingLevel>,
    pub context_percent: Option<u8>,
    pub log_entries: Vec<LogEntry>,
}
