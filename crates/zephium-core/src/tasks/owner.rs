use crate::areas::ConnectionId;
#[derive(
    Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Copy, Hash, Ord, PartialOrd,
)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum AgentProviderKind {
    Codex,
    Claude,
    Acp,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct TaskAgent {
    pub provider: AgentProviderKind,
    pub acp_agent: Option<String>,
    pub model: Option<String>,
    pub folder: Option<ConnectionId>,
}
impl TaskAgent {
    pub fn validate(&self) -> bool {
        let id_ok =
            |s: &String| !s.trim().is_empty() && s.len() <= 128 && !s.chars().any(char::is_control);
        match (&self.provider, &self.acp_agent) {
            (AgentProviderKind::Acp, Some(id)) if id_ok(id) => {}
            (AgentProviderKind::Codex | AgentProviderKind::Claude, None) => {}
            _ => return false,
        }
        self.model.as_ref().is_none_or(id_ok)
    }
}
#[derive(
    Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Hash, Ord, PartialOrd,
)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct AgentLabel {
    pub kind: AgentProviderKind,
    pub label: String,
    pub acp_agent: Option<String>,
}
