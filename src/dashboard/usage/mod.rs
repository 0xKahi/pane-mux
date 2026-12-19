//! Provider quota fetching and cross-process caching.

pub mod cache;
mod codex;
pub mod fetch;

pub use cache::{CachedProviderState, UsageCache};
pub use fetch::fetch_provider;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Claude,
    Codex,
    Agy,
}

impl Provider {
    pub const ALL: [Self; 3] = [Self::Claude, Self::Codex, Self::Agy];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Agy => "agy",
        }
    }

    pub(super) fn profile(self) -> std::path::PathBuf {
        let home = std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
        let configured = |key| {
            std::env::var_os(key)
                .filter(|s| !s.is_empty())
                .map(std::path::PathBuf::from)
        };
        match self {
            Self::Claude => configured("CLAUDE_CONFIG_DIR").unwrap_or_else(|| home.join(".claude")),
            Self::Codex => configured("CODEX_HOME").unwrap_or_else(|| home.join(".codex")),
            Self::Agy => home.join(".gemini/antigravity-cli"),
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Claude => "Claude",
            Self::Codex => "Codex",
            Self::Agy => "agy",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageWindow {
    pub label: String,
    pub percent: f64,
    pub resets_at: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum UsageErrorKind {
    NoAuth,
    Expired,
    HttpError,
    RateLimited(Option<i64>),
    Network,
    Unavailable,
}

impl UsageErrorKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NoAuth => "no-auth",
            Self::Expired => "expired",
            Self::RateLimited(_) => "rate-limited",
            Self::HttpError => "http-error",
            Self::Network => "network",
            Self::Unavailable => "unavailable",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProviderSnapshot {
    pub provider: Provider,
    pub windows: Vec<UsageWindow>,
    pub error: Option<UsageErrorKind>,
    pub error_detail: Option<String>,
    pub updated_at: Option<i64>,
    pub attempt_at: Option<i64>,
    pub stale: bool,
}

pub fn format_countdown(resets_at: i64, now: i64) -> String {
    if resets_at <= now {
        return "now".into();
    }
    let total_mins = resets_at.saturating_sub(now) / 60;
    if total_mins < 60 {
        format!("{total_mins}m")
    } else if total_mins < 24 * 60 {
        format!("{}h{}m", total_mins / 60, total_mins % 60)
    } else {
        format!("{}d{}h", total_mins / 1440, (total_mins % 1440) / 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn countdown() {
        for (seconds, expected) in [
            (1, "0m"),
            (1620, "27m"),
            (12300, "3h25m"),
            (190800, "2d5h"),
            (0, "now"),
            (-1, "now"),
        ] {
            assert_eq!(format_countdown(100 + seconds, 100), expected);
        }
    }
}
