use super::*;
use std::collections::HashMap;
use zephium_core::resources::{MediaOrigin, ResourceContent, ResourceDraft, MAX_RESOURCES};

pub(super) struct DeleteSet {
    pub(super) works: Vec<(WorkId, WorkRevision)>,
    pub(super) resources: Vec<(String, String)>,
    blobs: BTreeSet<String>,
    pub(super) deferred_resources: Vec<String>,
    pub(super) unknown_desks: bool,
}

impl DeleteSet {
    pub(super) fn load(conn: &Connection, desks: &[WorkEnvironmentId]) -> Result<Self, WorkError> {
        let keys = id_list(desks)?;
        let unknown_desks = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM work_environments WHERE indexed=0
                 AND id NOT IN (SELECT value FROM json_each(?1)))",
                [&keys],
                |row| row.get(0),
            )
            .map_err(db)?;
        let mut result = Self {
            works: Vec::new(),
            resources: Vec::new(),
            blobs: BTreeSet::new(),
            deferred_resources: Vec::new(),
            unknown_desks,
        };
        if unknown_desks {
            return Ok(result);
        }

        let mut targets = conn
            .prepare_cached(
                "SELECT DISTINCT r.kind,r.target
             FROM work_environment_refs r
             WHERE r.kind IN ('objective','resource')
               AND r.environment_id IN (SELECT value FROM json_each(?1))
               AND NOT EXISTS (
                 SELECT 1 FROM work_environment_refs o WHERE o.kind=r.kind AND o.target=r.target
                   AND o.environment_id NOT IN (SELECT value FROM json_each(?1)))
             ORDER BY r.kind,r.target",
            )
            .map_err(db)?;
        let mut rows = targets.query([&keys]).map_err(db)?;
        let mut resource_targets = Vec::new();
        while let Some(row) = rows.next().map_err(db)? {
            let kind = row.get::<_, String>(0).map_err(db)?;
            let target = row.get::<_, String>(1).map_err(db)?;
            if kind == "objective" {
                let work = WorkId::parse(&target).ok_or(WorkError::Unavailable)?;
                let current = conn
                    .query_row("SELECT revision FROM works WHERE id=?1", [&target], |row| {
                        row.get(0)
                    })
                    .optional()
                    .map_err(db)?;
                if let Some(current) = current {
                    result.works.push((work, revision(current)?));
                }
            } else {
                resource_targets.push(target);
            }
        }
        if !resource_targets.is_empty() {
            let inventory = ResourceInventory::load(conn)?;
            for target in resource_targets {
                match inventory.ownership(&target) {
                    FetchedOwnership::Exclusive(digest) => result.resources.push((target, digest)),
                    FetchedOwnership::Uncertain => result.deferred_resources.push(target),
                    FetchedOwnership::Other => {}
                }
            }
            let mut removed = HashMap::new();
            for (_, digest) in &result.resources {
                *removed.entry(digest).or_insert(0_usize) += 1;
            }
            result
                .blobs
                .extend(removed.into_iter().filter_map(|(digest, count)| {
                    (inventory.digests.get(digest) == Some(&count)).then_some(digest.clone())
                }));
        }
        Ok(result)
    }

    pub(super) fn confirmation(
        &self,
        conn: &Connection,
        desk: WorkEnvironmentId,
        media: &[[u8; 32]],
    ) -> Result<WorkRevision, WorkError> {
        let mut hash = Sha256::new();
        hash.update(b"desk deletion");
        hash.update(desk.to_string());
        let key = desk.to_string();
        for query in [
            "SELECT id,space_id,revision,body,created_ms,created_gen,confirmation_gen,incarnation FROM work_environments WHERE id=?1",
            "SELECT * FROM desk_searches WHERE environment_id=?1 ORDER BY id",
            "SELECT id,search_id,parent_id,row_slot,row_entry,url,title,host,opened_ms FROM desk_pages WHERE environment_id=?1 ORDER BY id",
        ] {
            hash_rows(&mut hash, conn, query, &key)?;
        }
        for (work, _) in &self.works {
            let key = work.to_string();
            for query in [
                "SELECT * FROM works WHERE id=?1",
                "SELECT * FROM work_plans WHERE work_id=?1 ORDER BY revision",
                "SELECT * FROM work_plan_nodes WHERE work_id=?1 ORDER BY plan_revision,node_id",
                "SELECT * FROM work_questions WHERE work_id=?1 ORDER BY question_id",
                "SELECT * FROM work_events WHERE work_id=?1 ORDER BY revision",
                "SELECT * FROM work_executions WHERE work_id=?1 ORDER BY execution_id",
                "SELECT * FROM work_commands WHERE work_id=?1 ORDER BY command_id",
                "SELECT * FROM work_context_consent WHERE work=?1 ORDER BY source",
            ] {
                hash_rows(&mut hash, conn, query, &key)?;
            }
        }
        for digest in &self.blobs {
            hash.update(b"exclusive blob");
            hash.update(digest);
        }
        for (resource, digest) in &self.resources {
            hash.update(digest);
            hash_rows(
                &mut hash,
                conn,
                "SELECT * FROM user_resources WHERE id=?1",
                resource,
            )?;
            hash_rows(
                &mut hash,
                conn,
                "SELECT * FROM user_resource_receipts WHERE resource_id=?1 ORDER BY request_id",
                resource,
            )?;
        }
        for fingerprint in media {
            hash.update(b"record media");
            hash.update(fingerprint);
        }
        confirmation_revision(hash)
    }
}

pub(super) fn confirmation_revision(hash: Sha256) -> Result<WorkRevision, WorkError> {
    const RANGE: u64 = 1 << 62;
    let mut prefix = [0; 8];
    prefix.copy_from_slice(&hash.finalize()[..8]);
    WorkRevision::new(RANGE + (u64::from_be_bytes(prefix) % RANGE)).ok_or(WorkError::Unavailable)
}

pub(super) fn hash_rows(
    hash: &mut Sha256,
    conn: &Connection,
    sql: &str,
    key: impl rusqlite::ToSql,
) -> Result<(), WorkError> {
    use rusqlite::types::ValueRef;
    hash.update(sql.as_bytes());
    let mut statement = conn.prepare_cached(sql).map_err(db)?;
    let columns = statement.column_count();
    let mut rows = statement.query([key]).map_err(db)?;
    while let Some(row) = rows.next().map_err(db)? {
        hash.update([1]);
        for column in 0..columns {
            match row.get_ref(column).map_err(db)? {
                ValueRef::Null => hash.update([0]),
                ValueRef::Integer(value) => {
                    hash.update([1]);
                    hash.update(value.to_be_bytes());
                }
                ValueRef::Real(value) => {
                    hash.update([2]);
                    hash.update(value.to_bits().to_be_bytes());
                }
                ValueRef::Text(bytes) | ValueRef::Blob(bytes) => {
                    hash.update([3]);
                    hash.update((bytes.len() as u64).to_be_bytes());
                    hash.update(bytes);
                }
            }
        }
    }
    hash.update([0]);
    Ok(())
}

pub(super) fn delete_confirmation(
    conn: &Connection,
    desk: WorkEnvironmentId,
    media: &[[u8; 32]],
) -> Result<WorkRevision, WorkError> {
    DeleteSet::load(conn, &[desk])?.confirmation(conn, desk, media)
}

pub(super) enum FetchedOwnership {
    Exclusive(String),
    Uncertain,
    Other,
}

#[derive(Default)]
pub(super) struct ResourceInventory {
    fetched: HashMap<String, String>,
    related: HashSet<String>,
    uncertain_media: HashSet<String>,
    digests: HashMap<String, usize>,
    uncertain: bool,
}

impl ResourceInventory {
    pub(super) fn load(conn: &Connection) -> Result<Self, WorkError> {
        let mut result = Self::default();
        let mut statement = conn
            .prepare_cached(
                "SELECT id,kind,pinned,CASE WHEN length(CAST(body AS BLOB))<=?1 THEN body END
             FROM user_resources LIMIT ?2",
            )
            .map_err(db)?;
        let mut rows = statement
            .query(params![
                super::super::super::resources::MAX_RESOURCE_BODY_BYTES,
                MAX_RESOURCES + 1
            ])
            .map_err(db)?;
        let mut count = 0;
        while let Some(row) = rows.next().map_err(db)? {
            count += 1;
            if count > MAX_RESOURCES {
                return Err(WorkError::Unavailable);
            }
            let id = row
                .get_ref(0)
                .map_err(db)?
                .as_str()
                .ok()
                .filter(|id| zephium_core::resources::valid_id(id));
            let kind = row.get_ref(1).map_err(db)?.as_str().ok();
            let pinned = row.get::<_, bool>(2).ok();
            let draft = row
                .get_ref(3)
                .map_err(db)?
                .as_str()
                .ok()
                .and_then(|body| crate::bounded_json::from_str::<ResourceDraft>(body).ok())
                .filter(ResourceDraft::validate);
            let (Some(id), Some(draft), Some(pinned)) = (id, draft, pinned) else {
                result.uncertain = true;
                if let Some(id) = id.filter(|_| kind == Some("media")) {
                    result.uncertain_media.insert(id.to_owned());
                }
                continue;
            };
            if draft.pinned != pinned {
                result.uncertain = true;
                if kind == Some("media") {
                    result.uncertain_media.insert(id.to_owned());
                }
                continue;
            }
            for related in draft.related {
                if related != id {
                    result.related.insert(related);
                }
            }
            if let ResourceContent::Media { asset } = draft.content {
                let digest = asset.digest.to_ascii_lowercase();
                *result.digests.entry(digest.clone()).or_default() += 1;
                if kind == Some("media")
                    && !pinned
                    && matches!(asset.origin, MediaOrigin::Fetched { .. })
                {
                    result.fetched.insert(id.to_owned(), digest);
                }
            } else if kind == Some("media") {
                result.uncertain = true;
                result.uncertain_media.insert(id.to_owned());
            }
        }
        Ok(result)
    }

    pub(super) fn ownership(&self, target: &str) -> FetchedOwnership {
        if self.related.contains(target) {
            return FetchedOwnership::Other;
        }
        match self.fetched.get(target) {
            Some(digest) if !self.uncertain => FetchedOwnership::Exclusive(digest.clone()),
            Some(_) => FetchedOwnership::Uncertain,
            None if self.uncertain_media.contains(target) => FetchedOwnership::Uncertain,
            None => FetchedOwnership::Other,
        }
    }
}
