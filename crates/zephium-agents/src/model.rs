use serde::{Deserialize, Serialize};

macro_rules! id {
    ($name:ident) => {
        #[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[cfg_attr(feature = "ipc-types", derive(specta::Type))]
        #[cfg_attr(feature = "ipc-types", specta(inline))]
        #[serde(transparent)]
        pub struct $name(pub String);
    };
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type), specta(type = String))]
pub struct SessionId(pub ulid::Ulid);

id!(TurnId);
id!(ItemId);
id!(RequestId);
id!(NativeId);
id!(ModeId);

pub type Provider = ProviderSel;

pub use zephium_session_records::agent_session::ProviderSel;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Launching,
    Initializing,
    ConnectingTools,
    Resuming,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    Person,
    AppClosed,
    ProfileDeleted,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Failure {
    Storage,
    Offline,
    NotInstalled,
    BelowFloor,
    SignedOut,
    UsageLimit {
        resets_at: Option<String>,
    },
    FolderMissing,
    Exited {
        code: Option<i32>,
        signal: Option<i32>,
    },
    Protocol,
    Spawn,
    SpawnTimeout,
    HandshakeTimeout,
    FirstMessageTimeout,
    Overloaded,
    /// The folder sets the program up in a way it cannot be told to leave out.
    BringsSetup,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum State {
    Starting(Phase),
    Ready { awake: bool },
    Working { turn: TurnId },
    NeedsYou { turn: Option<TurnId> },
    Stopping,
    Stopped(StopReason),
    Failed(Failure),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
pub struct Mode {
    pub id: ModeId,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
pub struct ModelChoice {
    pub id: String,
    pub label: String,
    /// What it is good for, as its maker says it.
    #[serde(default)]
    pub about: String,
    /// How thorough it can be told to be, where that is its own.
    #[serde(default)]
    pub efforts: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
pub struct Capabilities {
    pub steer: bool,
    pub fork: bool,
    pub images: bool,
    pub plan_mode: bool,
    pub resume_after_restart: bool,
    /// It sums up the talk when asked to.
    #[serde(default)]
    pub compact: bool,
    /// A new session can begin from the talk as it was before a message.
    #[serde(default)]
    pub rewind: bool,
    pub modes: Vec<Mode>,
    pub models: Vec<ModelChoice>,
    pub efforts: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum TurnOutcome {
    Completed,
    Interrupted,
    Failed(Failure),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum RequestOutcome {
    Answered,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Info,
    Warning,
    Error,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FileChangeKind {
    Add,
    Delete,
    Update,
    Move { from: String },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
pub struct FileDiff {
    pub path: String,
    pub kind: FileChangeKind,
    pub diff: String,
    pub added: u32,
    pub removed: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum PlanStatus {
    Pending,
    InProgress,
    Completed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
pub struct PlanEntry {
    pub text: String,
    pub status: PlanStatus,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum AttachmentKind {
    Image,
    File,
    Page,
    Selection,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
pub struct AttachmentRef {
    pub id: String,
    pub kind: AttachmentKind,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HandoffSource {
    Item { item: ItemId },
    Turn { turn: TurnId },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
pub struct HandoffRef {
    pub session: SessionId,
    pub source: HandoffSource,
}

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
pub struct TurnInput {
    pub text: String,
    /// What goes along with the words and is not a part of them. It is sent and
    /// never shown as if the person had said it.
    #[serde(default)]
    pub about: String,
    pub attachments: Vec<AttachmentRef>,
    pub handoff: Option<HandoffRef>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ItemStatus {
    Running,
    Done,
    Failed,
    Declined,
    Interrupted,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ItemBody {
    User {
        text: String,
        attachments: Vec<AttachmentRef>,
        handoff: Option<HandoffRef>,
    },
    Agent {
        markdown: String,
    },
    Reasoning {
        summary: String,
    },
    Command {
        command: String,
        cwd: String,
        output_tail: String,
        exit_code: Option<i32>,
        #[cfg_attr(feature = "ipc-types", specta(type = Option<f64>))]
        duration_ms: Option<u64>,
    },
    FileChange {
        files: Vec<FileDiff>,
    },
    Tool {
        server: Option<String>,
        name: String,
        input: String,
        result: String,
        error: bool,
    },
    Search {
        query: String,
    },
    Plan {
        entries: Vec<PlanEntry>,
    },
    Subagent {
        label: String,
        parent: Option<ItemId>,
    },
    Notice {
        level: Level,
        text: String,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub id: ItemId,
    pub turn: TurnId,
    pub seq: u64,
    pub rev: u32,
    pub status: ItemStatus,
    pub body: ItemBody,
    /// The sub-agent's item this was done under.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<Box<ItemId>>,
}

/// One window of the person's plan.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Limit {
    /// The program's own word for it.
    pub name: String,
    pub used_percent: Option<u8>,
    /// Seconds since 1970.
    pub resets_at: Option<i64>,
    pub window_minutes: Option<u64>,
}

/// A slash command or a skill the program offers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Offer {
    /// As it is typed, without the slash.
    pub name: String,
    pub about: String,
    pub skill: bool,
}

/// A picture in a result, not yet decoded.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Picture {
    Bytes {
        mime: String,
        bytes: Vec<u8>,
    },
    /// A file inside the folder the session works in.
    File(std::path::PathBuf),
}

/// What a program says about itself beside the talk. The newest of a kind
/// stands for the ones before it; pictures belong to their item.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "fact", content = "value", rename_all = "snake_case")]
pub enum Known {
    /// What the last turn used.
    Spent {
        input: u64,
        cached: u64,
        output: u64,
        reasoning: u64,
        duration_ms: Option<u64>,
    },
    Limits(Vec<Limit>),
    Offered(Vec<Offer>),
    /// The talk was summed up to make room.
    Compacted,
    Folder {
        repository: bool,
        branch: Option<String>,
    },
    Pictures {
        item: ItemId,
        pictures: Vec<Picture>,
    },
    /// Where the talk stood when this turn ended.
    Point {
        turn: TurnId,
        point: String,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
pub struct QuestionChoice {
    pub label: String,
    pub description: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
pub struct Question {
    pub id: String,
    pub text: String,
    pub options: Vec<QuestionChoice>,
    pub multiple: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RequestKind {
    Command {
        command: String,
        cwd: String,
        reason: Option<String>,
        /// It asks for this command, and for nothing that goes with it.
        #[serde(default)]
        alone: bool,
    },
    Edit {
        files: Vec<String>,
        diff: Option<String>,
        reason: Option<String>,
    },
    Permission {
        summary: String,
    },
    Tool {
        name: String,
        title: String,
        input: String,
    },
    Question {
        questions: Vec<Question>,
    },
    Plan {
        markdown: String,
    },
    Elicitation {
        message: String,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum OptionKind {
    AllowOnce,
    AllowSession,
    AllowAlways,
    Deny,
    DenyAndStop,
    Cancel,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
pub struct RequestOption {
    pub native: String,
    pub label: String,
    pub kind: OptionKind,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
pub struct Request {
    pub id: RequestId,
    pub item: Option<ItemId>,
    pub kind: RequestKind,
    pub options: Vec<RequestOption>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Answer {
    Option(String),
    Answers(Vec<Vec<String>>),
    Cancel,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum SessionEvent {
    Started {
        native: NativeId,
        parent: Option<NativeId>,
        model: Option<String>,
        /// How it works now, if the program said so.
        #[serde(default)]
        mode: Option<ModeId>,
        capabilities: Capabilities,
    },
    State(State),
    LinkedInput {
        link: String,
    },
    TurnStarted {
        turn: TurnId,
    },
    TurnEnded {
        turn: TurnId,
        outcome: TurnOutcome,
    },
    Item(Item),
    Delta {
        item: ItemId,
        append: String,
    },
    RequestOpened(Request),
    RequestSettled {
        id: RequestId,
        outcome: RequestOutcome,
    },
    Usage {
        input_tokens: u64,
        output_tokens: u64,
        context_window: Option<u64>,
        /// The latest context occupancy. Cumulative usage is not a fill level.
        #[serde(default)]
        context_used: Option<u64>,
        cost_usd: Option<f64>,
    },
    TurnDiff {
        turn: TurnId,
        diff: String,
    },
    Known(Known),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum SendDisposition {
    Started,
    Steered,
    Queued,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum SignedIn {
    Yes(Option<String>),
    No,
    Unknown,
}

impl Failure {
    pub fn recovery(&self) -> &'static str {
        match self {
            Self::Storage => "Could not save this session. Check the disk before continuing.",
            Self::Offline => "Connection lost. Reconnect and resume the session.",
            Self::NotInstalled => "Install the selected agent to continue.",
            Self::BelowFloor => "Update the agent to continue.",
            Self::SignedOut => "Sign in to the agent to continue.",
            Self::UsageLimit { .. } => "Usage limit reached. Resume when more is available.",
            Self::FolderMissing => "Choose the working folder again.",
            Self::Exited { .. } => "The agent quit unexpectedly. Resume the session.",
            Self::Protocol => "Could not read the agent’s reply. Check for an update.",
            Self::Spawn => "Could not start the agent. Check its installation.",
            Self::SpawnTimeout | Self::HandshakeTimeout | Self::FirstMessageTimeout => {
                "The agent did not respond in time. Try again."
            }
            Self::Overloaded => "The agent is busy. Try again later.",
            Self::BringsSetup => "This folder sets the agent up. It cannot be left out.",
        }
    }
}

/// A link says its words and not where it leads.
pub fn unlinked(line: &str) -> String {
    let (mut out, mut rest) = (String::new(), line);
    while let Some((before, words, after)) = rest.split_once('[').and_then(|(before, on)| {
        let (words, on) = on.split_once("](")?;
        Some((before, words, on.split_once(')')?.1))
    }) {
        out.extend([before, words]);
        rest = after;
    }
    out + rest
}

/// What an agent says first of what came of its work.
pub fn first_words(markdown: &str) -> Option<String> {
    let line = markdown.lines().find(|line| !line.trim().is_empty())?;
    let line = unlinked(line).replace(['*', '`'], "");
    let first = line.trim_start_matches(['#', '-', ' ']).trim_end();
    (!first.is_empty()).then(|| first.chars().take(240).collect())
}

#[test]
fn what_came_of_it_is_said_without_its_signs_and_addresses() {
    let said = "\n## **Fixed** in [index.js](/tmp/a/index.js:12)\n\nMore of it.";
    assert_eq!(first_words(said).as_deref(), Some("Fixed in index.js"));
    assert_eq!(first_words(" \n"), None);
}
