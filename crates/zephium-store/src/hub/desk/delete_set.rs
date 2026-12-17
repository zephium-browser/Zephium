use super::*;
use std::collections::HashMap;
use zephium_core::resources::{MediaOrigin, ResourceContent, ResourceDraft, MAX_RESOURCES};

pub(super) struct DeleteSet {
    pub(super) works: Vec<(WorkId, WorkRevision)>,
    pub(super) guarded_works: BTreeSet<(WorkId, WorkRevision)>,
    pub(super) fetched: Vec<FetchedTarget>,
    pub(super) blobs: BTreeSet<String>,
    pub(super) unknown_desks: bool,
}

pub(super) struct FetchedTarget {
    pub(super) id: String,
    pub(super) fingerprint: [u8; 32],
    pub(super) ownership: FetchedOwnership,
    pub(super) shared: bool,
    pub(super) unlink_blob: bool,
}

impl FetchedTarget {
    pub(super) fn may_erase(&self) -> bool {
        !self.shared && !matches!(self.ownership, FetchedOwnership::Other)
    }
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
        let works = if unknown_desks {
            Vec::new()
        } else {
            conn.prepare_cached(
                "SELECT w.id,w.revision FROM works w WHERE EXISTS(
                    SELECT 1 FROM work_environment_refs r WHERE r.kind='objective' AND r.target=w.id
                    AND r.environment_id IN (SELECT value FROM json_each(?1))
                    UNION ALL SELECT 1 FROM desk_agent_commands a WHERE a.work_id=w.id
                    AND a.environment_id IN (SELECT value FROM json_each(?1)))
                 AND NOT EXISTS(
                    SELECT 1 FROM work_environment_refs r WHERE r.kind='objective' AND r.target=w.id
                    AND r.environment_id NOT IN (SELECT value FROM json_each(?1))
                    UNION ALL SELECT 1 FROM desk_agent_commands a WHERE a.work_id=w.id
                    AND a.environment_id NOT IN (SELECT value FROM json_each(?1))) ORDER BY w.id",
            )
            .map_err(db)?
            .query_map([&keys], |r| Ok((r.get::<_, String>(0)?, r.get(1)?)))
            .map_err(db)?
            .map(|row| {
                let (id, current) = row.map_err(db)?;
                Ok((
                    WorkId::parse(&id).ok_or(WorkError::Unavailable)?,
                    revision(current)?,
                ))
            })
            .collect::<Result<Vec<_>, WorkError>>()?
        };
        let mut guarded_works: BTreeSet<_> = works.iter().copied().collect();
        let mut own = conn
            .prepare_cached(
                "SELECT w.id,w.revision FROM works w JOIN desk_agent_commands a ON a.work_id=w.id
             WHERE a.environment_id IN (SELECT value FROM json_each(?1))",
            )
            .map_err(db)?;
        for row in own
            .query_map([&keys], |row| Ok((row.get::<_, String>(0)?, row.get(1)?)))
            .map_err(db)?
        {
            let (id, current) = row.map_err(db)?;
            guarded_works.insert((
                WorkId::parse(&id).ok_or(WorkError::Unavailable)?,
                revision(current)?,
            ));
        }
        let (fetched, blobs) = fetched_targets(conn, &keys)?;
        Ok(Self {
            works,
            guarded_works,
            fetched,
            blobs,
            unknown_desks,
        })
    }

    pub(super) fn held_fetched(
        conn: &Connection,
        desk: Option<WorkEnvironmentId>,
    ) -> Result<(Vec<FetchedTarget>, BTreeSet<String>), WorkError> {
        match desk {
            Some(id) => fetched_targets(conn, &id_list(&[id])?),
            None => Ok((Vec::new(), BTreeSet::new())),
        }
    }

    pub(super) fn confirmation(
        &self,
        conn: &Connection,
        desk: WorkEnvironmentId,
        media: &ConfirmedRecordMedia,
    ) -> Result<WorkRevision, WorkError> {
        let mut hash = Sha256::new();
        hash.update(b"desk deletion");
        hash.update(desk.to_string());
        let key = super::held::rowid(conn, desk)?;
        hash_desk(&mut hash, conn, key, false)?;
        for (work, _) in &self.works {
            let key = work.to_string();
            for query in WORK_ROWS {
                hash_rows(&mut hash, conn, query, &key)?;
            }
        }
        hash_fetched(&mut hash, conn, &self.fetched, &self.blobs)?;
        for (work, fingerprints) in media {
            hash.update(b"record media");
            hash.update(work.to_string());
            for fingerprint in fingerprints {
                hash.update(fingerprint);
            }
        }
        confirmation_revision(hash)
    }
}

const DESK_CHILD_ROWS: &[&str] = &[
    "SELECT id,home_desk FROM agent_sessions WHERE home_desk=(SELECT id FROM work_environments WHERE rowid=?1) ORDER BY id",
    "SELECT * FROM agent_links WHERE desk=(SELECT id FROM work_environments WHERE rowid=?1) ORDER BY id",
    "SELECT * FROM automations WHERE desk=(SELECT id FROM work_environments WHERE rowid=?1) ORDER BY id",
    "SELECT * FROM automation_runs WHERE automation IN (SELECT id FROM automations WHERE desk=(SELECT id FROM work_environments WHERE rowid=?1)) ORDER BY automation,id",
    "SELECT * FROM automation_versions WHERE automation IN (SELECT id FROM automations WHERE desk=(SELECT id FROM work_environments WHERE rowid=?1)) ORDER BY automation,version",
    "SELECT * FROM work_environment_selection WHERE environment_id=(SELECT id FROM work_environments WHERE rowid=?1) ORDER BY space_id",
    "SELECT * FROM work_environment_checkpoints WHERE environment_id=(SELECT id FROM work_environments WHERE rowid=?1) ORDER BY expected_revision",
    "SELECT * FROM work_environment_refs WHERE environment_id=(SELECT id FROM work_environments WHERE rowid=?1) ORDER BY kind,target",
    "SELECT * FROM desk_agent_commands WHERE environment_id=(SELECT id FROM work_environments WHERE rowid=?1) ORDER BY command_id",
    "SELECT * FROM desk_agent_starts WHERE environment_id=(SELECT id FROM work_environments WHERE rowid=?1) ORDER BY command_id",
    "SELECT * FROM desk_searches WHERE environment_id=(SELECT id FROM work_environments WHERE rowid=?1) ORDER BY id",
    "SELECT id,search_id,parent_id,row_slot,row_entry,url,title,host,opened_ms,agent_origin,pinned,scroll FROM desk_pages WHERE environment_id=(SELECT id FROM work_environments WHERE rowid=?1) ORDER BY id",
    "SELECT * FROM desk_threads WHERE desk=(SELECT id FROM work_environments WHERE rowid=?1) ORDER BY id",
    "SELECT * FROM desk_moments WHERE desk=(SELECT id FROM work_environments WHERE rowid=?1) ORDER BY id",
    "SELECT moment,host,kind FROM moment_contacts WHERE moment IN (SELECT id FROM desk_moments WHERE desk=(SELECT id FROM work_environments WHERE rowid=?1)) ORDER BY moment,host,kind",
    "SELECT page,name,captured,length(bytes) FROM page_frames WHERE page IN (SELECT id FROM desk_pages WHERE environment_id=(SELECT id FROM work_environments WHERE rowid=?1)) ORDER BY page",
];

const HELD_PICTURES: &str =
    "SELECT name,node,mime,bytes,version FROM desk_pictures WHERE environment_id=(SELECT id FROM work_environments WHERE rowid=?1) ORDER BY name";

const WORK_ROWS: &[&str] = &[
    "SELECT * FROM works WHERE id=?1",
    "SELECT * FROM work_plans WHERE work_id=?1 ORDER BY revision",
    "SELECT * FROM work_plan_nodes WHERE work_id=?1 ORDER BY plan_revision,node_id",
    "SELECT * FROM work_questions WHERE work_id=?1 ORDER BY question_id",
    "SELECT * FROM work_events WHERE work_id=?1 ORDER BY revision",
    "SELECT * FROM work_executions WHERE work_id=?1 ORDER BY execution_id",
    "SELECT * FROM work_commands WHERE work_id=?1 ORDER BY command_id",
    "SELECT * FROM desk_agent_starts WHERE work_id=?1 ORDER BY command_id",
    "SELECT * FROM work_human_waits WHERE work_id=?1 ORDER BY execution_id,step_id",
    "SELECT * FROM work_context_consent WHERE work=?1 ORDER BY source",
    "SELECT id,work FROM work_memories WHERE work=?1 ORDER BY id",
];

const FETCHED_ROWS: &[&str] = &[
    "SELECT * FROM user_resources WHERE id=?1",
    "SELECT * FROM user_resource_receipts WHERE resource_id=?1 AND retained=1 ORDER BY request_id",
    "SELECT environment_id,resource_id FROM desk_fetched_cleanup WHERE resource_id=?1",
];

pub(super) fn hash_desk(
    hash: &mut Sha256,
    conn: &Connection,
    key: i64,
    held: bool,
) -> Result<(), WorkError> {
    hash_rows(
        hash,
        conn,
        "SELECT id,space_id,revision,body,created_ms,created_gen,confirmation_gen,incarnation
         FROM work_environments WHERE rowid=?1",
        key,
    )?;
    for query in DESK_CHILD_ROWS {
        hash_rows(hash, conn, query, key)?;
    }
    if held {
        hash_rows(hash, conn, HELD_PICTURES, key)?;
    }
    Ok(())
}

pub(super) fn fetched_fingerprint(conn: &Connection, id: &str) -> Result<[u8; 32], WorkError> {
    let mut hash = Sha256::new();
    // The cleanup row links the target to an erasure and is itself cascaded.
    // It does not change the identity or content of the target.
    for query in &FETCHED_ROWS[..2] {
        hash_rows(&mut hash, conn, query, id)?;
    }
    Ok(hash.finalize().into())
}

pub(super) fn hash_fetched(
    hash: &mut Sha256,
    conn: &Connection,
    targets: &[FetchedTarget],
    blobs: &BTreeSet<String>,
) -> Result<(), WorkError> {
    for digest in blobs {
        hash.update(b"exclusive blob");
        hash.update(digest);
    }
    for target in targets {
        hash.update(b"fetched resource");
        hash.update(target.fingerprint);
        hash.update([u8::from(target.shared), u8::from(target.may_erase())]);
        hash_rows(hash, conn, FETCHED_ROWS[2], &target.id)?;
    }
    Ok(())
}

fn fetched_targets(
    conn: &Connection,
    keys: &str,
) -> Result<(Vec<FetchedTarget>, BTreeSet<String>), WorkError> {
    let mut statement = conn.prepare_cached(
        "SELECT DISTINCT r.target, EXISTS(
            SELECT 1 FROM work_environment_refs other JOIN work_environments e ON e.id=other.environment_id
            WHERE other.kind='resource' AND other.target=r.target AND e.indexed=1
            AND other.environment_id NOT IN (SELECT value FROM json_each(?1)))
         FROM work_environment_refs r JOIN work_environments own ON own.id=r.environment_id
         JOIN user_resources u ON u.id=r.target
         WHERE r.kind='resource' AND own.indexed=1 AND r.environment_id IN (SELECT value FROM json_each(?1))
           AND u.kind='media'
           AND CASE WHEN json_valid(u.body) THEN json_extract(u.body,'$.content.asset.origin.kind')='fetched' ELSE 1 END
         ORDER BY r.target",
    ).map_err(db)?;
    let mut rows = statement
        .query_map([keys], |row| Ok((row.get::<_, String>(0)?, row.get(1)?)))
        .map_err(db)?
        .peekable();
    if rows.peek().is_none() {
        return Ok((Vec::new(), BTreeSet::new()));
    }
    let inventory = ResourceInventory::load(conn)?;
    let mut targets = Vec::new();
    for row in rows {
        let (id, shared) = row.map_err(db)?;
        targets.push(FetchedTarget {
            fingerprint: fetched_fingerprint(conn, &id)?,
            ownership: inventory.ownership(&id),
            shared,
            unlink_blob: false,
            id,
        });
    }
    let mut removed = HashMap::new();
    for target in targets.iter().filter(|target| target.may_erase()) {
        if let Some(digest) = inventory.fetched.get(&target.id) {
            *removed.entry(digest).or_insert(0_usize) += 1;
        }
    }
    let blobs: BTreeSet<_> = removed
        .into_iter()
        .filter(|(digest, count)| inventory.digests.get(*digest) == Some(count))
        .map(|(digest, _)| digest.clone())
        .collect();
    for target in targets.iter_mut().filter(|target| target.may_erase()) {
        target.unlink_blob = inventory
            .fetched
            .get(&target.id)
            .is_some_and(|digest| blobs.contains(digest));
    }
    Ok((targets, blobs))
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
    media: &ConfirmedRecordMedia,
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
    pub(super) fn blob_holders(&mut self, digest: &str) -> Result<&mut usize, WorkError> {
        self.digests
            .get_mut(digest)
            .filter(|holders| **holders > 0)
            .ok_or(WorkError::Unavailable)
    }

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
                if kind != Some("media") {
                    result.uncertain = true;
                    continue;
                }
                let digest = asset.digest.to_ascii_lowercase();
                *result.digests.entry(digest.clone()).or_default() += 1;
                if !pinned && matches!(asset.origin, MediaOrigin::Fetched { .. }) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_foreign_key_onto_a_deleted_table_has_a_delete_set_projection() {
        let mut conn = Connection::open_in_memory().unwrap();
        crate::migrations::apply(&mut conn, crate::migrations::PROFILE).unwrap();
        let projected: BTreeSet<_> = DESK_CHILD_ROWS
            .iter()
            .chain(WORK_ROWS)
            .chain(FETCHED_ROWS)
            .copied()
            .chain([HELD_PICTURES])
            .map(|sql| {
                sql.split_once(" FROM ")
                    .unwrap()
                    .1
                    .split_whitespace()
                    .next()
                    .unwrap()
            })
            .collect();
        let deleted: BTreeSet<_> = projected
            .iter()
            .copied()
            .filter(|table| !matches!(*table, "work_memories" | "agent_sessions"))
            .chain(["work_environments"])
            .collect();
        let actual: BTreeSet<_> = conn
            .prepare(
                r#"SELECT f."table",s.name,f."from",f."to",f.on_delete
               FROM sqlite_schema s JOIN pragma_foreign_key_list(s.name) f WHERE s.type='table'"#,
            )
            .unwrap()
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            })
            .unwrap()
            .map(Result::unwrap)
            .filter(|(parent, _, _, _, _)| deleted.contains(parent.as_str()))
            .collect();
        let expected = [
            ("work_environments", "desk_threads", "desk", "id", "CASCADE"),
            ("desk_threads", "desk_moments", "desk", "desk", "CASCADE"),
            ("desk_threads", "desk_moments", "thread", "id", "CASCADE"),
            ("desk_moments", "desk_moments", "source", "id", "SET NULL"),
            ("desk_moments", "moment_contacts", "moment", "id", "CASCADE"),
            ("desk_searches", "desk_moments", "search", "id", "CASCADE"),
            ("works", "desk_moments", "work", "id", "CASCADE"),
            ("desk_pages", "page_frames", "page", "id", "CASCADE"),
            (
                "work_environments",
                "agent_sessions",
                "home_desk",
                "id",
                "SET NULL",
            ),
            ("work_environments", "agent_links", "desk", "id", "CASCADE"),
            ("work_environments", "automations", "desk", "id", "CASCADE"),
            (
                "automations",
                "automation_runs",
                "automation",
                "id",
                "CASCADE",
            ),
            (
                "automations",
                "automation_versions",
                "automation",
                "id",
                "CASCADE",
            ),
            (
                "work_environments",
                "work_environment_selection",
                "environment_id",
                "id",
                "CASCADE",
            ),
            (
                "work_environments",
                "work_environment_checkpoints",
                "environment_id",
                "id",
                "CASCADE",
            ),
            (
                "work_environments",
                "work_environment_refs",
                "environment_id",
                "id",
                "CASCADE",
            ),
            (
                "work_environments",
                "desk_searches",
                "environment_id",
                "id",
                "CASCADE",
            ),
            (
                "work_environments",
                "desk_pages",
                "environment_id",
                "id",
                "CASCADE",
            ),
            (
                "work_environments",
                "desk_pictures",
                "environment_id",
                "id",
                "CASCADE",
            ),
            (
                "desk_searches",
                "desk_pages",
                "environment_id",
                "environment_id",
                "NO ACTION",
            ),
            (
                "desk_searches",
                "desk_pages",
                "search_id",
                "id",
                "NO ACTION",
            ),
            (
                "desk_pages",
                "desk_pages",
                "environment_id",
                "environment_id",
                "NO ACTION",
            ),
            ("desk_pages", "desk_pages", "parent_id", "id", "NO ACTION"),
            (
                "work_environments",
                "desk_agent_commands",
                "environment_id",
                "id",
                "CASCADE",
            ),
            ("works", "desk_agent_commands", "work_id", "id", "SET NULL"),
            ("works", "work_plans", "work_id", "id", "CASCADE"),
            ("works", "work_questions", "work_id", "id", "CASCADE"),
            ("works", "work_events", "work_id", "id", "CASCADE"),
            ("works", "work_executions", "work_id", "id", "CASCADE"),
            ("works", "work_commands", "work_id", "id", "CASCADE"),
            ("works", "desk_agent_starts", "work_id", "id", "CASCADE"),
            ("works", "work_human_waits", "work_id", "id", "CASCADE"),
            ("works", "work_memories", "work", "id", "SET NULL"),
            ("works", "work_context_consent", "work", "id", "CASCADE"),
            ("work_plans", "works", "id", "work_id", "NO ACTION"),
            (
                "work_plans",
                "works",
                "current_plan",
                "revision",
                "NO ACTION",
            ),
            (
                "work_plans",
                "work_plan_nodes",
                "work_id",
                "work_id",
                "CASCADE",
            ),
            (
                "work_plans",
                "work_plan_nodes",
                "plan_revision",
                "revision",
                "CASCADE",
            ),
            (
                "work_plans",
                "work_executions",
                "work_id",
                "work_id",
                "NO ACTION",
            ),
            (
                "work_plans",
                "work_executions",
                "plan_revision",
                "revision",
                "NO ACTION",
            ),
            (
                "user_resources",
                "user_resource_receipts",
                "resource_id",
                "id",
                "NO ACTION",
            ),
            (
                "user_resources",
                "desk_fetched_cleanup",
                "resource_id",
                "id",
                "CASCADE",
            ),
        ]
        .map(|(parent, child, from, to, action)| {
            assert!(projected.contains(child), "missing projection for {child}");
            (
                parent.to_owned(),
                child.to_owned(),
                from.to_owned(),
                to.to_owned(),
                action.to_owned(),
            )
        })
        .into_iter()
        .collect();
        assert_eq!(actual, expected);
    }
}
