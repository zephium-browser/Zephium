mod able;
mod activity;
pub use able::{able, Able};
pub mod changes;
pub use activity::{grouped, Activity, ActivityLine};
pub mod bounds;
pub use zephium_agentic::contains_recognized_secret;
mod locate;
mod login;
pub use login::sign_in_command;
mod pictures;
mod process;
pub use locate::{build, installed, only_in, AcpProgram, NativeConfig};
#[cfg(target_os = "macos")]
pub use process::{
    groups::{install as install_process_groups, shutdown_helpers},
    responsibility_disclaimed,
};
pub use process::{terminal, Listeners};
mod acp;
mod attachments;
pub use attachments::{
    save_image, stage_image, stage_page, StagedAttachment, STAGED_ATTACHMENT_BYTES,
};
mod claude;
mod codex;
mod diagnostics;
mod found;
pub use diagnostics::SessionStep;
mod discovery;
mod folder;
mod history;
mod host;
pub mod model;
mod protocol;
#[cfg(target_os = "macos")]
mod reads;
#[cfg(all(feature = "record", debug_assertions))]
mod record;
mod runtime;
mod setup;

pub use host::{AgentHost, StartReceipt};
pub use model::*;
pub use setup::{brings, kind, reads_little};
use std::path::PathBuf;
use zephium_control::grants::ScopedMcpEndpoint;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum HostConfig {
    #[default]
    Unavailable,
    Fake,
    Native(NativeConfig),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Place {
    #[default]
    Folder,
    OwnCopy,
}

pub struct StartSpec {
    pub place: Place,
    pub id: SessionId,
    pub provider: ProviderSel,
    pub folder: PathBuf,
    pub launch: Launch,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub mode: ModeId,
    pub mcp: Option<ScopedMcpEndpoint>,
    /// The person lets this program start with the servers, plugins and hooks
    /// they set up for it themselves.
    pub own_setup: bool,
    /// Present only on a launch into an independent session directory.
    pub copy_of: Option<PathBuf>,
    pub attachments_dir: PathBuf,
    #[cfg(target_os = "macos")]
    pub group_record: Option<PathBuf>,
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct SessionDiagnostics {
    pub program: Option<PathBuf>,
    pub version: Option<String>,
    pub permission_fallback: bool,
    pub malformed_lines: u64,
    pub unknown_events: u64,
    pub failed_step: Option<SessionStep>,
    pub failure_details: Option<String>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub enum Launch {
    New {
        prompt: Option<TurnInput>,
    },
    Continue(NativeId),
    Fork(NativeId),
    /// A new session with the talk as far as `point`, which the program named
    /// in `Known::Point`. The old one stays as it is.
    ForkAt {
        native: NativeId,
        point: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartRefusal {
    /// An admitted session will publish its own terminal state.
    SessionEnded,
    Unavailable,
    Full,
    AlreadyStarted,
    Invalid,
    Busy,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionRefusal {
    Full,
    Unavailable,
    NotFound,
    Invalid,
    Busy,
}

#[derive(Clone)]
pub enum ConfigChange {
    Model(String),
    Effort(String),
    Mode(ModeId),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProviderStatus {
    pub provider: ProviderSel,
    pub path: Option<PathBuf>,
    pub version: Option<String>,
    pub signed_in: SignedIn,
    pub below_floor: bool,
}

pub struct DiscoverQuery {
    pub provider: ProviderSel,
    pub folder: Option<PathBuf>,
    pub cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FoundSession {
    pub provider: ProviderSel,
    pub native: NativeId,
    pub title: String,
    pub folder: PathBuf,
    pub branch: Option<String>,
    pub updated_at: String,
    pub running_elsewhere: bool,
    pub folder_exists: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DiscoverPage {
    pub rows: Vec<FoundSession>,
    pub truncated: bool,
    pub cursor: Option<String>,
}

pub type Preview = Vec<Item>;

pub trait ItemArchive: Send + Sync {
    fn page(&self, id: &SessionId, before: Option<u64>, limit: usize) -> Vec<Item>;
}

#[derive(Clone, Debug, PartialEq)]
pub enum HostEvent {
    Drained,
    Session { id: SessionId, event: SessionEvent },
    Providers(Vec<ProviderStatus>),
}

#[cfg(feature = "fixture")]
#[path = "../fixtures/workspace.rs"]
pub mod workspace;
