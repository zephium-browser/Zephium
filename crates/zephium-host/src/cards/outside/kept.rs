//! What is kept of every coding agent between two starts of the app: its
//! models, and how the last one of it was set.

use std::time::{SystemTime, UNIX_EPOCH};
use zephium_agents as agent;

/// What a program said is taken for as long as this, unless it is another
/// build of it by then.
const DAY: u64 = 24 * 60 * 60;

/// When a program said what it can do, and which build of it did.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Said {
    build: String,
    at: u64,
}

impl Said {
    /// As it would be said now. None where the program is not here. It is
    /// looked at and not started.
    pub fn now(who: &agent::Provider) -> Option<Self> {
        let at = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
        Some(Self {
            build: agent::build(&agent::NativeConfig::default(), who)?,
            at: at.as_secs(),
        })
    }

    /// It would say the same now.
    pub fn holds(&self, now: &Self) -> bool {
        let old = now.at.checked_sub(self.at);
        self.build == now.build && old.is_some_and(|old| old < DAY)
    }
}

/// What a person chose for an agent. That it need not ask is not kept: it is
/// said anew each time.
#[derive(Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Set {
    pub model: Option<String>,
    pub effort: Option<String>,
    pub mode: Option<agent::ModeId>,
}

/// What can be chosen for the next one of a maker, once its program told it.
#[derive(Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Ways {
    pub can: agent::Capabilities,
    /// The model it takes where nobody chose one.
    pub model: Option<String>,
    /// None where it only told of it with work of its own.
    pub said: Option<Said>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Kept {
    pub who: agent::Provider,
    #[serde(default)]
    pub set: Set,
    #[serde(default)]
    pub ways: Ways,
}

pub fn read(kept: &str) -> Vec<Kept> {
    serde_json::from_str(kept).unwrap_or_default()
}

pub fn written(all: &[Kept]) -> String {
    serde_json::to_string(all).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_is_taken_for_a_day_and_for_one_build() {
        let said = |build: &str, at| Said {
            build: build.into(),
            at,
        };
        let first = said("one 1", 1_000);
        assert!(first.holds(&said("one 1", 1_000 + DAY - 1)));
        assert!(!first.holds(&said("one 1", 1_000 + DAY)));
        assert!(!first.holds(&said("two 1", 1_001)));
        // A clock that was put back says nothing.
        assert!(!first.holds(&said("one 1", 999)));
        // What was kept before this was said is still read.
        let old = r#"[{"who":{"kind":"claude"},"ways":{"model":"one"}}]"#;
        assert!(read(old).iter().all(|k| k.ways.said.is_none()));
    }
}
