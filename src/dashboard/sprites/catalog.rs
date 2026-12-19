//! Embedded sprite catalog with stable, semantic variant selection.

use std::collections::HashMap;

use crate::dashboard::types::{AgentInfo, AgentState, Harness};

#[derive(Debug)]
pub struct SpriteVariant {
    pub id: &'static str,
    pub harness: Harness,
    pub state: AgentState,
    pub bytes: &'static [u8],
}

// Grouped by harness and state so each lookup can return a static subslice.
static VARIANTS: [SpriteVariant; 76] = [
    SpriteVariant {
        id: "antigravity-blocked-locked",
        harness: Harness::Antigravity,
        state: AgentState::Blocked,
        bytes: include_bytes!(
            "../../../assets/pmux-bot/antigravity/blocked/antigravity-blocked-locked.gif"
        ),
    },
    SpriteVariant {
        id: "antigravity-blocked-paused",
        harness: Harness::Antigravity,
        state: AgentState::Blocked,
        bytes: include_bytes!(
            "../../../assets/pmux-bot/antigravity/blocked/antigravity-blocked-paused.gif"
        ),
    },
    SpriteVariant {
        id: "antigravity-blocked-roadblock",
        harness: Harness::Antigravity,
        state: AgentState::Blocked,
        bytes: include_bytes!(
            "../../../assets/pmux-bot/antigravity/blocked/antigravity-blocked-roadblock.gif"
        ),
    },
    SpriteVariant {
        id: "antigravity-done-check",
        harness: Harness::Antigravity,
        state: AgentState::Done,
        bytes: include_bytes!(
            "../../../assets/pmux-bot/antigravity/done/antigravity-done-check.gif"
        ),
    },
    SpriteVariant {
        id: "antigravity-done-delivery",
        harness: Harness::Antigravity,
        state: AgentState::Done,
        bytes: include_bytes!(
            "../../../assets/pmux-bot/antigravity/done/antigravity-done-delivery.gif"
        ),
    },
    SpriteVariant {
        id: "antigravity-done-ding",
        harness: Harness::Antigravity,
        state: AgentState::Done,
        bytes: include_bytes!(
            "../../../assets/pmux-bot/antigravity/done/antigravity-done-ding.gif"
        ),
    },
    SpriteVariant {
        id: "antigravity-done-unread",
        harness: Harness::Antigravity,
        state: AgentState::Done,
        bytes: include_bytes!(
            "../../../assets/pmux-bot/antigravity/done/antigravity-done-unread.gif"
        ),
    },
    SpriteVariant {
        id: "antigravity-error-bug",
        harness: Harness::Antigravity,
        state: AgentState::Error,
        bytes: include_bytes!(
            "../../../assets/pmux-bot/antigravity/error/antigravity-error-bug.gif"
        ),
    },
    SpriteVariant {
        id: "antigravity-error-crash",
        harness: Harness::Antigravity,
        state: AgentState::Error,
        bytes: include_bytes!(
            "../../../assets/pmux-bot/antigravity/error/antigravity-error-crash.gif"
        ),
    },
    SpriteVariant {
        id: "antigravity-error-short-circuit",
        harness: Harness::Antigravity,
        state: AgentState::Error,
        bytes: include_bytes!(
            "../../../assets/pmux-bot/antigravity/error/antigravity-error-short-circuit.gif"
        ),
    },
    SpriteVariant {
        id: "antigravity-error-warning",
        harness: Harness::Antigravity,
        state: AgentState::Error,
        bytes: include_bytes!(
            "../../../assets/pmux-bot/antigravity/error/antigravity-error-warning.gif"
        ),
    },
    SpriteVariant {
        id: "antigravity-idle-bubble",
        harness: Harness::Antigravity,
        state: AgentState::Idle,
        bytes: include_bytes!(
            "../../../assets/pmux-bot/antigravity/idle/antigravity-idle-bubble.gif"
        ),
    },
    SpriteVariant {
        id: "antigravity-idle-idle",
        harness: Harness::Antigravity,
        state: AgentState::Idle,
        bytes: include_bytes!(
            "../../../assets/pmux-bot/antigravity/idle/antigravity-idle-idle.gif"
        ),
    },
    SpriteVariant {
        id: "antigravity-idle-lying-down",
        harness: Harness::Antigravity,
        state: AgentState::Idle,
        bytes: include_bytes!(
            "../../../assets/pmux-bot/antigravity/idle/antigravity-idle-lying-down.gif"
        ),
    },
    SpriteVariant {
        id: "antigravity-idle-sleep",
        harness: Harness::Antigravity,
        state: AgentState::Idle,
        bytes: include_bytes!(
            "../../../assets/pmux-bot/antigravity/idle/antigravity-idle-sleep.gif"
        ),
    },
    SpriteVariant {
        id: "antigravity-working-inspecting",
        harness: Harness::Antigravity,
        state: AgentState::Working,
        bytes: include_bytes!(
            "../../../assets/pmux-bot/antigravity/working/antigravity-working-inspecting.gif"
        ),
    },
    SpriteVariant {
        id: "antigravity-working-progress",
        harness: Harness::Antigravity,
        state: AgentState::Working,
        bytes: include_bytes!(
            "../../../assets/pmux-bot/antigravity/working/antigravity-working-progress.gif"
        ),
    },
    SpriteVariant {
        id: "antigravity-working-sprint",
        harness: Harness::Antigravity,
        state: AgentState::Working,
        bytes: include_bytes!(
            "../../../assets/pmux-bot/antigravity/working/antigravity-working-sprint.gif"
        ),
    },
    SpriteVariant {
        id: "antigravity-working-typing",
        harness: Harness::Antigravity,
        state: AgentState::Working,
        bytes: include_bytes!(
            "../../../assets/pmux-bot/antigravity/working/antigravity-working-typing.gif"
        ),
    },
    SpriteVariant {
        id: "claude-blocked-locked",
        harness: Harness::Claude,
        state: AgentState::Blocked,
        bytes: include_bytes!("../../../assets/pmux-bot/claude/blocked/claude-blocked-locked.gif"),
    },
    SpriteVariant {
        id: "claude-blocked-paused",
        harness: Harness::Claude,
        state: AgentState::Blocked,
        bytes: include_bytes!("../../../assets/pmux-bot/claude/blocked/claude-blocked-paused.gif"),
    },
    SpriteVariant {
        id: "claude-blocked-roadblock",
        harness: Harness::Claude,
        state: AgentState::Blocked,
        bytes: include_bytes!(
            "../../../assets/pmux-bot/claude/blocked/claude-blocked-roadblock.gif"
        ),
    },
    SpriteVariant {
        id: "claude-done-check",
        harness: Harness::Claude,
        state: AgentState::Done,
        bytes: include_bytes!("../../../assets/pmux-bot/claude/done/claude-done-check.gif"),
    },
    SpriteVariant {
        id: "claude-done-delivery",
        harness: Harness::Claude,
        state: AgentState::Done,
        bytes: include_bytes!("../../../assets/pmux-bot/claude/done/claude-done-delivery.gif"),
    },
    SpriteVariant {
        id: "claude-done-ding",
        harness: Harness::Claude,
        state: AgentState::Done,
        bytes: include_bytes!("../../../assets/pmux-bot/claude/done/claude-done-ding.gif"),
    },
    SpriteVariant {
        id: "claude-done-unread",
        harness: Harness::Claude,
        state: AgentState::Done,
        bytes: include_bytes!("../../../assets/pmux-bot/claude/done/claude-done-unread.gif"),
    },
    SpriteVariant {
        id: "claude-error-bug",
        harness: Harness::Claude,
        state: AgentState::Error,
        bytes: include_bytes!("../../../assets/pmux-bot/claude/error/claude-error-bug.gif"),
    },
    SpriteVariant {
        id: "claude-error-crash",
        harness: Harness::Claude,
        state: AgentState::Error,
        bytes: include_bytes!("../../../assets/pmux-bot/claude/error/claude-error-crash.gif"),
    },
    SpriteVariant {
        id: "claude-error-short-circuit",
        harness: Harness::Claude,
        state: AgentState::Error,
        bytes: include_bytes!(
            "../../../assets/pmux-bot/claude/error/claude-error-short-circuit.gif"
        ),
    },
    SpriteVariant {
        id: "claude-error-warning",
        harness: Harness::Claude,
        state: AgentState::Error,
        bytes: include_bytes!("../../../assets/pmux-bot/claude/error/claude-error-warning.gif"),
    },
    SpriteVariant {
        id: "claude-idle-bubble",
        harness: Harness::Claude,
        state: AgentState::Idle,
        bytes: include_bytes!("../../../assets/pmux-bot/claude/idle/claude-idle-bubble.gif"),
    },
    SpriteVariant {
        id: "claude-idle-idle",
        harness: Harness::Claude,
        state: AgentState::Idle,
        bytes: include_bytes!("../../../assets/pmux-bot/claude/idle/claude-idle-idle.gif"),
    },
    SpriteVariant {
        id: "claude-idle-lying-down",
        harness: Harness::Claude,
        state: AgentState::Idle,
        bytes: include_bytes!("../../../assets/pmux-bot/claude/idle/claude-idle-lying-down.gif"),
    },
    SpriteVariant {
        id: "claude-idle-sleep",
        harness: Harness::Claude,
        state: AgentState::Idle,
        bytes: include_bytes!("../../../assets/pmux-bot/claude/idle/claude-idle-sleep.gif"),
    },
    SpriteVariant {
        id: "claude-working-inspecting",
        harness: Harness::Claude,
        state: AgentState::Working,
        bytes: include_bytes!(
            "../../../assets/pmux-bot/claude/working/claude-working-inspecting.gif"
        ),
    },
    SpriteVariant {
        id: "claude-working-progress",
        harness: Harness::Claude,
        state: AgentState::Working,
        bytes: include_bytes!(
            "../../../assets/pmux-bot/claude/working/claude-working-progress.gif"
        ),
    },
    SpriteVariant {
        id: "claude-working-sprint",
        harness: Harness::Claude,
        state: AgentState::Working,
        bytes: include_bytes!("../../../assets/pmux-bot/claude/working/claude-working-sprint.gif"),
    },
    SpriteVariant {
        id: "claude-working-typing",
        harness: Harness::Claude,
        state: AgentState::Working,
        bytes: include_bytes!("../../../assets/pmux-bot/claude/working/claude-working-typing.gif"),
    },
    SpriteVariant {
        id: "codex-blocked-locked",
        harness: Harness::Codex,
        state: AgentState::Blocked,
        bytes: include_bytes!("../../../assets/pmux-bot/codex/blocked/codex-blocked-locked.gif"),
    },
    SpriteVariant {
        id: "codex-blocked-paused",
        harness: Harness::Codex,
        state: AgentState::Blocked,
        bytes: include_bytes!("../../../assets/pmux-bot/codex/blocked/codex-blocked-paused.gif"),
    },
    SpriteVariant {
        id: "codex-blocked-roadblock",
        harness: Harness::Codex,
        state: AgentState::Blocked,
        bytes: include_bytes!("../../../assets/pmux-bot/codex/blocked/codex-blocked-roadblock.gif"),
    },
    SpriteVariant {
        id: "codex-done-check",
        harness: Harness::Codex,
        state: AgentState::Done,
        bytes: include_bytes!("../../../assets/pmux-bot/codex/done/codex-done-check.gif"),
    },
    SpriteVariant {
        id: "codex-done-delivery",
        harness: Harness::Codex,
        state: AgentState::Done,
        bytes: include_bytes!("../../../assets/pmux-bot/codex/done/codex-done-delivery.gif"),
    },
    SpriteVariant {
        id: "codex-done-ding",
        harness: Harness::Codex,
        state: AgentState::Done,
        bytes: include_bytes!("../../../assets/pmux-bot/codex/done/codex-done-ding.gif"),
    },
    SpriteVariant {
        id: "codex-done-unread",
        harness: Harness::Codex,
        state: AgentState::Done,
        bytes: include_bytes!("../../../assets/pmux-bot/codex/done/codex-done-unread.gif"),
    },
    SpriteVariant {
        id: "codex-error-bug",
        harness: Harness::Codex,
        state: AgentState::Error,
        bytes: include_bytes!("../../../assets/pmux-bot/codex/error/codex-error-bug.gif"),
    },
    SpriteVariant {
        id: "codex-error-crash",
        harness: Harness::Codex,
        state: AgentState::Error,
        bytes: include_bytes!("../../../assets/pmux-bot/codex/error/codex-error-crash.gif"),
    },
    SpriteVariant {
        id: "codex-error-short-circuit",
        harness: Harness::Codex,
        state: AgentState::Error,
        bytes: include_bytes!("../../../assets/pmux-bot/codex/error/codex-error-short-circuit.gif"),
    },
    SpriteVariant {
        id: "codex-error-warning",
        harness: Harness::Codex,
        state: AgentState::Error,
        bytes: include_bytes!("../../../assets/pmux-bot/codex/error/codex-error-warning.gif"),
    },
    SpriteVariant {
        id: "codex-idle-bubble",
        harness: Harness::Codex,
        state: AgentState::Idle,
        bytes: include_bytes!("../../../assets/pmux-bot/codex/idle/codex-idle-bubble.gif"),
    },
    SpriteVariant {
        id: "codex-idle-idle",
        harness: Harness::Codex,
        state: AgentState::Idle,
        bytes: include_bytes!("../../../assets/pmux-bot/codex/idle/codex-idle-idle.gif"),
    },
    SpriteVariant {
        id: "codex-idle-lying-down",
        harness: Harness::Codex,
        state: AgentState::Idle,
        bytes: include_bytes!("../../../assets/pmux-bot/codex/idle/codex-idle-lying-down.gif"),
    },
    SpriteVariant {
        id: "codex-idle-sleep",
        harness: Harness::Codex,
        state: AgentState::Idle,
        bytes: include_bytes!("../../../assets/pmux-bot/codex/idle/codex-idle-sleep.gif"),
    },
    SpriteVariant {
        id: "codex-working-inspecting",
        harness: Harness::Codex,
        state: AgentState::Working,
        bytes: include_bytes!(
            "../../../assets/pmux-bot/codex/working/codex-working-inspecting.gif"
        ),
    },
    SpriteVariant {
        id: "codex-working-progress",
        harness: Harness::Codex,
        state: AgentState::Working,
        bytes: include_bytes!("../../../assets/pmux-bot/codex/working/codex-working-progress.gif"),
    },
    SpriteVariant {
        id: "codex-working-sprint",
        harness: Harness::Codex,
        state: AgentState::Working,
        bytes: include_bytes!("../../../assets/pmux-bot/codex/working/codex-working-sprint.gif"),
    },
    SpriteVariant {
        id: "codex-working-typing",
        harness: Harness::Codex,
        state: AgentState::Working,
        bytes: include_bytes!("../../../assets/pmux-bot/codex/working/codex-working-typing.gif"),
    },
    SpriteVariant {
        id: "pi-blocked-locked",
        harness: Harness::Pi,
        state: AgentState::Blocked,
        bytes: include_bytes!("../../../assets/pmux-bot/pi/blocked/pi-blocked-locked.gif"),
    },
    SpriteVariant {
        id: "pi-blocked-paused",
        harness: Harness::Pi,
        state: AgentState::Blocked,
        bytes: include_bytes!("../../../assets/pmux-bot/pi/blocked/pi-blocked-paused.gif"),
    },
    SpriteVariant {
        id: "pi-blocked-roadblock",
        harness: Harness::Pi,
        state: AgentState::Blocked,
        bytes: include_bytes!("../../../assets/pmux-bot/pi/blocked/pi-blocked-roadblock.gif"),
    },
    SpriteVariant {
        id: "pi-done-check",
        harness: Harness::Pi,
        state: AgentState::Done,
        bytes: include_bytes!("../../../assets/pmux-bot/pi/done/pi-done-check.gif"),
    },
    SpriteVariant {
        id: "pi-done-delivery",
        harness: Harness::Pi,
        state: AgentState::Done,
        bytes: include_bytes!("../../../assets/pmux-bot/pi/done/pi-done-delivery.gif"),
    },
    SpriteVariant {
        id: "pi-done-ding",
        harness: Harness::Pi,
        state: AgentState::Done,
        bytes: include_bytes!("../../../assets/pmux-bot/pi/done/pi-done-ding.gif"),
    },
    SpriteVariant {
        id: "pi-done-unread",
        harness: Harness::Pi,
        state: AgentState::Done,
        bytes: include_bytes!("../../../assets/pmux-bot/pi/done/pi-done-unread.gif"),
    },
    SpriteVariant {
        id: "pi-error-bug",
        harness: Harness::Pi,
        state: AgentState::Error,
        bytes: include_bytes!("../../../assets/pmux-bot/pi/error/pi-error-bug.gif"),
    },
    SpriteVariant {
        id: "pi-error-crash",
        harness: Harness::Pi,
        state: AgentState::Error,
        bytes: include_bytes!("../../../assets/pmux-bot/pi/error/pi-error-crash.gif"),
    },
    SpriteVariant {
        id: "pi-error-short-circuit",
        harness: Harness::Pi,
        state: AgentState::Error,
        bytes: include_bytes!("../../../assets/pmux-bot/pi/error/pi-error-short-circuit.gif"),
    },
    SpriteVariant {
        id: "pi-error-warning",
        harness: Harness::Pi,
        state: AgentState::Error,
        bytes: include_bytes!("../../../assets/pmux-bot/pi/error/pi-error-warning.gif"),
    },
    SpriteVariant {
        id: "pi-idle-bubble",
        harness: Harness::Pi,
        state: AgentState::Idle,
        bytes: include_bytes!("../../../assets/pmux-bot/pi/idle/pi-idle-bubble.gif"),
    },
    SpriteVariant {
        id: "pi-idle-idle",
        harness: Harness::Pi,
        state: AgentState::Idle,
        bytes: include_bytes!("../../../assets/pmux-bot/pi/idle/pi-idle-idle.gif"),
    },
    SpriteVariant {
        id: "pi-idle-lying-down",
        harness: Harness::Pi,
        state: AgentState::Idle,
        bytes: include_bytes!("../../../assets/pmux-bot/pi/idle/pi-idle-lying-down.gif"),
    },
    SpriteVariant {
        id: "pi-idle-sleep",
        harness: Harness::Pi,
        state: AgentState::Idle,
        bytes: include_bytes!("../../../assets/pmux-bot/pi/idle/pi-idle-sleep.gif"),
    },
    SpriteVariant {
        id: "pi-working-inspecting",
        harness: Harness::Pi,
        state: AgentState::Working,
        bytes: include_bytes!("../../../assets/pmux-bot/pi/working/pi-working-inspecting.gif"),
    },
    SpriteVariant {
        id: "pi-working-progress",
        harness: Harness::Pi,
        state: AgentState::Working,
        bytes: include_bytes!("../../../assets/pmux-bot/pi/working/pi-working-progress.gif"),
    },
    SpriteVariant {
        id: "pi-working-sprint",
        harness: Harness::Pi,
        state: AgentState::Working,
        bytes: include_bytes!("../../../assets/pmux-bot/pi/working/pi-working-sprint.gif"),
    },
    SpriteVariant {
        id: "pi-working-typing",
        harness: Harness::Pi,
        state: AgentState::Working,
        bytes: include_bytes!("../../../assets/pmux-bot/pi/working/pi-working-typing.gif"),
    },
];

pub fn all_variants() -> &'static [SpriteVariant] {
    &VARIANTS
}

pub fn variants_for(harness: Harness, state: AgentState) -> &'static [SpriteVariant] {
    let start = VARIANTS
        .iter()
        .position(|v| v.harness == harness && v.state == state)
        .expect("every harness/state has embedded sprites");
    let len = VARIANTS[start..]
        .iter()
        .take_while(|v| v.harness == harness && v.state == state)
        .count();
    &VARIANTS[start..start + len]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Preference {
    Any,
    Rest,
    Auth,
    Permission,
    Question,
}

impl Preference {
    fn for_agent(agent: &AgentInfo) -> Self {
        match (agent.state, agent.blocked_kind.as_deref()) {
            (AgentState::Idle, _) if agent.long_idle => Self::Rest,
            (AgentState::Blocked, Some("auth")) => Self::Auth,
            (AgentState::Blocked, Some("permission")) => Self::Permission,
            (AgentState::Blocked, Some("question")) => Self::Question,
            _ => Self::Any,
        }
    }

    fn matches(self, id: &str) -> bool {
        match self {
            Self::Any => true,
            Self::Rest => id.contains("sleep") || id.contains("lying-down"),
            Self::Auth => id.ends_with("-locked"),
            Self::Permission => id.ends_with("-locked") || id.contains("roadblock"),
            Self::Question => id.contains("paused") || id.contains("thinking"),
        }
    }
}

#[derive(Default)]
pub struct SpriteChoices(HashMap<String, (Preference, &'static SpriteVariant)>);

impl SpriteChoices {
    pub fn update(&mut self, agents: &[AgentInfo]) {
        self.update_with(agents, |n| fastrand::usize(..n));
    }

    pub fn get(&self, block: &str) -> Option<&'static SpriteVariant> {
        self.0.get(block).map(|(_, variant)| *variant)
    }

    pub(crate) fn update_with(
        &mut self,
        agents: &[AgentInfo],
        mut draw: impl FnMut(usize) -> usize,
    ) {
        // Only carry forward choices from the immediately preceding snapshot.
        self.0 = agents
            .iter()
            .map(|agent| {
                let preference = Preference::for_agent(agent);
                let previous = self.0.get(&agent.block_id).copied();
                let variant = match previous {
                    Some((p, v))
                        if p == preference
                            && v.harness == agent.harness
                            && v.state == agent.state =>
                    {
                        v
                    }
                    _ => {
                        let variants = variants_for(agent.harness, agent.state);
                        let mut eligible = variants.iter().filter(|v| preference.matches(v.id));
                        let count = eligible.clone().count();
                        if count == 0 {
                            &variants[draw(variants.len())]
                        } else {
                            eligible.nth(draw(count)).unwrap()
                        }
                    }
                };
                (agent.block_id.clone(), (preference, variant))
            })
            .collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_is_complete() {
        assert_eq!(all_variants().len(), 76);
        for harness in Harness::ALL {
            for state in AgentState::ALL {
                assert!(!variants_for(harness, state).is_empty());
            }
        }
        assert!(all_variants().iter().all(|v| v.bytes.starts_with(b"GIF8")));
    }

    #[test]
    fn semantic_pools_exist_for_every_harness() {
        for harness in Harness::ALL {
            for (state, preference, count) in [
                (AgentState::Idle, Preference::Rest, 2),
                (AgentState::Blocked, Preference::Auth, 1),
                (AgentState::Blocked, Preference::Permission, 2),
                (AgentState::Blocked, Preference::Question, 1),
            ] {
                assert_eq!(
                    variants_for(harness, state)
                        .iter()
                        .filter(|v| preference.matches(v.id))
                        .count(),
                    count
                );
            }
        }
    }
}
