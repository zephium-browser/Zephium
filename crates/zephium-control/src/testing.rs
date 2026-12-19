use crate::{
    catalog::{Action, Name},
    ports::*,
    wire::{Error, Pair, Permission},
    McpPreset, ScopeSet,
};
use async_trait::async_trait;
use serde_json::Value;
use std::{collections::HashMap, sync::Mutex};
use tokio::sync::{broadcast, mpsc, oneshot};

pub fn pending_execution(access: Access) -> Execution {
    Execution::new(access)
}
pub fn disconnect(execution: &Execution) {
    execution.withdraw();
}

pub use crate::registry::MemoryRegistry;
pub struct Decision<T> {
    pub name: String,
    pub answer: oneshot::Sender<Result<T, Error>>,
}
pub struct FakePairing(pub mpsc::Sender<Decision<PairApproval>>);
#[async_trait]
impl Pairing for FakePairing {
    async fn decide(
        &self,
        _: u32,
        _: &str,
        pair: &Pair,
        _: Option<&crate::catalog::types::Profile>,
    ) -> Result<PairApproval, Error> {
        let (answer, rx) = oneshot::channel();
        self.0
            .try_send(Decision {
                name: pair.name.clone(),
                answer,
            })
            .map_err(|_| Error::Busy)?;
        rx.await.map_err(|_| Error::Unavailable)?
    }
}
pub struct FakeHost {
    pub target: Mutex<Result<Target, Error>>,
    pub sessions: Mutex<Vec<(String, String, String)>>,
    pub queued: Mutex<Option<oneshot::Sender<(Execution, Action, Target)>>>,
    pub settlement: Mutex<Option<oneshot::Receiver<()>>>,
    pub executions: std::sync::atomic::AtomicUsize,
    pub results: Mutex<HashMap<Name, Value>>,
    pub confirms: mpsc::Sender<Decision<()>>,
    pub events: broadcast::Sender<ProfileEvent>,
    pub permissions: mpsc::Sender<Decision<PermissionAnswer>>,
}
impl FakeHost {
    pub fn new(
        confirms: mpsc::Sender<Decision<()>>,
        permissions: mpsc::Sender<Decision<PermissionAnswer>>,
    ) -> Self {
        Self {
            target: Mutex::new(Ok(Target::default())),
            sessions: Default::default(),
            queued: Default::default(),
            settlement: Default::default(),
            executions: Default::default(),
            results: Default::default(),
            confirms,
            events: broadcast::channel(32).0,
            permissions,
        }
    }
    fn resolve_target(&self, within: Resolution<'_>, action: &Action) -> Result<Target, Error> {
        if let Action::AgentsRead(p) = action {
            let sessions = self.sessions.lock().unwrap();
            if !sessions.is_empty() {
                let mut rows = sessions
                    .iter()
                    .filter(|(profile, _, _)| profile == &within.caller.profile.id);
                let id = within.resolve(
                    &p.session,
                    rows.clone()
                        .map(|(_, task, id)| (id.as_str(), Some(task.as_str()))),
                )?;
                let (_, task, _) = rows.find(|(_, _, session)| session == id).unwrap();
                return Ok(Target {
                    label: None,
                    document: None,
                    task: Some(task.clone()),
                    session: Some(id.to_owned()),
                    ..Default::default()
                });
            }
        }
        self.target.lock().unwrap().clone()
    }
}
#[async_trait]
impl ActionHost for FakeHost {
    async fn resolve(&self, within: Resolution<'_>, action: &Action) -> Result<Target, Error> {
        self.resolve_target(within, action)
    }
    async fn confirm(&self, _: &Caller, action: &Action, _: &Target) -> Result<(), Error> {
        let (answer, rx) = oneshot::channel();
        self.confirms
            .try_send(Decision {
                name: action.name().wire().into(),
                answer,
            })
            .map_err(|_| Error::Busy)?;
        rx.await.map_err(|_| Error::Unavailable)?
    }
    async fn execute(
        &self,
        execution: Execution,
        action: Action,
        target: Target,
    ) -> Result<Value, Error> {
        let queued = self.queued.lock().unwrap().take();
        if let Some(queue) = queued {
            let _ = queue.send((execution, action, target));
            return std::future::pending().await;
        }
        let result = execution.commit(&action, &target, |caller| {
            if self.resolve_target(Resolution::for_action(caller, action.name()), &action)?
                != target
            {
                return Err(Error::Conflict);
            }

            self.executions
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            self.results
                .lock()
                .unwrap()
                .get(&action.name())
                .cloned()
                .ok_or(Error::Unavailable)
        });
        let settlement = self.settlement.lock().unwrap().take();
        if let Some(wait) = settlement {
            let _ = wait.await;
        }
        result
    }
    async fn permission(&self, _: &str, p: Permission) -> Result<PermissionAnswer, Error> {
        let (answer, rx) = oneshot::channel();
        self.permissions
            .try_send(Decision {
                name: p.tool_name.as_str().into(),
                answer,
            })
            .map_err(|_| Error::Busy)?;
        rx.await.map_err(|_| Error::Unavailable)?
    }
    fn events(&self, _: &Caller) -> broadcast::Receiver<ProfileEvent> {
        self.events.subscribe()
    }
}
pub fn reader() -> ScopeSet {
    ScopeSet::paired_mcp(McpPreset::Read, false, false)
}

pub async fn connect(
    server: std::sync::Arc<crate::server::Server>,
    hello: crate::wire::Hello,
) -> Result<crate::client::Client, Error> {
    let (client, peer) = tokio::io::duplex(8192);
    tokio::spawn(async move {
        if let Some(connection) = server.admit(Box::new(peer), std::process::id()) {
            connection.await;
        }
    });
    crate::client::Client::handshake(Box::new(client), hello).await
}
