use crate::{
    auth::TokenHash,
    catalog::{
        types::{ClientSummary, Id, Profile},
        Action, Name,
    },
    ports::*,
    wire::{Error, Pair, Permission},
    McpPreset, ScopeSet,
};
use async_trait::async_trait;
use serde_json::Value;
use std::{
    collections::{HashMap, VecDeque},
    sync::Mutex,
};
use tokio::sync::{broadcast, mpsc, oneshot, watch};

pub fn pending_execution(access: Access) -> Execution {
    Execution::new(access)
}
pub fn disconnect(execution: &Execution) {
    execution.withdraw();
}

struct Row {
    digest: TokenHash,
    sender: watch::Sender<Option<Caller>>,
}
type AuditRow = (String, Name, Option<String>);
#[derive(Default)]
pub struct MemoryRegistry {
    profiles: Mutex<HashMap<String, Profile>>,
    rows: Mutex<HashMap<String, Row>>,
    audit: Mutex<VecDeque<AuditRow>>,
}
impl MemoryRegistry {
    pub fn add_profile(&self, profile: Profile) {
        self.profiles
            .lock()
            .unwrap()
            .insert(profile.id.clone(), profile);
    }
    pub fn recent(&self) -> Vec<AuditRow> {
        self.audit.lock().unwrap().iter().cloned().collect()
    }
}
impl ClientRegistry for MemoryRegistry {
    fn regular_profile(&self, id: &str) -> Result<Profile, Error> {
        self.profiles
            .lock()
            .unwrap()
            .get(id)
            .cloned()
            .ok_or(Error::ProfileClosed)
    }
    fn is_registered(&self, id: &str) -> Result<bool, Error> {
        Ok(self.rows.lock().unwrap().contains_key(id))
    }
    fn list(&self, profile: &str) -> Result<Vec<ClientSummary>, Error> {
        self.regular_profile(profile)?;
        Ok(self
            .rows
            .lock()
            .unwrap()
            .values()
            .filter_map(|row| {
                let access = row.sender.borrow();
                let c = access.as_ref().filter(|c| c.profile.id == profile)?;
                Some(ClientSummary {
                    id: c.client.clone(),
                    kind: c.kind,
                    label: c.label.clone(),
                })
            })
            .collect())
    }
    fn revoke_from_cli(&self, caller: &str, target: &Id) -> Result<ClientSummary, Error> {
        let mut rows = self.rows.lock().unwrap();
        let profile = {
            let c = rows.get(caller).ok_or(Error::Unauthorized)?.sender.borrow();
            let c = c.as_ref().ok_or(Error::Unauthorized)?;
            if c.kind != ClientKind::Cli {
                return Err(Error::Scope);
            }
            c.profile.id.clone()
        };
        let ids = rows.iter().filter_map(|(id, row)| {
            row.sender
                .borrow()
                .as_ref()
                .is_some_and(|c| c.profile.id == profile)
                .then_some(id.as_str())
        });
        let id = target.resolve(ids)?.to_owned();
        let row = rows.remove(&id).ok_or(Error::NotFound)?;
        let caller = row.sender.send_replace(None).ok_or(Error::NotFound)?;
        Ok(ClientSummary {
            id,
            kind: caller.kind,
            label: caller.label,
        })
    }
    fn authenticate(&self, digest: &TokenHash) -> Result<Registration, Error> {
        let rows = self.rows.lock().unwrap();
        rows.values()
            .find(|r| r.digest.matches(digest))
            .map(|r| Registration {
                digest: r.digest.clone(),
                access: r.sender.subscribe(),
            })
            .ok_or(Error::Unauthorized)
    }
    fn register(&self, c: Caller, digest: TokenHash) -> Result<Access, Error> {
        self.regular_profile(&c.profile.id)?;
        let mut rows = self.rows.lock().unwrap();
        if rows.contains_key(&c.client) {
            return Err(Error::Conflict);
        }
        let count = rows
            .values()
            .filter(|r| {
                r.sender.borrow().as_ref().is_some_and(|v| {
                    if c.kind == ClientKind::Session {
                        v.kind == ClientKind::Session
                    } else {
                        v.kind != ClientKind::Session && v.profile.id == c.profile.id
                    }
                })
            })
            .count();
        if count >= 64 {
            return Err(Error::Busy);
        }
        let id = c.client.clone();
        let (sender, access) = watch::channel(Some(c));
        rows.insert(id, Row { digest, sender });
        Ok(access)
    }
    fn update_scopes(&self, id: &str, scopes: ScopeSet) -> Result<(), Error> {
        let rows = self.rows.lock().unwrap();
        let row = rows.get(id).ok_or(Error::Unauthorized)?;
        row.sender.send_modify(|c| {
            if let Some(c) = c {
                c.scopes = scopes
            }
        });
        Ok(())
    }
    fn revoke(&self, id: &str) -> Result<(), Error> {
        if let Some(row) = self.rows.lock().unwrap().remove(id) {
            row.sender.send_replace(None);
        }
        Ok(())
    }
    fn audit(&self, entry: Audit<'_>) {
        let mut audit = self.audit.lock().unwrap();
        if audit.len() == 10_000 {
            audit.pop_front();
        }
        audit.push_back((
            entry.client.into(),
            entry.action,
            entry.outcome.err().map(str::to_owned),
        ));
    }
}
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
