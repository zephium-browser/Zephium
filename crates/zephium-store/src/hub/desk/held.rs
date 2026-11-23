use super::delete_set::{confirmation_revision, hash_rows};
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

pub(super) fn inspect(
    conn: &Connection,
    profile: ProfileId,
    key: i64,
    recovery: bool,
    kept: &HashSet<SpaceId>,
) -> Result<Option<HeldDesk>, WorkError> {
    let (id, space, body, view_valid, indexed) = conn
        .query_row(
            "SELECT CAST(id AS BLOB),CAST(space_id AS BLOB),
                CASE WHEN length(CAST(body AS BLOB))<=?2 THEN CAST(body AS BLOB) END,
                json_valid(view),indexed
         FROM work_environments WHERE rowid=?1",
            params![key, MAX_ENVIRONMENT_BODY_BYTES],
            |row| {
                Ok((
                    row.get::<_, Vec<u8>>(0)?,
                    row.get::<_, Vec<u8>>(1)?,
                    row.get::<_, Option<Vec<u8>>>(2)?,
                    row.get::<_, bool>(3)?,
                    row.get::<_, bool>(4)?,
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
        .and_then(|body| std::str::from_utf8(body).ok())
        .and_then(|body| serde_json::from_str::<WorkEnvironmentSnapshot>(body).ok());
    let title = body
        .as_ref()
        .filter(|body| body.profile == profile && body.validate().is_ok())
        .map(|body| body.title.clone());
    let reason = match (id, space, body) {
        (None, _, _) | (_, None, _) => HeldDeskReason::UnreadableIdentity,
        (_, _, None) => HeldDeskReason::UnreadableBody,
        (Some(id), Some(space), Some(body)) => {
            if body.id != id || body.space != space || body.profile != profile {
                HeldDeskReason::OwnershipConflict
            } else if !view_valid || read_desk(conn, profile, id).is_err() {
                HeldDeskReason::UnreadableView
            } else if !indexed {
                HeldDeskReason::OwnershipConflict
            } else if recovery && !kept.contains(&space) {
                HeldDeskReason::MissingSpace
            } else {
                return Ok(None);
            }
        }
    };
    let mut hash = Sha256::new();
    hash.update(b"held desk deletion");
    hash.update(profile.to_string());
    hash_rows(
        &mut hash,
        conn,
        "SELECT rowid,id,space_id,revision,body,created_ms,created_gen,confirmation_gen,incarnation
         FROM work_environments WHERE rowid=?1",
        key,
    )?;
    Ok(Some(HeldDesk {
        key,
        id,
        space,
        title,
        reason,
        confirmation: confirmation_revision(hash)?,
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
        if let Some(desk) = inspect(conn, profile, key, recovery, kept)? {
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
) -> Result<HeldDesk, WorkError> {
    let desk = inspect(conn, profile, key, recovery, kept)?.ok_or(WorkError::Conflict)?;
    if desk.confirmation != expected {
        return Err(WorkError::Conflict);
    }
    Ok(desk)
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
    let desk = confirmed(&tx, profile, key, expected, recovery, kept)?;
    if let Some(id) = desk.id {
        remember_held_refs(&tx, id)?;
        tx.execute(
            "INSERT INTO desk_erasure(environment_id,recorded_ms,files_done,works_done) VALUES (?1,?2,0,1)
             ON CONFLICT(environment_id) DO UPDATE SET files_done=0",
            params![id.to_string(), now_ms()?],
        ).map_err(db)?;
    }
    tx.execute(
        "INSERT INTO desk_held_cleanup(raw_id,reason) SELECT CAST(id AS BLOB),?2
         FROM work_environments WHERE rowid=?1
         ON CONFLICT(raw_id) DO UPDATE SET reason=excluded.reason",
        params![key, (desk.reason == HeldDeskReason::MissingSpace)],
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
    let desk = confirmed(&tx, profile, key, expected, recovery, kept)?;
    let id = desk.id.ok_or(WorkError::Unavailable)?;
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
