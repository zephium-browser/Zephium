use super::*;
use std::collections::BTreeMap;

const MAX_ROWS: usize = 100_000;
const MAX_BYTES: usize = 64 << 20;
pub type RecordRows = BTreeMap<(RecordTable, ResourceId, u64), String>;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RecordTable {
    OutsideRuns,
    AgentResults,
    TaskDetails,
    Watches,
    TaskEvidence,
    Proposals,
    KnowledgeDetails,
    Skills,
    ProductOwners,
    KnowledgeRevisions,
    WorkflowRevisions,
}

impl RecordTable {
    const ALL: [(Self, &'static str); 11] = [
        (Self::OutsideRuns, "outside_runs"),
        (Self::AgentResults, "agent_results"),
        (Self::TaskDetails, "task_details"),
        (Self::Watches, "watches"),
        (Self::TaskEvidence, "task_evidence"),
        (Self::Proposals, "proposals"),
        (Self::KnowledgeDetails, "knowledge_details"),
        (Self::Skills, "skills"),
        (Self::ProductOwners, "product_owners"),
        (Self::KnowledgeRevisions, "knowledge_revisions"),
        (Self::WorkflowRevisions, "workflow_revisions"),
    ];
}

pub struct ProductEdit<'a> {
    pub(super) tx: &'a Transaction<'a>,
    pub(super) media: &'a crate::MediaStore,
    pub(super) profile: ProfileId,
    pub(super) by: std::cell::Cell<Author>,
}

impl ProductEdit<'_> {
    /// Who does what is edited from here on.
    pub fn set_by(&self, by: Author) {
        self.by.set(by);
    }
}

impl ProductStore {
    pub fn read_records(&self, profile: ProfileId) -> std::result::Result<RecordRows, Error> {
        if self.profile != profile {
            return Err(Error::Missing);
        }
        let mut rows = RecordRows::new();
        let mut bytes = 0;
        for (table, name) in RecordTable::ALL {
            let mut query = self
                .db
                .prepare(&format!("SELECT id,ordinal,body FROM {name}"))
                .map_err(error)?;
            let mut cursor = query.query([]).map_err(error)?;
            while let Some(row) = cursor.next().map_err(error)? {
                let key = (
                    table,
                    parse(row.get(0).map_err(error)?).map_err(error)?,
                    row.get(1).map_err(error)?,
                );
                let body: &str = row
                    .get_ref(2)
                    .map_err(error)?
                    .as_str()
                    .map_err(|_| Error::Invalid)?;
                bytes += body.len();
                if bytes > MAX_BYTES || rows.len() >= MAX_ROWS {
                    return Err(Error::Capacity);
                }
                if rows.insert(key, body.to_owned()).is_some() {
                    return Err(Error::Invalid);
                }
            }
        }
        Ok(rows)
    }

    #[cfg(feature = "measure")]
    pub fn take_write_timing(&mut self) -> Option<super::WriteTiming> {
        self.write_timing.take()
    }

    pub fn edit_with_records<T>(
        &mut self,
        work: impl FnOnce(ProductEdit<'_>) -> std::result::Result<T, Error>,
    ) -> std::result::Result<T, Error> {
        self.with_records(false, work)
    }

    /// Acquire the writer before reading revisions. SQLite can refuse a read
    /// transaction's upgrade immediately, even with a busy timeout.
    pub fn with_records<T>(
        &mut self,
        writing: bool,
        work: impl FnOnce(ProductEdit<'_>) -> std::result::Result<T, Error>,
    ) -> std::result::Result<T, Error> {
        use rusqlite::TransactionBehavior::{Deferred, Immediate};
        #[cfg(feature = "measure")]
        let begin = (writing && self._lock.is_some()).then(std::time::Instant::now);
        let tx = self
            .db
            .transaction_with_behavior(if writing { Immediate } else { Deferred })
            .map_err(error)?;
        let result = work(ProductEdit {
            tx: &tx,
            media: &self.media,
            profile: self.profile,
            by: Default::default(),
        })?;
        #[cfg(feature = "measure")]
        let committing = begin.map(|_| std::time::Instant::now());
        tx.commit().map_err(error)?;
        #[cfg(feature = "measure")]
        if let Some((begin, committing)) = begin.zip(committing) {
            self.write_timing = Some(super::WriteTiming {
                begin,
                committing,
                committed: std::time::Instant::now(),
            });
        }
        Ok(result)
    }
}

impl ProductEdit<'_> {
    /// The worker resolves the selected card and its revision. Read its
    /// immutable blob off the writer thread, verifying the contents on use.
    pub fn picture(
        &self,
        digest: String,
        limit: usize,
    ) -> impl FnOnce() -> Option<Vec<u8>> + Send + use<> {
        let media = self.media.clone();
        let profile = self.profile;
        move || {
            use sha2::{Digest, Sha256};
            let bytes = media.read(profile, &digest, limit.min(5 << 20))?;
            (format!("{:x}", Sha256::digest(&bytes)) == digest).then_some(bytes)
        }
    }

    /// The transcript stays out of the profile snapshot. Read an indexed page
    /// inside the same transaction that checked the session's owning card.
    pub fn agent_items(
        &self,
        run: ResourceId,
        before: Option<u64>,
        limit: usize,
    ) -> Result<Vec<(u64, String)>, Error> {
        let mut query = self.tx.prepare_cached(
            "SELECT ordinal,json_remove(body,'$.detail','$.settled') FROM agent_log WHERE id=?1 AND ordinal<?2 ORDER BY ordinal DESC LIMIT ?3"
        ).map_err(error)?;
        let mut rows = query
            .query(params![
                run.to_string(),
                before.unwrap_or(u64::MAX).min(i64::MAX as u64),
                limit.min(50)
            ])
            .map_err(error)?;
        let mut items = Vec::new();
        while let Some(row) = rows.next().map_err(error)? {
            let text = row
                .get_ref(1)
                .map_err(error)?
                .as_str()
                .map_err(|_| Error::Invalid)?;
            if text.len() > 65536 {
                return Err(Error::Invalid);
            }
            items.push((row.get(0).map_err(error)?, text.to_owned()));
        }
        items.reverse();
        Ok(items)
    }

    /// Only fetch the large fields on explicit inspection of a single entry.
    pub fn agent_entry(&self, run: ResourceId, seq: u64) -> Result<String, Error> {
        self.tx
            .prepare_cached("SELECT body FROM agent_log WHERE id=?1 AND ordinal=?2")
            .map_err(error)?
            .query_row(params![run.to_string(), seq], |r| r.get(0))
            .map_err(error)
    }

    pub fn settle_agent_turn(&self, run: ResourceId, seq: u64, details: &str) -> Result<(), Error> {
        if details.len() > 1 << 20 {
            return Err(Error::Capacity);
        }
        let changed=self.tx.prepare_cached("UPDATE agent_log SET body=json_set(body,'$.settled',json(?3)) WHERE id=?1 AND ordinal=?2").map_err(error)?
        .execute(params![run.to_string(),seq,details]).map_err(error)?;
        if changed != 1 {
            return Err(Error::Invalid);
        }
        Ok(())
    }

    pub fn save_agent_item(&self, run: ResourceId, seq: u64, body: &str) -> Result<(), Error> {
        if seq > MAX_ROWS as u64 || body.len() > 1 << 20 {
            return Err(Error::Capacity);
        }
        self.tx
            .prepare_cached(
                "INSERT INTO agent_log VALUES (?1,?2,?3)
            ON CONFLICT(id,ordinal) DO UPDATE SET body=CASE WHEN json_type(agent_log.body,'$.settled') IS NULL
              THEN excluded.body ELSE json_set(excluded.body,'$.settled',json_extract(agent_log.body,'$.settled')) END",
            )
            .map_err(error)?
            .execute(params![run.to_string(), seq, body])
            .map_err(error)?;
        Ok(())
    }

    pub fn update_records(
        &self,
        before: &RecordRows,
        after: &RecordRows,
    ) -> std::result::Result<(), Error> {
        if after.len() > MAX_ROWS || after.values().map(String::len).sum::<usize>() > MAX_BYTES {
            return Err(Error::Capacity);
        }
        for (table, name) in RecordTable::ALL {
            let mut delete = self
                .tx
                .prepare_cached(&format!("DELETE FROM {name} WHERE id=?1 AND ordinal=?2"))
                .map_err(error)?;
            for key in before
                .keys()
                .filter(|key| key.0 == table && !after.contains_key(key))
            {
                if table == RecordTable::OutsideRuns {
                    self.tx
                        .execute("DELETE FROM agent_log WHERE id=?1", [key.1.to_string()])
                        .map_err(error)?;
                }
                delete
                    .execute(params![key.1.to_string(), key.2])
                    .map_err(error)?;
            }
            let mut save=self.tx.prepare_cached(&format!("INSERT INTO {name} VALUES (?1,?2,?3) ON CONFLICT(id,ordinal) DO UPDATE SET body=excluded.body")).map_err(error)?;
            for (key, body) in after.iter().filter(|(k, _)| k.0 == table) {
                if before.get(key) != Some(body) {
                    save.execute(params![key.1.to_string(), key.2, body])
                        .map_err(error)?;
                }
            }
        }
        Ok(())
    }
}
