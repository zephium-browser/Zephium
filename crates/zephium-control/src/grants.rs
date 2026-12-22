//! Access for an agent that Zephium starts itself. It lasts as long as that
//! agent and never reaches past its space.
pub use crate::issuer::FileGrantIssuer;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct GrantId(pub String);

pub struct SessionGrantRequest {
    pub profile: String,
    pub space: String,
    pub session: String,
    pub label: String,
    pub work: bool,
}

pub struct ScopedMcpEndpoint {
    pub grant: GrantId,
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrantRefusal {
    Disabled,
    CliMissing,
    Capacity,
    Store,
}

pub trait GrantIssuer: Send + Sync + 'static {
    fn issue(&self, request: SessionGrantRequest) -> Result<ScopedMcpEndpoint, GrantRefusal>;
    fn revoke(&self, grant: &GrantId);
}
