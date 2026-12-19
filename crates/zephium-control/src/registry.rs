//! Profile-lifetime registrations. Only token digests and bounded audit outcomes live here.
use crate::{
    auth::TokenHash,
    catalog::{
        types::{ClientSummary, Id, Profile},
        Name,
    },
    ports::*,
    wire::Error,
    ScopeSet,
};
use std::{
    collections::{HashMap, VecDeque},
    sync::Mutex,
};
use tokio::sync::watch;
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
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(profile.id.clone(), profile);
    }
    pub fn recent(&self) -> Vec<AuditRow> {
        self.audit
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .cloned()
            .collect()
    }
}
impl ClientRegistry for MemoryRegistry {
    fn regular_profile(&self, id: &str) -> Result<Profile, Error> {
        self.profiles
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(id)
            .cloned()
            .ok_or(Error::ProfileClosed)
    }
    fn is_registered(&self, id: &str) -> Result<bool, Error> {
        Ok(self
            .rows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .contains_key(id))
    }
    fn list(&self, profile: &str) -> Result<Vec<ClientSummary>, Error> {
        self.regular_profile(profile)?;
        Ok(self
            .rows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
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
        let mut rows = self
            .rows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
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
        let rows = self
            .rows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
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
        let mut rows = self
            .rows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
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
        let rows = self
            .rows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let row = rows.get(id).ok_or(Error::Unauthorized)?;
        row.sender.send_modify(|c| {
            if let Some(c) = c {
                c.scopes = scopes
            }
        });
        Ok(())
    }
    fn revoke(&self, id: &str) -> Result<(), Error> {
        if let Some(row) = self
            .rows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(id)
        {
            row.sender.send_replace(None);
        }
        Ok(())
    }
    fn audit(&self, entry: Audit<'_>) {
        let mut audit = self
            .audit
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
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
