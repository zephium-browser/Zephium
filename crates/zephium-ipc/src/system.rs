use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::BTreeSet;
use zephium_core::{
    areas::{AreaSettings, FolderConnection},
    capture::{valid_input, CaptureContext},
    github::GithubError,
    ids::{ProfileId, ResourceId, SpaceId},
    inbox::{
        batch::{BatchPlan, BatchRefusal},
        AnswerRefusal, InboxId, InboxKind, InboxSection, OptionId,
    },
    tasks::{Cursor, Date},
};

use crate::SpaceView;

pub use zephium_core::{areas::AreaField as AreaFieldV1, inbox::InboxCounts as InboxCountsV1};

pub const MAX_SYSTEM_PAYLOAD_BYTES: usize = 64 * 1024;
pub const MAX_SYSTEM_PAGE_ROWS: usize = 100;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct AgentWorkingViewV1 {
    pub profile: ProfileId,
    pub space: SpaceId,
    pub session: ResourceId,
    pub area: Option<ResourceId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum AreaCallV1 {
    List,
    Get {
        space: SpaceId,
    },
    Update {
        space: SpaceId,
        expected_revision: String,
        set: Vec<AreaFieldV1>,
    },
    DeskCount {
        space: SpaceId,
    },
    Projects {
        space: SpaceId,
        after: Option<ResourceId>,
        limit: u16,
    },
    PickFolder {
        space: SpaceId,
    },
}

impl AreaCallV1 {
    pub fn validate(&self) -> bool {
        match self {
            Self::Projects { limit, .. } => {
                (1..=MAX_SYSTEM_PAGE_ROWS).contains(&usize::from(*limit))
            }
            Self::Update {
                expected_revision,
                set,
                ..
            } => {
                expected_revision
                    .parse::<u64>()
                    .is_ok_and(|n| n.to_string() == *expected_revision)
                    && AreaFieldV1::valid_set(set)
            }
            _ => true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct AreaV1 {
    pub space: SpaceView,
    pub settings: AreaSettings,
    pub counts: AreaCountsV1,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct AreaCountsV1 {
    pub needs_you: u32,
    pub today: u32,
    pub open: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum AreaReplyV1 {
    Areas {
        items: Vec<AreaV1>,
    },
    Area {
        area: AreaV1,
    },
    Applied {
        area: AreaV1,
    },
    DeskCount {
        count: u32,
    },
    Projects {
        items: Vec<zephium_core::tasks::ProjectRef>,
        next: Option<ResourceId>,
    },
    Folder {
        folder: FolderConnection,
    },
    Error {
        error: AreaErrorV1,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum AreaErrorV1 {
    Invalid,
    NotFound,
    Conflict,
    Capacity,
    Unavailable,
    Private,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum InboxCallV1 {
    Page {
        section: Option<InboxKind>,
        after: Option<Cursor>,
        limit: u16,
    },
    Counts,
    Answer {
        item: InboxId,
        generation: String,
        option: OptionId,
    },
    LinkUpdateTo {
        item: ResourceId,
        generation: String,
        task: ResourceId,
    },
    Preview {
        line: String,
        scope: Vec<InboxId>,
        focused: InboxKind,
    },
    ApplyBatch {
        plan: BatchPlan,
        generations: Vec<(InboxId, String)>,
    },
    Dismiss {
        items: Vec<InboxId>,
    },
}

impl InboxCallV1 {
    pub fn validate(&self) -> bool {
        match self {
            Self::Page { after, limit, .. } => {
                (1..=MAX_SYSTEM_PAGE_ROWS).contains(&usize::from(*limit))
                    && after.as_deref().is_none_or(|s| valid_key(s, 1024))
            }
            Self::Counts => true,
            Self::LinkUpdateTo {
                item, generation, ..
            } => valid_generation(&InboxId::Durable(*item), generation),
            Self::Answer {
                item,
                generation,
                option,
            } => item.validate() && valid_generation(item, generation) && valid_key(option, 128),
            Self::Preview { line, scope, .. } => {
                !line.trim().is_empty()
                    && line.len() <= 500
                    && !line.contains('\0')
                    && valid_items(scope)
            }
            Self::ApplyBatch { plan, generations } => {
                let total = plan.apply.len() + plan.leave.len() + plan.separately.len();
                if total > MAX_SYSTEM_PAGE_ROWS || generations.len() > MAX_SYSTEM_PAGE_ROWS {
                    return false;
                }
                let mut items = BTreeSet::new();
                let mut revisions = BTreeSet::new();
                generations.iter().all(|(id, generation)| {
                    id.validate() && valid_generation(id, generation) && revisions.insert(id)
                }) && plan.apply.iter().all(|(id, option)| {
                    revisions.contains(id) && items.insert(id) && valid_key(option, 128)
                }) && plan
                    .leave
                    .iter()
                    .chain(plan.separately.iter().map(|(id, _)| id))
                    .all(|id| id.validate() && items.insert(id))
            }
            Self::Dismiss { items } => !items.is_empty() && valid_items(items),
        }
    }
}

fn valid_generation(item: &InboxId, generation: &str) -> bool {
    match item {
        InboxId::Durable(_) => zephium_core::resources::revision(generation).is_some(),
        _ => valid_key(generation, 256),
    }
}

fn valid_items(items: &[InboxId]) -> bool {
    let mut unique = BTreeSet::new();
    items.len() <= MAX_SYSTEM_PAGE_ROWS && items.iter().all(|id| id.validate() && unique.insert(id))
}

fn valid_key(value: &str, max: usize) -> bool {
    !value.is_empty() && value.len() <= max && !value.chars().any(char::is_control)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum InboxReplyV1 {
    Page {
        sections: Vec<InboxSection>,
        counts: InboxCountsV1,
        next: Option<Cursor>,
    },
    Counts {
        counts: InboxCountsV1,
    },
    Answered {
        item: InboxId,
        outcome: InboxOutcomeV1,
    },
    Preview {
        plan: BatchPlan,
    },
    Batch {
        outcomes: Vec<(InboxId, InboxOutcomeV1)>,
    },
    Error {
        error: InboxErrorV1,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum InboxOutcomeV1 {
    Applied,
    Deferred { operation: String },
    Error { error: InboxErrorV1 },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum InboxErrorV1 {
    Stale,
    Invalid,
    NotFound,
    Unavailable,
    Private,
    Ambiguous {
        phrase: String,
        candidates: Vec<InboxId>,
    },
    NoMatch {
        phrase: String,
    },
}

impl From<AnswerRefusal> for InboxErrorV1 {
    fn from(error: AnswerRefusal) -> Self {
        match error {
            AnswerRefusal::Invalid => Self::Invalid,
            AnswerRefusal::Stale => Self::Stale,
            AnswerRefusal::NotFound => Self::NotFound,
        }
    }
}

impl From<BatchRefusal> for InboxErrorV1 {
    fn from(error: BatchRefusal) -> Self {
        match error {
            BatchRefusal::Invalid => Self::Invalid,
            BatchRefusal::Ambiguous { phrase, candidates } => {
                Self::Ambiguous { phrase, candidates }
            }
            BatchRefusal::NoMatch { phrase } => Self::NoMatch { phrase },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum GithubCallV1 {
    Status,
    ConnectDevice,
    PollDevice {
        flow: ResourceId,
    },
    CancelDevice {
        flow: ResourceId,
    },
    MarkRead {
        item: ResourceId,
    },
    Merge {
        item: ResourceId,
        generation: String,
        option: OptionId,
        method: GithubMergeMethodV1,
    },
    ImportGh,
    Disconnect,
    Refresh {
        task: Option<ResourceId>,
    },
    Resolve {
        link: ResourceId,
        keep: GithubKeepV1,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum GithubMergeMethodV1 {
    Merge,
    Squash,
    Rebase,
}

impl GithubCallV1 {
    pub fn validate(&self) -> bool {
        match self {
            Self::Merge {
                item,
                generation,
                option,
                ..
            } => valid_generation(&InboxId::Durable(*item), generation) && valid_key(option, 128),
            _ => true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum GithubKeepV1 {
    Remote,
    Mine,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum GithubReplyV1 {
    Status {
        state: GithubStatusV1,
        login: Option<String>,
        paused_reason: Option<GithubPausedReasonV1>,
    },
    Device {
        user_code: String,
        verification_uri: String,
        flow: ResourceId,
        expires_in: u32,
    },
    Connected {
        login: String,
    },
    Error {
        error: GithubErrorV1,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum GithubStatusV1 {
    Disconnected,
    Connected,
    Paused,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum GithubPausedReasonV1 {
    AwaitingApproval,
    Inaccessible,
    Missing,
    SignedOut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum GithubErrorV1 {
    Github { error: GithubError },
    NotConfigured,
    Pending,
    Expired,
    Declined,
    Unavailable,
    Private,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct CaptureParseV1 {
    pub text: String,
    pub today: Date,
    pub now: String,
    pub context: CaptureContext,
}

impl CaptureParseV1 {
    pub fn validate(&self) -> bool {
        self.now
            .parse::<i64>()
            .is_ok_and(|n| n.to_string() == self.now)
            && valid_input(&self.text)
            && self.context.validate()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct CaptureReadingV1 {
    #[serde(flatten)]
    pub reading: zephium_core::capture::CaptureReading,
    pub area_name: Option<String>,
    pub project_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LauncherUndoV1 {
    Trashed,
    Deferred { operation: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct ExtractItemsV1 {
    pub text: String,
    pub today: Date,
}

impl ExtractItemsV1 {
    pub fn validate(&self) -> bool {
        self.text.len() <= 16 * 1024
            && !self
                .text
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r'))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ExtractedItemV1 {
    pub title: String,
    pub date: Option<Date>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct SystemChangedV1 {
    pub profile: ProfileId,
    pub topics: Vec<SystemTopicV1>,
    pub counts: Option<InboxCountsV1>,
    // Null when Tasks is off, neither tasks nor projects changed, or counts could not be read.
    pub today: Option<TaskCountsLiteV1>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum SystemTopicV1 {
    Automations,
    Tasks,
    Projects,
    Areas,
    Inbox,
    Github,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct TaskCountsLiteV1 {
    pub today: u32,
    pub overdue: u32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use zephium_core::inbox::{InboxDraft, InboxGroup, InboxItem, InboxSource};

    #[test]
    fn capture_input_reuses_core_validation_and_wire_types() {
        let request = json!({
            "text":"Write ✍️ tomorrow",
            "today":"2026-11-29",
            "now":"1795953600000",
            "context":{},
        });
        assert!(serde_json::from_value::<CaptureParseV1>(request.clone())
            .unwrap()
            .validate());
        for (field, value) in [
            ("text", json!("é".repeat(1001))),
            ("text", json!("Draft\0")),
            ("now", json!("+1795953600000")),
            ("context", json!({"selection":"x".repeat(4001)})),
            ("context", json!({"project":"00000000000000000000000001"})),
        ] {
            let mut malformed = request.clone();
            malformed[field] = value;
            assert!(!serde_json::from_value::<CaptureParseV1>(malformed)
                .unwrap()
                .validate());
        }
        let mut malformed = request;
        malformed["today"] = json!("2026-02-29");
        assert!(serde_json::from_value::<CaptureParseV1>(malformed).is_err());
    }

    #[test]
    fn picker_requests_reject_malformed_ids_and_unbounded_pages() {
        let id = ResourceId::from(1);
        let page = |after, limit| {
            serde_json::from_value::<AreaCallV1>(
                json!({"kind":"projects","space": id, "after":after,"limit":limit}),
            )
        };
        assert!(page(None, 100).unwrap().validate());
        assert!(!page(None, 101).unwrap().validate());
        assert!(page(Some("bad"), 1).is_err());
        let link = |generation, task| {
            serde_json::from_value::<InboxCallV1>(
                json!({"kind":"link_update_to","item":id,"generation":generation,"task":task}),
            )
        };
        assert!(link("1", id.to_string()).unwrap().validate());
        assert!(!link("01", id.to_string()).unwrap().validate());
        assert!(link("1", "bad".into()).is_err());
    }

    #[test]
    fn area_updates_reject_unknown_fields_and_duplicate_changes() {
        let mut json = json!({
            "kind":"update",
            "space":"00000000000000000000000001",
            "expected_revision":"9007199254740993",
            "set":[{"default_agent":null}],
        });
        assert!(serde_json::from_value::<AreaCallV1>(json.clone())
            .unwrap()
            .validate());
        json["set"] = json!([{"default_agent":null},{"default_agent":null}]);
        assert!(!serde_json::from_value::<AreaCallV1>(json.clone())
            .unwrap()
            .validate());
        json["call"] = json!("pick_folder");
        assert!(serde_json::from_value::<AreaCallV1>(json).is_err());
    }

    #[test]
    fn inbox_refuses_malformed_ids_plans_and_page_sizes() {
        for (limit, valid) in [(0, false), (1, true), (100, true), (101, false)] {
            assert_eq!(
                InboxCallV1::Page {
                    section: None,
                    after: None,
                    limit
                }
                .validate(),
                valid
            );
        }
        let item = InboxId::Live("control:confirm".into());
        let mut plan = BatchPlan {
            apply: vec![(item.clone(), "yes".into())],
            leave: vec![],
            separately: vec![],
            schedule: None,
        };
        let generations = vec![(item.clone(), "generation".into())];
        assert!(InboxCallV1::ApplyBatch {
            plan: plan.clone(),
            generations: generations.clone()
        }
        .validate());
        assert!(!InboxCallV1::ApplyBatch {
            plan: plan.clone(),
            generations: vec![]
        }
        .validate());
        plan.leave.push(item.clone());
        assert!(!InboxCallV1::ApplyBatch { plan, generations }.validate());
        assert!(!InboxCallV1::Answer {
            item: InboxId::Live("another-source:confirm".into()),
            generation: "generation".into(),
            option: "yes".into(),
        }
        .validate());
        assert_eq!(
            serde_json::to_value(InboxErrorV1::from(AnswerRefusal::Stale)).unwrap(),
            json!({"kind":"stale"})
        );
    }

    #[test]
    fn durable_answers_and_mark_read_require_valid_item_identifiers() {
        for generation in ["", "0", "01", "-1", "1-2", "18446744073709551616"] {
            assert!(!InboxCallV1::Answer {
                item: InboxId::Durable(1.into()),
                generation: generation.into(),
                option: "start".into()
            }
            .validate());
        }
        let id = ResourceId::generate();
        let call: GithubCallV1 =
            serde_json::from_value(json!({"kind":"mark_read","item":id})).unwrap();
        assert_eq!(call, GithubCallV1::MarkRead { item: id });
        for bad in [
            json!({"kind":"mark_read","thread":"123"}),
            json!({"kind":"mark_read","item":"../1"}),
        ] {
            assert!(serde_json::from_value::<GithubCallV1>(bad).is_err());
        }
    }

    #[test]
    fn system_types_export_with_the_shared_ipc_model() {
        let types = specta::Types::default()
            .register::<AreaCallV1>()
            .register::<AreaReplyV1>()
            .register::<InboxCallV1>()
            .register::<InboxReplyV1>()
            .register::<GithubCallV1>()
            .register::<GithubReplyV1>()
            .register::<CaptureParseV1>()
            .register::<CaptureReadingV1>()
            .register::<SystemChangedV1>()
            .register::<crate::ResourceReply>()
            .register::<crate::PanelState>()
            .register::<crate::ToolKind>();
        let output = specta_typescript::Typescript::default()
            .export(&types, specta_serde::PhasesFormat)
            .unwrap();
        assert!(output.contains("export type AreaCallV1"));
        assert!(output.contains("export type CaptureReading"));
        assert!(output.contains("export type AgentTileV1"));
        assert!(output.contains("\"search\" | \"task\""));
        assert!(output.contains("\"inbox\""));
    }

    #[test]
    fn inbox_page_budget_for_one_hundred_short_results() {
        let groups = (1..=MAX_SYSTEM_PAGE_ROWS)
            .map(|n| InboxGroup {
                key: None,
                members: vec![InboxItem {
                    id: InboxId::Durable((n as u128).into()),
                    generation: n.to_string(),
                    body: InboxDraft {
                        reason: None,
                        kind: InboxKind::Result,
                        title: "Weekly review".into(),
                        detail: "Reviewed open tasks and prepared next actions.".into(),
                        untrusted: false,
                        source: InboxSource::System,
                        area: None,
                        area_name: None,
                        task: None,
                        task_title: None,
                        danger: false,
                        options: vec![],
                        recommendation: None,
                        group: None,
                        created_at: 1_795_953_600_000,
                        expires_at: None,
                    },
                }],
            })
            .collect();
        let page = InboxReplyV1::Page {
            sections: vec![InboxSection {
                kind: InboxKind::Result,
                groups,
            }],
            counts: InboxCountsV1 {
                results: MAX_SYSTEM_PAGE_ROWS as u32,
                ..Default::default()
            },
            next: None,
        };
        let bytes = serde_json::to_vec(&page).unwrap();
        eprintln!("100 short Inbox results: {} bytes", bytes.len());
        assert!(bytes.len() <= MAX_SYSTEM_PAYLOAD_BYTES);
        assert_eq!(
            serde_json::from_slice::<InboxReplyV1>(&bytes).unwrap(),
            page
        );
    }
}
