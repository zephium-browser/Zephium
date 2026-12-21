use super::*;
use crate::tasks::{Reminder, TaskPriority, TaskStep};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskPlan {
    /// A deliberate decision to stop, kept on the board instead of in Trash.
    #[serde(default)]
    pub declined: bool,
    pub priority: TaskPriority,
    pub duration: Option<u32>,
    pub steps: Vec<TaskStep>,
    pub labels: Vec<String>,
    pub heading: Option<String>,
    pub someday: bool,
    pub reminders: Vec<Reminder>,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskList {
    #[default]
    Today,
    Upcoming,
    Anytime,
    Someday,
    Done,
    Board,
    Trash,
    Project(ResourceId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskProject {
    pub id: ResourceId,
    pub title: String,
    pub notes: String,
    pub headings: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskPin {
    pub title: String,
    pub state: TaskState,
    pub date: Option<Date>,
    pub project: Option<(ResourceId, String)>,
}

pub type TaskSuggestion = (String, Option<u32>, Option<Date>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskSummary {
    pub project: Option<ResourceId>,
    pub id: ResourceId,
    pub title: String,
    pub due: Option<Date>,
    pub time: Option<String>,
    pub deadline: Option<Date>,
    pub priority: TaskPriority,
    pub duration: Option<u32>,
    pub labels: Vec<String>,
    pub heading: Option<String>,
    pub state: TaskState,
    pub steps: (usize, usize),
    pub agent: bool,
    pub run: Option<(ResourceId, TaskState)>,
    pub workspace: Option<WorkspaceId>,
}

pub const TASK_PAGE: usize = 48;
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskPage {
    pub rows: Vec<TaskSummary>,
    pub more: bool,
    pub revision: Revision,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TaskChange {
    Complete,
    Reopen,
    Remove,
    Restore,
    MoveTo(TaskState),
    Schedule(Option<Date>, Option<String>),
    Duration(u32),
    Deadline(Option<Date>),
    Someday,
    Priority(TaskPriority),
    Label(String),
    Project(Option<ResourceId>, Option<String>),
    Workspace(WorkspaceId),
    Before(TaskList, Option<ResourceId>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlannerEdit {
    LinkRun(ResourceId, ResourceId),
    Project(TaskProject),
    Add(Vec<Task>, Option<(TaskList, ResourceId)>),
    Update(Box<Task>),
    Promote(Box<Task>, String),
    Calendar(Bounds),
    Pin(ResourceId, Bounds),
    Change(Vec<ResourceId>, TaskChange),
    Undo,
}

/// Calendar sources supply local times. Only task entries can be moved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Agenda {
    pub revision: Revision,
    pub tasks: Vec<Planned>,
    pub events: Vec<Event>,
    pub more: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Planned {
    pub id: ResourceId,
    pub title: String,
    pub date: Option<Date>,
    pub time: Option<String>,
    pub minutes: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub date: Date,
    pub minute: u16,
    pub title: String,
    pub minutes: Option<u32>,
}
