use super::*;
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};
use tokio::sync::watch;
use zephium_control::{
    auth::TokenHash,
    catalog::{
        types::{ClientSummary, Id, Profile},
        Class,
    },
    ports::{Access, Audit, Caller, ClientKind, ClientRegistry, Registration},
    transport::RegularProfile,
    wire::Error,
    Scope, ScopeSet,
};
use zephium_store::{ControlAuditRecord, ControlClientRecord};

struct Entry {
    digest: TokenHash,
    access: watch::Sender<Option<Caller>>,
}
type Clients = HashMap<String, Entry>;
pub(super) struct Registry {
    store: Arc<SqliteStore>,
    notify: Box<dyn Fn(ProfileId) + Send + Sync>,
    clients: Mutex<Clients>,
    browser_writes: Mutex<()>,
    pub profiles: watch::Sender<Vec<RegularProfile>>,
}

fn profile_id(id: &str) -> Result<ProfileId, Error> {
    ProfileId::parse(id)
        .filter(|p| p.to_string() == id)
        .ok_or(Error::Invalid)
}

fn storage(e: ControlStoreError) -> Error {
    match e {
        ControlStoreError::Invalid => Error::Invalid,
        ControlStoreError::Capacity => Error::Busy,
        ControlStoreError::Conflict => Error::Conflict,
        ControlStoreError::ProfileClosed => Error::ProfileClosed,
        ControlStoreError::Unavailable => Error::Unavailable,
    }
}

fn kind(preset: ControlClientPreset) -> ClientKind {
    if preset == ControlClientPreset::CommandLine {
        ClientKind::Cli
    } else {
        ClientKind::Mcp
    }
}

fn summary(c: &Caller) -> ClientSummary {
    ClientSummary {
        id: c.client.clone(),
        label: c.label.clone(),
        kind: c.kind,
    }
}

impl Registry {
    pub(super) fn new(
        store: Arc<SqliteStore>,
        notify: impl Fn(ProfileId) + Send + Sync + 'static,
    ) -> Self {
        Self {
            store,
            notify: Box::new(notify),
            clients: Default::default(),
            browser_writes: Default::default(),
            profiles: watch::channel(vec![]).0,
        }
    }
    pub(super) fn set_profiles(&self, profiles: Vec<RegularProfile>) {
        let mut clients = self.lock();
        self.profiles.send_replace(profiles);
        let regular = self.profiles.borrow();
        let retired = clients
            .extract_if(|_, entry| {
                entry
                    .access
                    .borrow()
                    .as_ref()
                    .is_none_or(|c| !regular.iter().any(|p| p.id == c.profile.id))
            })
            .map(|(_, entry)| entry.access)
            .collect::<Vec<_>>();
        drop(regular);
        drop(clients);
        for access in retired {
            access.send_replace(None);
        }
    }
    fn lock(&self) -> MutexGuard<'_, Clients> {
        self.clients.lock().expect("control clients")
    }
    pub(super) fn settings_clients(&self, profile: ProfileId, rows: &mut Vec<ControlClientV1>) {
        let clients = self.lock();
        for row in rows.iter_mut() {
            row.connected = clients
                .get(&row.id)
                .is_some_and(|c| c.access.receiver_count() > 0 && c.access.borrow().is_some());
        }
        for entry in clients.values() {
            let access = entry.access.borrow();
            if let Some(c) = access.as_ref().filter(|c| {
                c.kind == ClientKind::Session && ProfileId::parse(&c.profile.id) == Some(profile)
            }) {
                rows.push(ControlClientV1 {
                    id: c.client.clone(),
                    name: c.label.clone(),
                    kind: ControlClientKindV1::Session,
                    connected: entry.access.receiver_count() > 1,
                    scopes: scope_labels(&c.scopes),
                    last_used: None,
                });
            }
        }
    }
    fn rows(&self, clients: &Clients, profile: &str) -> Result<Vec<ClientSummary>, Error> {
        let snapshot = self
            .store
            .control_snapshot(profile_id(profile)?)
            .map_err(storage)?;
        let mut rows: Vec<_> = snapshot
            .clients
            .into_iter()
            .filter(|r| {
                clients
                    .get(&r.id)
                    .is_none_or(|e| e.access.borrow().is_some())
            })
            .map(|r| ClientSummary {
                id: r.id,
                kind: kind(r.preset),
                label: r.name,
            })
            .collect();
        rows.extend(clients.values().filter_map(|e| {
            e.access
                .borrow()
                .as_ref()
                .filter(|c| c.kind == ClientKind::Session && c.profile.id == profile)
                .map(summary)
        }));
        Ok(rows)
    }
    fn detach(&self, clients: &mut Clients, id: &str) -> Result<Option<Entry>, Error> {
        if clients.get(id).is_some_and(|entry| {
            entry
                .access
                .borrow()
                .as_ref()
                .is_some_and(|c| c.kind == ClientKind::Session)
        }) {
            return Ok(clients.remove(id));
        }
        if let Some((profile, _, _)) = self
            .store
            .control_active_client(id.into())
            .map_err(storage)?
        {
            self.store
                .control_revoke(profile, id.into(), now_ms())
                .map_err(storage)?;
        }
        Ok(clients.remove(id))
    }
    pub(super) fn browser_access(&self, profile: ProfileId, on: bool) -> Result<(), Error> {
        let _write = self
            .browser_writes
            .lock()
            .expect("command line browser access");
        let senders = {
            let clients = self.lock();
            self.store
                .control_set_cli_browser_access(profile, on)
                .map_err(storage)?;
            let key = profile.to_string();
            clients
                .values()
                .filter(|e| {
                    e.access
                        .borrow()
                        .as_ref()
                        .is_some_and(|c| c.kind == ClientKind::Cli && c.profile.id == key)
                })
                .map(|e| e.access.clone())
                .collect::<Vec<_>>()
        };
        let profile = profile.to_string();
        for access in senders {
            access.send_if_modified(|value| {
                let Some(c) = value
                    .as_mut()
                    .filter(|c| c.kind == ClientKind::Cli && c.profile.id == profile)
                else {
                    return false;
                };
                c.scopes = ScopeSet::command_line(on);
                true
            });
        }
        Ok(())
    }
}

pub(super) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .try_into()
        .unwrap_or(i64::MAX)
}

impl ClientRegistry for Registry {
    fn regular_profile(&self, id: &str) -> Result<Profile, Error> {
        self.profiles
            .borrow()
            .iter()
            .find(|p| p.id == id)
            .map(|p| Profile {
                id: p.id.clone(),
                name: p.name.clone(),
            })
            .ok_or(Error::ProfileClosed)
    }
    fn is_registered(&self, id: &str) -> Result<bool, Error> {
        let clients = self.lock();
        if let Some(entry) = clients.get(id) {
            return Ok(entry.access.borrow().is_some());
        }
        Ok(self
            .store
            .control_active_client(id.into())
            .map_err(storage)?
            .is_some())
    }
    fn list(&self, profile: &str) -> Result<Vec<ClientSummary>, Error> {
        self.regular_profile(profile)?;
        self.rows(&self.lock(), profile)
    }
    fn revoke_from_cli(&self, caller: &str, target: &Id) -> Result<ClientSummary, Error> {
        let mut clients = self.lock();
        let profile = clients
            .get(caller)
            .and_then(|e| {
                e.access
                    .borrow()
                    .as_ref()
                    .filter(|c| c.kind == ClientKind::Cli)
                    .map(|c| c.profile.id.clone())
            })
            .ok_or(Error::Unauthorized)?;
        self.regular_profile(&profile)?;
        let rows = self.rows(&clients, &profile)?;
        let id = target
            .resolve(rows.iter().map(|r| r.id.as_str()))?
            .to_owned();
        let row = rows
            .into_iter()
            .find(|row| row.id == id)
            .ok_or(Error::NotFound)?;
        let entry = self.detach(&mut clients, &id)?;
        drop(clients);
        if let Some(entry) = entry {
            entry.access.send_replace(None);
        }
        Ok(row)
    }
    fn authenticate(&self, digest: &TokenHash) -> Result<Registration, Error> {
        let mut clients = self.lock();
        if let Some(entry) = clients.values().find(|e| e.digest.matches(digest)) {
            let live = entry.access.borrow();
            self.regular_profile(&live.as_ref().ok_or(Error::Unauthorized)?.profile.id)?;
            return Ok(Registration {
                digest: entry.digest.clone(),
                access: entry.access.subscribe(),
            });
        }
        let (profile, row, hash) = self
            .store
            .control_client_for_hash(digest.0)
            .map_err(storage)?
            .ok_or(Error::Unauthorized)?;
        let preset = match row.preset {
            ControlClientPreset::CommandLine => ControlPresetV1::CommandLine,
            ControlClientPreset::Read => ControlPresetV1::Read,
            ControlClientPreset::ReadAndChange => ControlPresetV1::ReadAndChange,
        };
        let browser = if preset == ControlPresetV1::CommandLine {
            self.store
                .control_snapshot(profile)
                .map_err(storage)?
                .cli_browser_access
        } else {
            row.browser_access
        };
        let c = Caller {
            client: row.id.clone(),
            kind: kind(row.preset),
            label: row.name,
            profile: self.regular_profile(&profile.to_string())?,
            scopes: client_scopes(preset, browser, row.ask_start_stop),
            space: None,
            session: None,
            task: None,
            permission_tool: false,
        };
        let (tx, access) = watch::channel(Some(c));
        clients.insert(
            row.id,
            Entry {
                digest: TokenHash(hash),
                access: tx,
            },
        );
        Ok(Registration {
            digest: TokenHash(hash),
            access,
        })
    }
    fn register(&self, mut c: Caller, digest: TokenHash) -> Result<Access, Error> {
        let mut clients = self.lock();
        self.regular_profile(&c.profile.id)?;
        if clients.contains_key(&c.client) {
            return Err(Error::Conflict);
        }
        if c.kind == ClientKind::Session {
            if clients
                .values()
                .filter(|e| {
                    e.access
                        .borrow()
                        .as_ref()
                        .is_some_and(|c| c.kind == ClientKind::Session)
                })
                .count()
                >= 64
            {
                return Err(Error::Busy);
            }
        } else {
            let cli = c.kind == ClientKind::Cli;
            if cli {
                let status = self
                    .store
                    .control_snapshot(profile_id(&c.profile.id)?)
                    .map_err(storage)?;
                c.scopes = ScopeSet::command_line(status.cli_browser_access);
            }
            let preset = if cli {
                ControlClientPreset::CommandLine
            } else if c.scopes.allows(Scope::TasksWrite, None) {
                ControlClientPreset::ReadAndChange
            } else {
                ControlClientPreset::Read
            };
            self.store
                .control_register(
                    profile_id(&c.profile.id)?,
                    ControlClientRecord {
                        id: c.client.clone(),
                        name: c.label.clone(),
                        preset,
                        browser_access: !cli && c.scopes.allows(Scope::PagesRead, None),
                        ask_start_stop: !cli && c.scopes.allows(Scope::AgentsLifecycle, None),
                        last_used: None,
                    },
                    digest.0,
                )
                .map_err(storage)?;
        }
        let profile = profile_id(&c.profile.id)?;
        let id = c.client.clone();
        let (tx, access) = watch::channel(Some(c));
        clients.insert(id, Entry { digest, access: tx });
        drop(clients);
        (self.notify)(profile);
        Ok(access)
    }
    fn update_scopes(&self, id: &str, scopes: ScopeSet) -> Result<(), Error> {
        let access = self
            .lock()
            .get(id)
            .map(|e| e.access.clone())
            .ok_or(Error::Unauthorized)?;
        if access.send_if_modified(|v| {
            if let Some(c) = v.as_mut().filter(|c| c.kind == ClientKind::Session) {
                c.scopes = scopes;
                true
            } else {
                false
            }
        }) {
            Ok(())
        } else {
            Err(Error::Unauthorized)
        }
    }
    fn revoke(&self, id: &str) -> Result<(), Error> {
        let entry = self.detach(&mut self.lock(), id)?;
        if let Some(entry) = entry {
            entry.access.send_replace(None);
        }
        Ok(())
    }
    fn audit(&self, a: Audit<'_>) {
        let profile = self.lock().get(a.client).and_then(|e| {
            e.access
                .borrow()
                .as_ref()
                .and_then(|c| ProfileId::parse(&c.profile.id))
        });
        if let Some(profile) = profile {
            let saved = self.store.control_append_audit(
                profile,
                ControlAuditRecord {
                    at: now_ms(),
                    client: a.client.to_owned(),
                    action: a.action.wire(),
                    class: match a.action.class() {
                        Class::Read => ControlAuditClass::Read,
                        Class::Write => ControlAuditClass::Write,
                        Class::Act => ControlAuditClass::Act,
                    },
                    outcome: match a.outcome {
                        Ok(()) => "ok",
                        Err("Cancelled.") => "cancelled",
                        Err(_) => "refused",
                    },
                    ms: a.ms,
                },
            );
            if saved.is_ok() {
                (self.notify)(profile);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zephium_core::{
        ports::store::Store,
        profiles::ProfileKind,
        session::{PersistedProfile, SessionState},
    };

    #[test]
    fn stopped_store_cannot_keep_a_session_grant_alive() {
        let store = Arc::new(SqliteStore::in_memory().unwrap());
        let registry = Registry::new(store.clone(), |_| {});
        let id = ProfileId::generate().to_string();
        registry.set_profiles(vec![RegularProfile {
            id: id.clone(),
            name: "Regular".into(),
            default: true,
        }]);
        let client = zephium_app::agent_sessions::new_id();
        let digest = TokenHash([9; 32]);
        let access = registry
            .register(
                Caller {
                    client: client.clone(),
                    kind: ClientKind::Session,
                    label: "Session".into(),
                    profile: registry.regular_profile(&id).unwrap(),
                    scopes: ScopeSet::agent_session(None),
                    space: None,
                    task: None,
                    session: Some(client.clone()),
                    permission_tool: false,
                },
                digest.clone(),
            )
            .unwrap();
        let connection = registry.authenticate(&digest).unwrap().access;
        store.shutdown_until(std::time::Instant::now() + std::time::Duration::from_secs(2));
        assert!(store.control_active_client(client.clone()).is_err());
        registry.revoke(&client).unwrap();
        assert!(access.borrow().is_none() && connection.borrow().is_none());
        assert!(registry.authenticate(&digest).is_err());
    }

    #[test]
    fn browser_access_and_revocation_reach_every_authenticated_connection() {
        let profile = ProfileId::generate();
        let store = Arc::new(SqliteStore::in_memory().unwrap());
        store.save_session(SessionState {
            profiles: vec![PersistedProfile {
                id: profile,
                name: "Regular".into(),
                kind: ProfileKind::Default,
            }],
            ..Default::default()
        });
        assert!(store.flush());
        let registry = Registry::new(store, |_| {});
        registry.set_profiles(vec![RegularProfile {
            id: profile.to_string(),
            name: "Regular".into(),
            default: true,
        }]);
        let id = zephium_app::agent_sessions::new_id();
        let digest = TokenHash([7; 32]);
        let access = registry
            .register(
                Caller {
                    client: id.clone(),
                    kind: ClientKind::Cli,
                    label: "Command line".into(),
                    profile: registry.regular_profile(&profile.to_string()).unwrap(),
                    scopes: ScopeSet::command_line(true),
                    space: None,
                    task: None,
                    session: None,
                    permission_tool: false,
                },
                digest.clone(),
            )
            .unwrap();
        let second = registry.authenticate(&digest).unwrap().access;
        assert!(!access
            .borrow()
            .as_ref()
            .unwrap()
            .scopes
            .allows(Scope::PagesRead, None));
        registry.browser_access(profile, true).unwrap();
        assert!(second
            .borrow()
            .as_ref()
            .unwrap()
            .scopes
            .allows(Scope::PagesRead, None));
        let target = serde_json::from_value(serde_json::json!(id)).unwrap();
        assert_eq!(registry.revoke_from_cli(&id, &target).unwrap().id, id);
        assert!(access.borrow().is_none() && second.borrow().is_none());
        assert!(matches!(
            registry.authenticate(&digest),
            Err(Error::Unauthorized)
        ));
        assert!(registry.list(&profile.to_string()).unwrap().is_empty());
    }
}
