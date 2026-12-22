use crate::{
    auth::TokenHash,
    catalog::{Action, Name},
    reply::Reply,
    wire::{Error, Pair},
};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use tokio::sync::watch;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClientKind {
    Cli,
    Mcp,
    /// An agent that Zephium started itself.
    Session,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Caller {
    pub client: String,
    pub kind: ClientKind,
    /// The name the program gave itself.
    pub label: String,
    pub profile: Profile,
    /// The one space it was let into.
    pub space: Option<String>,
    /// Whether it may work there, or only look.
    pub work: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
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

pub struct PairApproval {
    pub profile: Profile,
    pub space: String,
    pub work: bool,
}
#[async_trait]
pub trait Pairing: Send + Sync + 'static {
    /// Dropping the future withdraws the question.
    async fn decide(
        &self,
        peer_pid: u32,
        client: &str,
        pair: &Pair,
        profile: Option<&Profile>,
    ) -> Result<PairApproval, Error>;
    /// The answer took effect, or it could not. A program connected again
    /// under the same name replaces its earlier connection.
    fn finished(&self, _client: &str, _registered: bool, _replaced: Option<&str>) {}
}

/// One command under way. The person can withdraw its rights at any moment,
/// so every step of it runs under this lock, with the rights as they are then.
#[derive(Clone)]
pub struct Execution {
    name: Name,
    access: Access,
    withdrawn: Arc<Mutex<bool>>,
}
impl Execution {
    pub(crate) fn new(name: Name, access: Access) -> Self {
        Self {
            name,
            access,
            withdrawn: Arc::default(),
        }
    }
    pub fn access(&self) -> Access {
        self.access.clone()
    }
    pub fn name(&self) -> Name {
        self.name
    }
    /// Nobody waits for it any more, or its rights are gone.
    pub(crate) fn withdraw(&self) {
        *self
            .withdrawn
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = true;
    }
    pub fn step<T>(&self, apply: impl FnOnce(&Caller) -> Result<T, Error>) -> Result<T, Error> {
        let withdrawn = self.withdrawn.lock().map_err(|_| Error::Unavailable)?;
        let access = self.access.borrow();
        let caller = access.as_ref().ok_or(Error::Unauthorized)?;
        self.name.admit(caller)?;
        if *withdrawn {
            return Err(Error::Unavailable);
        }
        apply(caller)
    }
}

#[async_trait]
pub trait ActionHost: Send + Sync + 'static {
    /// Every read and change runs in a step of this execution.
    async fn execute(&self, execution: Execution, action: Action) -> Result<Reply, Error>;
}
