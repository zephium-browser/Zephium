use super::*;
use std::collections::BTreeMap;

const MAX_ROWS: usize = 100_000;
const MAX_BYTES: usize = 64 << 20;
pub type RecordRows = BTreeMap<(RecordTable, ResourceId, u64), String>;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RecordTable {
    OutsideRuns,
    AgentResults,
    AgentLog,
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
    const ALL: [(Self, &'static str); 12] = [
        (Self::OutsideRuns, "outside_runs"),
        (Self::AgentResults, "agent_results"),
        (Self::AgentLog, "agent_log"),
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
        let tx = self
            .db
            .transaction_with_behavior(if writing { Immediate } else { Deferred })
            .map_err(error)?;
        let result = work(ProductEdit {
            tx: &tx,
            media: &self.media,
            profile: self.profile,
        })?;
        tx.commit().map_err(error)?;
        Ok(result)
    }
}

impl ProductEdit<'_> {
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
