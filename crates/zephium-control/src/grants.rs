pub use crate::issuer::FileGrantIssuer;
use std::path::PathBuf;

pub use crate::scopes::ScopeSet;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct GrantId(pub String);

pub struct SessionGrantRequest {
    pub profile: String,
    pub space: String,
    pub task: Option<String>,
    pub session: String,
    pub label: String,
    pub scopes: ScopeSet,
    pub permission_tool: bool,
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
    fn update(&self, grant: &GrantId, scopes: ScopeSet) -> Result<(), GrantRefusal>;
    fn revoke(&self, grant: &GrantId);
}

pub struct NoGrants;

impl GrantIssuer for NoGrants {
    fn issue(&self, _: SessionGrantRequest) -> Result<ScopedMcpEndpoint, GrantRefusal> {
        Err(GrantRefusal::Disabled)
    }
    fn update(&self, _: &GrantId, _: ScopeSet) -> Result<(), GrantRefusal> {
        Err(GrantRefusal::Disabled)
    }
    fn revoke(&self, _: &GrantId) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_grants_refuses_both_creation_and_update() {
        let issuer: &dyn GrantIssuer = &NoGrants;
        let request = SessionGrantRequest {
            profile: "p".into(),
            space: "s".into(),
            task: None,
            session: "session".into(),
            label: String::new(),
            scopes: ScopeSet::agent_session(None),
            permission_tool: true,
        };
        assert!(matches!(issuer.issue(request), Err(GrantRefusal::Disabled)));
        let grant = GrantId("missing".into());
        assert_eq!(
            issuer.update(&grant, ScopeSet::command_line(true)),
            Err(GrantRefusal::Disabled)
        );
        issuer.revoke(&grant);
    }
}
