//! What is kept of every coding agent between two starts of the app: its
//! models, and how the last one of it was set.

use zephium_agents as agent;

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
