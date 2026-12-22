use super::*;
use serde::{de::DeserializeOwned, Serialize};
use zephium_store::{ProductEdit, RecordRows, RecordTable::*};

/// The worker is the sole writer. Keep the last committed rows for rollback
/// and avoid serializing any history during ordinary canvas edits.
pub(super) struct Cache {
    pub value: Records,
    committed: RecordRows,
    dirty: bool,
}
impl std::ops::Deref for Cache {
    type Target = Records;
    fn deref(&self) -> &Records {
        &self.value
    }
}
impl std::ops::DerefMut for Cache {
    fn deref_mut(&mut self) -> &mut Records {
        self.dirty = true;
        &mut self.value
    }
}
impl Cache {
    pub(super) fn load(profile: ProfileId, committed: RecordRows) -> Result<Self, Error> {
        let value = Records::restore(profile, &committed)?;
        Ok(Self {
            value,
            committed,
            dirty: false,
        })
    }
    pub(super) fn save(&self, tx: &ProductEdit<'_>) -> Result<Option<RecordRows>, Error> {
        if !self.dirty {
            return Ok(None);
        }
        let next = self.value.rows()?;
        tx.update_records(&self.committed, &next)?;
        Ok(Some(next))
    }
    pub(super) fn finish<T>(
        &mut self,
        result: Result<(T, Option<RecordRows>), Error>,
    ) -> Result<T, Error> {
        let dirty = std::mem::take(&mut self.dirty);
        match result {
            Ok((value, rows)) => {
                if let Some(rows) = rows {
                    self.committed = rows;
                }
                Ok(value)
            }
            Err(error) => {
                if dirty {
                    self.value = Records::restore(self.value.profile, &self.committed)?;
                }
                Err(error)
            }
        }
    }
}

fn encode(value: impl Serialize) -> Result<String, Error> {
    serde_json::to_string(&value).map_err(|_| Error::Invalid)
}
fn decode<T: DeserializeOwned>(body: &str) -> Result<T, Error> {
    serde_json::from_str(body).map_err(|_| Error::Invalid)
}
#[derive(serde::Deserialize)]
struct SavedSession(
    outside::Session,
    zephium_agents::Provider,
    Vec<String>,
    #[serde(default)] Option<ResourceId>,
);
#[derive(serde::Deserialize)]
struct SavedTask(
    i64,
    Option<Check>,
    i64,
    #[serde(default)] Option<watching::Watching>,
);

impl Records {
    fn rows(&self) -> Result<RecordRows, Error> {
        let mut rows = RecordRows::new();
        for (&id, s) in &self.sessions {
            rows.insert(
                (OutsideRuns, id, 0),
                encode((s.session, &s.provider, &s.steps, s.client))?,
            );
            for (i, item) in s.results.iter().enumerate() {
                rows.insert((AgentResults, id, i as u64), encode(item)?);
            }
            for (&seq, (item, _)) in &s.log {
                rows.insert((AgentLog, id, seq), encode(item)?);
            }
        }
        for (&id, t) in &self.tasks {
            rows.insert(
                (TaskDetails, id, 0),
                encode((t.order, &t.check, t.accepted_ms))?,
            );
            if let Some(w) = &t.watching {
                rows.insert((Watches, id, 0), encode(w)?);
            }
            for (i, e) in t.evidence.iter().enumerate() {
                rows.insert((TaskEvidence, id, i as u64), encode(e)?);
            }
        }
        for (&id, p) in &self.proposals {
            rows.insert((Proposals, id, 0), encode(p)?);
        }
        for (&id, p) in &self.pages {
            rows.insert((KnowledgeDetails, id, 0), encode(p)?);
        }
        for (&id, owner) in &self.outside_owners {
            rows.insert((ProductOwners, id, 0), encode(owner)?);
        }
        for (&id, r) in &self.workflow_changes {
            rows.insert((WorkflowRevisions, id, 0), encode(r)?);
        }
        for (i, s) in self.skills.iter().enumerate() {
            rows.insert((Skills, 0.into(), i as u64), encode(s)?);
        }
        for (i, r) in self.knowledge_changes.iter().enumerate() {
            rows.insert((KnowledgeRevisions, 0.into(), i as u64), encode(r)?);
        }
        Ok(rows)
    }

    fn restore(profile: ProfileId, rows: &RecordRows) -> Result<Self, Error> {
        use zephium_agents::bounds::ITEMS;
        let mut records = Self::new(profile);
        for (&(table, id, n), body) in rows {
            match table {
                AgentResults | AgentLog | TaskEvidence => {}
                Skills if id == 0.into() && n == records.skills.len() as u64 && n < 32 => {}
                KnowledgeRevisions
                    if id == 0.into() && n == records.knowledge_changes.len() as u64 => {}
                Skills | KnowledgeRevisions => return Err(Error::Invalid),
                _ if n != 0 => return Err(Error::Invalid),
                _ => {}
            }
            match table {
                OutsideRuns => {
                    let SavedSession(session, provider, steps, client) = decode(body)?;
                    if session.scope.profile != profile
                        || session.run != id
                        || steps.len() > ITEMS
                        || records.sessions.len() >= 512
                    {
                        return Err(Error::Invalid);
                    }
                    records.sessions.insert(
                        id,
                        outside::SessionRecord {
                            session,
                            provider,
                            client,
                            steps,
                            results: vec![],
                            log: Default::default(),
                            log_bytes: 0,
                        },
                    );
                }
                AgentResults => {
                    let r = records.sessions.get_mut(&id).ok_or(Error::Invalid)?;
                    if r.results.len() >= ITEMS || n != r.results.len() as u64 {
                        return Err(Error::Invalid);
                    }
                    r.results.push(decode(body)?);
                }
                AgentLog => {
                    let item: zephium_agents::Item = decode(body)?;
                    if item.seq != n
                        || !records
                            .sessions
                            .get_mut(&id)
                            .ok_or(Error::Invalid)?
                            .record(item)
                    {
                        return Err(Error::Invalid);
                    }
                }
                TaskDetails => {
                    let SavedTask(order, check, accepted_ms, watching) = decode(body)?;
                    if watching.as_ref().is_some_and(|w| !w.valid(profile, id)) {
                        return Err(Error::Invalid);
                    }
                    if check.as_ref().is_some_and(|c| c.task != id) {
                        return Err(Error::Invalid);
                    }
                    records.tasks.insert(
                        id,
                        super::TaskDetails {
                            order,
                            check,
                            accepted_ms,
                            watching,
                            evidence: vec![],
                        },
                    );
                }
                Watches => {
                    let row: watching::Watching = decode(body)?;
                    let task = records.tasks.get_mut(&id).ok_or(Error::Invalid)?;
                    if n != 0 || !row.valid(profile, id) || task.watching.replace(row).is_some() {
                        return Err(Error::Invalid);
                    }
                }
                TaskEvidence => {
                    let e: Evidence = decode(body)?;
                    let history = &mut records.tasks.get_mut(&id).ok_or(Error::Invalid)?.evidence;
                    if e.check.task != id || n != history.len() as u64 || n >= 100 {
                        return Err(Error::Invalid);
                    }
                    history.push(e);
                }
                Proposals => {
                    let p: Pending = decode(body)?;
                    if p.id != id || p.scope.profile != profile || records.proposals.len() >= 256 {
                        return Err(Error::Invalid);
                    }
                    records.proposals.insert(id, p);
                }
                KnowledgeDetails => {
                    records.pages.insert(id, decode(body)?);
                }
                ProductOwners => {
                    records.outside_owners.insert(id, decode(body)?);
                }
                WorkflowRevisions => {
                    records.workflow_changes.insert(id, decode(body)?);
                }
                Skills => records.skills.push(decode(body)?),
                KnowledgeRevisions => records.knowledge_changes.push(decode(body)?),
            }
        }
        Ok(records)
    }
}
