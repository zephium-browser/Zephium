use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};

pub const VERSION: &str = match option_env!("ZEPHIUM_CLI_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};

#[derive(Parser)]
#[command(version = VERSION, about = "Command line for Zephium, a native Rust browser")]
pub struct Cli {
    /// Print the result as JSON
    #[arg(long, global = true)]
    pub json: bool,
    /// Select a profile by name or ID
    #[arg(long, global = true)]
    pub profile: Option<String>,
    /// Select a space by name or ID
    #[arg(long = "space", alias = "area", global = true)]
    pub selected_area: Option<String>,
    /// Select the running app identity
    #[arg(long, global = true, value_parser = crate::identity::parse_channel)]
    pub channel: Option<zephium_control::transport::Identity>,
    /// Disable colors
    #[arg(long, global = true)]
    pub no_color: bool,
    /// Suppress human results and progress messages
    #[arg(short, long, global = true)]
    pub quiet: bool,
    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum Channel {
    Stable,
    Dev,
}

impl Channel {
    pub fn built() -> Self {
        if let Some("dev") = option_env!("ZEPHIUM_CHANNEL") {
            return Self::Dev;
        }
        Self::Stable
    }

    pub const fn command(self) -> &'static str {
        match self {
            Self::Stable => "zephium",
            Self::Dev => "zephium-dev",
        }
    }
}

#[derive(Subcommand)]
pub enum Command {
    /// See what needs your attention today
    Today,
    /// Capture a task from text
    Add {
        #[arg(required = true, num_args = 1..)]
        text: Vec<String>,
    },
    /// List and manage tasks
    Tasks {
        #[command(flatten)]
        filters: TaskFilters,
        #[command(subcommand)]
        command: Option<TaskCommand>,
    },
    /// List, read and edit notes
    Notes {
        #[command(flatten)]
        filter: TaskFilter,
        #[command(subcommand)]
        command: Option<NoteCommand>,
    },
    /// Read or change a workspace. Use full IDs and the revision returned by the last read
    Workspace {
        #[arg(long, global = true)]
        workspace: Option<String>,
        #[arg(long, global = true)]
        revision: Option<i64>,
        #[command(subcommand)]
        command: crate::workspace::Workspace,
    },
    #[command(hide = true)]
    /// Show what's in the workspace and focus a task
    Desk {
        #[command(subcommand)]
        command: Option<DeskCommand>,
    },
    /// List and manage browser tabs
    Tabs {
        #[command(subcommand)]
        command: Option<TabCommand>,
    },
    /// Manage signed-out browser leases
    Session {
        #[command(flatten)]
        params: crate::browser::Params,
        #[command(subcommand)]
        command: Option<crate::browser::SessionCommand>,
    },
    /// Manage tabs inside a browser lease
    Tab {
        #[command(flatten)]
        params: crate::browser::Params,
        #[arg(long, required_unless_present = "stdin")]
        session: Option<String>,
        #[command(subcommand)]
        command: Option<crate::browser::TabCommand>,
    },
    /// Navigate a leased tab and check its result
    Go {
        #[command(flatten)]
        target: crate::browser::Target,
        #[arg(required_unless_present = "stdin")]
        url: Option<String>,
    },
    /// Observe the semantic tree of a leased tab
    Snapshot {
        #[command(flatten)]
        target: crate::browser::Target,
        #[command(flatten)]
        scope: crate::browser::Scope,
        /// Return the changes since this revision
        #[arg(long = "delta")]
        since: Option<String>,
    },
    /// Read rendered content in a leased tab
    Read {
        #[command(flatten)]
        target: crate::browser::Target,
        #[command(flatten)]
        scope: crate::browser::Scope,
    },
    /// Interact with a leased tab
    Act {
        #[command(flatten)]
        target: crate::browser::Target,
        #[arg(long, required_unless_present = "stdin")]
        revision: Option<String>,
        #[command(subcommand)]
        command: Option<crate::browser::ActCommand>,
    },
    /// Wait for evidence in a leased tab
    Wait {
        #[command(flatten)]
        target: crate::browser::Target,
        #[arg(long, conflicts_with_all = ["url", "reference"])]
        text: Option<String>,
        #[arg(long, conflicts_with = "reference")]
        url: Option<String>,
        #[arg(long, requires_all = ["revision", "ref_state"])]
        reference: Option<String>,
        #[arg(long, requires = "reference")]
        revision: Option<String>,
        #[arg(long, value_enum, requires = "reference")]
        ref_state: Option<crate::browser::RefState>,
        #[arg(long, default_value_t = 3000)]
        timeout_ms: u32,
    },
    /// Capture a redacted image of a leased tab
    Shot {
        #[command(flatten)]
        target: crate::browser::Target,
        #[arg(long)]
        marks: bool,
    },
    /// Check the download associated with a browser action
    Download {
        #[command(flatten)]
        target: crate::browser::Target,
        #[arg(required_unless_present = "stdin")]
        action: Option<String>,
    },
    /// Print the browser skill for MCP and CLI clients
    Skill {
        /// Install the skill in the current project
        #[arg(long, value_enum)]
        install: Option<crate::browser::SkillClient>,
    },
    /// Find items in Zephium or search the web
    Search {
        query: String,
        /// Start a web search in the workspace
        #[arg(long, conflicts_with_all = ["kinds", "limit"])]
        web: bool,
        /// Filter local results by kind
        #[arg(long, value_enum, value_delimiter = ',')]
        kinds: Vec<SearchKind>,
        /// Limit local results
        #[arg(long, value_parser = clap::value_parser!(u16).range(1..=50))]
        limit: Option<u16>,
    },
    /// Show time spent browsing and focusing
    Time {
        #[arg(value_enum, default_value = "today")]
        range: TimeRange,
    },
    /// List or switch areas
    #[command(alias = "spaces")]
    Areas {
        #[command(subcommand)]
        command: Option<AreaCommand>,
    },
    /// List and manage projects
    Projects {
        #[command(subcommand)]
        command: Option<ProjectCommand>,
    },
    /// List, read and message agent sessions
    Agents {
        #[command(flatten)]
        filter: TaskFilter,
        #[command(subcommand)]
        command: Option<AgentCommand>,
    },
    /// List Inbox items. Answer them in Zephium
    Inbox {
        #[arg(long, value_enum)]
        kind: Option<InboxKind>,
    },
    #[command(hide = true)]
    Needs,
    /// Stream live events as newline-delimited JSON
    Watch {
        #[arg(
            long,
            value_enum,
            value_delimiter = ',',
            default_value = "tasks,agents,needs"
        )]
        topics: Vec<Topic>,
    },
    /// Bring Zephium forward or launch it
    Open {
        #[command(subcommand)]
        target: Option<OpenTarget>,
    },
    /// List and revoke connected clients
    Clients {
        #[command(subcommand)]
        command: Option<ClientCommand>,
    },
    /// Serve Zephium tools over MCP on standard input and output
    Mcp {
        /// Use this session grant file
        #[arg(long)]
        grant: Option<PathBuf>,
    },
    /// Print a shell completion script
    Completions {
        #[arg(value_enum)]
        shell: CompletionShell,
    },
}

impl Command {
    pub fn is_browser(&self) -> bool {
        matches!(
            self,
            Self::Session { .. }
                | Self::Tab { .. }
                | Self::Go { .. }
                | Self::Snapshot { .. }
                | Self::Read { .. }
                | Self::Act { .. }
                | Self::Wait { .. }
                | Self::Shot { .. }
                | Self::Download { .. }
        )
    }
}

#[derive(Args, Default)]
pub struct TaskFilters {
    /// Select a task view
    #[arg(long, value_enum)]
    pub view: Option<TaskView>,
    /// Filter by project name or ID
    #[arg(long)]
    pub project: Option<String>,
    /// Filter by task state
    #[arg(long, value_enum)]
    pub state: Option<TaskState>,
    /// List tasks you own
    #[arg(long, conflicts_with = "agents")]
    pub mine: bool,
    /// List tasks owned by agents
    #[arg(long)]
    pub agents: bool,
}

#[derive(Args, Default)]
pub struct TaskFilter {
    /// Select a task by ID or unique prefix
    #[arg(long)]
    pub task: Option<String>,
}

#[derive(Subcommand)]
pub enum TaskCommand {
    /// List tasks
    List(TaskFilters),
    /// Add a task
    Add {
        title: String,
        #[command(flatten)]
        fields: TaskFields,
    },
    /// Show task details
    Show { task: String },
    /// Mark a task done
    Done { task: String },
    /// Move a task back to Ready
    Reopen { task: String },
    /// Mark a task as waiting
    Wait { task: String },
    /// Cancel a task
    Cancel { task: String },
    /// Attach a link to a task
    Link { task: String, url: String },
    /// Add a comment. Use - to read from stdin
    Comment { task: String, text: String },
    /// Edit a task
    Edit {
        task: String,
        #[arg(long)]
        title: Option<String>,
        #[command(flatten)]
        fields: TaskFields,
        /// Clear the due date
        #[arg(long, conflicts_with = "due")]
        no_due: bool,
        #[arg(long, value_parser = editable_state)]
        state: Option<TaskState>,
    },
    /// Remove a task after you confirm in Zephium
    Rm { task: String },
}

#[derive(Args)]
pub struct TaskFields {
    #[arg(long)]
    pub project: Option<String>,
    #[arg(long, value_name = "DATE")]
    pub due: Option<String>,
    #[arg(long)]
    pub time: Option<String>,
    #[arg(long)]
    pub repeat: Option<String>,
    #[arg(long, value_enum)]
    pub owner: Option<TaskOwner>,
    #[arg(long, value_name = "PROVIDER", value_parser = provider)]
    pub agent: Option<String>,
    #[arg(long, value_enum)]
    pub priority: Option<Priority>,
    #[arg(long)]
    pub next: Option<String>,
}

#[derive(Subcommand)]
pub enum NoteCommand {
    /// List notes
    List(TaskFilter),
    /// Add a note. With no text or with -, read from stdin
    Add {
        #[command(flatten)]
        filter: TaskFilter,
        #[arg(default_value = "-")]
        text: String,
    },
    /// Read a note
    Show { note: String },
    /// Append to a note. With no text or with -, read from stdin
    Append {
        note: String,
        #[arg(default_value = "-")]
        text: String,
    },
    /// Remove a note after you confirm in Zephium
    Rm { note: String },
}

#[derive(Subcommand)]
pub enum DeskCommand {
    /// Show the focused task, cards and items in the workspace
    Show,
    /// Focus a task in the workspace
    Focus { task: String },
    /// Add something to the desk
    Add {
        #[command(subcommand)]
        thing: DeskThing,
    },
}

#[derive(Subcommand)]
pub enum DeskThing {
    /// Add a page to the desk
    Page {
        url: String,
        #[command(flatten)]
        filter: TaskFilter,
    },
    /// Add a note to the desk. With no text or with -, read from stdin
    Note {
        #[arg(default_value = "-")]
        text: String,
        #[command(flatten)]
        filter: TaskFilter,
    },
}

#[derive(Subcommand)]
pub enum TabCommand {
    /// List tabs
    List,
    /// Open a tab in the background by default
    Open {
        url: String,
        /// Bring the new tab to the foreground
        #[arg(long)]
        front: bool,
        #[command(flatten)]
        filter: TaskFilter,
    },
    /// Focus a tab
    Focus { tab: String },
    /// Close a tab after you confirm in Zephium
    Close { tab: String },
    /// Navigate a tab after you confirm in Zephium
    Go { tab: String, url: String },
    /// Read text from the current page
    Read { tab: String },
}

#[derive(Subcommand)]
pub enum AreaCommand {
    /// List areas
    List,
    /// Switch to an area
    Switch { area: String },
}

#[derive(Subcommand)]
pub enum ProjectCommand {
    /// List projects
    List,
    /// Create a project
    Add {
        title: String,
        #[arg(long)]
        goal: Option<String>,
        #[arg(long)]
        target: Option<String>,
    },
    /// Edit a project
    Edit {
        project: String,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        goal: Option<String>,
        #[arg(long, value_enum)]
        state: Option<ProjectState>,
        #[arg(long)]
        start: Option<String>,
        #[arg(long)]
        target: Option<String>,
        #[arg(long)]
        expect_revision: Option<u64>,
    },
}

#[derive(Subcommand)]
pub enum AgentCommand {
    /// List agent sessions
    List(TaskFilter),
    /// Read a session or stream new events for it
    Show {
        session: String,
        #[arg(long)]
        follow: bool,
    },
    /// Send a message to a session. Use - to read from stdin
    Send { session: String, text: String },
    /// Stop a session after you confirm in Zephium
    Stop { session: String },
    /// Start a session after you confirm in Zephium
    Start {
        #[arg(value_name = "PROVIDER", value_parser = provider)]
        provider: String,
        #[arg(long, default_value = ".")]
        folder: PathBuf,
        #[arg(long, value_enum)]
        mode: Option<AgentMode>,
        #[arg(long)]
        model: Option<String>,
        #[command(flatten)]
        filter: TaskFilter,
        text: String,
    },
}

fn provider(value: &str) -> Result<String, &'static str> {
    zephium_control::catalog::types::Provider::try_from(value.to_owned())
        .map(|_| value.to_owned())
        .map_err(|_| "choose codex, claude or acp:NAME")
}

fn editable_state(value: &str) -> Result<TaskState, &'static str> {
    match TaskState::from_str(value, false) {
        Ok(
            state
            @ (TaskState::Ready | TaskState::Waiting | TaskState::Done | TaskState::Cancelled),
        ) => Ok(state),
        Ok(TaskState::Running | TaskState::NeedsYou) => Err("Zephium sets that state itself"),
        _ => Err("choose ready, waiting, done or cancelled"),
    }
}

#[derive(Subcommand)]
pub enum OpenTarget {
    /// Open a task in the workspace
    Task { task: String },
    /// Open an existing tab
    Tab { tab: String },
    /// Open an agent session
    Session { session: String },
    /// Open the Inbox
    #[command(alias = "needs")]
    Inbox,
}

#[derive(Subcommand)]
pub enum ClientCommand {
    /// List connected and registered clients
    List,
    /// Revoke a client's access
    Revoke { client: String },
}

#[derive(Clone, Copy, ValueEnum)]
#[value(rename_all = "snake_case")]
pub enum TaskState {
    Inbox,
    #[value(alias = "todo")]
    Ready,
    Running,
    Waiting,
    NeedsYou,
    Done,
    Cancelled,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum TaskView {
    Today,
    Upcoming,
    Inbox,
    Agents,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum TaskOwner {
    You,
    Agent,
    Both,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum Priority {
    None,
    Low,
    Medium,
    High,
    Urgent,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum ProjectState {
    Planned,
    Active,
    Paused,
    Done,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum InboxKind {
    Needs,
    Results,
    Updates,
    Captures,
}

impl InboxKind {
    pub fn wire(self) -> &'static str {
        match self {
            Self::Needs => "needs_you",
            Self::Results => "result",
            Self::Updates => "update",
            Self::Captures => "capture",
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
pub enum TimeRange {
    Today,
    Week,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum Topic {
    Tasks,
    Agents,
    Needs,
    Inbox,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum SearchKind {
    Task,
    Note,
    Tab,
    History,
}

#[derive(Clone, Copy, ValueEnum)]
#[value(rename_all = "snake_case")]
pub enum AgentMode {
    Ask,
    ReadOnly,
    Edits,
    Plan,
}

pub fn value<T: ValueEnum>(value: T) -> String {
    value
        .to_possible_value()
        .expect("all values are public")
        .get_name()
        .into()
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum CompletionShell {
    Bash,
    Zsh,
    Fish,
    #[value(name = "powershell")]
    PowerShell,
}

pub fn completions(shell: CompletionShell, channel: Channel) -> Vec<u8> {
    use clap::CommandFactory;
    use clap_complete::Shell;

    let shell = match shell {
        CompletionShell::Bash => Shell::Bash,
        CompletionShell::Zsh => Shell::Zsh,
        CompletionShell::Fish => Shell::Fish,
        CompletionShell::PowerShell => Shell::PowerShell,
    };
    let mut script = Vec::new();
    clap_complete::generate(shell, &mut Cli::command(), channel.command(), &mut script);
    script
}
