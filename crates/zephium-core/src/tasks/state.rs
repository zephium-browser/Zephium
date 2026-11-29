#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Copy, Default)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum TaskState {
    #[default]
    Inbox,
    #[serde(alias = "open", alias = "active")]
    Ready,
    Running,
    #[serde(alias = "blocked")]
    Waiting,
    NeedsYou,
    Done,
    Cancelled,
}
impl TaskState {
    pub fn closed(self) -> bool {
        matches!(self, Self::Done | Self::Cancelled)
    }
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Copy, Default)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum TaskOwner {
    #[default]
    #[serde(alias = "user")]
    You,
    Agent,
    Both,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
#[non_exhaustive]
pub enum TaskOrigin {
    #[default]
    #[serde(alias = "user")]
    You,
    Agent {
        session: Option<String>,
    },
    #[serde(rename = "github")]
    GitHub,
    Capture,
}
