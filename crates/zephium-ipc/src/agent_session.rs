use serde::{Deserialize, Serialize};
use specta::Type;
pub use zephium_agents::model::{
    AttachmentRef, Capabilities, Failure, HandoffRef, ItemBody, ItemStatus, ProviderSel, Request,
    RequestKind, RequestOption, SendDisposition, SignedIn, State,
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum AgentProviderKindV1 {
    Codex,
    Claude,
    Acp,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(transparent)]
pub struct AttachmentV1(pub AttachmentRef);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(transparent)]
pub struct AgentStateV1(pub State);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(transparent)]
pub struct AgentRequestV1(pub Request);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct AgentItemV1 {
    pub id: String,
    pub turn: String,
    pub seq: String,
    pub rev: u32,
    pub status: ItemStatus,
    pub body: ItemBody,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct AgentProviderLabelV1 {
    pub kind: AgentProviderKindV1,
    pub label: String,
    pub acp_agent: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct AgentProviderV1 {
    pub provider: AgentProviderLabelV1,
    pub path: Option<String>,
    pub version: Option<String>,
    pub signed_in: SignedIn,
    pub below_floor: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct AgentFolderV1 {
    pub grant: String,
    pub display: String,
    pub trusted: bool,
    pub settings_files: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub protected: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum AgentStartFolderV1 {
    Grant {
        grant: String,
    },
    NewFolder,
    /// The folder another session of this space works in, as it stands trusted.
    Session {
        session: String,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct AgentStartV1 {
    #[serde(default)]
    pub desk: Option<String>,
    /// Where the person's view has free room for the card, as its top-left.
    #[serde(default)]
    pub at: Option<zephium_core::work::desk::DeskPoint>,
    pub space: String,
    pub task: Option<String>,
    pub folder: AgentStartFolderV1,
    pub provider: AgentProviderKindV1,
    pub acp_agent: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub mode: String,
    pub confirm_full_access: bool,
    pub text: String,
    pub attachments: Vec<AttachmentV1>,
    pub handoff: Option<HandoffRef>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct AgentSessionIdV1 {
    pub session: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct AgentDiscoverV1 {
    pub provider: AgentProviderKindV1,
    pub acp_agent: Option<String>,
    pub folder: Option<String>,
    pub cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct AgentFoundV1 {
    pub provider: AgentProviderLabelV1,
    pub native: String,
    pub title: String,
    pub folder_display: String,
    pub branch: Option<String>,
    pub updated_at: String,
    pub running_elsewhere: bool,
    pub folder_exists: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub protected: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct AgentDiscoverPageV1 {
    pub rows: Vec<AgentFoundV1>,
    pub cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum AgentContinueHowV1 {
    Continue,
    Copy,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct AgentContinueV1 {
    pub provider: ProviderSel,
    pub native: String,
    pub how: AgentContinueHowV1,
    pub space: String,
    pub task: Option<String>,
    pub folder_override: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct AgentSendInputV1 {
    pub session: String,
    pub text: String,
    pub attachments: Vec<AttachmentV1>,
    pub handoff: Option<HandoffRef>,
    #[serde(default)]
    pub confirm_full_access: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct AgentSendV1 {
    pub disposition: SendDisposition,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum AgentAnswerV1 {
    Option { native: String },
    Answers { answers: Vec<Vec<String>> },
    Cancel,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct AgentConfigureV1 {
    pub session: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub mode: Option<String>,
    pub confirm_full_access: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct AgentItemsPageV1 {
    pub items: Vec<AgentItemV1>,
    pub cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct AgentHandoffChipV1 {
    pub source: HandoffRef,
    pub provider: AgentProviderLabelV1,
    pub task: String,
    pub folder_display: String,
    pub excerpt: String,
    pub diff: Option<String>,
    pub files: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum AgentOriginV1 {
    New,
    Continued,
    Forked,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum AgentAttentionReasonV1 {
    Asked,
    Finished,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum AgentPairRoleV1 {
    Builder,
    Reviewer,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct AgentPlanProgressV1 {
    pub done: u32,
    pub total: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct AgentPairProgressV1 {
    pub round: u8,
    pub limit: u8,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
pub struct AgentTailEntryV1 {
    pub id: String,
    pub kind: AgentTailKindV1,
    pub text: String,
    pub at: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct AgentTileV1 {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home_desk: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home_task: Option<zephium_core::ids::ResourceId>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub request: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub started_at: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tail: Vec<AgentTailEntryV1>,
    pub session: String,
    pub task: String,
    pub provider: AgentProviderLabelV1,
    pub title: String,
    pub folder_name: String,
    pub model_label: String,
    pub state: AgentStateV1,
    pub line: String,
    pub last_text: String,
    pub requests: u32,
    pub plan: Option<AgentPlanProgressV1>,
    pub changed_files: u32,
    pub attention: bool,
    pub attention_reason: Option<AgentAttentionReasonV1>,
    pub origin: AgentOriginV1,
    pub pair_role: Option<AgentPairRoleV1>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pair_progress: Option<AgentPairProgressV1>,
    pub updated_at: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum AgentRecoveryV1 {
    SignIn,
    Update,
    PickFolder,
    Restart,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct AgentFailureV1 {
    pub kind: Failure,
    pub message: String,
    pub action: Option<AgentRecoveryV1>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
pub struct AgentSessionV1 {
    #[serde(flatten)]
    pub tile: AgentTileV1,
    pub folder_display: String,
    pub program_version: Option<String>,
    pub mode: String,
    /// The reasoning effort chosen for its turns, when one was.
    pub effort: Option<String>,
    pub capabilities: Capabilities,
    pub browser_access: bool,
    pub failure: Option<AgentFailureV1>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct AgentNeedV1 {
    pub session: String,
    pub task: String,
    pub request: String,
    pub kind: RequestKind,
    pub summary: String,
    pub options: Vec<RequestOption>,
    pub created_at: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct AgentSessionsChanged {
    pub space: String,
    pub sessions: Vec<AgentSessionV1>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct AgentTilesChanged {
    pub tiles: Vec<AgentTileV1>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct AgentNeedsChanged {
    pub space: String,
    pub items: Vec<AgentNeedV1>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum AgentStreamV1 {
    Item(AgentItemV1),
    Delta { item: String, append: String },
    Request(AgentRequestV1),
    Settled { request: String },
    State(AgentStateV1),
    Diff { turn: String, diff: String },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct AgentPairMemberV1 {
    pub provider: ProviderSel,
    pub model: Option<String>,
    pub effort: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct AgentPairV1 {
    pub id: String,
    pub name: String,
    pub builder: AgentPairMemberV1,
    pub reviewer: AgentPairMemberV1,
    pub prompt: String,
    pub max_rounds: u8,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct AgentAcpV1 {
    pub id: String,
    pub name: String,
    pub program: String,
    pub args: Vec<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, Type)]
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct AgentLinksChanged {
    pub desk: String,
    pub links: Vec<AgentLinkV1>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn answer_round_trip_preserves_the_native_choice_and_refuses_unknown_fields() {
        let wire = json!({"kind":"option", "native":"acceptWithExecpolicyAmendment"});
        let answer: AgentAnswerV1 = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(serde_json::to_value(answer).unwrap(), wire);
        assert!(
            serde_json::from_value::<AgentAnswerV1>(json!({"kind":"option", "label":"Allow"}))
                .is_err()
        );
        assert!(serde_json::from_value::<AgentAnswerV1>(
            json!({"kind":"option", "native":"x","grant":"injected"})
        )
        .is_err());
    }

    #[test]
    fn pair_progress_is_optional_for_existing_tiles() {
        let mut wire = json!({
            "session":"s","task":"a","provider":{"kind":"codex","label":"Codex","acp_agent":null},
            "title":"Build","folder_name":"repo","model_label":"","state":{"kind":"ready","value":{"awake":true}},
            "line":"","last_text":"","requests":0,"plan":null,"changed_files":0,"attention":false,
            "attention_reason":null,"origin":"new","pair_role":"builder","updated_at":"2026-11-29T00:00:00Z"
        });
        let tile: AgentTileV1 = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(tile.home_task, None);
        assert_eq!(tile.pair_progress, None);
        assert_eq!(serde_json::to_value(tile).unwrap(), wire);
        wire["pair_progress"] = json!({"round":2,"limit":3});
        let tile: AgentTileV1 = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(tile.pair_progress.unwrap().round, 2);
    }

    #[test]
    fn streamed_items_keep_the_full_sequence_cursor() {
        let wire = json!({"kind":"item","value":{"id":"item","turn":"turn","seq":u64::MAX.to_string(),"rev":2,"status":"done","body":{"kind":"agent","markdown":"reply"}}});
        let event: AgentStreamV1 = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(serde_json::to_value(event).unwrap(), wire);
    }
}
