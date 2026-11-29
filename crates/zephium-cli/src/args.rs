use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};

pub const VERSION: &str = match option_env!("ZEPHIUM_CLI_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};

#[derive(Parser)]
#[command(version = VERSION, about = "Your Zephium browser and desk")]
pub struct Cli {
    /// Print the result as JSON
    #[arg(long, global = true)]
    pub json: bool,
    /// Select a profile by name or ID
    #[arg(long, global = true)]
    pub profile: Option<String>,
    /// Select a Space by name or ID
    #[arg(long = "space", global = true)]
    pub selected_space: Option<String>,
    /// Select the running app identity
    #[arg(long, global = true, value_enum)]
    pub channel: Option<Channel>,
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

    pub const fn identifier(self) -> &'static str {
        match self {
            Self::Stable => "app.zephium",
            Self::Dev => "app.zephium.dev",
        }
    }
}

#[derive(Subcommand)]
pub enum Command {
    /// See what needs your attention today
    Today,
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
    /// See what's on the desk and change the task on stage
    Desk {
        #[command(subcommand)]
        command: Option<DeskCommand>,
    },
    /// List and manage browser tabs
    Tabs {
        #[command(subcommand)]
        command: Option<TabCommand>,
    },
    /// Find items in Zephium or search the web
    Search {
        query: String,
        /// Start a web search on the desk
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
    /// List or switch Spaces
    Spaces {
        #[command(subcommand)]
        command: Option<SpaceCommand>,
    },
    /// List, read and message agent sessions
    Agents {
        #[command(flatten)]
        filter: TaskFilter,
        #[command(subcommand)]
        command: Option<AgentCommand>,
    },
    /// See requests that need you. Answer them in the app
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

#[derive(Args, Default)]
pub struct TaskFilters {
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
        #[arg(long, value_name = "DATE")]
        due: Option<String>,
        #[arg(long)]
        next: Option<String>,
    },
    /// Show task details
    Show { task: String },
    /// Mark a task done
    Done { task: String },
    /// Move a task back to To do
    Reopen { task: String },
    /// Mark a task as waiting
    Wait { task: String },
    /// Edit a task
    Edit {
        task: String,
        #[arg(long)]
        title: Option<String>,
        #[arg(long, value_name = "DATE", conflicts_with = "no_due")]
        due: Option<String>,
        /// Clear the due date
        #[arg(long)]
        no_due: bool,
        #[arg(long)]
        next: Option<String>,
    },
    /// Remove a task after you confirm in Zephium
    Rm { task: String },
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
    /// Show the stage, cards and things
    Show,
    /// Put a task on stage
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
pub enum SpaceCommand {
    /// List Spaces
    List,
    /// Switch to a Space
    Switch { space: String },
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
    if matches!(value, "codex" | "claude")
        || value
            .strip_prefix("acp:")
            .is_some_and(|name| !name.is_empty())
    {
        Ok(value.into())
    } else {
        Err("choose codex, claude or acp:NAME")
    }
}

#[derive(Subcommand)]
pub enum OpenTarget {
    /// Open a task on the desk
    Task { task: String },
    /// Open an existing tab
    Tab { tab: String },
    /// Open an agent session
    Session { session: String },
    /// Open Needs you
    Needs,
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
    Todo,
    Running,
    NeedsYou,
    Waiting,
    Done,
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
