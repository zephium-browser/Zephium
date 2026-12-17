use super::*;
use crate::{
    github::{GithubBadge, GithubLinkView},
    ids::{ResourceId, SpaceId},
    projects::ProjectId,
    resources::ResourceKind,
};
pub type Cursor = String;
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Copy)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum TaskView {
    Today,
    Upcoming { days: u8 },
    Inbox,
    Area,
    Project,
    AgentWork,
    Done,
    Trash,
    Search,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct TaskQuery {
    pub view: TaskView,
    pub today: Date,
    pub area: Option<SpaceId>,
    pub project: Option<ProjectId>,
    pub search: String,
    pub after: Option<Cursor>,
    pub limit: u16,
}
impl TaskQuery {
    pub fn validate(&self) -> bool {
        (1..=100).contains(&self.limit)
            && self.search.len() <= 200
            && !self.search.contains('\0')
            && self
                .after
                .as_ref()
                .is_none_or(|s| !s.is_empty() && s.len() <= 2048 && !s.contains('\0'))
            && match self.view {
                TaskView::Upcoming { days } => (1..=31).contains(&days),
                TaskView::Area => self.area.is_some(),
                TaskView::Project => self.project.is_some(),
                _ => true,
            }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct TaskPage {
    pub sections: Vec<TaskSection>,
    pub next: Option<Cursor>,
    pub counts: TaskCounts,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct TaskSection {
    pub key: SectionKey,
    pub total: u32,
    pub rows: Vec<TaskRow>,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Copy)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum SectionKey {
    Overdue,
    Today,
    Finished,
    Ready,
    Day(Date),
    Later(YearMonth),
    State(TaskState),
    Project(ProjectId),
    Area(SpaceId),
    Loose,
    Phase(AgentPhase),
    Done,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Copy)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct YearMonth {
    pub year: u16,
    pub month: u8,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Copy)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum AgentPhase {
    Planning,
    Running,
    Waiting,
    NeedsYou,
    Finished,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct ProjectRef {
    pub id: ProjectId,
    pub title: String,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct LiveAgent {
    pub state: AgentPhase,
    pub line: String,
    pub asks: u32,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Copy)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum DoneBy {
    You,
    Agent,
    #[serde(rename = "github")]
    GitHub,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct TaskRow {
    pub id: ResourceId,
    pub revision: String,
    pub title: String,
    pub status: TaskState,
    pub owner: TaskOwner,
    pub agent: Option<AgentLabel>,
    pub area: Option<SpaceId>,
    pub project: Option<ProjectRef>,
    pub priority: TaskPriority,
    pub due_date: Option<Date>,
    pub due_time: Option<String>,
    pub deadline: Option<Date>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<TaskContext>,
    pub repeat: bool,
    pub reminder: bool,
    pub next_action: Option<String>,
    pub steps: (u32, u32),
    pub github: Option<GithubBadge>,
    pub live: Option<LiveAgent>,
    pub done_by: Option<DoneBy>,
    pub completed_at: Option<String>,
    pub updated_at: String,
    pub sort_key: Option<String>,
}
impl TaskRow {
    pub fn day_due(&self) -> Option<Date> {
        self.due_date.into_iter().chain(self.deadline).min()
    }
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct TaskCounts {
    pub inbox: u32,
    pub today: u32,
    pub overdue: u32,
    pub needs_you: u32,
    pub running: u32,
    pub upcoming: u32,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct TaskDetail<S = TaskSessionRef> {
    pub row: TaskRow,
    pub description: String,
    pub steps: Vec<TaskStep>,
    pub related: Vec<RelatedResource>,
    pub links: Vec<TaskLink>,
    pub github: Vec<GithubLinkView>,
    pub desks: Vec<DeskRef>,
    pub sessions: Vec<S>,
    pub reminders: Vec<Reminder>,
    pub repeat: Option<Repeat>,
    pub context: Option<TaskContext>,
    pub activity: ActivityPage,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct DeskRef {
    pub id: String,
    pub title: String,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct TaskSessionRef {
    pub session: String,
    pub title: String,
    pub provider: AgentLabel,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct RelatedResource {
    pub id: ResourceId,
    pub title: String,
    pub kind: ResourceKind,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Copy)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum LinkKind {
    Page,
    File,
    Github,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct TaskLink {
    pub id: ResourceId,
    pub kind: LinkKind,
    pub target: String,
    pub title: String,
    #[serde(with = "crate::tasks::decimal")]
    #[cfg_attr(feature="ipc-types",specta(type=String))]
    pub created_at: Timestamp,
}
impl TaskLink {
    pub fn validate(&self) -> bool {
        self.title.len() <= 1024
            && !self.title.contains('\0')
            && self.target.len() <= 4096
            && match self.kind {
                LinkKind::Page => valid_page_link(&self.target),
                LinkKind::File => crate::areas::local_path(&self.target),
                LinkKind::Github => crate::github::parse(&self.target).is_some(),
            }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct ActivityPage {
    pub entries: Vec<ActivityEntry>,
    pub before: Option<Cursor>,
}
