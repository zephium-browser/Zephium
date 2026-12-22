//! Who is connected right now. Only digests of keys and the outcomes of
//! commands live here, never a key or what a command said.
use crate::{auth::TokenHash, catalog::Name, ports::*, wire::Error};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Mutex, MutexGuard, PoisonError},
};
use tokio::sync::watch;

struct Row {
    digest: TokenHash,
    sender: watch::Sender<Option<Caller>>,
}
type AuditRow = (String, Name, Option<&'static str>);
#[derive(Default)]
pub struct Registry {
    profiles: Mutex<HashMap<String, Profile>>,
    rows: Mutex<HashMap<String, Row>>,
    audit: Mutex<VecDeque<AuditRow>>,
}
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}
impl Registry {
    pub fn add_profile(&self, profile: Profile) {
        lock(&self.profiles).insert(profile.id.clone(), profile);
    }
    pub fn profile(&self, id: &str) -> Result<Profile, Error> {
        lock(&self.profiles)
            .get(id)
            .cloned()
            .ok_or(Error::ProfileClosed)
    }
    pub fn contains(&self, id: &str) -> bool {
        lock(&self.rows).contains_key(id)
    }
    /// Live connections in this profile, with the sessions Zephium started.
    pub fn list(&self, profile: &str) -> Vec<Caller> {
        lock(&self.rows)
            .values()
            .filter_map(|r| r.sender.borrow().clone())
            .filter(|c| c.profile.id == profile)
            .collect()
    }
    pub fn known(&self, id: &str) -> Option<(Caller, TokenHash)> {
        let rows = lock(&self.rows);
        let row = rows.get(id)?;
        let caller = row.sender.borrow().clone()?;
        Some((caller, row.digest.clone()))
    }
    pub fn authenticate(&self, digest: &TokenHash) -> Result<Registration, Error> {
        lock(&self.rows)
            .values()
            .find(|r| r.digest.matches(digest))
            .map(|r| Registration {
                digest: r.digest.clone(),
                access: r.sender.subscribe(),
            })
            .ok_or(Error::Unauthorized)
    }
    /// At most 64 connected programs in a profile, and 64 sessions in all.
    pub fn register(&self, c: Caller, digest: TokenHash) -> Result<Access, Error> {
        self.profile(&c.profile.id)?;
        let mut rows = lock(&self.rows);
        if rows.contains_key(&c.client) {
            return Err(Error::Conflict);
        }
        let session = c.kind == ClientKind::Session;
        let count = rows
            .values()
            .filter(|r| {
                r.sender.borrow().as_ref().is_some_and(|v| {
                    session == (v.kind == ClientKind::Session)
                        && (session || v.profile.id == c.profile.id)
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
    /// Whoever is connected with it hears of the change.
    pub fn let_work(&self, id: &str, work: bool) {
        if let Some(row) = lock(&self.rows).get(id) {
            row.sender.send_modify(|caller| {
                if let Some(caller) = caller {
                    caller.work = work;
                }
            });
        }
    }
    /// Everything that still holds this access loses it before this returns.
    pub fn revoke(&self, id: &str) {
        if let Some(row) = lock(&self.rows).remove(id) {
            row.sender.send_replace(None);
        }
    }
    pub fn audit(&self, entry: Audit<'_>) {
        let mut audit = lock(&self.audit);
        if audit.len() == 10_000 {
            audit.pop_front();
        }
        audit.push_back((entry.client.into(), entry.action, entry.outcome.err()));
    }
    #[cfg(any(test, feature = "test-support"))]
    pub fn recent(&self) -> Vec<AuditRow> {
        lock(&self.audit).iter().cloned().collect()
    }
}
