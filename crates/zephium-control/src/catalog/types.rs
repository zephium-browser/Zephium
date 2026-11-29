pub use super::values::*;
use crate::ports::ClientKind;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

macro_rules! record {
    ($name:ident { $( $(#[$attr:meta])* $field:ident : $ty:ty ),* $(,)? }) => {
        #[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
        #[serde(deny_unknown_fields)]
        pub struct $name { $( $(#[$attr])* pub $field: $ty ),* }
    }
}
macro_rules! choices {
    ($name:ident { $($(#[$attr:meta])* $variant:ident),* }) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
        #[serde(rename_all="snake_case")]
        pub enum $name { $($(#[$attr])* $variant),* }
    }
}
choices!(TaskState {
    Inbox,
    #[serde(alias = "todo")]
    Ready,
    Running,
    Waiting,
    NeedsYou,
    Done,
    Cancelled
});
choices!(EditableState {
    #[serde(alias = "todo")]
    Ready,
    Waiting,
    Done,
    Cancelled
});
choices!(InitialTaskState {
    Inbox,
    #[serde(alias = "todo")]
    Ready
});
choices!(Owner { You, Agent, Both });
choices!(Priority {
    None,
    Low,
    Medium,
    High,
    Urgent
});
choices!(TaskView {
    Today,
    Upcoming,
    Inbox,
    Agents
});
choices!(ProjectState {
    Planned,
    Active,
    Paused,
    Done
});
choices!(GithubState {
    Open,
    Closed,
    Merged
});
choices!(InboxKind {
    #[serde(alias = "needs")]
    NeedsYou,
    #[serde(alias = "results")]
    Result,
    #[serde(alias = "updates")]
    Update,
    #[serde(alias = "captures")]
    Capture
});
choices!(TodayKey {
    Overdue,
    Today,
    Finished,
    Ready
});
choices!(SearchKind {
    Task,
    Note,
    Tab,
    History
});
choices!(TimeRange { Today, Week });
choices!(DeskKind {
    Page,
    Note,
    Checklist
});
choices!(Mode {
    Ask,
    ReadOnly,
    Edits,
    Plan
});
choices!(AgentProvider { Codex, Claude, Acp });
choices!(Disposition {
    Started,
    Steered,
    Queued
});
choices!(ProposalState { WaitingForPerson });

record!(Empty {});
record!(ByClient { client: Id });
record!(ClientSummary {
    id: String,
    kind: ClientKind,
    label: String
});
record!(Task {
    id: String,
    title: String,
    state: TaskState,
    owner: Owner,
    area: Option<String>,
    space: Option<String>,
    project: Option<String>,
    priority: Priority,
    #[serde(skip_serializing_if = "Option::is_none")] time: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] repeat: Option<String>,
    github: Vec<GithubLink>,
    #[serde(skip_serializing_if = "Option::is_none")] due: Option<Date>,
    #[serde(skip_serializing_if = "Option::is_none")] next: Option<String>,
    revision: u64,
    updated_at: String,
    sessions: Vec<String>,
});
record!(TaskDetail {
    id: String,
    title: String,
    state: TaskState,
    owner: Owner,
    area: Option<String>,
    space: Option<String>,
    project: Option<String>,
    priority: Priority,
    #[serde(skip_serializing_if = "Option::is_none")] time: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] repeat: Option<String>,
    github: Vec<GithubLink>,
    #[serde(skip_serializing_if = "Option::is_none")] due: Option<Date>,
    #[serde(skip_serializing_if = "Option::is_none")] next: Option<String>,
    revision: u64,
    updated_at: String,
    description: String,
    steps: Vec<Step>,
    notes: Vec<Note>,
    pages: Vec<Page>,
    sessions: Vec<Session>,
});
record!(GithubLink {
    url: LinkUrl,
    state: Option<GithubState>,
});
record!(Step {
    title: String,
    done: bool,
});
record!(Note {
    id: String,
    title: String,
    #[serde(skip_serializing_if = "Option::is_none")] task: Option<String>,
    updated_at: String,
    #[serde(skip_serializing_if = "Option::is_none")] text: Option<NoteText>,
});
record!(Page {
    title: String,
    host: String,
});
record!(Session {
    id: String,
    #[serde(skip_serializing_if = "Option::is_none")] task: Option<String>,
    provider: AgentProvider,
    title: String,
    state: String,
    folder_name: String,
    #[serde(skip_serializing_if = "Option::is_none")] model: Option<String>,
    line: String,
    updated_at: String,
});
record!(SessionDetail {
    id: String,
    #[serde(skip_serializing_if = "Option::is_none")] task: Option<String>,
    provider: AgentProvider,
    title: String,
    state: String,
    folder_name: String,
    #[serde(skip_serializing_if = "Option::is_none")] model: Option<String>,
    line: String,
    updated_at: String,
    items: Vec<Item>,
});
record!(Item {
    kind: String,
    status: String,
    text: ItemText,
});
record!(Tab {
    id: String,
    title: String,
    host: String,
    url: String,
    space: String,
    active: bool,
    #[serde(skip_serializing_if = "Option::is_none")] task: Option<String>,
});
record!(Card {
    task: String,
    title: String,
    state: TaskState,
});
record!(Thing {
    kind: String,
    id: String,
    title: String,
});
record!(Desk {
    space: String,
    #[serde(skip_serializing_if = "Option::is_none")] stage: Option<Task>,
    cards: Vec<Card>,
    things: Vec<Thing>,
});
record!(Profile {
    id: String,
    name: String,
});
record!(Identity {
    #[schemars(range(min = 2, max = 2))] catalog_version: u32,
    client: String,
    kind: ClientKind,
    label: String,
    profile: Profile,
    scopes: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")] task: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] space: Option<String>,
});
record!(Status {
    app_version: String,
    profile: String,
    space: String,
    running: u32,
    needs_you: u32,
    due_today: u32,
});
record!(Today {
    sections: Vec<TodaySection>,
    needs_you: u32,
});
record!(TodaySection {
    key: TodayKey,
    total: u32,
    rows: Vec<Task>,
});
record!(InboxEntry {
    kind: InboxKind,
    title: String,
    detail: InboxDetail,
    #[serde(skip_serializing_if = "Option::is_none")] task: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] area: Option<String>,
    options: Vec<String>,
});
record!(InboxDetail {
    text: String,
    untrusted: bool,
});
record!(Area {
    id: String,
    name: String,
    current: bool,
    needs_you: u32,
    open: u32,
});
record!(Project {
    id: String,
    area: String,
    title: String,
    goal: String,
    state: ProjectState,
    #[serde(skip_serializing_if = "Option::is_none")] start: Option<Date>,
    #[serde(skip_serializing_if = "Option::is_none")] target: Option<Date>,
    revision: u64,
});
record!(Time {
    range: TimeRange,
    total_min: u32,
    focus_min: u32,
    #[schemars(length(max = 20))] sites: Vec<Site>,
});
record!(Site {
    host: String,
    min: u32,
});
record!(TaskList {
    tasks: Vec<Task>,
    #[serde(skip_serializing_if = "Option::is_none")] cursor: Option<Cursor>,
});
record!(NoteList {
    notes: Vec<Note>,
    #[serde(skip_serializing_if = "Option::is_none")] cursor: Option<Cursor>,
});
record!(PageContent {
    tab: String,
    title: String,
    host: String,
    text: String,
    truncated: bool,
    untrusted: True,
});
record!(Hit {
    kind: SearchKind,
    id: String,
    title: String,
    #[serde(skip_serializing_if = "Option::is_none")] host: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] snippet: Option<String>,
});
record!(WebSearch {
    search: String,
    #[schemars(length(max = 10))] results: Vec<WebHit>,
    untrusted: True,
});
record!(WebHit {
    title: String,
    host: String,
    url: String,
    snippet: String,
});
record!(OkResult { ok: True });
record!(IdResult { id: String });
record!(SessionResult { session: String });
record!(SendResult {
    disposition: Disposition,
});
record!(Proposal {
    proposal: String,
    status: ProposalState,
});
record!(SelectSpace {
    #[serde(skip_serializing_if = "Option::is_none")] space: Option<Id>,
});
record!(ListTasks {
    #[serde(alias = "space", skip_serializing_if = "Option::is_none")] area: Option<HomeName>,
    #[serde(skip_serializing_if = "Option::is_none")] project: Option<HomeName>,
    #[serde(skip_serializing_if = "Option::is_none")] view: Option<TaskView>,
    #[serde(skip_serializing_if = "Option::is_none")] state: Option<TaskState>,
    #[serde(skip_serializing_if = "Option::is_none")] owner: Option<Owner>,
    #[serde(default)] limit: Count<100,50>,
    #[serde(skip_serializing_if = "Option::is_none")] cursor: Option<Cursor>,
});
record!(ByTask { task: Id });
record!(ListNotes {
    #[serde(skip_serializing_if = "Option::is_none")] task: Option<Id>,
    #[serde(default)] limit: Count<100,50>,
    #[serde(skip_serializing_if = "Option::is_none")] cursor: Option<Cursor>,
});
record!(ByNote { note: Id });
record!(ByTab { tab: Id });
record!(ReadPage {
    tab: Id,
    #[serde(default)] max_chars: Count<32000,16000>,
});
record!(LocalSearch {
    query: Title,
    #[serde(skip_serializing_if = "Option::is_none")] #[schemars(length(max = 4))] kinds: Option<Vec<SearchKind>>,
    #[serde(default)] limit: Count<50,50>,
});
record!(ReadTime { range: TimeRange });
record!(ListAgents {
    #[serde(skip_serializing_if = "Option::is_none")] task: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")] state: Option<Title>,
});
record!(ReadAgent {
    session: Id,
    #[serde(default)] last: Count<50,20>,
});
record!(CreateTask {
    title: TaskTitle,
    #[serde(alias = "space", skip_serializing_if = "Option::is_none")] area: Option<HomeName>,
    #[serde(skip_serializing_if = "Option::is_none")] project: Option<HomeName>,
    #[serde(skip_serializing_if = "Option::is_none")] next: Option<Next>,
    #[serde(skip_serializing_if = "Option::is_none")] time: Option<ScheduleText>,
    #[serde(skip_serializing_if = "Option::is_none")] repeat: Option<ScheduleText>,
    #[serde(skip_serializing_if = "Option::is_none")] owner: Option<Owner>,
    #[serde(skip_serializing_if = "Option::is_none")] agent: Option<Provider>,
    #[serde(skip_serializing_if = "Option::is_none")] priority: Option<Priority>,
    #[serde(skip_serializing_if = "Option::is_none")] notes: Option<TaskNotes>,
    #[serde(skip_serializing_if = "Option::is_none")] due: Option<ScheduleText>,
    #[serde(skip_serializing_if = "Option::is_none")] state: Option<InitialTaskState>,
});
record!(UpdateTask {
    task: Id,
    #[serde(skip_serializing_if = "Option::is_none")] title: Option<TaskTitle>,
    #[serde(alias = "space", skip_serializing_if = "Option::is_none")] area: Option<HomeName>,
    #[serde(skip_serializing_if = "Option::is_none")] project: Option<HomeName>,
    #[serde(skip_serializing_if = "Option::is_none")] next: Option<Next>,
    #[serde(skip_serializing_if = "Option::is_none")] time: Option<ScheduleText>,
    #[serde(skip_serializing_if = "Option::is_none")] repeat: Option<ScheduleText>,
    #[serde(skip_serializing_if = "Option::is_none")] owner: Option<Owner>,
    #[serde(skip_serializing_if = "Option::is_none")] agent: Option<Provider>,
    #[serde(skip_serializing_if = "Option::is_none")] priority: Option<Priority>,
    #[serde(skip_serializing_if = "Option::is_none")] notes: Option<TaskNotes>,
    #[serde(default, skip_serializing_if = "DueChange::unchanged")] #[schemars(with = "Option<ScheduleText>")] due: DueChange,
    #[serde(skip_serializing_if = "Option::is_none")] state: Option<EditableState>,
    #[serde(skip_serializing_if = "Option::is_none")] expect_revision: Option<u64>,
});
record!(CaptureTask { text: CaptureText });
record!(CommentTask {
    task: Id,
    text: CommentText
});
record!(LinkTask {
    task: Id,
    url: LinkUrl
});

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
pub enum CaptureResult {
    Applied { task: Box<Task>, reading: Reading },
    Ambiguous { reading: Reading },
}
record!(Reading {
    title: String,
    notes: String,
    area: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] area_name: Option<String>,
    project: Option<String>,
    owner: Owner,
    agent: Option<CaptureAgent>,
    priority: Priority,
    date: Option<Date>,
    time: Option<String>,
    repeat: Option<CaptureRepeat>,
    spans: Vec<CaptureSpan>,
    ambiguities: Vec<CaptureAmbiguity>,
});
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CaptureAgent {
    Selected(CaptureAgentSelection),
    NeedsAgent,
}
record!(CaptureAgentSelection {
    provider: AgentProvider,
    acp_agent: Option<String>,
    model: Option<String>,
    folder: Option<String>,
});
record!(CaptureRepeat {
    every: u16,
    unit: RepeatUnit,
    weekdays: u8,
    month_day: Option<u8>,
    from: RepeatFrom,
    until: Option<Date>,
});
choices!(RepeatUnit {
    Day,
    Week,
    Month,
    Year
});
choices!(RepeatFrom { Due, Completion });
choices!(SpanKind {
    Area,
    Project,
    Owner,
    Priority,
    Date,
    Time,
    Repeat
});
record!(CaptureSpan {
    start_utf16: u16,
    end_utf16: u16,
    kind: SpanKind,
});
record!(CaptureAmbiguity {
    span: CaptureSpan,
    candidates: Vec<HomeCandidate>,
});
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum HomeCandidate {
    Area {
        id: String,
        label: String,
    },
    Project {
        id: String,
        area: String,
        label: String,
    },
}

record!(ListProjects {
    #[serde(skip_serializing_if = "Option::is_none")] area: Option<HomeName>,
});
record!(CreateProject {
    title: TaskTitle,
    #[serde(skip_serializing_if = "Option::is_none")] area: Option<HomeName>,
    #[serde(skip_serializing_if = "Option::is_none")] goal: Option<ProjectGoal>,
    #[serde(skip_serializing_if = "Option::is_none")] target: Option<ScheduleText>,
});
record!(UpdateProject {
    project: HomeName,
    #[serde(skip_serializing_if = "Option::is_none")] title: Option<TaskTitle>,
    #[serde(skip_serializing_if = "Option::is_none")] goal: Option<ProjectGoal>,
    #[serde(skip_serializing_if = "Option::is_none")] state: Option<ProjectState>,
    #[serde(skip_serializing_if = "Option::is_none")] start: Option<ScheduleText>,
    #[serde(skip_serializing_if = "Option::is_none")] target: Option<ScheduleText>,
    #[serde(skip_serializing_if = "Option::is_none")] expect_revision: Option<u64>,
});
record!(ListInbox {
    #[serde(skip_serializing_if = "Option::is_none")] kind: Option<InboxKind>,
});
record!(CreateNote {
    text: NoteText,
    #[serde(skip_serializing_if = "Option::is_none")] title: Option<Title>,
    #[serde(skip_serializing_if = "Option::is_none")] task: Option<Id>,
});
record!(AppendNote {
    note: Id,
    text: NoteText,
});
record!(DeskAdd {
    kind: DeskKind,
    #[serde(skip_serializing_if = "Option::is_none")] task: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")] url: Option<NavigationUrl>,
    #[serde(skip_serializing_if = "Option::is_none")] text: Option<NoteText>,
});
record!(OpenTab {
    url: NavigationUrl,
    #[serde(default = "background_default")] background: bool,
    #[serde(skip_serializing_if = "Option::is_none")] task: Option<Id>,
});
record!(SwitchArea {
    #[serde(alias = "space")]
    area: HomeName
});
record!(SwitchSpace { space: HomeName });
record!(SearchWeb {
    query: Title,
    #[serde(skip_serializing_if = "Option::is_none")] space: Option<Id>,
});
record!(SendAgent {
    session: Id,
    text: Message,
});
record!(Handoff {
    to: HandoffTarget,
    text: Message,
    #[serde(default)]
    include_diff: bool,
});
record!(ToSession { session: Id });
record!(ToProvider { provider: Provider });
record!(Navigate {
    tab: Id,
    url: NavigationUrl,
});
record!(StartAgent {
    provider: Provider,
    folder: Folder,
    text: Message,
    #[serde(skip_serializing_if = "Option::is_none")] mode: Option<Mode>,
    #[serde(skip_serializing_if = "Option::is_none")] model: Option<Title>,
    #[serde(skip_serializing_if = "Option::is_none")] task: Option<Id>,
});
record!(BySession { session: Id });
fn background_default() -> bool {
    true
}
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum HandoffTarget {
    Session(ToSession),
    Provider(ToProvider),
}
