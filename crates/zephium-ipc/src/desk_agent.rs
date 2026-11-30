use serde::{Deserialize, Serialize};
use specta::Type;
use zephium_core::{
    ids::ItemId,
    search::SearchEngine,
    work::{
        artifact::WorkArtifactDataV1,
        desk::{DeskAgentCreate, DeskAgentReplayInput, DeskContextItem},
        objects::WorkFigureV1,
        WorkArtifactId, WorkCommandId, WorkEnvironmentId, WorkExecutionId, WorkId, WorkPartId,
        WorkStepId,
    },
};

#[derive(Clone, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DeskAgentIntentV1 {
    Read {
        desk: WorkEnvironmentId,
    },
    ReadArtifact {
        desk: WorkEnvironmentId,
        request: WorkId,
        execution: WorkExecutionId,
        artifact: WorkArtifactId,
    },
    Ask {
        #[serde(default)]
        #[specta(optional)]
        source_moment: Option<String>,
        desk: WorkEnvironmentId,
        command: WorkCommandId,
        text: String,
        context: Vec<DeskContextItem>,
        about: Option<WorkId>,
    },
    Stop {
        desk: WorkEnvironmentId,
        command: WorkCommandId,
        request: WorkId,
    },
    Answer {
        desk: WorkEnvironmentId,
        command: WorkCommandId,
        request: WorkId,
        ask: WorkStepId,
        choice: Option<DeskAgentChoiceV1>,
        option: Option<u8>,
    },
    Again {
        desk: WorkEnvironmentId,
        command: WorkCommandId,
        request: WorkId,
    },
    KeepGoing {
        desk: WorkEnvironmentId,
        command: WorkCommandId,
        request: WorkId,
    },
    OpenVisit {
        desk: WorkEnvironmentId,
        request: WorkId,
        visit: WorkStepId,
    },
    Forget {
        desk: WorkEnvironmentId,
        request: WorkId,
    },
}

impl DeskAgentIntentV1 {
    pub fn desk(&self) -> WorkEnvironmentId {
        match self {
            Self::Read { desk }
            | Self::ReadArtifact { desk, .. }
            | Self::Ask { desk, .. }
            | Self::Stop { desk, .. }
            | Self::Answer { desk, .. }
            | Self::Again { desk, .. }
            | Self::KeepGoing { desk, .. }
            | Self::OpenVisit { desk, .. }
            | Self::Forget { desk, .. } => *desk,
        }
    }

    pub fn replay_input(&self) -> Option<(WorkCommandId, DeskAgentReplayInput)> {
        use DeskAgentReplayInput as Input;
        Some(match self {
            Self::Ask {
                source_moment,
                command,
                text,
                context,
                about,
                ..
            } => (
                *command,
                Input::Ask(DeskAgentCreate {
                    source_moment: source_moment.clone(),
                    command: *command,
                    text: text.clone(),
                    context: context.clone(),
                    about: *about,
                }),
            ),
            Self::Again { command, .. } => (*command, Input::Again),
            Self::KeepGoing {
                command, request, ..
            } => (*command, Input::Continue(*request)),
            Self::Stop {
                command, request, ..
            } => (*command, Input::Stop(*request)),
            Self::Answer {
                command,
                request,
                ask,
                choice,
                option,
                ..
            } => (
                *command,
                Input::Answer {
                    work: *request,
                    step: *ask,
                    choice: choice.map(|choice| matches!(choice, DeskAgentChoiceV1::Allow)),
                    option: *option,
                },
            ),
            Self::Read { .. }
            | Self::ReadArtifact { .. }
            | Self::OpenVisit { .. }
            | Self::Forget { .. } => return None,
        })
    }
}

#[derive(Clone, Copy, Deserialize, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum DeskAgentChoiceV1 {
    Allow,
    Deny,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum DeskAgentRefusalV1 {
    Running,
    Full,
    Model,
    Busy,
    Unknown,
    Private,
    AiOff,
    NotFound,
    Invalid,
    NotWaiting,
    Expired,
}

impl From<zephium_core::work::WorkError> for DeskAgentRefusalV1 {
    fn from(error: zephium_core::work::WorkError) -> Self {
        use zephium_core::work::WorkError;
        match error {
            WorkError::Expired => Self::Expired,
            WorkError::AiOff => Self::AiOff,
            WorkError::Running => Self::Running,
            WorkError::Capacity => Self::Full,
            WorkError::NotFound | WorkError::ProfileUnavailable => Self::NotFound,
            WorkError::Conflict | WorkError::Unavailable | WorkError::Shutdown => Self::Busy,
            WorkError::OutcomeUnknown | WorkError::CorruptRun => Self::Unknown,
            WorkError::Invalid | WorkError::ReviewRequired => Self::Invalid,
        }
    }
}

#[derive(Clone, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DeskAgentResponseV1 {
    Snapshot { snapshot: DeskAgentSnapshotV1 },
    Artifact { data: Box<WorkArtifactDataV1> },
    Admitted { request: WorkId },
    Applied,
    Refused { refusal: DeskAgentRefusalV1 },
}

#[derive(Clone, Debug, Deserialize, Serialize, Type)]
pub struct DeskAgentsChangedV1 {
    pub desk: WorkEnvironmentId,
}

#[derive(Clone, Serialize, Type)]
pub struct DeskAgentSnapshotV1 {
    pub desk: WorkEnvironmentId,
    pub requests: Vec<DeskAgentRequestV1>,
    pub elsewhere: Vec<DeskAgentElsewhereV1>,
    pub running: u8,
    pub omitted: u16,
    pub unreadable: u16,
}

#[derive(Clone, Serialize, Type)]
pub struct DeskAgentElsewhereV1 {
    pub desk: WorkEnvironmentId,
    pub name: String,
    pub working: u8,
    pub waiting: u8,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum DeskAgentStateV1 {
    NotStarted,
    Starting,
    Working,
    Waiting,
    Done,
    Stopped,
    Failed,
    Interrupted,
    Unknown,
}

#[derive(Clone, Copy, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum DeskAgentPartStateV1 {
    Working,
    Waiting,
    Done,
    Failed,
    Stopped,
}

#[derive(Clone, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DeskAgentEndV1 {
    Stopped,
    Budget,
    Provider { fix: DeskAgentProviderFixV1 },
    Closed,
    Unknown { site: String },
    Failed,
}

#[derive(Clone, Copy, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum DeskAgentProviderFixV1 {
    Settings,
    Later,
}

#[derive(Clone, Copy, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum DeskAgentVisitKindV1 {
    Page,
    Search,
}

#[derive(Clone, Copy, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum DeskAgentVisitStateV1 {
    Live,
    Read,
    Failed,
    Signin,
}

#[derive(Clone, Serialize, Type)]
pub struct DeskAgentVisitV1 {
    pub id: WorkStepId,
    pub kind: DeskAgentVisitKindV1,
    pub title: String,
    pub host: String,
    pub engine: Option<SearchEngine>,
    pub icon: Option<crate::IconRef>,
    pub picture: Option<String>,
    #[specta(optional)]
    pub preview: Option<String>,
    pub state: DeskAgentVisitStateV1,
    pub tab: Option<ItemId>,
}

#[derive(Clone, Serialize, Type)]
pub struct DeskAgentFoundV1 {
    pub id: String,
    pub text: String,
    pub visit: Option<WorkStepId>,
}

#[derive(Clone, Serialize, Type)]
pub struct DeskAgentPartV1 {
    pub id: WorkPartId,
    pub title: String,
    pub state: DeskAgentPartStateV1,
    pub now: Option<String>,
    pub visits: Vec<DeskAgentVisitV1>,
    pub found: Vec<DeskAgentFoundV1>,
}

#[derive(Clone, Copy, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum DeskAgentMadeKindV1 {
    Document,
    Table,
    Chart,
    Checklist,
    Plan,
    Code,
    Picks,
}

#[derive(Clone, Serialize, Type)]
pub struct DeskAgentMadeV1 {
    pub id: WorkArtifactId,
    pub execution: WorkExecutionId,
    pub kind: DeskAgentMadeKindV1,
    pub title: String,
    pub summary: String,
    pub data: Option<WorkArtifactDataV1>,
    pub withheld: Option<DeskAgentMadeWithheldV1>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum DeskAgentMadeWithheldV1 {
    Size,
    Unavailable,
}

#[derive(Clone, Serialize, Type)]
pub struct DeskAgentReplyV1 {
    pub headline: String,
    pub text: String,
    pub points: Vec<String>,
    pub figures: Vec<WorkFigureV1>,
}

#[derive(Clone, Copy, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum DeskAgentAskStateV1 {
    Waiting,
    DecideElsewhere,
    Allowed,
    Denied,
    Expired,
}

#[derive(Clone, Serialize, Type)]
pub struct DeskAgentAskV1 {
    pub id: WorkStepId,
    pub part: Option<WorkPartId>,
    pub asked_by: String,
    pub elsewhere: Option<DeskAgentNativeAskV1>,
    pub headline: String,
    pub exact: Option<String>,
    pub facts: Vec<DeskAgentFactV1>,
    pub host: String,
    pub picture: Option<String>,
    pub choices: Vec<DeskAgentChoiceV1>,
    pub options: Vec<DeskAgentOptionV1>,
    pub state: DeskAgentAskStateV1,
    pub at: u16,
    pub of: u16,
}

#[derive(Clone, Serialize, Type)]
pub struct DeskAgentNativeAskV1 {
    pub work: WorkId,
    pub execution: zephium_core::work::WorkExecutionId,
    pub step: WorkStepId,
}

#[derive(Clone, Serialize, Type)]
pub struct DeskAgentOptionV1 {
    pub index: u8,
    pub label: String,
}

#[derive(Clone, Serialize, Type)]
pub struct DeskAgentFactV1 {
    pub label: String,
    pub value: String,
}

#[derive(Clone, Serialize, Type)]
pub struct DeskAgentStepV1 {
    pub id: WorkStepId,
    pub text: String,
    pub part: Option<WorkPartId>,
}

#[derive(Clone, Serialize, Type)]
pub struct DeskAgentSourceV1 {
    pub title: String,
    pub host: String,
}

#[derive(Clone, Default, Serialize, Type)]
pub struct DeskAgentDetailV1 {
    pub steps: Vec<DeskAgentStepV1>,
    pub sources: Vec<DeskAgentSourceV1>,
    pub model: Option<String>,
    pub seconds: u32,
    pub cost: Option<String>,
}

#[derive(Clone, Default, Serialize, Type)]
pub struct DeskAgentOmittedV1 {
    pub parts: u16,
    pub visits: u16,
    pub found: u16,
    pub made: u16,
    pub steps: u16,
    pub sources: u16,
    pub asks: u16,
    pub replies: u16,
}

#[derive(Clone, Serialize, Type)]
pub struct DeskAgentRequestV1 {
    pub id: WorkId,
    pub root: Option<WorkId>,
    pub about: Option<WorkId>,
    pub text: String,
    #[specta(type = f64)]
    pub at: u64,
    pub state: DeskAgentStateV1,
    pub now: Option<String>,
    pub end: Option<DeskAgentEndV1>,
    pub parts: Vec<DeskAgentPartV1>,
    pub visits: Vec<DeskAgentVisitV1>,
    pub reply: Option<DeskAgentReplyV1>,
    pub made: Vec<DeskAgentMadeV1>,
    pub asks: Vec<DeskAgentAskV1>,
    pub detail: DeskAgentDetailV1,
    pub omitted: DeskAgentOmittedV1,
}
