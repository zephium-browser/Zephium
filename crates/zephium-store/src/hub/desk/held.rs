use super::delete_set::{confirmation_revision, hash_desk, hash_fetched, hash_rows, FetchedTarget};
use super::*;

pub(super) fn rowid(conn: &Connection, id: WorkEnvironmentId) -> Result<i64, WorkError> {
    conn.query_row(
        "SELECT rowid FROM work_environments WHERE id=?1",
        [id.to_string()],
        |row| row.get(0),
    )
    .optional()
    .map_err(db)?
    .ok_or(WorkError::NotFound)
}

pub(super) struct DeskStatus {
    id: Option<WorkEnvironmentId>,
    space: Option<SpaceId>,
    title: Option<String>,
    reason: Option<HeldDeskReason>,
    verified: bool,
}

impl DeskStatus {
    pub(super) fn held(&self) -> bool {
        self.reason.is_some()
    }
}

pub(super) fn classify(
    conn: &Connection,
    profile: ProfileId,
    key: i64,
    missing: impl FnOnce(SpaceId) -> bool,
    recovery: bool,
) -> Result<DeskStatus, WorkError> {
    let (id, space, body, indexed, created_gen) = conn
        .query_row(
            "SELECT CAST(id AS BLOB),CAST(space_id AS BLOB),
                CASE WHEN length(CAST(body AS BLOB))<=?2 THEN CAST(body AS BLOB) END,
                indexed,created_gen
             FROM work_environments WHERE rowid=?1",
            params![key, MAX_ENVIRONMENT_BODY_BYTES],
            |row| {
                Ok((
                    row.get::<_, Vec<u8>>(0)?,
                    row.get::<_, Vec<u8>>(1)?,
                    row.get::<_, Option<Vec<u8>>>(2)?,
                    row.get::<_, bool>(3)?,
                    row.get::<_, Option<i64>>(4)?,
                ))
            },
        )
        .optional()
        .map_err(db)?
        .ok_or(WorkError::NotFound)?;
    let id = canonical_desk_id(&id);
    let space = std::str::from_utf8(&space)
        .ok()
        .and_then(SpaceId::parse)
        .filter(|id| id.to_string().as_bytes() == space);
    let body = body
        .as_deref()
        .and_then(|body| serde_json::from_slice::<WorkEnvironmentSnapshot>(body).ok());
    let title = body
        .as_ref()
        .filter(|body| body.profile == profile && body.validate().is_ok())
        .map(|body| body.title.clone());
    let mut verified = false;
    let reason = match (id, space, body) {
        (None, _, _) | (_, None, _) => Some(HeldDeskReason::UnreadableIdentity),
        (_, _, None) => Some(HeldDeskReason::UnreadableBody),
        (Some(id), Some(space), Some(body)) => {
            if body.id != id || body.space != space || body.profile != profile {
                Some(HeldDeskReason::OwnershipConflict)
            } else if read_desk(conn, profile, id).is_err() {
                Some(HeldDeskReason::UnreadableView)
            } else if !indexed {
                Some(HeldDeskReason::OwnershipConflict)
            } else {
                verified = true;
                if !missing(space) {
                    None
                } else if recovery || created_gen.is_none() {
                    Some(HeldDeskReason::MissingSpace)
                } else if desk_searches(conn, id)?.1 != 0 || desk_pages(conn, id)?.1 != 0 {
                    Some(HeldDeskReason::UnreadableChildren)
                } else {
                    None
                }
            }
        }
    };
    Ok(DeskStatus {
        id,
        space,
        title,
        reason,
        verified,
    })
}

struct HeldDeleteSet {
    desk: HeldDesk,
    fetched: Vec<FetchedTarget>,
    verified: bool,
}

fn inspect(
    conn: &Connection,
    profile: ProfileId,
    key: i64,
    recovery: bool,
    kept: &HashSet<SpaceId>,
) -> Result<Option<HeldDeleteSet>, WorkError> {
    let status = classify(conn, profile, key, |space| !kept.contains(&space), recovery)?;
    let Some(reason) = status.reason else {
        return Ok(None);
    };
    let (fetched, blobs) = DeleteSet::held_fetched(conn, status.id.filter(|_| status.verified))?;
    let mut hash = Sha256::new();
    hash.update(b"held desk deletion");
    hash.update(profile.to_string());
    hash_rows(
        &mut hash,
        conn,
        "SELECT rowid,view_revision,view FROM work_environments WHERE rowid=?1",
        key,
    )?;
    hash_desk(&mut hash, conn, key, true)?;
    hash_fetched(&mut hash, conn, &fetched, &blobs)?;
    Ok(Some(HeldDeleteSet {
        desk: HeldDesk {
            key,
            id: status.id,
            space: status.space,
            title: status.title,
            reason,
            confirmation: confirmation_revision(hash)?,
        },
        fetched,
        verified: status.verified,
    }))
}

pub(super) fn list(
    conn: &Connection,
    profile: ProfileId,
    after: Option<i64>,
    limit: u16,
    recovery: bool,
    kept: &HashSet<SpaceId>,
) -> Result<DeskReply, WorkError> {
    let keys = conn
        .prepare_cached(
            "SELECT rowid FROM work_environments WHERE (?1 IS NULL OR rowid>?1)
         ORDER BY rowid LIMIT ?2",
        )
        .map_err(db)?
        .query_map(params![after, MAX_DESKS_PER_PROFILE], |row| row.get(0))
        .map_err(db)?
        .collect::<Result<Vec<i64>, _>>()
        .map_err(db)?;
    let mut desks = Vec::new();
    for key in keys {
        if let Some(HeldDeleteSet { desk, .. }) = inspect(conn, profile, key, recovery, kept)? {
            if desks.len() == usize::from(limit) {
                let next = desks.last().map(|desk: &HeldDesk| desk.key);
                return Ok(DeskReply::Held { desks, next });
            }
            desks.push(desk);
        }
    }
    Ok(DeskReply::Held { desks, next: None })
}

fn confirmed(
    conn: &Connection,
    profile: ProfileId,
    key: i64,
    expected: WorkRevision,
    recovery: bool,
    kept: &HashSet<SpaceId>,
) -> Result<HeldDeleteSet, WorkError> {
    let set = inspect(conn, profile, key, recovery, kept)?.ok_or(WorkError::Conflict)?;
    if set.desk.confirmation != expected {
        return Err(WorkError::Conflict);
    }
    Ok(set)
}

pub(super) fn delete(
    conn: &mut Connection,
    profile: ProfileId,
    key: i64,
    expected: WorkRevision,
    recovery: bool,
    kept: &HashSet<SpaceId>,
) -> Result<DeskErasure, WorkError> {
    let tx = conn.transaction().map_err(db)?;
    let HeldDeleteSet {
        desk,
        fetched,
        verified,
    } = confirmed(&tx, profile, key, expected, recovery, kept)?;
    require_idle_references(&tx, key)?;
    if let Some(id) = desk.id {
        remember_held_refs(&tx, id)?;
        tx.execute(
            "INSERT INTO desk_erasure(environment_id,recorded_ms,files_done,works_done) VALUES (?1,?2,0,1)
             ON CONFLICT(environment_id) DO UPDATE SET files_done=0",
            params![id.to_string(), now_ms()?],
        ).map_err(db)?;
        for target in &fetched {
            queue_fetched(&tx, id, target)?;
        }
    }
    tx.execute(
        "INSERT INTO desk_held_cleanup(raw_id,reason) SELECT CAST(id AS BLOB),?2
         FROM work_environments WHERE rowid=?1
         ON CONFLICT(raw_id) DO UPDATE SET reason=excluded.reason",
        params![key, verified],
    )
    .map_err(db)?;
    tx.execute("DELETE FROM work_environments WHERE rowid=?1", [key])
        .map_err(db)?;
    tx.commit().map_err(|_| WorkError::OutcomeUnknown)?;
    Ok(DeskErasure {
        desks: desk.id.into_iter().collect(),
        files_pending: true,
        ..DeskErasure::default()
    })
}

fn require_idle_references(conn: &Connection, key: i64) -> Result<(), WorkError> {
    let mut statement = conn
        .prepare_cached(
            "SELECT w.id,w.revision FROM work_environment_refs r
             JOIN works w ON w.id=r.target
             WHERE r.environment_id=(SELECT id FROM work_environments WHERE rowid=?1)
             AND r.kind='objective'
             UNION SELECT w.id,w.revision FROM desk_agent_commands a JOIN works w ON w.id=a.work_id
             WHERE a.environment_id=(SELECT id FROM work_environments WHERE rowid=?1)
             ORDER BY id LIMIT ?2",
        )
        .map_err(db)?;
    let rows = statement
        .query_map(params![key, MAX_HELD_REF_COUNT + 1], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })
        .map_err(db)?;
    require_idle_desk_works(
        conn,
        rows.enumerate().map(|(index, row)| {
            if index == MAX_HELD_REF_COUNT {
                return Err(WorkError::Capacity);
            }
            let (id, current) = row.map_err(db)?;
            let id = WorkId::parse(&id).ok_or(WorkError::Unavailable)?;
            Ok((id, revision(current)?))
        }),
    )
}

pub(super) fn move_to(
    conn: &mut Connection,
    profile: ProfileId,
    key: i64,
    expected: WorkRevision,
    recovery: bool,
    kept: &HashSet<SpaceId>,
    space: SpaceId,
) -> Result<(), WorkError> {
    let tx = conn.transaction().map_err(db)?;
    let set = confirmed(&tx, profile, key, expected, recovery, kept)?;
    let id = set.desk.id.ok_or(WorkError::Unavailable)?;
    let mut snapshot = super::super::environment_store::read_for_move(&tx, profile, id)?;
    snapshot.space = space;
    tx.execute(
        "DELETE FROM work_environment_selection WHERE environment_id=?1",
        [id.to_string()],
    )
    .map_err(db)?;
    super::super::environment_store::write(&tx, &snapshot, false)?;
    tx.commit().map_err(|_| WorkError::OutcomeUnknown)
}
