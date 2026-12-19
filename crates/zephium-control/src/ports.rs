use crate::{
    auth::TokenHash,
    catalog::{
        types::{ClientSummary, Id, Profile},
        Action, Name,
    },
    wire::{Error, HelloResult, Pair, Permission, Topic},
    ScopeSet,
};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::{Arc, Mutex};
use tokio::sync::{broadcast, watch};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ClientKind {
    Cli,
    Mcp,
    Session,
}

#[derive(Clone)]
pub struct Caller {
    pub client: String,
    pub kind: ClientKind,
    pub label: String,
    pub profile: Profile,
    pub scopes: ScopeSet,
    pub space: Option<String>,
    pub task: Option<String>,
    pub session: Option<String>,
    pub permission_tool: bool,
}
impl Caller {
    pub fn hello(&self) -> HelloResult {
        HelloResult {
            client: self.client.clone(),
            profile: self.profile.clone(),
            scopes: self.scopes.clone(),
            permission_tool: self.kind == ClientKind::Session && self.permission_tool,
            limits: Default::default(),
            workspace: false,
        }
    }
}
pub type Access = watch::Receiver<Option<Caller>>;
pub struct Registration {
    pub digest: TokenHash,
    pub access: Access,
}
pub struct Audit<'a> {
    pub client: &'a str,
    pub action: Name,
    pub outcome: Result<(), &'static str>,
    pub ms: u32,
}

pub trait ClientRegistry: Send + Sync + 'static {
    fn regular_profile(&self, id: &str) -> Result<Profile, Error>;
    fn is_registered(&self, id: &str) -> Result<bool, Error>;
    /// Return live registrations in this regular profile, including session grants.
    fn list(&self, profile: &str) -> Result<Vec<ClientSummary>, Error>;
    /// Resolve the prefix within the live CLI caller's profile and revoke atomically.
    fn revoke_from_cli(&self, caller: &str, target: &Id) -> Result<ClientSummary, Error>;
    fn authenticate(&self, digest: &TokenHash) -> Result<Registration, Error>;
    /// Atomically enforce 64 live CLI/MCP clients per profile and 64 session grants globally.
    fn register(&self, caller: Caller, digest: TokenHash) -> Result<Access, Error>;
    fn update_scopes(&self, id: &str, scopes: ScopeSet) -> Result<(), Error>;
    /// Invalidate all live receivers before returning, including on durable storage failure.
    fn revoke(&self, id: &str) -> Result<(), Error>;
    fn audit(&self, entry: Audit<'_>);
}

pub struct PairApproval {
    pub profile: Profile,
    pub scopes: ScopeSet,
}
#[async_trait]
pub trait Pairing: Send + Sync + 'static {
    /// Dropping the future withdraws the pairing card.
    async fn decide(
        &self,
        peer_pid: u32,
        client: &str,
        pair: &Pair,
        profile: Option<&Profile>,
    ) -> Result<PairApproval, Error>;
    fn finished(&self, _client: &str, _registered: bool) {}
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Target {
    pub label: Option<String>,
    pub document: Option<String>,
    pub document_epoch: Option<u64>,
    pub space: Option<String>,
    pub desk: Option<String>,
    pub task: Option<String>,
    pub session: Option<String>,
    pub resource: Option<String>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub topic: Topic,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
}
#[derive(Clone)]
pub struct ProfileEvent {
    pub profile: String,
    pub event: Event,
}
pub enum PermissionAnswer {
    Allow { updated_input: Value },
    Deny,
}

/// The task filter applies to candidates before prefix matching or ambiguity reporting.
#[derive(Clone, Copy)]
pub struct Resolution<'a> {
    pub caller: &'a Caller,
    pub task: Option<&'a str>,
}
impl<'a> Resolution<'a> {
    pub fn for_action(caller: &'a Caller, name: Name) -> Self {
        let task = caller
            .scopes
            .iter()
            .find_map(|(scope, bound)| name.scopes().contains(&scope).then_some(bound).flatten());
        Self { caller, task }
    }

    pub fn resolve<'b>(
        &self,
        prefix: &Id,
        candidates: impl IntoIterator<Item = (&'b str, Option<&'b str>)>,
    ) -> Result<&'b str, Error> {
        prefix.resolve(
            candidates
                .into_iter()
                .filter_map(|(id, task)| (self.task.is_none() || self.task == task).then_some(id)),
        )
    }
}

#[derive(Clone)]
pub struct Execution {
    access: Access,
    state: Arc<Mutex<ExecutionState>>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum ExecutionState {
    Pending,
    Started,
    Withdrawn,
}
impl Execution {
    pub fn caller(&self) -> Result<Caller, Error> {
        self.access.borrow().clone().ok_or(Error::Unauthorized)
    }
    pub fn access(&self) -> Access {
        self.access.clone()
    }
    pub(crate) fn new(access: Access) -> Self {
        Self {
            access,
            state: Arc::new(Mutex::new(ExecutionState::Pending)),
        }
    }
    pub(crate) fn withdraw(&self) -> bool {
        let mut state = self.state.lock().unwrap();
        std::mem::replace(&mut *state, ExecutionState::Withdrawn) == ExecutionState::Started
    }
    /// Run the actor's synchronous commit under the cancellation and grant checks.
    pub fn commit<T>(
        &self,
        action: &Action,
        target: &Target,
        apply: impl FnOnce(&Caller) -> Result<T, Error>,
    ) -> Result<T, Error> {
        self.authorized(action, target, true, apply)
    }
    pub fn prepare<T>(
        &self,
        action: &Action,
        target: &Target,
        apply: impl FnOnce(&Caller) -> Result<T, Error>,
    ) -> Result<T, Error> {
        self.authorized(action, target, false, apply)
    }
    /// Recheck authority before dispatching another native step from this call.
    pub fn checkpoint<T>(
        &self,
        action: &Action,
        target: &Target,
        apply: impl FnOnce(&Caller) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let state = self.state.lock().unwrap();
        if *state != ExecutionState::Started {
            return Err(Error::Unavailable);
        }
        let access = self.access.borrow();
        let caller = access.as_ref().ok_or(Error::Unauthorized)?;
        action.authorize(caller, target.task.as_deref(), target.session.as_deref())?;
        apply(caller)
    }
    fn authorized<T>(
        &self,
        action: &Action,
        target: &Target,
        commit: bool,
        apply: impl FnOnce(&Caller) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let mut state = self.state.lock().unwrap();
        if *state != ExecutionState::Pending {
            return Err(Error::Unavailable);
        }
        let access = self.access.borrow();
        let caller = access.as_ref().ok_or(Error::Unauthorized)?;
        action.authorize(caller, target.task.as_deref(), target.session.as_deref())?;
        if commit {
            *state = ExecutionState::Started;
        }
        apply(caller)
    }
}
#[async_trait]
pub trait ActionHost: Send + Sync + 'static {
    fn workspace_catalog(&self) -> bool {
        false
    }
    /// Query only objects in this resolution before matching identifiers.
    async fn resolve(&self, within: Resolution<'_>, action: &Action) -> Result<Target, Error>;
    /// Dropping this future withdraws the pending confirmation.
    async fn confirm(&self, caller: &Caller, action: &Action, target: &Target)
        -> Result<(), Error>;
    /// Atomically revalidate the live grant, profile and resolved target before committing.
    async fn execute(
        &self,
        execution: Execution,
        action: Action,
        target: Target,
    ) -> Result<Value, Error>;
    async fn permission(&self, grant: &str, request: Permission)
        -> Result<PermissionAnswer, Error>;
    /// Deliver events only from this profile.
    fn events(&self, caller: &Caller) -> broadcast::Receiver<ProfileEvent>;
}
