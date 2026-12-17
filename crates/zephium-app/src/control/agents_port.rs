use std::{future::Future, path::PathBuf, pin::Pin};
use zephium_control::grants::{GrantId, ScopeSet};
use zephium_ipc::agent_session::{AgentProviderKindV1, AgentStateV1, ProviderSel, SendDisposition};

pub struct Caller {
    pub client: String,
    pub kind: zephium_ipc::control::ControlClientKindV1,
    pub label: String,
    pub profile: String,
    pub space: Option<String>,
    pub task: Option<String>,
    pub session: Option<String>,
    pub scopes: ScopeSet,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Unauthorized,
    Scope,
    Bound,
    ConfirmDeclined,
    ConfirmTimeout,
    NotFound,
    Invalid,
    Conflict,
    TooLarge,
    Busy,
    Unavailable,
    Private,
    ProfileClosed,
}

pub struct SessionSummary {
    pub id: String,
    pub task: String,
    pub provider: AgentProviderKindV1,
    pub title: String,
    pub state: AgentStateV1,
    pub folder_name: String,
    pub model: Option<String>,
    pub line: String,
    pub updated_at: String,
    pub finished: bool,
}

pub struct SessionDetail {
    pub session: SessionSummary,
    pub items: Vec<SessionItem>,
}

pub struct SessionItem {
    pub kind: String,
    pub status: zephium_ipc::agent_session::ItemStatus,
    pub text: String,
}

pub struct SendOutcome {
    pub disposition: SendDisposition,
}

pub enum HandoffTarget {
    Session(String),
    Provider(ProviderSel),
}

pub enum StartMode {
    Ask,
    ReadOnly,
    Edits,
    Plan,
}

pub struct StartRequest {
    pub provider: ProviderSel,
    pub folder: PathBuf,
    pub text: String,
    pub mode: Option<StartMode>,
    pub model: Option<String>,
    pub task: Option<String>,
}

pub struct ProposalId(pub String);
pub struct ConfirmTicket(pub String);

pub enum PermissionDecision {
    Allow { updated_input: serde_json::Value },
    Deny,
}
pub type PermissionWait = Pin<Box<dyn Future<Output = Result<PermissionDecision, Refusal>> + Send>>;

pub trait AgentActions: Send + Sync + 'static {
    fn inbox(&self, _: &Caller) -> Result<Vec<zephium_core::inbox::InboxItem>, Refusal> {
        Ok(vec![])
    }

    fn needs(&self, _: &Caller) -> Result<Vec<zephium_ipc::agent_session::AgentNeedV1>, Refusal> {
        Err(Refusal::Unavailable)
    }
    fn list(&self, caller: &Caller, task: Option<&str>) -> Result<Vec<SessionSummary>, Refusal>;
    fn read(&self, caller: &Caller, session: &str, last: usize) -> Result<SessionDetail, Refusal>;
    fn send(&self, caller: &Caller, session: &str, text: &str) -> Result<SendOutcome, Refusal>;
    fn propose_handoff(
        &self,
        caller: &Caller,
        to: HandoffTarget,
        text: &str,
        include_diff: bool,
    ) -> Result<ProposalId, Refusal>;
    fn request_start(&self, caller: &Caller, start: StartRequest)
        -> Result<ConfirmTicket, Refusal>;
    fn request_stop(&self, caller: &Caller, session: &str) -> Result<ConfirmTicket, Refusal>;
    fn permission_request(
        &self,
        grant: &GrantId,
        tool: &str,
        input: &serde_json::Value,
    ) -> PermissionWait;
}

pub struct Unavailable;

impl AgentActions for Unavailable {
    fn list(&self, _: &Caller, _: Option<&str>) -> Result<Vec<SessionSummary>, Refusal> {
        Err(Refusal::Unavailable)
    }
    fn read(&self, _: &Caller, _: &str, _: usize) -> Result<SessionDetail, Refusal> {
        Err(Refusal::Unavailable)
    }
    fn send(&self, _: &Caller, _: &str, _: &str) -> Result<SendOutcome, Refusal> {
        Err(Refusal::Unavailable)
    }
    fn propose_handoff(
        &self,
        _: &Caller,
        _: HandoffTarget,
        _: &str,
        _: bool,
    ) -> Result<ProposalId, Refusal> {
        Err(Refusal::Unavailable)
    }
    fn request_start(&self, _: &Caller, _: StartRequest) -> Result<ConfirmTicket, Refusal> {
        Err(Refusal::Unavailable)
    }
    fn request_stop(&self, _: &Caller, _: &str) -> Result<ConfirmTicket, Refusal> {
        Err(Refusal::Unavailable)
    }
    fn permission_request(&self, _: &GrantId, _: &str, _: &serde_json::Value) -> PermissionWait {
        Box::pin(std::future::ready(Err(Refusal::Unavailable)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::task::{Context, Poll, Waker};

    #[test]
    fn unavailable_refuses_every_port_operation_including_permission() {
        let port: &dyn AgentActions = &Unavailable;
        let caller = Caller {
            client: "cli".into(),
            kind: zephium_ipc::control::ControlClientKindV1::Cli,
            label: "Command line".into(),
            profile: "profile".into(),
            space: None,
            task: None,
            session: None,
            scopes: ScopeSet::command_line(true),
        };
        let start = StartRequest {
            provider: ProviderSel::Codex,
            folder: PathBuf::new(),
            text: String::new(),
            mode: None,
            model: None,
            task: None,
        };
        assert!(matches!(
            port.list(&caller, None),
            Err(Refusal::Unavailable)
        ));
        assert!(matches!(
            port.read(&caller, "s", 1),
            Err(Refusal::Unavailable)
        ));
        assert!(matches!(
            port.send(&caller, "s", "hello"),
            Err(Refusal::Unavailable)
        ));
        assert!(matches!(
            port.propose_handoff(&caller, HandoffTarget::Session("s".into()), "hello", true),
            Err(Refusal::Unavailable)
        ));
        assert!(matches!(
            port.request_start(&caller, start),
            Err(Refusal::Unavailable)
        ));
        assert!(matches!(
            port.request_stop(&caller, "s"),
            Err(Refusal::Unavailable)
        ));
        let mut wait =
            port.permission_request(&GrantId("grant".into()), "tool", &serde_json::Value::Null);
        assert!(matches!(
            wait.as_mut().poll(&mut Context::from_waker(Waker::noop())),
            Poll::Ready(Err(Refusal::Unavailable))
        ));
    }
}
