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
    ($name:ident { $($variant:ident),* }) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
        #[serde(rename_all="snake_case")]
        pub enum $name { $($variant),* }
    }
}
choices!(TaskState {
    Todo,
    Running,
    NeedsYou,
    Waiting,
    Done
});
choices!(EditableState {
    Todo,
    Waiting,
    Done
});
choices!(Owner { You, Agent });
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
    space: String,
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
    space: String,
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
    running: Vec<Task>,
    needs_you: Vec<Need>,
    due: Vec<Task>,
    finished: Vec<Task>,
    #[serde(skip_serializing_if = "Option::is_none")] time: Option<Time>,
});
record!(Need {
    id: String,
    kind: String,
    summary: String,
    #[serde(skip_serializing_if = "Option::is_none")] task: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] session: Option<String>,
});
record!(Space {
    id: String,
    name: String,
    current: bool,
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
    #[serde(skip_serializing_if = "Option::is_none")] space: Option<Id>,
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
    title: Title,
    #[serde(skip_serializing_if = "Option::is_none")] space: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")] next: Option<Next>,
    #[serde(skip_serializing_if = "Option::is_none")] due: Option<Date>,
    #[serde(skip_serializing_if = "Option::is_none")] owner: Option<Owner>,
});
record!(UpdateTask {
    task: Id,
    #[serde(skip_serializing_if = "Option::is_none")] title: Option<Title>,
    #[serde(skip_serializing_if = "Option::is_none")] next: Option<Next>,
    #[serde(default, skip_serializing_if = "DueChange::unchanged")] #[schemars(with = "Option<Date>")] due: DueChange,
    #[serde(skip_serializing_if = "Option::is_none")] state: Option<EditableState>,
    #[serde(skip_serializing_if = "Option::is_none")] expect_revision: Option<u64>,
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
record!(SwitchSpace { space: Id });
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
