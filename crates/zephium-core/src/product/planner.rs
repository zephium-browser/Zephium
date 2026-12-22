use super::*;
use crate::tasks::{Reminder, TaskPriority, TaskStep};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskPlan {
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
    /// What is being done, what is due, what comes in the week after it, and
    /// what was finished today.
    #[default]
    Today,
    Upcoming,
    Anytime,
    Someday,
    /// Finished, or given up on.
    Done,
    /// Every task that is not in the trash, by its state.
    All,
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
    /// Put off, with no day in sight.
    pub someday: bool,
    pub state: TaskState,
    pub steps: (usize, usize),
    pub agent: bool,
    pub run: Option<(ResourceId, TaskState)>,
    pub workspace: Option<WorkspaceId>,
    /// It came from a page, or holds one.
    pub page: Option<CardId>,
}

pub const TASK_PAGE: usize = 200;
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
    /// Moves it to another day at its own time.
    Day(Option<Date>),
    /// Without a day of its own it is meant for today.
    Time(Option<String>),
    Repeat(Option<Repeat>),
    Duration(Option<u32>),
    /// A day, the time it starts and how many minutes, all at once.
    Span(Date, String, u32),
    Deadline(Option<Date>),
    Someday,
    Priority(TaskPriority),
    /// Puts a label on it, or takes it off.
    Label(String, bool),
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
    /// Its tasks stay, and belong to no project.
    RemoveProject(ResourceId),
    Promote(Box<Task>, String),
    Calendar(Bounds),
    Pin(ResourceId, Bounds),
    Change(Vec<ResourceId>, TaskChange),
    Undo,
}

/// What the clock has to say about tasks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reminders {
    /// What has just come, to be said once in one window.
    pub say: Option<String>,
    /// What came since yesterday and is not dealt with, the newest first.
    pub due: Vec<Due>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Due {
    pub task: ResourceId,
    pub title: String,
    /// None where it belongs to no space of its own.
    pub space: Option<SpaceId>,
    pub date: Date,
    pub time: String,
    /// Moving its hour moves the reminder, and nothing but this once.
    pub moves: bool,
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
    pub done: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub date: Date,
    pub minute: u16,
    pub title: String,
    pub minutes: Option<u32>,
}
