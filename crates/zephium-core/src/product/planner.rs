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
    /// Written down, and not yet given a day or a list.
    Inbox,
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
    /// The colour it is told by.
    pub ink: u8,
}

impl TaskProject {
    /// The colours a list can have. The first is for one that chose none.
    pub const INKS: u8 = 10;

    /// The colour the fewest of these have, for the next one.
    pub fn next_ink(all: &[Self]) -> u8 {
        let used = |ink: &u8| all.iter().filter(|p| p.ink == *ink).count();
        (1..Self::INKS).min_by_key(used).unwrap_or(1)
    }
}

/// How many tasks are open in each list, and on each of the days ahead.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TaskCounts {
    pub inbox: usize,
    /// Due today or before.
    pub today: usize,
    pub upcoming: usize,
    pub someday: usize,
    pub projects: Vec<(ResourceId, usize)>,
    /// From today on.
    pub days: Vec<(Date, usize)>,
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
    /// The same for several on one day, each its own time.
    Plan(Date, Vec<(String, u32)>),
    Deadline(Option<Date>),
    /// How many minutes before its time it is brought to mind. Without a
    /// number it is said when it is time.
    Remind(Option<u16>),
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
    Assign(ResourceId, Assignment),
    Limit(u8),
    Accept(Vec<PlanStep>),
    Approve(ResourceId, Vec<PlanStep>),
    FromRun(ResourceId),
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
    /// When there is something to say again, if nothing changes.
    pub next: Option<(Date, u16)>,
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
    pub project: Option<ResourceId>,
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

/// Only the person may choose a folder or offer work to a connected client.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Doer {
    #[default]
    Person,
    Zephium,
    Coding {
        agent: String,
        folder: std::path::PathBuf,
    },
    Workflow(ResourceId),
    Offered(ResourceId),
    /// A session already running when the person attached it.
    Session(ResourceId),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Assignment {
    pub doer: Doer,
    pub review: bool,
    /// Absolute time, independent of the task's due date.
    pub start_ms: Option<i64>,
    /// What of the task the person does not want to give along.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub without: Vec<Along>,
}

/// A part of a task that goes to whoever does it, beside its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Along {
    Notes,
    /// The steps that are still open.
    Steps,
    /// The passage it was noted from.
    Source,
    /// What the steps before it came to, and what they made.
    Before,
    Card(CardId),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanStep {
    pub title: String,
    pub assignment: Assignment,
    /// Zero-based positions earlier in this same proposal.
    pub after: Vec<u8>,
    /// The day it is meant for, where one was named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due: Option<Date>,
}

pub fn valid_plan(steps: &[PlanStep]) -> bool {
    (1..=32).contains(&steps.len())
        && steps.iter().enumerate().all(|(i, s)| {
            bounded(&s.title, 1024)
                && !s.title.chars().any(char::is_control)
                && s.after.len() <= i
                && s.after
                    .iter()
                    .enumerate()
                    .all(|(j, &n)| usize::from(n) < i && !s.after[..j].contains(&n))
                && s.assignment.valid()
        })
}
impl Assignment {
    pub fn valid(&self) -> bool {
        self.start_ms
            .is_none_or(|t| (0..=253402300799999).contains(&t))
            && self.without.len() <= 64
            && match &self.doer {
                Doer::Coding { agent, folder } => {
                    bounded(agent, 256)
                        && folder.is_absolute()
                        && folder
                            .to_str()
                            .is_some_and(|s| bounded(s, 4096) && !s.chars().any(char::is_control))
                }
                Doer::Session(_) => false,
                _ => true,
            }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkState {
    Planned,
    Working,
    NeedsYou,
    Review,
    Done,
    Failed,
    Paused,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkItem {
    pub task: ResourceId,
    pub title: String,
    pub assignment: Assignment,
    pub after: Vec<ResourceId>,
    pub run: Option<ResourceId>,
    pub state: WorkState,
    pub line: String,
    pub at_ms: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Proof {
    Focus(i64),
    Task(ResourceId),
    Run(ResourceId),
    Decision(ResourceId),
    Watch(ResourceId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkFact {
    pub doer: Option<Doer>,
    pub source: Proof,
    pub at_ms: i64,
    pub state: WorkState,
    pub line: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    pub workspace: WorkspaceId,
    pub happened: Vec<WorkFact>,
    pub moves: Vec<WorkFact>,
    pub waits: Vec<WorkFact>,
    pub next: Vec<WorkFact>,
    pub more: bool,
}
impl Standing {
    /// A writer gets exactly the same evidence as the plain sentence.
    pub fn sentence(&self) -> String {
        self.waits
            .first()
            .or(self.moves.first())
            .or(self.happened.first())
            .or(self.next.first())
            .map(|f| {
                let mut text = f.line.trim().to_owned();
                if !text.is_empty() && !text.ends_with(['.', '?', '!', '…']) {
                    text.push('.');
                }
                text
            })
            .unwrap_or_default()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkSpan {
    pub workspace: Option<WorkspaceId>,
    pub source: Proof,
    pub title: String,
    /// What it does, asks for or came to, in one line.
    pub line: String,
    pub state: WorkState,
    pub all_day: bool,
    pub start_ms: i64,
    pub end_ms: Option<i64>,
    pub doer: Doer,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkPage<T> {
    pub rows: Vec<T>,
    pub more: bool,
    pub revision: Revision,
}

/// An unguessable generation issued by the profile writer, never by a model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dispatch {
    pub scope: Scope,
    pub token: ResourceId,
    pub item: WorkItem,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskQuestion {
    pub id: ResourceId,
    pub run: ResourceId,
    pub workspace: WorkspaceId,
    pub client: ResourceId,
    pub words: String,
    pub choices: Vec<String>,
    /// The program has not yet collected the person's answer.
    pub answered: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PersonalAnswer {
    /// Zero-based index into the exact question the person saw.
    Choice(u8),
    Words(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Drive {
    Question {
        client: ResourceId,
        run: ResourceId,
        words: String,
        choices: Vec<String>,
    },
    Answer {
        run: ResourceId,
        question: ResourceId,
        answer: PersonalAnswer,
    },
    Collect {
        client: ResourceId,
        run: ResourceId,
        question: ResourceId,
        withdraw: bool,
    },
    Start(ResourceId, Owner, String, Vec<CardId>),
    Failed(ResourceId, String),
    Report(ResourceId, WorkState, String),
    Take(ResourceId, ResourceId),
    /// Who, what it is at, and the run it is at it in, where it has begun.
    Announce(ResourceId, String, Option<ResourceId>),
    Say {
        client: ResourceId,
        run: ResourceId,
        state: WorkState,
        line: String,
    },
}

#[derive(Clone, Debug)]
pub struct StopWork {
    pub scope: Scope,
    pub run: ResourceId,
    pub workflow: Option<ResourceId>,
}
#[derive(Clone, Debug)]
pub struct WorkQueue {
    pub next: Option<Dispatch>,
    pub stop: Vec<StopWork>,
    pub wake_ms: Option<i64>,
}

#[derive(Clone, Copy, Debug)]
pub enum WorkRead {
    Plan,
    /// Every task of the space that was given to somebody and is open, or
    /// was finished after that moment.
    Given(i64),
    Standing,
    Away(i64),
    Time(i64, i64),
}
#[derive(Clone, Debug)]
pub enum WorkView {
    Plan(WorkPage<WorkItem>, u8),
    Standing(WorkPage<Standing>),
    Time(WorkPage<WorkSpan>),
}
