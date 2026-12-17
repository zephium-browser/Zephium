//! Atomic environment edits and retained replay receipts on the profile actor.
use super::{db, read as read_objective};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use sha2::{Digest, Sha256};
const MAX_ENVIRONMENT_VIEW_BYTES: usize = 65_536;
const MAX_ENVIRONMENT_COMMANDS: usize = 8_192;
const MAX_ENVIRONMENT_CHECKPOINTS: usize = 64;

use zephium_core::{
    ids::ProfileId,
    work::{artifact::WorkArtifactDataV1, desk::MAX_DESKS_PER_PROFILE, environment::*, *},
};

pub(in crate::hub) fn read(
    tx: &Connection,
    profile: ProfileId,
    id: WorkEnvironmentId,
) -> Result<WorkEnvironmentSnapshot, WorkError> {
    read_bound(tx, profile, id, false)
}

pub(super) fn read_for_move(
    conn: &Connection,
    profile: ProfileId,
    id: WorkEnvironmentId,
) -> Result<WorkEnvironmentSnapshot, WorkError> {
    read_bound(conn, profile, id, true)
}

fn read_bound(
    tx: &Connection,
    profile: ProfileId,
    id: WorkEnvironmentId,
    moving: bool,
) -> Result<WorkEnvironmentSnapshot, WorkError> {
    let (body, view, space, revision, view_revision): (
        Option<String>,
        Option<String>,
        String,
        i64,
        i64,
    ) = tx
        .query_row(
            "SELECT CASE WHEN length(CAST(body AS BLOB))<=?2 THEN body END,
                    CASE WHEN length(CAST(view AS BLOB))<=?3 THEN view END,
                    space_id,revision,view_revision FROM work_environments WHERE id=?1",
            params![
                id.to_string(),
                MAX_ENVIRONMENT_BODY_BYTES,
                MAX_ENVIRONMENT_VIEW_BYTES
            ],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()
        .map_err(db)?
        .ok_or(WorkError::NotFound)?;
    let body = body.ok_or(WorkError::Capacity)?;
    let view = view.ok_or(WorkError::Capacity)?;
    let mut snapshot: WorkEnvironmentSnapshot =
        serde_json::from_str(&body).map_err(|_| WorkError::Unavailable)?;
    snapshot.view = serde_json::from_str(&view).map_err(|_| WorkError::Unavailable)?;
    snapshot.normalize_focus();
    snapshot.validate()?;
    if snapshot.id != id
        || snapshot.profile != profile
        || (!moving && snapshot.space.to_string() != space)
        || snapshot.revision.get() as i64 != revision
        || snapshot.view.revision.get() as i64 != view_revision
    {
        return Err(WorkError::Unavailable);
    }
    Ok(snapshot)
}

pub(super) fn write(
    tx: &Transaction<'_>,
    snapshot: &WorkEnvironmentSnapshot,
    creating: bool,
) -> Result<(), WorkError> {
    snapshot.validate()?;
    let view = serde_json::to_string(&snapshot.view).map_err(|_| WorkError::Invalid)?;
    let mut semantic = snapshot.clone();
    semantic.view = WorkEnvironmentView::default();
    let body = serde_json::to_string(&semantic).map_err(|_| WorkError::Invalid)?;
    if body.len() > MAX_ENVIRONMENT_BODY_BYTES || view.len() > MAX_ENVIRONMENT_VIEW_BYTES {
        return Err(WorkError::Capacity);
    }
    if creating {
        let count: usize = tx
            .query_row("SELECT count(*) FROM work_environments", [], |r| r.get(0))
            .map_err(db)?;
        if count >= MAX_DESKS_PER_PROFILE {
            return Err(WorkError::Capacity);
        }
    }
    let id = snapshot.id.to_string();
    let space = snapshot.space.to_string();
    let revision = snapshot.revision.get() as i64;
    let view_revision = snapshot.view.revision.get() as i64;
    let changed = if creating {
        let now = super::desk_store::now_ms()?;
        tx.execute(
            "INSERT INTO work_environments(id,space_id,revision,view_revision,body,view,created_ms,opened_ms,incarnation) VALUES (?1,?2,?3,?4,?5,?6,?7,?7,?8)",
            params![id, space, revision, view_revision, body, view, now, WorkEnvironmentId::generate().to_string()],
        )
    } else {
        super::desk_store::reserve_desk_revision(tx, snapshot.id, revision, 0)?;
        tx.execute(
            "UPDATE work_environments SET space_id=?2,revision=?3,view_revision=?4,body=?5,view=?6,indexed=1 WHERE id=?1",
            params![id, space, revision, view_revision, body, view],
        )
    }
    .map_err(db)?;
    if changed != 1 {
        return Err(WorkError::Conflict);
    }
    tx.execute(
        "UPDATE desk_agent_starts SET state='cancelled'
         WHERE environment_id=?1 AND state='pending' AND (space_id<>?2 OR ?3)",
        params![id, space, snapshot.lifecycle != WorkLifecycle::Active],
    )
    .map_err(db)?;
    super::desk_store::index_refs(tx, snapshot)
}

fn validate_reference(
    tx: &Transaction<'_>,
    profile: ProfileId,
    environment: WorkEnvironmentId,
    reference: &WorkEnvironmentReference,
    note_available: bool,
) -> Result<(), WorkError> {
    match reference {
        WorkEnvironmentReference::Resource { resource } => {
            // A note is a file outside this store; the application actor
            // attests it. Any other resource must be live here.
            let exists: bool = tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM user_resources WHERE id=?1 AND trashed=0)",
                    [resource.to_string()],
                    |r| r.get(0),
                )
                .map_err(db)?;
            if !exists && !note_available {
                return Err(WorkError::NotFound);
            }
        }
        WorkEnvironmentReference::Objective { objective } => {
            read_objective(tx, profile, *objective)?;
            // One desk owns an objective, so deleting a desk is never ambiguous.
            if super::desk_store::held_elsewhere(tx, *objective, environment)? {
                return Err(WorkError::Conflict);
            }
        }
        WorkEnvironmentReference::Search { search } => {
            if !super::desk_store::search_on_desk(tx, environment, *search)? {
                return Err(WorkError::NotFound);
            }
        }
        WorkEnvironmentReference::Session { .. }
        | WorkEnvironmentReference::DeskPage { .. }
        | WorkEnvironmentReference::DeskResource { .. } => {
            return Err(WorkError::Invalid);
        }
        WorkEnvironmentReference::Artifact {
            objective,
            execution,
            artifact,
        } => {
            super::runtime_store::validate_artifact_reference(
                tx, profile, *objective, *execution, *artifact,
            )?;
        }
        WorkEnvironmentReference::Subject {
            objective,
            execution,
            artifact,
            index,
        } => {
            let value = super::runtime_store::read_artifact(
                tx, profile, *objective, *execution, *artifact,
            )?;
            let subjects = match &value.data {
                WorkArtifactDataV1::ComparisonMatrix { subjects, .. }
                | WorkArtifactDataV1::Findings { subjects, .. }
                | WorkArtifactDataV1::EvidenceCollection { subjects, .. } => subjects.len(),
                _ => 0,
            };
            if usize::from(*index) >= subjects {
                return Err(WorkError::NotFound);
            }
        }
        WorkEnvironmentReference::Finding {
            objective,
            execution,
            artifact,
            index,
        } => {
            let value = super::runtime_store::read_artifact(
                tx, profile, *objective, *execution, *artifact,
            )?;
            let items = match &value.data {
                WorkArtifactDataV1::Findings { items, .. } => items.len(),
                _ => 0,
            };
            if usize::from(*index) >= items {
                return Err(WorkError::NotFound);
            }
        }
        WorkEnvironmentReference::Source {
            objective,
            execution,
            artifact,
            index,
        } => {
            let value = super::runtime_store::read_artifact(
                tx, profile, *objective, *execution, *artifact,
            )?;
            let entries = match &value.data {
                WorkArtifactDataV1::EvidenceCollection { entries, .. } => entries.len(),
                _ => 0,
            };
            if usize::from(*index) >= entries {
                return Err(WorkError::NotFound);
            }
        }
        // Native tab ownership is validated by the application actor. The Store
        // retains only the ID; it neither opens a URL nor constructs a context.
        WorkEnvironmentReference::Browser { .. } => {}
        // Admitted by the application before placement; the run re-checks it.
        WorkEnvironmentReference::Folder { .. } => {}
        // Validated as a public URL on the edit; nothing to look up.
        WorkEnvironmentReference::Link { .. } => {}
    }
    Ok(())
}

pub(super) fn apply(
    tx: &Transaction<'_>,
    profile: ProfileId,
    call: WorkEnvironmentCall,
    space_available: bool,
    browser_available: bool,
    note_available: bool,
) -> Result<(WorkEnvironmentReply, bool), WorkError> {
    call.validate()?;
    match call {
        WorkEnvironmentCall::ComposerRead { .. } | WorkEnvironmentCall::ComposerSave { .. } => {
            Err(WorkError::Invalid)
        }
        WorkEnvironmentCall::Checkpoint { id, expected, view } => {
            checkpoint(tx, profile, id, expected, view)
        }
        WorkEnvironmentCall::Open { id } => {
            let snapshot = read(tx, profile, id)?;
            if snapshot.lifecycle != WorkLifecycle::Active {
                return Err(WorkError::Conflict);
            }
            select(tx, &snapshot)?;
            super::desk_store::opened(tx, id)?;
            Ok((
                WorkEnvironmentReply::Snapshot {
                    snapshot: Box::new(snapshot),
                },
                true,
            ))
        }
        WorkEnvironmentCall::Read { id } => Ok((
            WorkEnvironmentReply::Snapshot {
                snapshot: Box::new(read(tx, profile, id)?),
            },
            false,
        )),
        WorkEnvironmentCall::ReadSelected { .. } => Err(WorkError::Invalid),
        WorkEnvironmentCall::FindObjective { space, objective } => {
            if !space_available {
                return Err(WorkError::NotFound);
            }
            let mut query = tx
                .prepare_cached(
                    "SELECT e.id FROM work_environment_refs r JOIN work_environments e
                 ON e.id=r.environment_id WHERE r.kind='objective' AND r.target=?1
                 AND e.space_id=?2 AND e.indexed=1 ORDER BY e.opened_ms DESC,e.id DESC",
                )
                .map_err(db)?;
            let mut rows = query
                .query(params![objective.to_string(), space.to_string()])
                .map_err(db)?;
            for _ in 0..MAX_DESKS_PER_PROFILE {
                let Some(row) = rows.next().map_err(db)? else {
                    break;
                };
                let id = WorkEnvironmentId::parse(&row.get::<_, String>(0).map_err(db)?)
                    .ok_or(WorkError::Unavailable)?;
                let snapshot = read(tx, profile, id)?;
                if snapshot.lifecycle == WorkLifecycle::Active
                    && snapshot.space == space
                    && snapshot.elements.iter().any(|element| matches!(
                        element.reference,
                        WorkEnvironmentReference::Objective { objective: work } if work == objective
                    ))
                {
                    return Ok((WorkEnvironmentReply::Snapshot { snapshot: Box::new(snapshot) }, false));
                }
            }
            Err(WorkError::NotFound)
        }
        WorkEnvironmentCall::List {
            space,
            after,
            limit,
        } => {
            if !space_available {
                return Err(WorkError::NotFound);
            }
            // Most recently opened first. The cursor is the last desk of the
            // previous page; a desk opened meanwhile moves ahead of it.
            let cursor: Option<(i64, String)> = match after {
                None => None,
                Some(after) => Some(
                    tx.query_row(
                        "SELECT opened_ms,id FROM work_environments WHERE id=?1 AND space_id=?2",
                        params![after.to_string(), space.to_string()],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()
                    .map_err(db)?
                    .ok_or(WorkError::Conflict)?,
                ),
            };
            let mut query = tx.prepare("SELECT CAST(id AS BLOB) FROM work_environments WHERE space_id=?1 AND (?2 IS NULL OR opened_ms<?2 OR (opened_ms=?2 AND id<?3)) ORDER BY opened_ms DESC,id DESC LIMIT ?4").map_err(db)?;
            let mut ids = query
                .query(params![
                    space.to_string(),
                    cursor.as_ref().map(|c| c.0),
                    cursor.as_ref().map(|c| &c.1),
                    MAX_DESKS_PER_PROFILE,
                ])
                .map_err(db)?;
            let mut works = vec![];
            let mut next = None;
            let mut held = 0_u16;
            while let Some(row) = ids.next().map_err(db)? {
                let summary = row
                    .get_ref(0)
                    .ok()
                    .and_then(|v| v.as_blob().ok())
                    .and_then(super::desk_store::canonical_desk_id)
                    .and_then(|id| read(tx, profile, id).ok())
                    .and_then(|snapshot| summary(tx, snapshot).ok());
                let Some(summary) = summary else {
                    held = held.saturating_add(1);
                    continue;
                };
                if works.len() == usize::from(limit) {
                    next = works.last().map(|work: &WorkEnvironmentSummary| work.id);
                    break;
                }
                works.push(summary);
            }
            let selected = tx.query_row(
                "SELECT CAST(environment_id AS BLOB) FROM work_environment_selection WHERE space_id=?1",
                [space.to_string()],
                |r| r.get::<_, Vec<u8>>(0),
            ).optional().map_err(db)?;
            let selected = selected.and_then(|raw| {
                let selected = super::desk_store::canonical_desk_id(&raw)
                    .and_then(|id| read(tx, profile, id).ok())
                    .filter(|snapshot| {
                        snapshot.space == space && snapshot.lifecycle == WorkLifecycle::Active
                    })
                    .map(|snapshot| snapshot.id);
                if selected.is_none() {
                    held = held.saturating_add(1);
                }
                selected
            });
            Ok((
                WorkEnvironmentReply::Page {
                    works,
                    next,
                    selected,
                    held,
                },
                false,
            ))
        }
        WorkEnvironmentCall::Command { command, intent } => command_apply(
            tx,
            profile,
            command,
            intent,
            space_available,
            browser_available,
            note_available,
        ),
    }
}

/// A work as its list shows it: what its runs asked and were called, and when it was last worked in.
pub(super) fn summary(
    tx: &Connection,
    snapshot: WorkEnvironmentSnapshot,
) -> Result<WorkEnvironmentSummary, WorkError> {
    let (mut asked, mut unreadable) = super::desk_store::asked(tx, snapshot.id)?;
    unreadable = unreadable.saturating_add(super::desk_store::desk_pages(tx, snapshot.id)?.1);
    let mut first = asked.iter().map(|(at, _)| *at).min();
    let mut name = None;
    let mut touched = 0_i64;
    let mut runs = tx
        .prepare_cached(
            "SELECT body,approved_unix_ms FROM work_executions WHERE work_id=?1 ORDER BY approved_unix_ms",
        )
        .map_err(db)?;
    let mut objective = tx
        .prepare_cached("SELECT objective, updated_unix_ms FROM works WHERE id=?1")
        .map_err(db)?;
    let mut seen = std::collections::HashSet::new();
    for element in &snapshot.elements {
        let WorkEnvironmentReference::Objective { objective: work } = &element.reference else {
            continue;
        };
        if !seen.insert(*work) {
            continue;
        }
        let id = work.to_string();
        let Ok(Some((text, updated))) = objective
            .query_row([&id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
            .optional()
        else {
            unreadable = unreadable.saturating_add(1);
            continue;
        };
        touched = touched.max(updated);
        type Run = (Option<String>, Option<String>, Option<String>, i64);
        let rows = runs
            .query_map([&id], |row| {
                let approved = row.get(1)?;
                let body = row.get_ref(0)?.as_str()?;
                let body: serde_json::Value = crate::bounded_json::from_str(body)
                    .map_err(|_| rusqlite::Error::InvalidQuery)?;
                let text = |path| {
                    body.pointer(path)
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_owned)
                };
                let reply = body
                    .get("artifacts")
                    .and_then(serde_json::Value::as_array)
                    .into_iter()
                    .flatten()
                    .find(|artifact| {
                        matches!(
                            artifact
                                .pointer("/data/kind")
                                .and_then(serde_json::Value::as_str),
                            Some("reply" | "answer")
                        )
                    })
                    .and_then(|artifact| artifact.get("title"))
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned);
                Ok((text("/spec/request"), text("/title"), reply, approved))
            })
            .map_err(db)?
            .filter_map(|row: rusqlite::Result<Run>| match row {
                Ok(run) => Some(run),
                Err(_) => {
                    unreadable = unreadable.saturating_add(1);
                    None
                }
            })
            .collect::<Vec<_>>();
        if rows.is_empty() {
            asked.push((updated, text.clone()));
            if first.is_none_or(|at| updated < at) {
                first = Some(updated);
                name = None;
            }
        }
        for (index, (request, title, reply, approved)) in rows.into_iter().enumerate() {
            touched = touched.max(approved);
            let request = request.filter(|request| !request.trim().is_empty());
            asked.push((
                approved,
                request.unwrap_or_else(|| {
                    if index == 0 {
                        text.clone()
                    } else {
                        String::new()
                    }
                }),
            ));
            if first.is_none_or(|at| approved < at) {
                first = Some(approved);
                name = title
                    .as_deref()
                    .and_then(request_line)
                    .or_else(|| reply.as_deref().and_then(request_line));
            }
        }
    }
    asked.sort_by_key(|(at, _)| *at);
    let mut requests: Vec<String> = vec![];
    for (_, text) in &asked {
        push_request(&mut requests, text);
    }
    let (opened, searches, pages, pictures) = super::desk_store::counts(tx, snapshot.id)?;
    let kept = !snapshot.title.trim().is_empty()
        || !snapshot.elements.is_empty()
        || !snapshot.areas.is_empty()
        || super::desk_store::holds_kept(tx, snapshot.id)?;
    Ok(WorkEnvironmentSummary {
        id: snapshot.id,
        space: snapshot.space,
        empty: snapshot.elements.is_empty()
            && snapshot.areas.is_empty()
            && searches == 0
            && pages == 0,
        kept,
        opened_ms: opened.max(0).to_string(),
        searches,
        pages,
        pictures,
        title: snapshot.title,
        lifecycle: snapshot.lifecycle,
        revision: snapshot.revision,
        name,
        requests,
        touched_ms: touched.max(0).to_string(),
        unreadable,
    })
}

fn push_request(requests: &mut Vec<String>, text: &str) {
    if requests.len() >= MAX_SUMMARY_REQUESTS {
        return;
    }
    if let Some(line) = request_line(text).filter(|line| !requests.contains(line)) {
        requests.push(line);
    }
}

fn request_line(text: &str) -> Option<String> {
    let mut line = String::new();
    let mut remaining = MAX_SUMMARY_REQUEST_CHARS;
    for word in text.split(|c: char| c.is_whitespace() || c.is_control()) {
        if word.is_empty() {
            continue;
        }
        if !line.is_empty() {
            if remaining <= 1 {
                break;
            }
            line.push(' ');
            remaining -= 1;
        }
        for character in word.chars().take(remaining) {
            line.push(character);
            remaining -= 1;
        }
        if remaining == 0 {
            break;
        }
    }
    (!line.is_empty()).then_some(line)
}

fn command_apply(
    tx: &Transaction<'_>,
    profile: ProfileId,
    command: WorkCommandId,
    intent: WorkEnvironmentIntent,
    space_available: bool,
    browser_available: bool,
    note_available: bool,
) -> Result<(WorkEnvironmentReply, bool), WorkError> {
    let bytes = serde_json::to_vec(&intent).map_err(|_| WorkError::Invalid)?;
    if bytes.len() > MAX_ENVIRONMENT_BODY_BYTES {
        return Err(WorkError::Capacity);
    }
    let digest = Sha256::digest(bytes).to_vec();
    if let Some((id, applied_revision, applied_view_revision)) =
        command_receipt(tx, command, &digest)?
    {
        return Ok((
            WorkEnvironmentReply::Applied {
                command,
                applied_revision,
                applied_view_revision,
                replayed: true,
                snapshot: Box::new(read(tx, profile, id)?),
            },
            false,
        ));
    }
    require_command_capacity(tx)?;
    let creating = matches!(intent, WorkEnvironmentIntent::Create { .. });
    let retitled = creating
        || matches!(
            &intent,
            WorkEnvironmentIntent::Edit {
                edit: WorkEnvironmentEdit::Rename { .. },
                ..
            }
        );
    let snapshot = match intent {
        WorkEnvironmentIntent::Create { space, title } => {
            if !space_available {
                return Err(WorkError::NotFound);
            }
            WorkEnvironmentSnapshot::create(WorkEnvironmentId::generate(), profile, space, title)?
        }
        WorkEnvironmentIntent::Edit { id, expected, edit } => {
            let current = read(tx, profile, id)?;
            if current.revision != expected {
                return Err(WorkError::Conflict);
            }
            if let WorkEnvironmentEdit::Add { reference, .. } = &edit {
                if matches!(reference, WorkEnvironmentReference::Browser { .. })
                    && !browser_available
                {
                    return Err(WorkError::NotFound);
                }
                validate_reference(tx, profile, id, reference, note_available)?;
            }
            current.edit(
                edit,
                WorkElementId::generate(),
                WorkAreaId::generate(),
                WorkRelationId::generate(),
            )?
        }
    };
    write(tx, &snapshot, creating)?;
    if retitled {
        super::desk_store::index_text(tx, snapshot.id, &snapshot.title)?;
    }
    if creating {
        select(tx, &snapshot)?;
    }
    if snapshot.lifecycle == WorkLifecycle::Archived {
        tx.execute(
            "DELETE FROM work_environment_selection WHERE environment_id=?1",
            [snapshot.id.to_string()],
        )
        .map_err(db)?;
    }
    record_command(tx, command, &digest, &snapshot)?;
    Ok((
        WorkEnvironmentReply::Applied {
            command,
            applied_revision: snapshot.revision,
            applied_view_revision: snapshot.view.revision,
            replayed: false,
            snapshot: Box::new(snapshot),
        },
        true,
    ))
}

pub(super) fn command_receipt(
    tx: &Transaction<'_>,
    command: WorkCommandId,
    digest: &[u8],
) -> Result<Option<(WorkEnvironmentId, WorkRevision, WorkRevision)>, WorkError> {
    let receipt: Option<(Vec<u8>, String, i64, i64)> = tx.query_row(
        "SELECT digest,environment_id,revision,view_revision FROM work_environment_commands WHERE command_id=?1",
        [command.to_string()], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)),
    ).optional().map_err(db)?;
    receipt
        .map(|(previous, id, revision, view_revision)| {
            if previous != digest {
                return Err(WorkError::Conflict);
            }
            Ok((
                WorkEnvironmentId::parse(&id).ok_or(WorkError::Unavailable)?,
                super::revision(revision).map_err(|_| WorkError::Unavailable)?,
                super::revision(view_revision).map_err(|_| WorkError::Unavailable)?,
            ))
        })
        .transpose()
}

pub(super) fn require_command_capacity(tx: &Transaction<'_>) -> Result<(), WorkError> {
    let receipts: usize = tx
        .query_row("SELECT count(*) FROM work_environment_commands", [], |r| {
            r.get(0)
        })
        .map_err(db)?;
    if receipts >= MAX_ENVIRONMENT_COMMANDS {
        return Err(WorkError::Capacity);
    }
    Ok(())
}

pub(super) fn record_command(
    tx: &Transaction<'_>,
    command: WorkCommandId,
    digest: &[u8],
    snapshot: &WorkEnvironmentSnapshot,
) -> Result<(), WorkError> {
    tx.execute("INSERT INTO work_environment_commands(command_id,digest,environment_id,revision,view_revision) VALUES (?1,?2,?3,?4,?5)",
        params![command.to_string(), digest, snapshot.id.to_string(), snapshot.revision.get() as i64, snapshot.view.revision.get() as i64]).map_err(db)?;
    Ok(())
}

pub(super) fn checkpoint_receipt(
    tx: &Transaction<'_>,
    current: &WorkEnvironmentSnapshot,
    expected: WorkRevision,
    digest: &[u8],
) -> Result<(WorkRevision, bool), WorkError> {
    let receipt: Option<(Vec<u8>, i64)> = tx.query_row(
        "SELECT digest,applied_revision FROM work_environment_checkpoints WHERE environment_id=?1 AND expected_revision=?2",
        params![current.id.to_string(), expected.get() as i64], |r| Ok((r.get(0)?,r.get(1)?)),
    ).optional().map_err(db)?;
    let applied = expected.next()?;
    if let Some((previous, revision)) = receipt {
        if previous != digest {
            return Err(WorkError::Conflict);
        }
        if revision != applied.get() as i64 || current.view.revision < applied {
            return Err(WorkError::Unavailable);
        }
        return Ok((applied, true));
    }
    if current.lifecycle != WorkLifecycle::Active || current.view.revision != expected {
        return Err(WorkError::Conflict);
    }
    Ok((applied, false))
}

pub(super) fn record_checkpoint(
    tx: &Transaction<'_>,
    current: &WorkEnvironmentSnapshot,
    expected: WorkRevision,
    digest: &[u8],
) -> Result<(), WorkError> {
    write(tx, current, false)?;
    // Older expected revisions stay stale after their receipts are pruned.
    tx.execute("DELETE FROM work_environment_checkpoints WHERE environment_id=?1 AND expected_revision NOT IN (SELECT expected_revision FROM work_environment_checkpoints WHERE environment_id=?1 ORDER BY expected_revision DESC LIMIT ?2)", params![current.id.to_string(), MAX_ENVIRONMENT_CHECKPOINTS - 1]).map_err(db)?;
    tx.execute("INSERT INTO work_environment_checkpoints(environment_id,expected_revision,digest,applied_revision) VALUES (?1,?2,?3,?4)", params![current.id.to_string(),expected.get() as i64,digest,current.view.revision.get() as i64]).map_err(db)?;
    Ok(())
}

fn checkpoint(
    tx: &Transaction<'_>,
    profile: ProfileId,
    id: WorkEnvironmentId,
    expected: WorkRevision,
    mut view: WorkEnvironmentView,
) -> Result<(WorkEnvironmentReply, bool), WorkError> {
    let mut current = read(tx, profile, id)?;
    let bytes = serde_json::to_vec(&view).map_err(|_| WorkError::Invalid)?;
    if bytes.len() > MAX_ENVIRONMENT_VIEW_BYTES {
        return Err(WorkError::Capacity);
    }
    let digest = Sha256::digest(bytes);
    let (applied, replayed) = checkpoint_receipt(tx, &current, expected, &digest)?;
    if !replayed {
        let mut desk: std::collections::BTreeMap<_, _> = current
            .view
            .placements
            .iter()
            .filter(|place| place.revision == WORK_PLACEMENT_DESK_ABSOLUTE)
            .map(|place| (place.element, place.clone()))
            .collect();
        // Only an explicit desk placement can replace one that already exists.
        view.placements.retain(|place| {
            (place.revision == WORK_PLACEMENT_DESK_ABSOLUTE) == desk.contains_key(&place.element)
        });
        for place in &view.placements {
            desk.remove(&place.element);
        }
        view.placements.extend(desk.into_values());
        current.view = view;
        current.normalize_focus();
        current.view.revision = applied;
        record_checkpoint(tx, &current, expected, &digest)?;
    }
    Ok((
        WorkEnvironmentReply::Checkpointed {
            expected,
            applied_view_revision: applied,
            replayed,
            snapshot: Box::new(current),
        },
        !replayed,
    ))
}

fn select(tx: &Transaction<'_>, snapshot: &WorkEnvironmentSnapshot) -> Result<(), WorkError> {
    tx.execute("INSERT INTO work_environment_selection(space_id,environment_id) VALUES (?1,?2) ON CONFLICT(space_id) DO UPDATE SET environment_id=excluded.environment_id",
        params![snapshot.space.to_string(), snapshot.id.to_string()]).map_err(db)?;
    Ok(())
}

#[cfg(test)]
#[path = "work_environment/tests.rs"]
mod tests;
