mod host;
pub mod model;

pub use host::AgentHost;
pub use model::*;
use std::path::PathBuf;
use zephium_control::grants::ScopedMcpEndpoint;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HostConfig {
    #[default]
    Unavailable,
    Fake,
}

pub struct StartSpec {
    pub id: SessionId,
    pub provider: ProviderSel,
    pub folder: PathBuf,
    pub launch: Launch,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub mode: ModeId,
    pub mcp: Option<ScopedMcpEndpoint>,
    pub attachments_dir: PathBuf,
    pub env_extra: Vec<(String, String)>,
}

pub enum Launch {
    New { prompt: Option<TurnInput> },
    Continue(NativeId),
    Fork(NativeId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartRefusal {
    Unavailable,
    Full,
    AlreadyStarted,
    Invalid,
    Busy,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionRefusal {
    Unavailable,
    NotFound,
    Invalid,
    Busy,
}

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
    pub cursor: Option<String>,
}

pub type Preview = Vec<Item>;

#[derive(Clone, Debug, PartialEq)]
pub enum HostEvent {
    Session { id: SessionId, event: SessionEvent },
    Providers(Vec<ProviderStatus>),
}
