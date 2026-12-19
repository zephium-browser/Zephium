use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProviderSel {
    Codex,
    Claude,
    Acp { preset_or_custom: String },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentAttentionReasonV1 {
    Asked,
    Finished,
    Failed,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentTailKindV1 {
    Message,
    Thinking,
    Tool,
    Command,
    Diff,
    Plan,
    Error,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AgentTailEntryV1 {
    pub id: String,
    pub kind: AgentTailKindV1,
    pub text: String,
    pub at: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentRefusalV1 {
    Private,
    NotFound,
    Folder,
    CreateFolder,
    FolderTimeout,
    AdmissionTimeout,
    NeedsTrust,
    Full,
    Provider,
    FullAccessConfirmationRequired,
    PageAttachmentUnsupported,
    Invalid,
    Busy,
    Unavailable,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentPairMemberV1 {
    pub provider: ProviderSel,
    pub model: Option<String>,
    pub effort: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentPairV1 {
    pub id: String,
    pub name: String,
    pub builder: AgentPairMemberV1,
    pub reviewer: AgentPairMemberV1,
    pub prompt: String,
    pub max_rounds: u8,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentAcpV1 {
    pub id: String,
    pub name: String,
    pub program: String,
    pub args: Vec<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentLinkStateV1 {
    Idle,
    Passing,
    Reviewing,
    Returning,
    Passed,
    Stopped,
    NeedsYou,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentLinkV1 {
    pub id: String,
    pub desk: String,
    pub from: String,
    pub to: String,
    pub back: bool,
    pub limit: u8,
    pub round: u8,
    pub state: AgentLinkStateV1,
}
