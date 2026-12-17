//! Desks on the profile connection: searches, pages, pictures, history and
//! erasure. Every erasure decides what goes from `work_environment_refs`
//! inside the transaction that deletes; files follow only after commit.
use super::environment_store::{read as read_desk, summary};
#[path = "desk/agents.rs"]
pub(super) mod agents;
#[path = "desk/canvas.rs"]
mod canvas;
#[path = "desk/delete_set.rs"]
mod delete_set;
#[path = "desk/threads.rs"]
pub(crate) mod threads;
use delete_set::{delete_confirmation, DeleteSet, FetchedOwnership, FetchedTarget};
#[path = "desk/held.rs"]
mod held;
#[path = "desk/transfer.rs"]
mod transfer;
use super::{db, revision, runtime_store, Hub};
use crate::desk_pictures::{real_directory, remove_entry, DeskPictureStore, Found};
use crate::hub::work_record_media::{
    ConfirmedRecordMedia, RecordMediaScope, MAX_CONFIRMED_MEDIA_HEX_BYTES,
};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::io::Read;
use std::path::Path;
use zephium_core::home::{PageRow, SearchId, SearchKind};
use zephium_core::ids::{ItemId, ProfileId, SpaceId};
use zephium_core::search::SearchEngine;
use zephium_core::work::desk::*;
use zephium_core::work::environment::{
    WorkEnvironmentReference, WorkEnvironmentSnapshot, MAX_ENVIRONMENT_BODY_BYTES,
};
use zephium_core::work::*;

/// Victims one sweep commits before it unlinks their files.
const MAX_SWEEP_VICTIMS: usize = 64;
/// Old frame folder entries one call looks at, and sidecars it acts on.
const MAX_FRAME_SCAN: usize = 2048;
const MAX_FRAMES_PER_IMPORT: usize = 256;
const MAX_FRAME_SIDECAR_BYTES: u64 = 8192;
const MAX_PICTURE_NODE_BYTES: usize = 512;
const MAX_FRAME_DECODE_BYTES: u64 = 256 * 1024 * 1024;

#[cfg(test)]
thread_local! {
    /// Stops an erasure right after its commit, as a crash would.
    pub(super) static STOP_AFTER_ERASURE_COMMIT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(super) fn now_ms() -> Result<i64, WorkError> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .ok_or(WorkError::Unavailable)
}

fn millis(value: u64) -> Result<i64, WorkError> {
    i64::try_from(value).map_err(|_| WorkError::Invalid)
}

fn stored_millis(value: i64) -> Option<u64> {
    u64::try_from(value).ok()
}

fn unavailable<E>(_: E) -> WorkError {
    WorkError::Unavailable
}

fn kind_name(kind: SearchKind) -> Result<String, WorkError> {
    match serde_json::to_value(kind) {
        Ok(serde_json::Value::String(name)) => Ok(name),
        _ => Err(WorkError::Invalid),
    }
}

fn parse_kind(name: &str) -> Option<SearchKind> {
    serde_json::from_value(serde_json::Value::String(name.to_owned())).ok()
}

fn element_refs(snapshot: &WorkEnvironmentSnapshot) -> BTreeSet<(String, String)> {
    let mut refs = BTreeSet::new();
    for element in &snapshot.elements {
        let entry = match &element.reference {
            WorkEnvironmentReference::Objective { objective }
            | WorkEnvironmentReference::Artifact { objective, .. }
            | WorkEnvironmentReference::Subject { objective, .. }
            | WorkEnvironmentReference::Finding { objective, .. }
            | WorkEnvironmentReference::Source { objective, .. } => {
                ("objective", objective.to_string())
            }
            WorkEnvironmentReference::Resource { resource }
            | WorkEnvironmentReference::DeskResource { resource, .. } => {
                ("resource", resource.to_string())
            }
            WorkEnvironmentReference::Browser { tab } => ("browser", tab.to_string()),
            WorkEnvironmentReference::Search { search } => ("search", search.to_string()),
            WorkEnvironmentReference::Session { .. }
            | WorkEnvironmentReference::DeskPage { .. }
            | WorkEnvironmentReference::Folder { .. }
            | WorkEnvironmentReference::Link { .. } => {
                continue;
            }
        };
        refs.insert((entry.0.to_owned(), entry.1));
    }
    refs
}

/// Brings the desk's reference rows to what its body and searches hold.
pub(super) fn index_refs(
    tx: &Transaction<'_>,
    snapshot: &WorkEnvironmentSnapshot,
) -> Result<(), WorkError> {
    let id = snapshot.id.to_string();
    let mut wanted = element_refs(snapshot);
    let mut searches = tx
        .prepare_cached("SELECT CAST(id AS BLOB) FROM desk_searches WHERE environment_id=?1")
        .map_err(db)?;
    let mut rows = searches.query([&id]).map_err(db)?;
    while let Some(row) = rows.next().map_err(db)? {
        let raw = row.get_ref(0).map_err(db)?;
        if let Some(search) = raw
            .as_blob()
            .ok()
            .and_then(|bytes| std::str::from_utf8(bytes).ok())
            .and_then(SearchId::parse)
        {
            wanted.insert(("search".into(), search.to_string()));
        }
    }
    tx.execute(
        "DELETE FROM work_environment_refs WHERE environment_id=?1",
        [&id],
    )
    .map_err(db)?;
    let mut insert = tx
        .prepare_cached(
            "INSERT INTO work_environment_refs(environment_id,kind,target) VALUES (?1,?2,?3)",
        )
        .map_err(db)?;
    for (kind, target) in wanted {
        insert.execute(params![id, kind, target]).map_err(db)?;
    }
    Ok(())
}

/// Whether another desk already holds this objective.
pub(super) fn held_elsewhere(
    tx: &Transaction<'_>,
    objective: WorkId,
    environment: WorkEnvironmentId,
) -> Result<bool, WorkError> {
    tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM work_environment_refs WHERE kind='objective' AND target=?1 AND environment_id!=?2)",
        params![objective.to_string(), environment.to_string()],
        |r| r.get(0),
    )
    .map_err(db)
}

pub(super) fn search_on_desk(
    conn: &Connection,
    environment: WorkEnvironmentId,
    search: SearchId,
) -> Result<bool, WorkError> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM desk_searches WHERE id=?1 AND environment_id=?2)",
        params![search.to_string(), environment.to_string()],
        |r| r.get(0),
    )
    .map_err(db)
}

/// The desk came to the front: its history order and its pictures' age.
pub(super) fn opened(tx: &Transaction<'_>, id: WorkEnvironmentId) -> Result<(), WorkError> {
    let now = now_ms()?;
    tx.execute(
        "UPDATE work_environments SET opened_ms=max(opened_ms,?2) WHERE id=?1",
        params![id.to_string(), now],
    )
    .map_err(db)?;
    tx.execute(
        "UPDATE desk_pictures SET seen_ms=max(seen_ms,?2) WHERE environment_id=?1",
        params![id.to_string(), now],
    )
    .map_err(db)?;
    Ok(())
}

/// What was searched on the desk, for its history line. Addresses are left out.
pub(super) fn asked(
    tx: &Connection,
    id: WorkEnvironmentId,
) -> Result<(Vec<(i64, String)>, u16), WorkError> {
    let (searches, held) = desk_searches(tx, id)?;
    Ok((
        searches
            .into_iter()
            .filter(|search| search.kind != SearchKind::Address)
            .filter_map(|search| {
                i64::try_from(search.asked_ms)
                    .ok()
                    .map(|at| (at, search.text))
            })
            .collect(),
        held,
    ))
}

/// (opened, searches, pages, pictures) of one desk.
pub(super) fn counts(
    tx: &Connection,
    id: WorkEnvironmentId,
) -> Result<(i64, u16, u16, u16), WorkError> {
    let (opened, searches, pages, pictures): (i64, i64, i64, i64) = tx
        .prepare_cached(
            "SELECT opened_ms,
                (SELECT count(*) FROM desk_searches WHERE environment_id=?1),
                (SELECT count(*) FROM desk_pages WHERE environment_id=?1),
                (SELECT count(*) FROM desk_pictures WHERE environment_id=?1)
             FROM work_environments WHERE id=?1",
        )
        .map_err(db)?
        .query_row([id.to_string()], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })
        .map_err(db)?;
    let count = |value: i64| u16::try_from(value).map_err(unavailable);
    Ok((opened, count(searches)?, count(pages)?, count(pictures)?))
}

/// Whether the desk holds an agent request, is home to a coding session, or has a
/// pinned page: each an indexed existence check, older schemas answering without
/// the columns they lack.
pub(super) fn holds_kept(tx: &Connection, id: WorkEnvironmentId) -> Result<bool, WorkError> {
    let version: i64 = tx
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(db)?;
    let pinned = if version >= 54 {
        "OR EXISTS(SELECT 1 FROM desk_pages WHERE environment_id=?1 AND pinned=1)"
    } else {
        ""
    };
    let session = if version >= 55 {
        "OR EXISTS(SELECT 1 FROM agent_sessions WHERE home_desk=?1)"
    } else {
        ""
    };
    tx.prepare_cached(&format!(
        "SELECT EXISTS(SELECT 1 FROM desk_agent_commands WHERE environment_id=?1)
            OR EXISTS(SELECT 1 FROM desk_agent_starts WHERE environment_id=?1 AND state<>'cancelled')
            {pinned} {session}"
    ))
    .map_err(db)?
    .query_row([id.to_string()], |row| row.get(0))
    .map_err(db)
}

pub(super) fn index_text(
    tx: &Transaction<'_>,
    id: WorkEnvironmentId,
    title: &str,
) -> Result<(), WorkError> {
    reindex(tx, id, Some(title))
}

/// Rebuilds the desk's one Find row: its title, what was searched, page titles.
fn reindex(
    tx: &Transaction<'_>,
    id: WorkEnvironmentId,
    title: Option<&str>,
) -> Result<(), WorkError> {
    let key = id.to_string();
    let title = match title {
        Some(title) => title.to_owned(),
        None => tx
            .query_row(
                "SELECT CASE WHEN length(CAST(body AS BLOB))<=?2 AND json_valid(body) THEN json_extract(body,'$.title') END FROM work_environments WHERE id=?1",
                params![key, MAX_ENVIRONMENT_BODY_BYTES as i64],
                |r| r.get::<_, Option<String>>(0),
            )
            .optional()
            .map_err(db)?
            .flatten()
            .unwrap_or_default(),
    };
    tx.prepare_cached("DELETE FROM desk_fts WHERE environment=?1")
        .map_err(db)?
        .execute([&key])
        .map_err(db)?;
    let (searches, _) = desk_searches(tx, id)?;
    let (pages, _) = desk_pages(tx, id)?;
    let mut texts = vec![title];
    texts.extend(searches.into_iter().map(|search| search.text));
    texts.extend(pages.into_iter().map(|page| page.title));
    let text = texts
        .iter()
        .filter(|text| !text.trim().is_empty())
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join("\n");
    if !text.is_empty() {
        tx.prepare_cached("INSERT INTO desk_fts(environment,text) VALUES (?1,?2)")
            .map_err(db)?
            .execute(params![key, text])
            .map_err(db)?;
    }
    Ok(())
}

/// v42: derives every desk's references, times and Find rows from what is
/// stored. A body that cannot be read (oversized, not UTF-8, not a desk)
/// keeps its desk and its bytes, gets no references and is marked
/// unindexed, which makes every erasure keep all shared records.
pub(crate) fn backfill(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    let rows = tx
        .prepare(
            "SELECT CASE WHEN length(CAST(id AS BLOB))=26 THEN CAST(id AS BLOB) END, CASE WHEN length(CAST(body AS BLOB))<=?1 THEN CAST(body AS BLOB) END, rowid FROM work_environments ORDER BY rowid LIMIT ?2",
        )?
        .query_map(
            params![
                MAX_ENVIRONMENT_BODY_BYTES as i64,
                MAX_DESKS_PER_PROFILE as i64 + 1
            ],
            |r| {
                Ok((
                    r.get::<_, Option<Vec<u8>>>(0)?,
                    r.get::<_, Option<Vec<u8>>>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            },
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > MAX_DESKS_PER_PROFILE {
        return Err(rusqlite::Error::InvalidQuery);
    }
    for (id, body, rowid) in rows {
        let id = id
            .and_then(|id| String::from_utf8(id).ok())
            .and_then(|id| WorkEnvironmentId::parse(&id).filter(|parsed| parsed.to_string() == id));
        let body = body.and_then(|body| String::from_utf8(body).ok());
        let created = id
            .map(|id| i64::try_from(id.timestamp_ms()).unwrap_or(0))
            .unwrap_or(0);
        tx.execute(
            "UPDATE work_environments SET created_ms=?2 WHERE rowid=?1",
            params![rowid, created],
        )?;
        let snapshot = match (id, body) {
            (Some(id), Some(body)) => {
                crate::bounded_json::from_str::<WorkEnvironmentSnapshot>(&body)
                    .ok()
                    .filter(|snapshot| snapshot.id == id && snapshot.validate().is_ok())
            }
            _ => None,
        };
        let indexed = match &snapshot {
            Some(snapshot) => index_refs(tx, snapshot)
                .and_then(|()| reindex(tx, snapshot.id, Some(&snapshot.title)))
                .is_ok(),
            None => false,
        };
        if !indexed {
            tx.execute(
                "DELETE FROM work_environment_refs WHERE environment_id=(SELECT id FROM work_environments WHERE rowid=?1)",
                [rowid],
            )?;
        }
        tx.execute(
            "UPDATE work_environments SET indexed=?2 WHERE rowid=?1",
            params![rowid, indexed],
        )?;
    }
    tx.execute_batch(
        "UPDATE work_environments SET opened_ms=max(created_ms,coalesce((SELECT max(w.updated_unix_ms) FROM work_environment_refs r JOIN works w ON w.id=r.target WHERE r.environment_id=work_environments.id AND r.kind='objective'),0));",
    )
}

pub(crate) fn reconcile_desks_v44(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch(include_str!("../desk_schema_v3.sql"))?;
    super::super::work_record_media::retain_legacy_custody(tx)?;
    tx.execute_batch(
        "INSERT INTO settings(key,value)
         SELECT 'desk_record_media_confirmation-'||environment_id||'-'||work_id,'legacy'
         FROM desk_erasure_works WHERE media_done=0;",
    )?;
    tx.execute_batch(
        "UPDATE desk_payload_usage SET bytes=
           (SELECT coalesce(sum(length(CAST(text AS BLOB))+length(CAST(body AS BLOB))),0) FROM desk_searches)
         + (SELECT coalesce(sum(length(CAST(url AS BLOB))+length(CAST(title AS BLOB))
                      +length(CAST(host AS BLOB))+coalesce(length(CAST(row_entry AS BLOB)),0)),0) FROM desk_pages)
         WHERE id=1;",
    )?;
    tx.execute_batch(DESK_PAYLOAD_GROWTH)?;
    tx.execute_batch("UPDATE work_environments SET indexed=0,confirmation_gen=created_gen;")?;
    let mut works = tx.prepare("SELECT CAST(id AS BLOB) FROM works")?;
    let mut work_rows = works.query([])?;
    while let Some(row) = work_rows.next()? {
        let id: Vec<u8> = row.get(0)?;
        tx.execute(
            "UPDATE works SET legacy_frame_custody=1 WHERE id=CAST(?1 AS TEXT)",
            [id],
        )?;
    }
    let mut parents = tx.prepare(
        "SELECT CAST(environment_id AS BLOB) FROM desk_erasure WHERE works_done=1
         AND EXISTS(SELECT 1 FROM desk_erasure_works w WHERE w.environment_id=desk_erasure.environment_id AND w.media_done=0)",
    )?;
    let mut pending = parents.query([])?;
    while let Some(row) = pending.next()? {
        let key: Vec<u8> = row.get(0)?;
        tx.execute(
            "UPDATE desk_erasure SET works_done=0 WHERE environment_id=CAST(?1 AS TEXT)",
            [key],
        )?;
    }
    let mut retired =
        tx.prepare("SELECT DISTINCT CAST(work_id AS BLOB) FROM desk_erasure_works")?;
    let mut identities = retired.query([])?;
    let mut filter = vec![0; ERASED_WORK_FILTER_BYTES];
    while let Some(row) = identities.next()? {
        let id: Vec<u8> = row.get(0)?;
        if let Some(work) = std::str::from_utf8(&id).ok().and_then(WorkId::parse) {
            mark_erased_work(&mut filter, work);
        }
    }
    if filter.iter().any(|byte| *byte != 0) {
        write_erased_work_filter(tx, &filter)?;
    }
    Ok(())
}

const DESK_PAYLOAD_GROWTH: &str =
    "CREATE TRIGGER desk_payload_growth BEFORE UPDATE ON desk_payload_usage
WHEN NEW.bytes>67108864 AND NEW.bytes>OLD.bytes
BEGIN SELECT RAISE(ABORT,'CHECK constraint failed: desk_payload_budget'); END;";

fn desk_exists(conn: &Connection, id: WorkEnvironmentId) -> Result<bool, WorkError> {
    conn.prepare_cached("SELECT EXISTS(SELECT 1 FROM work_environments WHERE id=?1)")
        .map_err(db)?
        .query_row([id.to_string()], |r| r.get(0))
        .map_err(db)
}

/// Whether a row holds exactly this file.
fn picture_row(conn: &Connection, picture: &Picture) -> Result<bool, WorkError> {
    conn.prepare_cached(
        "SELECT EXISTS(SELECT 1 FROM desk_pictures WHERE environment_id=?1 AND name=?2 AND mime=?3 AND version=?4)",
    )
    .map_err(db)?
    .query_row(
        params![
            picture.desk.to_string(),
            picture.name.as_str(),
            picture.mime.as_str(),
            picture.version
        ],
        |r| r.get(0),
    )
    .map_err(db)
}

/// The node a row is bound to, when it parses and names the row.
fn bound_node(name: &DeskPictureName, node: Option<&str>) -> Option<DeskPictureNode> {
    let node: DeskPictureNode = crate::bounded_json::from_str(node?).ok()?;
    (DeskPictureName::of(&node).ok()? == *name).then_some(node)
}

fn dimensions(mime: DeskPictureMime, bytes: &[u8], limit: u32) -> Result<(), WorkError> {
    let format = match mime {
        DeskPictureMime::Jpeg => image::ImageFormat::Jpeg,
        DeskPictureMime::Png => image::ImageFormat::Png,
    };
    let (width, height) = image::ImageReader::with_format(std::io::Cursor::new(bytes), format)
        .into_dimensions()
        .map_err(|_| WorkError::Invalid)?;
    if width == 0 || height == 0 || width > limit || height > limit {
        return Err(WorkError::Invalid);
    }
    Ok(())
}

fn node_on_desk(
    conn: &Connection,
    profile: ProfileId,
    desk: WorkEnvironmentId,
    node: &DeskPictureNode,
) -> Result<bool, WorkError> {
    match node {
        DeskPictureNode::Results { search } | DeskPictureNode::Row { search, .. } => {
            search_on_desk(conn, desk, *search)
        }
        DeskPictureNode::Page { page } => page_on_desk(conn, desk, *page),
        DeskPictureNode::Asset { element, .. } => {
            let snapshot = super::environment_store::read(conn, profile, desk)?;
            Ok(snapshot.elements.iter().any(|entry| {
                entry.id == *element
                    && matches!(
                        entry.reference,
                        zephium_core::work::environment::WorkEnvironmentReference::Subject { .. }
                    )
            }))
        }
        DeskPictureNode::Frame { attempt, step } => {
            let mut works = conn
                .prepare_cached(
                    "SELECT target FROM work_environment_refs
                 WHERE environment_id=?1 AND kind='objective'
                 UNION SELECT work_id FROM desk_agent_commands WHERE environment_id=?1 AND work_id IS NOT NULL
                 ORDER BY target LIMIT ?2",
                )
                .map_err(db)?;
            let ids = works
                .query_map(
                    params![
                        desk.to_string(),
                        zephium_core::work::environment::MAX_ENVIRONMENT_ELEMENTS
                    ],
                    |row| row.get::<_, String>(0),
                )
                .map_err(db)?;
            for id in ids {
                let Ok(id) = id else { continue };
                let Some(work) = WorkId::parse(&id) else {
                    continue;
                };
                if owner_of(conn, work)? == Some(desk)
                    && runtime_store::has_frame(conn, work, *attempt, *step).unwrap_or(false)
                {
                    return Ok(true);
                }
            }
            Ok(false)
        }
    }
}

fn page_on_desk(
    conn: &Connection,
    desk: WorkEnvironmentId,
    page: DeskPageId,
) -> Result<bool, WorkError> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM desk_pages WHERE id=?1 AND environment_id=?2)",
        params![page.to_string(), desk.to_string()],
        |r| r.get(0),
    )
    .map_err(db)
}

struct Picture {
    desk: WorkEnvironmentId,
    name: DeskPictureName,
    mime: DeskPictureMime,
    version: u32,
}

/// A row as (desk, name, mime, bytes, version).
type PictureRow = (String, String, String, i64, i64);

fn picture_of(row: &PictureRow) -> Option<Picture> {
    Some(Picture {
        desk: WorkEnvironmentId::parse(&row.0)?,
        name: DeskPictureName::parse(&row.1)?,
        mime: DeskPictureMime::parse(&row.2)?,
        version: u32::try_from(row.4).ok()?,
    })
}

fn picture_rows(
    tx: &Transaction<'_>,
    sql: &str,
    args: &[&dyn rusqlite::ToSql],
) -> Result<Vec<PictureRow>, WorkError> {
    tx.prepare(sql)
        .map_err(db)?
        .query_map(args, |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })
        .map_err(db)?
        .collect::<Result<_, _>>()
        .map_err(db)
}

/// Unlinks files whose rows are gone; a file that has a row stays.
fn unlink(pictures: &DeskPictureStore, profile: ProfileId, conn: &Connection, gone: &[Picture]) {
    for picture in gone {
        let held = picture_row(conn, picture).unwrap_or(true);
        if !held
            && pictures
                .remove(
                    profile,
                    picture.desk,
                    &picture.name,
                    picture.mime,
                    picture.version,
                )
                .is_err()
        {
            pictures.restart_scan(profile);
        }
    }
}

fn over_ceiling(conn: &Connection) -> Result<bool, WorkError> {
    let (count, total): (i64, i64) = conn
        .query_row(
            "SELECT count(*),coalesce(sum(bytes),0) FROM desk_pictures",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(db)?;
    Ok(count > MAX_PROFILE_PICTURES as i64 || total > MAX_PROFILE_PICTURE_BYTES as i64)
}

/// One bounded sweep: pictures of desks not opened for 30 days first, then
/// the least recently seen until the profile is under its ceiling. Rows are
/// committed away before any file goes. Returns whether more remains.
fn sweep(
    pictures: &DeskPictureStore,
    profile: ProfileId,
    conn: &mut Connection,
) -> Result<bool, WorkError> {
    let stale_before = now_ms()?.saturating_sub(DESK_PICTURE_RETENTION_MS as i64);
    let tx = conn.transaction().map_err(unavailable)?;
    let mut victims = picture_rows(
        &tx,
        "SELECT p.environment_id,p.name,p.mime,p.bytes,p.version FROM desk_pictures p JOIN work_environments e ON e.id=p.environment_id WHERE e.indexed=1 AND e.opened_ms<?1 ORDER BY p.seen_ms,p.environment_id,p.name LIMIT ?2",
        &[&stale_before, &(MAX_SWEEP_VICTIMS as i64 + 1)],
    )?;
    let mut more = victims.len() > MAX_SWEEP_VICTIMS;
    victims.truncate(MAX_SWEEP_VICTIMS);
    for (desk, name, ..) in &victims {
        tx.execute(
            "DELETE FROM desk_pictures WHERE environment_id=?1 AND name=?2",
            params![desk, name],
        )
        .map_err(db)?;
        tx.execute(
            "UPDATE work_environments SET pictures_dropped=1 WHERE id=?1",
            [desk],
        )
        .map_err(db)?;
    }
    if !more && over_ceiling(&tx)? {
        let budget = MAX_SWEEP_VICTIMS - victims.len();
        let mut room = make_room(&tx, None, 0, budget)?;
        more = room.more;
        victims.append(&mut room.victims);
    }
    tx.commit().map_err(|_| WorkError::OutcomeUnknown)?;
    let gone: Vec<Picture> = victims.iter().filter_map(picture_of).collect();
    unlink(pictures, profile, conn, &gone);
    Ok(more)
}

struct Room {
    victims: Vec<PictureRow>,
    /// Still over the ceiling when the budget ran out.
    more: bool,
}

/// Deletes the least recently seen rows until the profile holds `adding`
/// more bytes in one more picture (or, with no picture to add, until it is
/// under its ceiling). `keep` is the row being written. At most `budget` rows.
fn make_room(
    tx: &Transaction<'_>,
    keep: Option<(&str, &str)>,
    adding: i64,
    budget: usize,
) -> Result<Room, WorkError> {
    let (keep_desk, keep_name) = keep.unzip();
    let (mut count, mut total): (i64, i64) = tx
        .query_row(
            "SELECT count(*),coalesce(sum(bytes),0) FROM desk_pictures WHERE NOT (environment_id IS ?1 AND name IS ?2)",
            params![keep_desk, keep_name],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(db)?;
    if keep.is_some() {
        count += 1;
        total += adding;
    }
    let over = |count: i64, total: i64| {
        count > MAX_PROFILE_PICTURES as i64 || total > MAX_PROFILE_PICTURE_BYTES as i64
    };
    let mut victims = vec![];
    while over(count, total) && victims.len() < budget {
        let batch = picture_rows(
            tx,
            "SELECT environment_id,name,mime,bytes,version FROM desk_pictures p WHERE NOT (environment_id IS ?1 AND name IS ?2)
             AND EXISTS(SELECT 1 FROM work_environments e WHERE e.id=p.environment_id AND e.indexed=1) ORDER BY seen_ms,environment_id,name LIMIT ?3",
            &[&keep_desk, &keep_name, &(MAX_SWEEP_VICTIMS as i64)],
        )?;
        if batch.is_empty() {
            break;
        }
        for victim in batch {
            if !over(count, total) || victims.len() == budget {
                break;
            }
            tx.execute(
                "DELETE FROM desk_pictures WHERE environment_id=?1 AND name=?2",
                params![victim.0, victim.1],
            )
            .map_err(db)?;
            count -= 1;
            total -= victim.3;
            victims.push(victim);
        }
    }
    Ok(Room {
        more: over(count, total),
        victims,
    })
}

fn directory_empty(path: &Path) -> bool {
    match real_directory(path) {
        Ok(false) => true,
        Ok(true) => std::fs::read_dir(path).is_ok_and(|mut entries| entries.next().is_none()),
        Err(_) => false,
    }
}

fn remove_frames(
    conn: &Connection,
    frames: &Path,
    profile: ProfileId,
    desk: Option<WorkEnvironmentId>,
    work: Option<WorkId>,
) -> std::io::Result<()> {
    let dir = frames.join(profile.to_string());
    if !real_directory(frames)? || !real_directory(&dir)? {
        return Ok(());
    }
    let mut owed = conn.prepare_cached(
        "SELECT EXISTS(SELECT 1 FROM desk_erasure_works WHERE environment_id=?1 AND work_id=?2),
                EXISTS(SELECT 1 FROM works WHERE id=?2)",
    ).map_err(std::io::Error::other)?;
    let mut failed = false;
    let mut entries = std::fs::read_dir(&dir)?;
    for entry in entries.by_ref().take(MAX_FRAME_SCAN) {
        let entry = entry?;
        let Some((stem, record)) = frame_sidecar(&entry) else {
            failed |= is_named_frame(&entry, ".json");
            if is_named_frame(&entry, ".png") {
                let sidecar = entry.path().with_extension("json");
                failed |= match sidecar.symlink_metadata() {
                    Ok(metadata) => !metadata.is_file(),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => !matches!(
                        entry.path().symlink_metadata(),
                        Err(error) if error.kind() == std::io::ErrorKind::NotFound
                    ),
                    Err(_) => true,
                };
            }
            continue;
        };
        let (journaled, live): (bool, bool) = owed
            .query_row(
                params![desk.map(|id| id.to_string()), record.work.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(std::io::Error::other)?;
        if journaled || work == Some(record.work) {
            failed |= live || remove_frame(&dir, &stem, &entry.path()).is_err();
        }
    }
    if failed || entries.next().is_some() {
        return Err(std::io::Error::other("frame removal incomplete"));
    }
    Ok(())
}

fn is_named_frame(entry: &std::fs::DirEntry, extension: &str) -> bool {
    entry.file_name().to_str().is_some_and(|name| {
        name.strip_suffix(extension)
            .and_then(|stem| stem.split_once('-'))
            .is_some_and(|(attempt, step)| {
                WorkAttemptId::parse(attempt).is_some() && WorkStepId::parse(step).is_some()
            })
    })
}

/// Removes one old frame; its sidecar names it, so it goes only after the PNG.
fn remove_frame(dir: &Path, stem: &str, sidecar: &Path) -> std::io::Result<()> {
    remove_entry(&dir.join(format!("{stem}.png")))?;
    remove_entry(sidecar)
}

/// A bounded, well-formed `<attempt>-<step>.json` sidecar of the old store.
fn frame_sidecar(entry: &std::fs::DirEntry) -> Option<(String, crate::WorkFrameRecord)> {
    let name = entry.file_name();
    let stem = name.to_str()?.strip_suffix(".json")?.to_owned();
    let meta = entry.metadata().ok()?;
    if !entry.file_type().ok()?.is_file() || meta.len() > MAX_FRAME_SIDECAR_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    std::fs::File::open(entry.path())
        .ok()?
        .take(MAX_FRAME_SIDECAR_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_FRAME_SIDECAR_BYTES {
        return None;
    }
    let record: crate::WorkFrameRecord = serde_json::from_slice(&bytes).ok()?;
    (stem == format!("{}-{}", record.attempt, record.step)).then_some((stem, record))
}

/// Completes the file half of one committed erasure. Never touches the
/// directory of a desk that exists.
fn finish_files(
    files: Option<(&DeskPictureStore, &Path)>,
    profile: ProfileId,
    conn: &Connection,
    desk: WorkEnvironmentId,
) -> Result<bool, WorkError> {
    if desk_exists(conn, desk)? {
        return Ok(false);
    }
    let key = desk.to_string();
    if conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM desk_held_cleanup WHERE raw_id=CAST(?1 AS BLOB) AND reason=0)",
        [&key], |row| row.get::<_, bool>(0),
    ).map_err(db)? {
        return Ok(false);
    }
    if conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM desk_fetched_cleanup WHERE environment_id=?1)",
            [&key],
            |row| row.get::<_, bool>(0),
        )
        .map_err(db)?
    {
        return Ok(false);
    }
    if !recheck_held_refs(conn, desk)? {
        return Ok(false);
    }
    if let Some((pictures, frames)) = files {
        let has_works: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM desk_erasure_works WHERE environment_id=?1)",
                [&key],
                |r| r.get(0),
            )
            .map_err(db)?;
        let erased = pictures.erase_desk(profile, desk).is_ok();
        let framed = !has_works || remove_frames(conn, frames, profile, Some(desk), None).is_ok();
        if !erased || !framed {
            return Ok(false);
        }
    }
    conn.execute(
        "DELETE FROM desk_held_cleanup WHERE raw_id=CAST(?1 AS BLOB)",
        [&key],
    )
    .map_err(db)?;
    conn.execute(
        "UPDATE desk_erasure SET files_done=1 WHERE environment_id=?1",
        [desk.to_string()],
    )
    .map_err(db)?;
    Ok(true)
}

const MAX_HELD_REF_COUNT: usize = zephium_core::work::environment::MAX_ENVIRONMENT_ELEMENTS;
const MAX_HELD_REF_BYTES: usize = MAX_HELD_REF_COUNT * 64;

fn held_refs_key(desk: WorkEnvironmentId) -> String {
    format!("desk_erasure_hold-{desk}")
}

fn held_refs(conn: &Connection, key: &str) -> Result<BTreeSet<(String, String)>, WorkError> {
    let value = conn.query_row(
        "SELECT CASE WHEN length(CAST(value AS BLOB))<=?2 THEN value END FROM settings WHERE key=?1",
        params![key, MAX_HELD_REF_BYTES],
        |row| row.get::<_, Option<String>>(0),
    ).optional().map_err(db)?;
    let Some(value) = value else {
        return Ok(BTreeSet::new());
    };
    let refs: BTreeSet<_> = crate::bounded_json::from_str(&value.ok_or(WorkError::Unavailable)?)
        .map_err(unavailable)?;
    if refs.len() > MAX_HELD_REF_COUNT {
        return Err(WorkError::Unavailable);
    }
    Ok(refs)
}

fn remember_held_refs(tx: &Transaction<'_>, desk: WorkEnvironmentId) -> Result<(), WorkError> {
    let key = held_refs_key(desk);
    let mut retained = held_refs(tx, &key)?;
    let mut statement = tx
        .prepare(
            "SELECT r.kind,r.target FROM work_environment_refs r WHERE r.environment_id=?1
         AND r.kind='objective' AND EXISTS(SELECT 1 FROM works w WHERE w.id=r.target)",
        )
        .map_err(db)?;
    let mut rows = statement.query([desk.to_string()]).map_err(db)?;
    while let Some(row) = rows.next().map_err(db)? {
        retained.insert((row.get(0).map_err(db)?, row.get(1).map_err(db)?));
        if retained.len() > MAX_HELD_REF_COUNT {
            return Err(WorkError::Capacity);
        }
    }
    if !retained.is_empty() {
        let encoded = serde_json::to_string(&retained).map_err(unavailable)?;
        if encoded.len() > MAX_HELD_REF_BYTES {
            return Err(WorkError::Capacity);
        }
        tx.execute(
            "INSERT INTO settings(key,value) VALUES (?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![key, encoded],
        ).map_err(db)?;
    }
    Ok(())
}

fn recheck_held_refs(conn: &Connection, desk: WorkEnvironmentId) -> Result<bool, WorkError> {
    let key = held_refs_key(desk);
    let refs = held_refs(conn, &key)?;
    if refs.is_empty() {
        return Ok(true);
    }
    let mut resolved = conn.prepare_cached(
        "SELECT EXISTS(SELECT 1 FROM work_environment_refs r JOIN work_environments e ON e.id=r.environment_id
                       WHERE e.indexed=1 AND r.kind=?1 AND r.target=?2)
              OR (?1='objective' AND NOT EXISTS(SELECT 1 FROM works w WHERE w.id=?2))
              OR (?1='resource' AND NOT EXISTS(SELECT 1 FROM user_resources u WHERE u.id=?2))",
    ).map_err(db)?;
    for (kind, target) in refs {
        if !resolved
            .query_row(params![kind, target], |row| row.get::<_, bool>(0))
            .map_err(db)?
        {
            return Ok(false);
        }
    }
    conn.execute("DELETE FROM settings WHERE key=?1", [&key])
        .map_err(db)?;
    Ok(true)
}

fn forget_finished(conn: &Connection) -> Result<(), WorkError> {
    conn.execute(
        "DELETE FROM desk_erasure WHERE files_done=1 AND works_done=1
         AND NOT EXISTS (SELECT 1 FROM desk_fetched_cleanup f WHERE f.environment_id=desk_erasure.environment_id)
         AND NOT EXISTS (SELECT 1 FROM desk_erasure_works w WHERE w.environment_id=desk_erasure.environment_id AND w.media_done=0)",
        [],
    )
    .map_err(db)?;
    Ok(())
}

/// One fair turn of the file journal: up to one batch after the cursor.
/// Returns whether the pass over every pending entry is complete.
fn journal_turn(
    pictures: &DeskPictureStore,
    frames: &Path,
    profile: ProfileId,
    conn: &Connection,
) -> Result<bool, WorkError> {
    let cursor = pictures.with_state(profile, |state| state.journal_cursor.clone());
    let pending = conn
        .prepare(
            "SELECT CAST(environment_id AS BLOB) FROM desk_erasure WHERE files_done=0 AND (?1 IS NULL OR environment_id>CAST(?1 AS TEXT)) ORDER BY environment_id LIMIT ?2",
        )
        .map_err(db)?
        .query_map(params![cursor, MAX_DESKS_PER_ERASURE as i64], |r| {
            r.get::<_, Vec<u8>>(0)
        })
        .map_err(db)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db)?;
    let complete = pending.len() < MAX_DESKS_PER_ERASURE;
    for key in &pending {
        if let Some(desk) = canonical_desk_id(key) {
            if finish_files(Some((pictures, frames)), profile, conn, desk).is_err() {
                eprintln!("store: desk erasure files deferred");
            }
        }
    }
    let next = if complete {
        None
    } else {
        pending.last().cloned()
    };
    pictures.with_state(profile, |state| state.journal_cursor = next);
    forget_finished(conn)?;
    let remaining: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM desk_erasure WHERE files_done=0)",
            [],
            |r| r.get(0),
        )
        .map_err(db)?;
    Ok(!remaining)
}

/// Store-turn upkeep on a profile connection: the erasure journal retries
/// pending entries fairly in bounded turns, a sweep
/// runs when due unless a foreground open holds it, and each turn scans a
/// bounded slice of the picture folders. Failures wait and log no path.
pub(in crate::hub) fn maintain(
    pictures: &DeskPictureStore,
    frames: &Path,
    profile: ProfileId,
    conn: &mut Connection,
) {
    pictures.with_state(profile, |state| {
        if !state.resumed {
            state.resumed = true;
            state.sweep_due = true;
            state.journal_due = true;
        }
    });
    if pictures.with_state(profile, |state| state.journal_due) {
        let complete = journal_turn(pictures, frames, profile, conn).unwrap_or_else(|_| {
            eprintln!("store: desk erasure resume deferred");
            false
        });
        pictures.with_state(profile, |state| state.journal_due = !complete);
    }
    if pictures.with_state(profile, |state| state.sweep_due && !state.sweep_held) {
        match sweep(pictures, profile, conn) {
            Ok(more) => pictures.with_state(profile, |state| state.sweep_due = more),
            Err(_) => eprintln!("store: desk picture sweep deferred"),
        }
    }
    let rows: &Connection = conn;
    let judged = pictures.scan_turn(profile, |found| {
        let removable = match found {
            Found::Desk(desk) => rows
                .query_row(
                    "SELECT NOT EXISTS(SELECT 1 FROM work_environments WHERE id=?1)
                   AND NOT EXISTS(SELECT 1 FROM desk_held_cleanup WHERE raw_id=CAST(?1 AS BLOB))",
                    [desk.to_string()],
                    |row| row.get(0),
                )
                .map_err(db),
            Found::File {
                desk,
                name,
                mime,
                version,
                ..
            } => rows
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM work_environments WHERE id=?1 AND indexed=0)
                  OR EXISTS(SELECT 1 FROM desk_held_cleanup WHERE raw_id=CAST(?1 AS BLOB))",
                    [desk.to_string()],
                    |row| row.get::<_, bool>(0),
                )
                .map_err(db)
                .and_then(|protected| {
                    if protected {
                        return Ok(false);
                    }
                    picture_row(
                        rows,
                        &Picture {
                            desk: *desk,
                            name: name.clone(),
                            mime: *mime,
                            version: *version,
                        },
                    )
                    .map(|held| !held)
                }),
            Found::Temporary(_) => Ok(true),
        };
        removable.map_err(|_| std::io::Error::other("desk rows unavailable"))
    });
    if judged.is_err() {
        eprintln!("store: desk picture scan deferred");
    }
}

/// Which desks one erasure removes. Generations come from the meta counter
/// that every process start and session commit advances.
enum Doomed {
    One {
        id: WorkEnvironmentId,
        space: SpaceId,
        /// The content and incarnation the person confirmed.
        expected: WorkRevision,
    },
    /// A Space the latest committed session no longer holds; desks created
    /// before that commit.
    Space {
        profile: ProfileId,
        space: SpaceId,
        session: i64,
    },
    /// Spaces the latest committed session no longer holds; desks created
    /// before that commit and before this process opened.
    Missing {
        profile: ProfileId,
        kept: Vec<SpaceId>,
        session: i64,
        opened: i64,
    },
    /// Empty desks no window shows. `older` limits automatic tidying to
    /// desks made before this process opened.
    Untouched {
        profile: ProfileId,
        only: Option<WorkEnvironmentId>,
        keep: Vec<WorkEnvironmentId>,
        older: Option<i64>,
    },
}

fn id_list<T: ToString>(ids: &[T]) -> Result<String, WorkError> {
    serde_json::to_string(&ids.iter().map(ToString::to_string).collect::<Vec<_>>())
        .map_err(|_| WorkError::Invalid)
}

pub(in crate::hub) fn verify_desks(
    conn: &mut Connection,
    profile: ProfileId,
) -> rusqlite::Result<bool> {
    let tx = conn.transaction()?;
    let mut all_verified = true;
    let mut verification_changed = false;
    {
        let mut statement = tx.prepare(
            "SELECT rowid,CAST(id AS BLOB),incarnation IS NULL,indexed FROM work_environments ORDER BY rowid LIMIT ?1",
        )?;
        let mut rows = statement.query([MAX_DESKS_PER_PROFILE + 1])?;
        let mut count = 0;
        while let Some(row) = rows.next()? {
            count += 1;
            if count > MAX_DESKS_PER_PROFILE {
                return Err(rusqlite::Error::InvalidQuery);
            }
            let rowid: i64 = row.get(0)?;
            let raw = row
                .get_ref(1)?
                .as_blob()
                .map_err(|_| rusqlite::Error::InvalidQuery)?;
            let snapshot = canonical_desk_id(raw).and_then(|id| read_desk(&tx, profile, id).ok());
            all_verified &= snapshot.is_some();
            if let Some(snapshot) = &snapshot {
                index_refs(&tx, snapshot).map_err(|_| rusqlite::Error::InvalidQuery)?;
                reindex(&tx, snapshot.id, Some(&snapshot.title))
                    .map_err(|_| rusqlite::Error::InvalidQuery)?;
            }
            let missing_incarnation = row.get::<_, bool>(2)?;
            verification_changed |= missing_incarnation || !row.get::<_, bool>(3)?;
            let incarnation =
                missing_incarnation.then(|| WorkEnvironmentId::generate().to_string());
            tx.execute(
                "UPDATE work_environments SET indexed=?2,incarnation=coalesce(incarnation,?3) WHERE rowid=?1",
                params![rowid, snapshot.is_some(), incarnation],
            )?;
        }
    }
    tx.commit()?;
    Ok(all_verified && verification_changed)
}

pub(super) fn canonical_desk_id(row: &[u8]) -> Option<WorkEnvironmentId> {
    std::str::from_utf8(row)
        .ok()
        .and_then(WorkEnvironmentId::parse)
        .filter(|id| id.to_string().as_bytes() == row)
}

/// Stored desk ids, read as bytes; one that does not parse is held back and
/// counted, never fatal to its neighbours.
fn parse_ids(rows: Vec<Vec<u8>>) -> (Vec<WorkEnvironmentId>, u16) {
    let mut held = 0_u16;
    let mut ids = vec![];
    for row in rows {
        match canonical_desk_id(&row) {
            Some(id) => ids.push(id),
            None => held = held.saturating_add(1),
        }
    }
    (ids, held)
}

#[cfg(test)]
fn select_doomed(
    tx: &Transaction<'_>,
    doomed: &Doomed,
) -> Result<(Vec<WorkEnvironmentId>, bool, u16), WorkError> {
    select_doomed_with_media(tx, doomed, &ConfirmedRecordMedia::new())
}

fn select_doomed_with_media(
    tx: &Connection,
    doomed: &Doomed,
    media: &ConfirmedRecordMedia,
) -> Result<(Vec<WorkEnvironmentId>, bool, u16), WorkError> {
    let limit = MAX_DESKS_PER_PROFILE as i64 + 1;
    let rows =
        |sql: &str, args: &[&dyn rusqlite::ToSql]| -> Result<Vec<(i64, Vec<u8>)>, WorkError> {
            tx.prepare(sql)
                .map_err(db)?
                .query_map(args, |r| Ok((r.get(0)?, r.get(1)?)))
                .map_err(db)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(db)
        };
    let (profile, selected) = match doomed {
        Doomed::One { id, space, expected } => {
            let (stored_space, indexed): (String, bool) = tx
                .query_row(
                    "SELECT space_id,indexed FROM work_environments WHERE id=?1",
                    [id.to_string()],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .map_err(db)?
                .ok_or(WorkError::NotFound)?;
            if stored_space != space.to_string() {
                return Err(WorkError::NotFound);
            }
            if !indexed {
                return Err(WorkError::Unavailable);
            }
            if delete_confirmation(tx, *id, media)? != *expected {
                return Err(WorkError::Conflict);
            }
            return Ok((vec![*id], false, 0));
        }
        Doomed::Space { profile, space, session } => (*profile, rows(
            "SELECT rowid,CAST(id AS BLOB) FROM work_environments WHERE space_id=?1 AND (created_gen IS NULL OR created_gen<?2) ORDER BY id LIMIT ?3",
            &[&space.to_string(), session, &limit],
        )?),
        Doomed::Missing {
            profile,
            kept,
            session,
            opened,
        } => (*profile, rows(
            "SELECT rowid,CAST(id AS BLOB) FROM work_environments WHERE space_id NOT IN (SELECT value FROM json_each(?1)) AND (created_gen IS NULL OR (created_gen<?2 AND created_gen<?3)) ORDER BY id LIMIT ?4",
            &[&id_list(kept)?, session, opened, &limit],
        )?),
        Doomed::Untouched { profile, only, keep, older } => (*profile, rows(
            "SELECT rowid,CAST(id AS BLOB) FROM work_environments e WHERE revision=1 AND content_writes=0
                AND (?1 IS NULL OR id=?1) AND id NOT IN (SELECT value FROM json_each(?2))
                AND (?3 IS NULL OR created_gen<?3)
                AND NOT EXISTS (SELECT 1 FROM work_environment_selection s WHERE s.environment_id=e.id)
                AND CASE WHEN json_valid(body) THEN json_array_length(body,'$.elements')=0 AND json_array_length(body,'$.areas')=0 ELSE 0 END
                AND NOT EXISTS (SELECT 1 FROM work_environment_refs r WHERE r.environment_id=e.id)
                AND NOT EXISTS (SELECT 1 FROM agent_sessions s WHERE s.home_desk=e.id)
                AND NOT EXISTS (SELECT 1 FROM desk_searches s WHERE s.environment_id=e.id)
                AND NOT EXISTS (SELECT 1 FROM desk_pages p WHERE p.environment_id=e.id)
                AND NOT EXISTS (SELECT 1 FROM desk_pictures p WHERE p.environment_id=e.id)
             ORDER BY id LIMIT ?4",
            &[
                &only.map(|id| id.to_string()),
                &id_list(keep)?,
                older,
                &limit,
            ],
        )?),
    };
    if selected.len() > MAX_DESKS_PER_PROFILE {
        return Err(WorkError::Unavailable);
    }
    let mut ids = Vec::new();
    let mut held = 0_u16;
    let mut more = false;
    let missing = matches!(doomed, Doomed::Space { .. } | Doomed::Missing { .. });
    for (key, raw) in selected {
        if held::classify(tx, profile, key, |_| missing, false)?.held() {
            held = held.saturating_add(1);
            continue;
        }
        let id = canonical_desk_id(&raw).ok_or(WorkError::Unavailable)?;
        if ids.len() == MAX_DESKS_PER_ERASURE {
            more = true;
        } else {
            ids.push(id);
        }
    }
    Ok((ids, more, held))
}

const ERASED_REQUESTS_KEY: &str = "desk_erased_resource_requests";
const MAX_ERASED_REQUESTS: usize = 1000;
const MAX_ERASED_LEDGER_BYTES: usize = MAX_ERASED_REQUESTS * 256;

#[derive(Default, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct ErasedRequests {
    receipts: Vec<(String, String)>,
    retired_generation: Option<u64>,
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum StoredErasedRequests {
    Current(ErasedRequests),
    Legacy(Vec<(String, String)>),
}

pub(in crate::hub) enum ErasedRequest {
    Receipt(Vec<u8>),
    Retired,
    UnknownAssetHistory,
}

#[cfg(test)]
pub(in crate::hub) fn erased_request(
    conn: &Connection,
    request: &str,
) -> rusqlite::Result<Option<ErasedRequest>> {
    erased_request_for_asset(conn, request, false)
}

pub(in crate::hub) fn erased_request_for_asset(
    conn: &Connection,
    request: &str,
    unsigned_history_unknown: bool,
) -> rusqlite::Result<Option<ErasedRequest>> {
    let signed = signed_request_generation(conn, request)?;
    if unsigned_history_unknown && signed.is_none() {
        return Ok(Some(ErasedRequest::UnknownAssetHistory));
    }
    let ledger = erased_requests(conn)?;
    if let Some((_, digest)) = ledger.receipts.into_iter().find(|(id, _)| id == request) {
        return Ok(Some(ErasedRequest::Receipt(
            hex_bytes(&digest).ok_or(rusqlite::Error::InvalidQuery)?,
        )));
    }
    let retired = if let Some(sequence) = signed {
        let horizon = setting_u64(conn, RETIRED_MEDIA_SEQUENCE)?.unwrap_or(0);
        sequence <= horizon
    } else {
        request.starts_with(MEDIA_SEQUENCE_PREFIX)
            || ledger.retired_generation.is_some_and(|horizon| {
                request_generation(request).is_none_or(|generation| generation <= horizon)
            })
    };
    Ok(retired.then_some(ErasedRequest::Retired))
}

const MEDIA_SEQUENCE_PREFIX: &str = "fetched-sequence-";
const MEDIA_SEQUENCE: &str = "desk_media_sequence";
const MEDIA_SEQUENCE_KEY: &str = "desk_media_sequence_secret";
const RETIRED_MEDIA_SEQUENCE: &str = "desk_media_sequence_retired";

fn setting_u64(conn: &Connection, key: &str) -> rusqlite::Result<Option<u64>> {
    conn.query_row(
        "SELECT CASE WHEN length(value)<=20 THEN value END FROM settings WHERE key=?1",
        [key],
        |row| row.get::<_, String>(0),
    )
    .optional()?
    .map(|value| value.parse().map_err(|_| rusqlite::Error::InvalidQuery))
    .transpose()
}

fn set_text(conn: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    conn.execute("INSERT INTO settings(key,value) VALUES (?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![key, value])?;
    Ok(())
}

fn sequence_secret(conn: &Connection) -> rusqlite::Result<Option<String>> {
    conn.query_row(
        "SELECT CASE WHEN length(value)=52 THEN value END FROM settings WHERE key=?1",
        [MEDIA_SEQUENCE_KEY],
        |row| row.get(0),
    )
    .optional()
}

fn signed_media_request(secret: &str, sequence: u64) -> String {
    let mut hash = Sha256::new();
    hash.update(secret);
    hash.update(MEDIA_SEQUENCE_PREFIX);
    hash.update(sequence.to_be_bytes());
    format!("{MEDIA_SEQUENCE_PREFIX}{sequence}-{:x}", hash.finalize())
}

fn signed_request_generation(conn: &Connection, request: &str) -> rusqlite::Result<Option<u64>> {
    let Some((sequence, _)) = request
        .strip_prefix(MEDIA_SEQUENCE_PREFIX)
        .and_then(|text| text.split_once('-'))
    else {
        return Ok(None);
    };
    let Ok(sequence) = sequence.parse::<u64>() else {
        return Ok(None);
    };
    Ok(sequence_secret(conn)?
        .filter(|secret| signed_media_request(secret, sequence) == request)
        .map(|_| sequence))
}

fn record_retired_media_sequence(conn: &Connection, sequence: u64) -> rusqlite::Result<()> {
    let last = setting_u64(conn, RETIRED_MEDIA_SEQUENCE)?.unwrap_or(0);
    set_text(
        conn,
        RETIRED_MEDIA_SEQUENCE,
        &last.max(sequence).to_string(),
    )
}

pub(in crate::hub) fn issue_media_request(conn: &mut Connection) -> rusqlite::Result<String> {
    let tx = conn.transaction()?;
    let sequence = setting_u64(&tx, MEDIA_SEQUENCE)?
        .unwrap_or(0)
        .checked_add(1)
        .ok_or(rusqlite::Error::InvalidQuery)?;
    let secret = match sequence_secret(&tx)? {
        Some(secret) => secret,
        None => {
            let secret = format!(
                "{}{}",
                WorkEnvironmentId::generate(),
                WorkEnvironmentId::generate()
            );
            set_text(&tx, MEDIA_SEQUENCE_KEY, &secret)?;
            secret
        }
    };
    set_text(&tx, MEDIA_SEQUENCE, &sequence.to_string())?;
    tx.commit()?;
    Ok(signed_media_request(&secret, sequence))
}

pub(in crate::hub) fn retire_media_alias(
    tx: &Transaction<'_>,
    request: &str,
    resource: &str,
) -> rusqlite::Result<()> {
    if let Some(sequence) = signed_request_generation(tx, request)? {
        record_retired_media_sequence(tx, sequence)?;
    } else if tx.execute(
        "UPDATE user_resources SET unsigned_history_unknown=1 WHERE id=?1",
        [resource],
    )? != 1
    {
        return Err(rusqlite::Error::InvalidQuery);
    }
    if tx.execute(
        "DELETE FROM user_resource_receipts WHERE request_id=?1",
        [request],
    )? != 1
    {
        return Err(rusqlite::Error::InvalidQuery);
    }
    Ok(())
}

fn request_generation(request: &str) -> Option<u64> {
    let id = request
        .strip_prefix("media-admit-")
        .or_else(|| request.strip_prefix("media-import-"))?;
    let parsed = zephium_core::ids::ResourceId::parse(id)?;
    (parsed.to_string() == id)
        .then(|| ulid::Ulid::from(u128::from_be_bytes(parsed.bytes())).timestamp_ms())
}

fn erased_requests(conn: &Connection) -> rusqlite::Result<ErasedRequests> {
    let value = conn
        .query_row(
            "SELECT CASE WHEN length(CAST(value AS BLOB))<=?2 THEN value END FROM settings WHERE key=?1",
            params![ERASED_REQUESTS_KEY, MAX_ERASED_LEDGER_BYTES],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()?;
    let Some(value) = value else {
        return Ok(ErasedRequests::default());
    };
    let value = value.ok_or(rusqlite::Error::InvalidQuery)?;
    let ledger =
        match crate::bounded_json::from_str(&value).map_err(|_| rusqlite::Error::InvalidQuery)? {
            StoredErasedRequests::Current(ledger) => ledger,
            StoredErasedRequests::Legacy(receipts) => ErasedRequests {
                retired_generation: (receipts.len() == MAX_ERASED_REQUESTS).then_some(u64::MAX),
                receipts,
            },
        };
    if ledger.receipts.len() > MAX_ERASED_REQUESTS {
        return Err(rusqlite::Error::InvalidQuery);
    }
    let mut identities = HashSet::new();
    for (id, digest) in &ledger.receipts {
        if !zephium_core::resources::valid_request(id)
            || !identities.insert(id)
            || !super::super::media::valid_digest(digest)
        {
            return Err(rusqlite::Error::InvalidQuery);
        }
    }
    Ok(ledger)
}

fn encode_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn hex_bytes(text: &str) -> Option<Vec<u8>> {
    text.len()
        .is_multiple_of(2)
        .then(|| {
            (0..text.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
                .collect()
        })
        .flatten()
}

fn remember_erased_requests(tx: &Transaction<'_>, resource: &str) -> Result<(), WorkError> {
    let mut statement = tx
        .prepare("SELECT request_id,digest FROM user_resource_receipts WHERE resource_id=?1 AND retained=1 ORDER BY rowid")
        .map_err(db)?;
    let mut receipts = statement.query([resource]).map_err(db)?;
    let mut ledger = erased_requests(tx).map_err(db)?;
    let unknown = tx
        .query_row(
            "SELECT unsigned_history_unknown FROM user_resources WHERE id=?1",
            [resource],
            |row| row.get::<_, bool>(0),
        )
        .map_err(db)?;
    let mut changed = unknown && ledger.retired_generation != Some(u64::MAX);
    if unknown {
        ledger.retired_generation = Some(u64::MAX);
    }
    let mut window = VecDeque::from(std::mem::take(&mut ledger.receipts));
    let mut previous: HashSet<_> = window.iter().map(|(id, _)| id.clone()).collect();
    while let Some(row) = receipts.next().map_err(db)? {
        let request: String = row.get(0).map_err(db)?;
        let digest: Vec<u8> = row.get(1).map_err(db)?;
        if !zephium_core::resources::valid_request(&request) || digest.len() != 32 {
            return Err(WorkError::Unavailable);
        }
        changed = true;
        if previous.remove(&request) {
            window.retain(|(id, _)| *id != request);
        }
        window.push_back((request, encode_hex(&digest)));
        if window.len() > MAX_ERASED_REQUESTS {
            let (id, _) = window.pop_front().ok_or(WorkError::Unavailable)?;
            previous.remove(&id);
            if let Some(sequence) = signed_request_generation(tx, &id).map_err(db)? {
                record_retired_media_sequence(tx, sequence).map_err(db)?;
            } else {
                ledger.retired_generation = Some(u64::MAX);
            }
        }
    }
    if !changed {
        return Ok(());
    }
    ledger.receipts = window.into();
    let value = serde_json::to_string(&ledger).map_err(|_| WorkError::Invalid)?;
    if value.len() > MAX_ERASED_LEDGER_BYTES {
        return Err(WorkError::Capacity);
    }
    tx.execute(
        "INSERT INTO settings(key,value) VALUES (?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![ERASED_REQUESTS_KEY, value],
    )
    .map_err(db)?;
    Ok(())
}

const ERASED_WORK_FILTER_KEY: &str = "desk_erased_work_filter";
const ERASED_WORK_FILTER_BYTES: usize = 1024;

fn erased_work_filter(conn: &Connection) -> rusqlite::Result<Vec<u8>> {
    let stored = conn.query_row(
        "SELECT CASE WHEN length(CAST(value AS BLOB))=?2 THEN value END FROM settings WHERE key=?1",
        params![ERASED_WORK_FILTER_KEY, ERASED_WORK_FILTER_BYTES * 2],
        |row| row.get::<_, Option<String>>(0),
    ).optional()?;
    match stored {
        None => Ok(vec![0; ERASED_WORK_FILTER_BYTES]),
        Some(value) => value
            .as_deref()
            .and_then(hex_bytes)
            .ok_or(rusqlite::Error::InvalidQuery),
    }
}

fn work_filter_bits(work: WorkId) -> impl Iterator<Item = usize> {
    let hash = Sha256::digest(work.to_string());
    let offsets = [0, 2, 4, 6];
    offsets.into_iter().map(move |offset| {
        usize::from(u16::from_be_bytes([hash[offset], hash[offset + 1]]))
            % (ERASED_WORK_FILTER_BYTES * 8)
    })
}

fn mark_erased_work(filter: &mut [u8], work: WorkId) {
    for bit in work_filter_bits(work) {
        filter[bit / 8] |= 1 << (bit % 8);
    }
}

fn write_erased_work_filter(tx: &Transaction<'_>, filter: &[u8]) -> rusqlite::Result<()> {
    let value = encode_hex(filter);
    tx.execute(
        "INSERT INTO settings(key,value) VALUES (?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![ERASED_WORK_FILTER_KEY, value],
    )?;
    Ok(())
}

pub(super) fn retire_work(
    tx: &Transaction<'_>,
    work: WorkId,
    expected: WorkRevision,
) -> Result<(), WorkError> {
    if tx
        .execute(
            "DELETE FROM works WHERE id=?1 AND revision=?2",
            params![work.to_string(), expected.get() as i64],
        )
        .map_err(db)?
        != 1
    {
        return Err(WorkError::Conflict);
    }
    let mut filter = erased_work_filter(tx).map_err(db)?;
    mark_erased_work(&mut filter, work);
    write_erased_work_filter(tx, &filter).map_err(db)
}

fn requires_frame_custody(
    conn: &Connection,
    work: WorkId,
    filter: &[u8],
) -> Result<bool, WorkError> {
    let legacy: bool = conn
        .query_row(
            "SELECT legacy_frame_custody FROM works WHERE id=?1",
            [work.to_string()],
            |row| row.get(0),
        )
        .map_err(db)?;
    // False positives require execution evidence and never authorize a move.
    Ok(legacy || work_filter_bits(work).all(|bit| filter[bit / 8] & (1 << (bit % 8)) != 0))
}

/// The transaction of one erasure. What goes besides the desks is decided
/// here from reference rows: objectives and fetched media no other desk
/// references. While any other desk's references are unknown, nothing
/// shared goes at all. `custody` says whether an erased work may still have
/// protected record media that a capable store must remove later.
pub(in crate::hub) fn record_media_cleanup(
    conn: &Connection,
    work: WorkId,
    protected: bool,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO desk_record_media_cleanup VALUES (?1,?2)
         ON CONFLICT(work_id) DO UPDATE SET protected_media=max(protected_media,excluded.protected_media)",
        params![work.to_string(), protected],
    )?;
    Ok(())
}

fn delete_fetched(tx: &Transaction<'_>, target: &str) -> Result<(), WorkError> {
    remember_erased_requests(tx, target)?;
    tx.execute(
        "DELETE FROM user_resource_receipts WHERE resource_id=?1",
        [target],
    )
    .map_err(db)?;
    tx.execute(
        "DELETE FROM user_resources WHERE id=?1 AND kind='media'",
        [target],
    )
    .map_err(db)?;
    Ok(())
}

fn fetched_cleanup_proof(fingerprint: [u8; 32], unlink_blob: bool) -> String {
    let mut hash = Sha256::new();
    hash.update(b"desk fetched cleanup");
    hash.update(fingerprint);
    hash.update([u8::from(unlink_blob)]);
    encode_hex(&hash.finalize())
}

// A row with erasure authority can only be written from a matched delete set.
fn queue_fetched(
    tx: &Transaction<'_>,
    desk: WorkEnvironmentId,
    target: &FetchedTarget,
) -> Result<(), WorkError> {
    if !target.may_erase() {
        return Ok(());
    }
    if delete_set::fetched_fingerprint(tx, &target.id)? != target.fingerprint {
        return Err(WorkError::Conflict);
    }
    let written = tx
        .execute(
            "INSERT OR IGNORE INTO desk_fetched_cleanup(resource_id,environment_id) VALUES (?1,?2)",
            params![target.id, desk.to_string()],
        )
        .map_err(db)?;
    if written == 1 {
        set_text(
            tx,
            &format!("desk_fetched_confirmation-{}", target.id),
            &fetched_cleanup_proof(target.fingerprint, target.unlink_blob),
        )
        .map_err(db)?;
    }
    Ok(())
}

pub(in crate::hub) fn resume_fetched_cleanup(
    conn: &mut Connection,
    after: &mut Option<String>,
    full_pass: bool,
) -> Result<bool, WorkError> {
    use delete_set::ResourceInventory;
    use zephium_core::resources::MAX_RESOURCES;
    let tx = conn.transaction().map_err(db)?;
    let limit = if full_pass {
        MAX_RESOURCES + 1
    } else {
        MAX_DESKS_PER_ERASURE
    };
    let cursor = if full_pass { None } else { after.as_deref() };
    let pending = tx
        .prepare_cached(
            "SELECT q.resource_id,CASE WHEN length(CAST(c.value AS BLOB))=64 THEN CAST(c.value AS BLOB) END
             FROM desk_fetched_cleanup q
             LEFT JOIN settings c ON c.key='desk_fetched_confirmation-'||q.resource_id
             WHERE (?1 IS NULL OR q.resource_id>?1) ORDER BY q.resource_id LIMIT ?2",
        )
        .map_err(db)?
        .query_map(params![cursor, limit], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, Option<Vec<u8>>>(1)?))
        })
        .map_err(db)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db)?;
    if full_pass && pending.len() > MAX_RESOURCES {
        return Err(WorkError::Capacity);
    }
    *after = if !full_pass && pending.len() == limit {
        pending.last().map(|(id, _)| id.clone())
    } else {
        None
    };
    if pending.is_empty() {
        return Ok(false);
    }
    let unknown_desks: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM work_environments WHERE indexed=0)",
            [],
            |row| row.get(0),
        )
        .map_err(db)?;
    let mut inventory = ResourceInventory::load(&tx)?;
    let mut retired = false;
    for (target, confirmed) in pending {
        let held: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM work_environment_refs r
             JOIN work_environments e ON e.id=r.environment_id
             WHERE r.kind='resource' AND r.target=?1 AND e.indexed=1)",
                [&target],
                |row| row.get(0),
            )
            .map_err(db)?;
        match inventory.ownership(&target) {
            ownership if held || matches!(ownership, FetchedOwnership::Other) => {
                tx.execute(
                    "DELETE FROM desk_fetched_cleanup WHERE resource_id=?1",
                    [&target],
                )
                .map_err(db)?;
            }
            FetchedOwnership::Exclusive(digest) if !unknown_desks => {
                if let Some(confirmed) = confirmed {
                    let fingerprint = delete_set::fetched_fingerprint(&tx, &target)?;
                    let holders = inventory.blob_holders(&digest)?;
                    if fetched_cleanup_proof(fingerprint, true).as_bytes() == confirmed
                        || (*holders > 1
                            && fetched_cleanup_proof(fingerprint, false).as_bytes() == confirmed)
                    {
                        delete_fetched(&tx, &target)?;
                        *holders -= 1;
                        retired = true;
                    }
                }
            }
            _ => {}
        }
    }
    tx.commit().map_err(db)?;
    Ok(retired)
}

struct MediaCustody {
    pending: bool,
    protected: bool,
}

impl From<(bool, bool)> for MediaCustody {
    fn from((pending, protected): (bool, bool)) -> Self {
        Self { pending, protected }
    }
}

#[cfg(test)]
fn commit_erasure(
    conn: &mut Connection,
    doomed: &Doomed,
    custody: impl Fn(WorkId) -> bool,
) -> Result<DeskErasure, WorkError> {
    commit_erasure_with_media(conn, doomed, &ConfirmedRecordMedia::new(), |work| {
        (custody(work), false).into()
    })
}

fn commit_erasure_with_media(
    conn: &mut Connection,
    doomed: &Doomed,
    record_media: &ConfirmedRecordMedia,
    custody: impl Fn(WorkId) -> MediaCustody,
) -> Result<DeskErasure, WorkError> {
    let tx = conn.transaction().map_err(unavailable)?;
    let (desks, more, held) = select_doomed_with_media(&tx, doomed, record_media)?;
    if desks.is_empty() {
        return Ok(DeskErasure {
            held,
            more,
            ..DeskErasure::default()
        });
    }
    let set = DeleteSet::load(&tx, &desks)?;
    require_idle_desk_works(&tx, set.guarded_works.iter().copied().map(Ok))?;
    let mut works = Vec::new();
    let mut media = Vec::new();
    let mut blobs = set.blobs;
    for (work, current) in set.works {
        retire_work(&tx, work, current)?;
        works.push(work);
    }
    let confirmed = matches!(doomed, Doomed::One { .. });
    let mut deferred = Vec::new();
    for target in &set.fetched {
        if !target.may_erase() {
            continue;
        }
        match &target.ownership {
            FetchedOwnership::Exclusive(digest) if !set.unknown_desks => {
                delete_fetched(&tx, &target.id)?;
                if blobs.remove(digest) {
                    media.push(digest.clone());
                }
            }
            _ if confirmed => deferred.push(target),
            _ => {}
        }
    }
    let owed: Vec<_> = works.iter().map(|work| (*work, custody(*work))).collect();
    let recorded = now_ms()?;
    for (index, desk) in desks.iter().enumerate() {
        let key = desk.to_string();
        // An entry an older incarnation left is claimed, keeping its works.
        let works_pending = index == 0 && owed.iter().any(|(_, owed)| owed.pending);
        tx.execute(
            "INSERT INTO desk_erasure(environment_id,recorded_ms,files_done,works_done) VALUES (?1,?2,0,?3)
             ON CONFLICT(environment_id) DO UPDATE SET files_done=0,works_done=min(works_done,excluded.works_done)",
            params![key, recorded, !works_pending],
        )
        .map_err(db)?;
    }
    for target in deferred {
        queue_fetched(&tx, desks[0], target)?;
    }
    if set.unknown_desks {
        for desk in &desks {
            remember_held_refs(&tx, *desk)?;
        }
    }
    for desk in &desks {
        let key = desk.to_string();
        if tx
            .execute("DELETE FROM work_environments WHERE id=?1", [&key])
            .map_err(db)?
            != 1
        {
            return Err(WorkError::Conflict);
        }
    }
    for (work, owed) in &owed {
        tx.execute(
            "INSERT INTO desk_erasure_works(environment_id,work_id,media_done) VALUES (?1,?2,?3)
             ON CONFLICT(environment_id,work_id) DO UPDATE SET media_done=min(media_done,excluded.media_done)",
            params![desks[0].to_string(), work.to_string(), !owed.pending],
        )
        .map_err(db)?;
        if owed.pending {
            let fingerprints = record_media
                .get(work)
                .map(Vec::as_slice)
                .unwrap_or_default();
            let encoded = encode_hex(fingerprints.as_flattened());
            if encoded.len() > MAX_CONFIRMED_MEDIA_HEX_BYTES {
                return Err(WorkError::Capacity);
            }
            tx.execute(
                "INSERT OR IGNORE INTO settings VALUES (?1,?2)",
                params![
                    format!("desk_record_media_confirmation-{}-{work}", desks[0]),
                    encoded
                ],
            )
            .map_err(db)?;
        }
        if owed.protected {
            tx.execute(
                "INSERT OR IGNORE INTO desk_protected_erasure VALUES (?1,?2)",
                params![desks[0].to_string(), work.to_string()],
            )
            .map_err(db)?;
        }
    }
    tx.commit().map_err(|_| WorkError::OutcomeUnknown)?;
    Ok(DeskErasure {
        desks,
        works,
        media,
        files_pending: true,
        more,
        held,
    })
}

fn require_idle_desk_works(
    conn: &Connection,
    works: impl IntoIterator<Item = Result<(WorkId, WorkRevision), WorkError>>,
) -> Result<(), WorkError> {
    let mut running = false;
    for work in works {
        let (id, revision) = work?;
        running |= runtime_store::desk_work_running(conn, id, revision)?;
    }
    if running {
        return Err(WorkError::Running);
    }
    Ok(())
}

fn read_search(row: &rusqlite::Row<'_>) -> rusqlite::Result<Option<DeskSearch>> {
    read_search_body(row, None)
}

fn read_search_body(
    row: &rusqlite::Row<'_>,
    fallback: Option<&DeskSearchBody>,
) -> rusqlite::Result<Option<DeskSearch>> {
    let id: Option<String> = row.get(0)?;
    let text: Option<String> = row.get(1)?;
    let kind: String = row.get(2)?;
    let engine: String = row.get(3)?;
    let asked: i64 = row.get(4)?;
    let body = row
        .get::<_, Option<String>>(5)?
        .and_then(|body| DeskSearchBody::new(body).ok());
    let body = body.or_else(|| fallback.cloned());
    let parsed = (|| {
        let search = DeskSearch {
            id: SearchId::parse(&id?)?,
            text: text?,
            kind: parse_kind(&kind)?,
            engine: SearchEngine::from_id(&engine)?,
            asked_ms: stored_millis(asked)?,
            body: body?,
        };
        search.validate().ok().map(|()| search)
    })();
    Ok(parsed)
}

fn read_page(row: &rusqlite::Row<'_>) -> rusqlite::Result<Option<DeskPage>> {
    let text = |col: usize| row.get_ref(col).ok()?.as_str_or_null().ok();
    let slot: Option<i64> = row.get(3)?;
    let opened: i64 = row.get(9)?;
    let closed: Option<i64> = row.get(10)?;
    let parsed = (|| {
        let mut page = DeskPage {
            pinned: row.get(12).ok()?,
            scroll: row.get(13).ok()?,
            id: DeskPageId::parse(text(0)??)?,
            search: match text(1)? {
                Some(search) => Some(SearchId::parse(search)?),
                None => None,
            },
            parent: match text(2)? {
                Some(parent) => Some(DeskPageId::parse(parent)?),
                None => None,
            },
            row: match (slot, text(4)?) {
                (Some(slot), Some(entry)) if entry.len() <= MAX_DESK_ROW_ENTRY_BYTES => {
                    Some(PageRow {
                        slot: u8::try_from(slot).ok()?,
                        entry: entry.to_owned(),
                    })
                }
                (None, None) => None,
                _ => return None,
            },
            tab: match text(5)? {
                Some(tab) => Some(ItemId::parse(tab).filter(|id| id.to_string() == tab)?),
                None => None,
            },
            agent: match text(11)? {
                Some(origin) => {
                    let (work, step) = origin.split_once('/')?;
                    let parsed = (WorkId::parse(work)?, WorkStepId::parse(step)?);
                    if parsed.0.to_string() != work || parsed.1.to_string() != step {
                        return None;
                    }
                    Some(parsed)
                }
                None => None,
            },
            url: text(6)??.to_owned(),
            title: text(7)??.to_owned(),
            host: text(8)??.to_owned(),
            opened_ms: stored_millis(opened)?,
            closed_ms: match closed {
                Some(closed) => Some(stored_millis(closed)?),
                None => None,
            },
        };
        page.validate().ok()?;
        if page.tab.is_none() && page.closed_ms.is_none() {
            page.closed_ms = Some(page.opened_ms);
        }
        Some(page)
    })();
    Ok(parsed)
}

fn read_desk_rows<T>(
    mut rows: rusqlite::Rows<'_>,
    decode: impl Fn(&rusqlite::Row<'_>) -> rusqlite::Result<Option<T>>,
) -> Result<(Vec<T>, u16), WorkError> {
    let mut found = Vec::new();
    let mut unreadable = 0_u16;
    while let Some(row) = rows.next().map_err(db)? {
        match decode(row) {
            Ok(Some(value)) => found.push(value),
            _ => unreadable = unreadable.saturating_add(1),
        }
    }
    Ok((found, unreadable))
}

fn desk_searches(
    conn: &Connection,
    id: WorkEnvironmentId,
) -> Result<(Vec<DeskSearch>, u16), WorkError> {
    desk_search_rows(conn, id, read_search)
}

fn desk_search_rows(
    conn: &Connection,
    id: WorkEnvironmentId,
    decode: impl Fn(&rusqlite::Row<'_>) -> rusqlite::Result<Option<DeskSearch>>,
) -> Result<(Vec<DeskSearch>, u16), WorkError> {
    let mut searches = conn.prepare(
        "SELECT CASE WHEN length(CAST(id AS BLOB))=16 THEN id END, CASE WHEN length(CAST(text AS BLOB))<=?2 THEN text END, kind, engine, asked_ms, CASE WHEN length(CAST(body AS BLOB))<=?3 THEN body ELSE X'' END FROM desk_searches WHERE environment_id=?1 ORDER BY asked_ms,id LIMIT ?4",
    ).map_err(db)?;
    let rows = searches
        .query(params![
            id.to_string(),
            MAX_DESK_SEARCH_TEXT_BYTES as i64,
            MAX_DESK_SEARCH_BODY_BYTES as i64,
            MAX_DESK_SEARCHES as i64,
        ])
        .map_err(db)?;
    read_desk_rows(rows, decode)
}

const PAGE_COLUMNS: &str = "CASE WHEN length(CAST(p.id AS BLOB))=26 THEN p.id END,
    CASE WHEN p.search_id IS NULL OR length(CAST(p.search_id AS BLOB))=16 THEN p.search_id ELSE X'' END,
    CASE WHEN p.parent_id IS NULL OR length(CAST(p.parent_id AS BLOB))=26 THEN p.parent_id ELSE X'' END,
    p.row_slot,
    CASE WHEN p.row_entry IS NULL OR length(CAST(p.row_entry AS BLOB))<=?4 THEN p.row_entry ELSE X'' END,
    CASE WHEN p.tab_id IS NULL OR length(CAST(p.tab_id AS BLOB))=26 THEN p.tab_id ELSE X'' END,
    CASE WHEN length(CAST(p.url AS BLOB))<=?1 THEN p.url END,
    CASE WHEN length(CAST(p.title AS BLOB))<=?2 THEN p.title END,
    CASE WHEN length(CAST(p.host AS BLOB))<=?3 THEN p.host END,
    p.opened_ms,p.closed_ms";
const PAGE_AGENT_ORIGIN: &str =
    "CASE WHEN p.agent_origin IS NULL OR length(CAST(p.agent_origin AS BLOB))=53
          THEN p.agent_origin ELSE X'' END";

pub(super) fn desk_pages(
    conn: &Connection,
    id: WorkEnvironmentId,
) -> Result<(Vec<DeskPage>, u16), WorkError> {
    let version: i64 = conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(db)?;
    let origin = if version >= 45 {
        PAGE_AGENT_ORIGIN
    } else {
        "NULL"
    };
    let frame_state = if version >= 54 {
        "p.pinned,p.scroll"
    } else {
        "0,0"
    };
    let mut pages = conn.prepare_cached(&format!(
        "SELECT {PAGE_COLUMNS},{origin},{frame_state} FROM desk_pages p WHERE p.environment_id=?5 ORDER BY p.opened_ms,p.id LIMIT ?6"
    )).map_err(db)?;
    let rows = pages
        .query(params![
            MAX_DESK_PAGE_URL_BYTES,
            MAX_DESK_PAGE_TITLE_BYTES,
            MAX_DESK_PAGE_HOST_BYTES,
            MAX_DESK_ROW_ENTRY_BYTES,
            id.to_string(),
            MAX_DESK_PAGES,
        ])
        .map_err(db)?;
    read_desk_rows(rows, read_page)
}

fn claimed_pages(conn: &Connection) -> Result<rusqlite::CachedStatement<'_>, WorkError> {
    conn.prepare_cached(&format!(
        "SELECT {PAGE_COLUMNS},{PAGE_AGENT_ORIGIN},p.pinned,p.scroll,
                CASE WHEN length(CAST(e.id AS BLOB))=26 THEN e.id END,
                CASE WHEN length(CAST(e.space_id AS BLOB))=26 THEN e.space_id END
         FROM desk_pages p JOIN work_environments e ON e.id=p.environment_id
         WHERE p.tab_id IS NOT NULL AND e.indexed=1 ORDER BY p.environment_id,p.id"
    ))
    .map_err(db)
}

fn read_tab_page(profile: ProfileId, row: &rusqlite::Row<'_>) -> Option<DeskTabPage> {
    let page = read_page(row).ok().flatten()?;
    let raw_desk = row.get_ref(14).ok()?.as_str().ok()?;
    let desk = WorkEnvironmentId::parse(raw_desk).filter(|id| id.to_string() == raw_desk)?;
    let raw_space = row.get_ref(15).ok()?.as_str().ok()?;
    let space = SpaceId::parse(raw_space).filter(|id| id.to_string() == raw_space)?;
    Some(DeskTabPage {
        profile,
        desk,
        space,
        page,
    })
}

const PAGE_LIMITS: [usize; 4] = [
    MAX_DESK_PAGE_URL_BYTES,
    MAX_DESK_PAGE_TITLE_BYTES,
    MAX_DESK_PAGE_HOST_BYTES,
    MAX_DESK_ROW_ENTRY_BYTES,
];

fn tab_pages(
    conn: &Connection,
    profile: ProfileId,
    live: Vec<ItemId>,
    limit: usize,
) -> Result<DeskTabPages, WorkError> {
    let live: HashSet<_> = live.into_iter().collect();
    let mut statement = claimed_pages(conn)?;
    let mut rows = statement
        .query(rusqlite::params_from_iter(PAGE_LIMITS))
        .map_err(db)?;
    let mut claims = HashMap::new();
    let mut result = DeskTabPages::default();
    while let Some(row) = rows.next().map_err(db)? {
        let tab = row
            .get_ref(5)
            .ok()
            .and_then(|raw| raw.as_str().ok())
            .and_then(ItemId::parse);
        let record = read_tab_page(profile, row);
        if record.is_none() {
            result.unreadable = result.unreadable.saturating_add(1);
        }
        if let Some(tab) = tab.filter(|tab| live.contains(tab)) {
            claims
                .entry(tab)
                .and_modify(|owner| *owner = None)
                .or_insert(record);
        }
    }
    result.pages = claims.into_values().flatten().collect();
    result
        .pages
        .sort_unstable_by_key(|record| (record.desk, record.page.id));
    result.truncated = result.pages.len() > limit;
    result.pages.truncate(limit);
    Ok(result)
}

fn detach_page(
    tx: &Transaction<'_>,
    environment: WorkEnvironmentId,
    page: DeskPageId,
    tab: ItemId,
    closed_ms: i64,
) -> Result<(), WorkError> {
    tx.execute(
        "UPDATE desk_pages SET closed_ms=MAX(opened_ms,?4),tab_id=NULL
         WHERE environment_id=?1 AND id=?2 AND tab_id=?3",
        params![
            environment.to_string(),
            page.to_string(),
            tab.to_string(),
            closed_ms
        ],
    )
    .map_err(db)?;
    Ok(())
}

const MAX_DESK_CLAIMS: usize = MAX_DESKS_PER_PROFILE * MAX_DESK_PAGES;

fn reconcile_tab_claims(
    tx: &Transaction<'_>,
    profile: ProfileId,
    agreements: Vec<(ItemId, TabDesk)>,
) -> Result<DeskTabClaims, WorkError> {
    let count = agreements.len();
    let agreements: HashMap<_, _> = agreements.into_iter().collect();
    if agreements.len() != count
        || agreements
            .values()
            .any(|binding| binding.profile != profile)
    {
        return Err(WorkError::Invalid);
    }
    let mut statement = tx
        .prepare_cached(
            "SELECT CASE WHEN length(CAST(p.tab_id AS BLOB))=26 THEN p.tab_id END,
                CASE WHEN length(CAST(p.id AS BLOB))=26 THEN p.id END,
                CASE WHEN length(CAST(e.id AS BLOB))=26 THEN e.id END,
                CASE WHEN length(CAST(e.space_id AS BLOB))=26 THEN e.space_id END, p.search_id IS NOT NULL AND (p.row_slot IS NOT NULL OR p.parent_id IS NOT NULL), p.pinned
         FROM desk_pages p JOIN work_environments e ON e.id=p.environment_id
         WHERE p.tab_id IS NOT NULL AND e.indexed=1 LIMIT ?1",
        )
        .map_err(db)?;
    let mut rows = statement.query([MAX_DESK_CLAIMS + 1]).map_err(db)?;
    let mut matched = HashMap::new();
    let mut map_tabs = Vec::new();
    let mut seen = HashSet::new();
    let mut stale = Vec::new();
    for index in 0..=MAX_DESK_CLAIMS {
        let Some(row) = rows.next().map_err(db)? else {
            break;
        };
        if index == MAX_DESK_CLAIMS {
            return Err(WorkError::Capacity);
        }
        let text = |column| row.get_ref(column).ok()?.as_str().ok();
        let Some((raw, tab)) = text(0).and_then(|raw| Some((raw, ItemId::parse(raw)?))) else {
            continue;
        };
        let duplicate = agreements.contains_key(&tab) && !seen.insert(tab);
        if duplicate {
            if let Some(prior) = matched.remove(&tab) {
                stale.push((tab, prior));
            }
        }
        let identity = (|| {
            let page = text(1).and_then(DeskPageId::parse)?;
            let desk = text(2).and_then(WorkEnvironmentId::parse)?;
            let space = text(3).and_then(SpaceId::parse)?;
            (tab.to_string() == raw
                && text(1) == Some(page.to_string().as_str())
                && text(2) == Some(desk.to_string().as_str())
                && text(3) == Some(space.to_string().as_str()))
            .then_some(TabDesk {
                profile,
                space,
                desk,
                page,
            })
        })();
        let Some(identity) = identity else { continue };
        if !duplicate && agreements.get(&tab) == Some(&identity) {
            matched.insert(tab, identity);
            if row.get::<_, bool>(4).map_err(db)? {
                map_tabs.push((tab, row.get(5).map_err(db)?));
            }
        } else {
            stale.push((tab, identity));
        }
    }
    drop(rows);
    let mut clear = tx
        .prepare_cached(
            "UPDATE desk_pages SET tab_id=NULL WHERE environment_id=?1 AND id=?2 AND tab_id=?3",
        )
        .map_err(db)?;
    for (tab, binding) in stale {
        clear
            .execute(params![
                binding.desk.to_string(),
                binding.page.to_string(),
                tab.to_string()
            ])
            .map_err(db)?;
    }
    let desks: HashSet<_> = matched
        .values()
        .map(|binding| (binding.space, binding.desk))
        .collect();
    let mut names = Vec::new();
    let listed = desks
        .into_iter()
        .filter_map(|(space, desk)| {
            let snapshot = read_desk(tx, profile, desk)
                .ok()
                .filter(|s| s.space == space)?;
            let name = if snapshot.title.is_empty() {
                summary(tx, snapshot)
                    .ok()
                    .and_then(|s| s.display_name().map(str::to_owned))
            } else {
                Some(snapshot.title)
            };
            if let Some(name) = name {
                names.push((desk, name));
            }
            Some((space, desk))
        })
        .collect();
    Ok(DeskTabClaims {
        map_tabs: map_tabs
            .into_iter()
            .filter(|(tab, _)| matched.contains_key(tab))
            .collect(),
        names,
        agreements: matched.into_iter().collect(),
        listed,
    })
}

fn read_record(
    conn: &Connection,
    id: WorkEnvironmentId,
    media: &ConfirmedRecordMedia,
) -> Result<DeskRecord, WorkError> {
    let key = id.to_string();
    let (space, dropped): (String, bool) = conn
        .query_row(
            "SELECT space_id,pictures_dropped FROM work_environments WHERE id=?1",
            [&key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(db)?
        .ok_or(WorkError::NotFound)?;
    let (searches, bad_searches) = desk_searches(conn, id)?;
    let (pages, bad_pages) = desk_pages(conn, id)?;
    Ok(DeskRecord {
        id,
        space: SpaceId::parse(&space).ok_or(WorkError::Unavailable)?,
        revision: delete_confirmation(conn, id, media)?,
        searches,
        pages,
        pictures_dropped: dropped,
        unreadable: bad_searches
            .saturating_add(bad_pages)
            .saturating_add(list_pictures(conn, id)?.1),
    })
}

pub(super) fn reserve_desk_revision(
    tx: &Transaction<'_>,
    environment: WorkEnvironmentId,
    semantic: i64,
    content_increment: i64,
) -> Result<(), WorkError> {
    let writes: i64 = tx
        .query_row(
            "SELECT content_writes FROM work_environments WHERE id=?1",
            [environment.to_string()],
            |r| r.get(0),
        )
        .map_err(db)?;
    semantic
        .checked_add(writes)
        .and_then(|combined| combined.checked_add(content_increment))
        .ok_or(WorkError::Capacity)?;
    Ok(())
}

fn content_written(tx: &Transaction<'_>, environment: WorkEnvironmentId) -> Result<(), WorkError> {
    let semantic: i64 = tx
        .query_row(
            "SELECT revision FROM work_environments WHERE id=?1",
            [environment.to_string()],
            |r| r.get(0),
        )
        .map_err(db)?;
    reserve_desk_revision(tx, environment, semantic, 1)?;
    tx.execute(
        "UPDATE work_environments SET content_writes=content_writes+1 WHERE id=?1",
        [environment.to_string()],
    )
    .map_err(db)?;
    Ok(())
}

fn require_tab_claim(conn: &Connection, binding: TabDesk, tab: ItemId) -> Result<(), WorkError> {
    let roster = tab_pages(conn, binding.profile, vec![tab], 1)?;
    if roster
        .pages
        .iter()
        .any(|record| record.agreement() == binding)
    {
        Ok(())
    } else {
        Err(WorkError::Conflict)
    }
}

pub(in crate::hub) fn remove_session_placement(
    tx: &Transaction<'_>,
    profile: ProfileId,
    id: WorkEnvironmentId,
    session: &str,
) -> Result<(), WorkError> {
    let mut snapshot = read_desk(tx, profile, id)?;
    let element = snapshot.elements.iter().find(|e| {
        matches!(&e.reference, WorkEnvironmentReference::Session { session: id } if id == session)
    });
    if let Some(element) = element {
        snapshot.remove_element(element.id)?;
        snapshot.revision = snapshot.revision.next()?;
        super::environment_store::write(tx, &snapshot, false)?;
    }
    Ok(())
}

pub(in crate::hub) fn place_new_session(
    tx: &Transaction<'_>,
    profile: ProfileId,
    id: WorkEnvironmentId,
    session: &str,
    near: Option<DeskPoint>,
) -> Result<Option<DeskPoint>, WorkError> {
    canvas::place_session(tx, profile, id, session, near)
}

fn require_desk(conn: &Connection, id: WorkEnvironmentId) -> Result<(), WorkError> {
    if desk_exists(conn, id)? {
        Ok(())
    } else {
        Err(WorkError::NotFound)
    }
}

/// The desk a search or page row belongs to.
fn holder(tx: &Transaction<'_>, table: &str, id: &str) -> Result<Option<String>, WorkError> {
    let sql = match table {
        "desk_searches" => "SELECT environment_id FROM desk_searches WHERE id=?1",
        "desk_pages" => "SELECT environment_id FROM desk_pages WHERE id=?1",
        _ => return Err(WorkError::Invalid),
    };
    tx.query_row(sql, [id], |r| r.get(0)).optional().map_err(db)
}

fn save_search(
    tx: &Transaction<'_>,
    environment: WorkEnvironmentId,
    search: &DeskSearch,
) -> Result<(), WorkError> {
    save_search_from(tx, environment, search, None)
}

fn save_search_from(
    tx: &Transaction<'_>,
    environment: WorkEnvironmentId,
    search: &DeskSearch,
    source: Option<&str>,
) -> Result<(), WorkError> {
    require_desk(tx, environment)?;
    let key = environment.to_string();
    let values = params![
        search.id.to_string(),
        key,
        search.text,
        kind_name(search.kind)?,
        search.engine.id(),
        millis(search.asked_ms)?,
        search.body.as_str()
    ];
    let changed = match holder(tx, "desk_searches", &search.id.to_string())? {
        Some(holder) if holder != key => return Err(WorkError::Conflict),
        Some(_) => tx.execute(
            "UPDATE desk_searches SET text=?3,kind=?4,engine=?5,asked_ms=?6,body=?7 WHERE id=?1 AND environment_id=?2",
            values,
        ),
        None => {
            let count = tx.execute(
                "INSERT INTO desk_searches(id,environment_id,text,kind,engine,asked_ms,body) VALUES (?1,?2,?3,?4,?5,?6,?7)",
                values,
            ).map_err(db)?;
            if search.kind != SearchKind::Address {
                threads::record(tx, &key, &search.id.to_string(), &search.text,
                    millis(search.asked_ms)?, source, true).map_err(db)?;
            }
            Ok(count)
        }
    }
    .map_err(db)?;
    if changed != 1 {
        return Err(WorkError::Conflict);
    }
    tx.execute(
        "INSERT OR IGNORE INTO work_environment_refs(environment_id,kind,target) VALUES (?1,'search',?2)",
        params![key, search.id.to_string()],
    )
    .map_err(db)?;
    content_written(tx, environment)?;
    reindex(tx, environment, None)
}

fn save_page(
    tx: &Transaction<'_>,
    environment: WorkEnvironmentId,
    page: &DeskPage,
) -> Result<(), WorkError> {
    require_desk(tx, environment)?;
    if let Some(search) = page.search {
        if !search_on_desk(tx, environment, search)? {
            return Err(WorkError::NotFound);
        }
    }
    if let Some(parent) = page.parent {
        if !page_on_desk(tx, environment, parent)? {
            return Err(WorkError::NotFound);
        }
    }
    let id = page.id.to_string();
    let tab = page.tab.map(|tab| tab.to_string());
    if let Some(tab) = &tab {
        tx.execute(
            "UPDATE desk_pages SET tab_id=NULL WHERE tab_id=?1 AND id!=?2",
            params![tab, id],
        )
        .map_err(db)?;
    }
    let key = environment.to_string();
    let search = page.search.map(|s| s.to_string());
    let parent = page.parent.map(|p| p.to_string());
    let slot = page.row.as_ref().map(|row| i64::from(row.slot));
    let entry = page.row.as_ref().map(|row| &row.entry);
    let opened = millis(page.opened_ms)?;
    let agent_origin = page.agent.map(|(work, step)| format!("{work}/{step}"));
    let values = params![
        id,
        key,
        search,
        parent,
        slot,
        entry,
        tab,
        page.url,
        page.title,
        page.host,
        opened,
        page.closed_ms.map(millis).transpose()?,
        agent_origin,
    ];
    let previous = holder(tx, "desk_pages", &id)?;
    if previous.as_ref().is_some_and(|holder| holder != &key) {
        return Err(WorkError::Conflict);
    }
    let (same_content, same_origin) = if previous.is_some() {
        tx.query_row(
            "SELECT search_id IS ?3 AND parent_id IS ?4 AND row_slot IS ?5 AND row_entry IS ?6
                    AND url IS ?7 AND title IS ?8 AND host IS ?9 AND opened_ms IS ?10,
                    agent_origin IS ?11
             FROM desk_pages WHERE id=?1 AND environment_id=?2",
            params![
                id,
                key,
                search,
                parent,
                slot,
                entry,
                page.url,
                page.title,
                page.host,
                opened,
                agent_origin
            ],
            |row| Ok((row.get::<_, bool>(0)?, row.get::<_, bool>(1)?)),
        )
        .map_err(db)?
    } else {
        (false, false)
    };
    if let Some((work, step)) = page.agent.filter(|_| !same_origin) {
        if owner_of(tx, work)? != Some(environment) || !runtime_store::has_step(tx, work, step)? {
            return Err(WorkError::Conflict);
        }
    }
    let content_changed = !same_content || !same_origin;
    if content_changed {
        content_written(tx, environment)?;
    }
    if previous.is_some() && !same_content {
        tx.execute(
            "DELETE FROM page_frames WHERE page=?1 AND EXISTS(SELECT 1 FROM desk_pages WHERE id=?1 AND url!=?2)",
            params![page.id.to_string(), page.url],
        ).map_err(db)?;
    }
    let changed = match previous {
        Some(_) => tx.execute(
            "UPDATE desk_pages SET scroll=CASE WHEN url=?8 THEN scroll ELSE 0 END,search_id=?3,parent_id=?4,row_slot=?5,row_entry=?6,tab_id=?7,url=?8,title=?9,host=?10,opened_ms=?11,closed_ms=?12,agent_origin=?13 WHERE id=?1 AND environment_id=?2",
            values,
        ),
        None => tx.execute(
            "INSERT INTO desk_pages(id,environment_id,search_id,parent_id,row_slot,row_entry,tab_id,url,title,host,opened_ms,closed_ms,agent_origin) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
            values,
        ),
    }
    .map_err(db)?;
    if changed != 1 {
        return Err(WorkError::Conflict);
    }
    if content_changed {
        reindex(tx, environment, None)?;
    }
    Ok(())
}

fn close_page(
    tx: &Transaction<'_>,
    environment: WorkEnvironmentId,
    page: DeskPageId,
    closed_ms: u64,
) -> Result<(), WorkError> {
    let changed = tx
        .execute(
            "UPDATE desk_pages SET closed_ms=?3,tab_id=NULL WHERE id=?1 AND environment_id=?2 AND opened_ms<=?3",
            params![page.to_string(), environment.to_string(), millis(closed_ms)?],
        )
        .map_err(db)?;
    if changed == 1 {
        return Ok(());
    }
    if page_on_desk(tx, environment, page)? {
        Err(WorkError::Invalid)
    } else {
        Err(WorkError::NotFound)
    }
}

fn list_pictures(
    conn: &Connection,
    environment: WorkEnvironmentId,
) -> Result<(Vec<DeskPictureEntry>, u16), WorkError> {
    require_desk(conn, environment)?;
    let mut statement=conn.prepare_cached(
        "SELECT name,node,mime,bytes,seen_ms FROM (
          SELECT name,CASE WHEN length(CAST(node AS BLOB))<=?2 THEN node END node,mime,bytes,seen_ms FROM desk_pictures d WHERE environment_id=?1 AND NOT EXISTS(SELECT 1 FROM page_frames f WHERE f.name=d.name)
          UNION ALL SELECT f.name,json_object('kind','page','page',p.id),CASE WHEN substr(f.bytes,1,2)=X'FFD8' THEN 'image/jpeg' ELSE 'image/png' END,length(f.bytes),f.captured FROM desk_pages p JOIN page_frames f ON f.page=p.id WHERE p.environment_id=?1
        ) ORDER BY seen_ms DESC,name LIMIT ?3").map_err(db)?;
    let rows = statement
        .query(params![
            environment.to_string(),
            MAX_PICTURE_NODE_BYTES,
            MAX_DESK_PICTURES,
        ])
        .map_err(db)?;
    read_desk_rows(rows, |row| {
        let name: String = row.get(0)?;
        let node: Option<String> = row.get(1)?;
        let mime: String = row.get(2)?;
        let bytes: i64 = row.get(3)?;
        let seen: i64 = row.get(4)?;
        Ok((|| {
            let name = DeskPictureName::parse(&name)?;
            Some(DeskPictureEntry {
                node: bound_node(&name, node.as_deref())?,
                name,
                mime: DeskPictureMime::parse(&mime)?,
                bytes: u32::try_from(bytes).ok()?,
                seen_ms: stored_millis(seen)?,
            })
        })())
    })
}

/// Desks of one Space whose title, searches or page titles hold every term.
fn find(
    tx: &Transaction<'_>,
    profile: ProfileId,
    space: SpaceId,
    query: &str,
    limit: u16,
) -> Result<DeskReply, WorkError> {
    let terms: Vec<String> = find_terms(query)
        .map(|term| format!("\"{term}\"*"))
        .collect();
    if terms.is_empty() {
        return Ok(DeskReply::Found(vec![]));
    }
    let mut statement = tx
        .prepare_cached(
            "SELECT CAST(id AS BLOB) FROM work_environments WHERE space_id=?2
          AND id IN (SELECT environment FROM desk_fts WHERE desk_fts MATCH ?1)
         ORDER BY opened_ms DESC,id DESC LIMIT ?3",
        )
        .map_err(db)?;
    let mut rows = statement
        .query(params![
            terms.join(" "),
            space.to_string(),
            MAX_DESKS_PER_PROFILE
        ])
        .map_err(db)?;
    let mut found = Vec::new();
    let mut held = 0_u16;
    while let Some(row) = rows.next().map_err(db)? {
        let result = row
            .get_ref(0)
            .ok()
            .and_then(|raw| raw.as_blob().ok())
            .and_then(canonical_desk_id)
            .and_then(|id| read_desk(tx, profile, id).ok())
            .and_then(|snapshot| summary(tx, snapshot).ok());
        if let Some(result) = result {
            if found.len() < usize::from(limit) {
                found.push(result);
            }
        } else {
            held = held.saturating_add(1);
        }
    }
    if held == 0 {
        Ok(DeskReply::Found(found))
    } else {
        Ok(DeskReply::FoundWithHeld {
            matches: found,
            held,
        })
    }
}

fn owner_of(conn: &Connection, objective: WorkId) -> Result<Option<WorkEnvironmentId>, WorkError> {
    let key = objective.to_string();
    let record = conn
        .query_row(
            "SELECT environment_id FROM desk_agent_commands WHERE work_id=?1",
            [&key],
            |row| row.get::<_, String>(0),
        )
        .optional()
        .map_err(db)?;
    if let Some(id) = record {
        return Ok(Some(
            WorkEnvironmentId::parse(&id).ok_or(WorkError::Invalid)?,
        ));
    }
    let former_request = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM desk_agent_starts WHERE work_id=?1)",
            [&key],
            |row| row.get::<_, bool>(0),
        )
        .map_err(db)?;
    if former_request {
        return Ok(None);
    }
    match holders_of(conn, objective)?.as_slice() {
        [holder] => Ok(Some(*holder)),
        _ => Ok(None),
    }
}

/// Every desk that holds an objective, for a frame of its work.
fn validate_agent_context(
    conn: &Connection,
    profile: ProfileId,
    desk: WorkEnvironmentId,
    space: SpaceId,
    items: &[DeskContextItem],
) -> Result<(), WorkError> {
    validate_desk_agent_context(items)?;
    require_desk(conn, desk)?;
    let snapshot = read_desk(conn, profile, desk)?;
    if snapshot.space != space || snapshot.lifecycle != WorkLifecycle::Active {
        return Err(WorkError::NotFound);
    }
    for item in items {
        let present = match *item {
            DeskContextItem::Element { element } => {
                let Some(node) = snapshot.elements.iter().find(|node| node.id == element) else {
                    return Err(WorkError::NotFound);
                };
                match &node.reference {
                    WorkEnvironmentReference::Objective { objective }
                    | WorkEnvironmentReference::Artifact { objective, .. }
                    | WorkEnvironmentReference::Subject { objective, .. }
                    | WorkEnvironmentReference::Finding { objective, .. }
                    | WorkEnvironmentReference::Source { objective, .. } => {
                        owner_of(conn, *objective)? == Some(desk)
                    }
                    WorkEnvironmentReference::Session { .. }
                    | WorkEnvironmentReference::DeskPage { .. }
                    | WorkEnvironmentReference::DeskResource { .. } => false,
                    _ => true,
                }
            }
            DeskContextItem::Search { search } => search_on_desk(conn, desk, search)?,
            DeskContextItem::Page { page } => page_on_desk(conn, desk, page)?,
            DeskContextItem::Artifact {
                work,
                execution,
                artifact,
            } => {
                if owner_of(conn, work)? != Some(desk) {
                    return Err(WorkError::NotFound);
                }
                runtime_store::validate_artifact_reference(
                    conn, profile, work, execution, artifact,
                )?;
                true
            }
        };
        if !present {
            return Err(WorkError::NotFound);
        }
    }
    Ok(())
}

fn holders_of(conn: &Connection, objective: WorkId) -> Result<Vec<WorkEnvironmentId>, WorkError> {
    let rows = conn
        .prepare_cached(
            "SELECT CAST(environment_id AS BLOB) FROM work_environment_refs WHERE kind='objective' AND target=?1 ORDER BY environment_id LIMIT ?2",
        )
        .map_err(db)?
        .query_map(
            params![objective.to_string(), MAX_DESKS_PER_PROFILE as i64],
            |r| r.get::<_, Vec<u8>>(0),
        )
        .map_err(db)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db)?;
    let (holders, held) = parse_ids(rows);
    if held > 0 {
        return Err(WorkError::Unavailable);
    }
    Ok(holders)
}

enum FrameDestination {
    Absent,
    Readable,
    Held,
}

fn frame_destination(
    pictures: &DeskPictureStore,
    profile: ProfileId,
    conn: &Connection,
    desk: WorkEnvironmentId,
    name: &DeskPictureName,
) -> Result<FrameDestination, WorkError> {
    let row = conn
        .query_row(
            "SELECT mime,bytes,version,CASE WHEN length(CAST(node AS BLOB))<=?3 THEN node END
         FROM desk_pictures WHERE environment_id=?1 AND name=?2",
            params![
                desk.to_string(),
                name.as_str(),
                MAX_PICTURE_NODE_BYTES as i64
            ],
            |r| {
                let mime: String = r.get(0)?;
                let bytes: i64 = r.get(1)?;
                let version: i64 = r.get(2)?;
                let node: Option<String> = r.get(3)?;
                Ok((|| {
                    bound_node(name, node.as_deref())?;
                    let mime = DeskPictureMime::parse(&mime)?;
                    let bytes = usize::try_from(bytes).ok()?;
                    if bytes == 0 || bytes > MAX_DESK_PICTURE_BYTES {
                        return None;
                    }
                    Some((mime, bytes, u32::try_from(version).ok()?))
                })())
            },
        )
        .optional();
    match row {
        Ok(None) => Ok(FrameDestination::Absent),
        Ok(Some(Some((mime, bytes, version)))) => {
            let verified = pictures
                .read(profile, desk, name, mime, version, bytes)
                .is_some_and(|bytes| readable_frame(mime, &bytes));
            Ok(if verified {
                FrameDestination::Readable
            } else {
                FrameDestination::Held
            })
        }
        Ok(Some(None))
        | Err(
            rusqlite::Error::FromSqlConversionFailure(..) | rusqlite::Error::InvalidColumnType(..),
        ) => Ok(FrameDestination::Held),
        Err(error) => Err(db(error)),
    }
}

fn readable_frame(mime: DeskPictureMime, bytes: &[u8]) -> bool {
    let format = match mime {
        DeskPictureMime::Png => image::ImageFormat::Png,
        DeskPictureMime::Jpeg => image::ImageFormat::Jpeg,
    };
    if DeskPictureMime::sniff(bytes) != Some(mime) {
        return false;
    }
    let mut reader = image::ImageReader::with_format(std::io::Cursor::new(bytes), format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_DESK_PICTURE_DIMENSION);
    limits.max_image_height = Some(MAX_DESK_PICTURE_DIMENSION);
    limits.max_alloc = Some(MAX_FRAME_DECODE_BYTES);
    reader.limits(limits);
    reader.decode().is_ok()
}

enum LegacyFrame {
    Absent,
    Readable(Vec<u8>),
    Held,
}

fn legacy_pixels(path: &Path) -> LegacyFrame {
    let meta = match std::fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return LegacyFrame::Absent,
        Err(_) => return LegacyFrame::Held,
    };
    if !meta.file_type().is_file() || meta.len() > MAX_DESK_PICTURE_BYTES as u64 {
        return LegacyFrame::Held;
    }
    let Ok(file) = std::fs::File::open(path) else {
        return LegacyFrame::Held;
    };
    let mut bytes = Vec::new();
    if file
        .take(MAX_DESK_PICTURE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .is_ok()
        && bytes.len() <= MAX_DESK_PICTURE_BYTES
        && readable_frame(DeskPictureMime::Png, &bytes)
    {
        LegacyFrame::Readable(bytes)
    } else {
        LegacyFrame::Held
    }
}

/// One picture write: its row, and the oldest picture of the same desk when
/// the desk is full.
struct PictureWrite<'a> {
    desk: WorkEnvironmentId,
    name: &'a DeskPictureName,
    node: &'a str,
    mime: DeskPictureMime,
    bytes: usize,
    allow_eviction: bool,
}

/// Writes the picture as a new version, then commits its row together with
/// whatever must go to keep the desk and the profile within their ceilings,
/// then retires the replaced version. A refused commit leaves the previous
/// version readable and removes the new file again.
fn put_picture(
    pictures: &DeskPictureStore,
    profile: ProfileId,
    conn: &mut Connection,
    write: PictureWrite<'_>,
    content: &[u8],
) -> Result<(), WorkError> {
    let key = write.desk.to_string();
    let previous: Option<(String, i64)> = conn
        .query_row(
            "SELECT mime,version FROM desk_pictures WHERE environment_id=?1 AND name=?2",
            params![key, write.name.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(db)?;
    let version = match &previous {
        None => 0,
        Some((_, version)) => u32::try_from(*version)
            .ok()
            .and_then(|version| version.checked_add(1))
            .ok_or(WorkError::Capacity)?,
    };
    let bytes = i64::try_from(write.bytes).map_err(|_| WorkError::Capacity)?;
    pictures
        .write(
            profile, write.desk, write.name, write.mime, version, content,
        )
        .map_err(unavailable)?;
    let committed = (|| {
        let tx = conn.transaction().map_err(unavailable)?;
        let mut victims = vec![];
        if previous.is_none() {
            victims = picture_rows(
                &tx,
                "SELECT environment_id,name,mime,bytes,version FROM desk_pictures WHERE environment_id=?1 AND (SELECT count(*) FROM desk_pictures WHERE environment_id=?1)>=?2 ORDER BY seen_ms,name LIMIT 1",
                &[&key, &(MAX_DESK_PICTURES as i64)],
            )?;
            if !write.allow_eviction && !victims.is_empty() {
                return Err(WorkError::Capacity);
            }
            for victim in &victims {
                tx.execute(
                    "DELETE FROM desk_pictures WHERE environment_id=?1 AND name=?2",
                    params![victim.0, victim.1],
                )
                .map_err(db)?;
            }
        }
        let room = make_room(
            &tx,
            Some((&key, write.name.as_str())),
            bytes,
            if write.allow_eviction {
                MAX_PROFILE_PICTURES
            } else {
                0
            },
        )?;
        if room.more {
            return Err(WorkError::Capacity);
        }
        victims.extend(room.victims);
        tx.execute(
            "INSERT INTO desk_pictures(environment_id,name,node,mime,bytes,seen_ms,version) VALUES (?1,?2,?3,?4,?5,?6,?7)
             ON CONFLICT(environment_id,name) DO UPDATE SET node=excluded.node,mime=excluded.mime,bytes=excluded.bytes,seen_ms=excluded.seen_ms,version=excluded.version",
            params![
                key,
                write.name.as_str(),
                write.node,
                write.mime.as_str(),
                bytes,
                now_ms()?,
                version
            ],
        )
        .map_err(db)?;
        tx.execute(
            "UPDATE work_environments SET pictures_dropped=0 WHERE id=?1 AND pictures_dropped!=0",
            [&key],
        )
        .map_err(db)?;
        tx.commit().map_err(|_| WorkError::OutcomeUnknown)?;
        Ok(victims)
    })();
    let fresh = Picture {
        desk: write.desk,
        name: write.name.clone(),
        mime: write.mime,
        version,
    };
    let gone: Vec<Picture> = match &committed {
        Err(_) => vec![fresh],
        Ok(victims) => {
            let mut gone: Vec<Picture> = victims.iter().filter_map(picture_of).collect();
            if let Some((mime, old)) = &previous {
                gone.extend(picture_of(&(
                    key.clone(),
                    write.name.as_str().to_owned(),
                    mime.clone(),
                    0,
                    *old,
                )));
            }
            gone
        }
    };
    unlink(pictures, profile, conn, &gone);
    committed.map(|_| ())
}

/// Advances the desk generation counter in the meta `state` row: once per
/// process start and once in every session commit, inside its transaction.
pub(in crate::hub) fn advance_generation(conn: &Connection) -> Result<i64, WorkError> {
    conn.query_row(
        "INSERT INTO state(id,desk_generation) VALUES (1,1) ON CONFLICT(id) DO UPDATE SET desk_generation=desk_generation+1 WHERE desk_generation<9223372036854775807 RETURNING desk_generation",
        [],
        |r| r.get(0),
    )
    .map_err(db)
}

/// Records that the session being committed carries a new generation.
pub(in crate::hub) fn commit_session_generation(
    conn: &Connection,
) -> rusqlite::Result<Option<i64>> {
    let generation = advance_generation(conn).ok();
    conn.execute(
        "UPDATE state SET desk_session_generation=?1 WHERE id=1",
        [generation],
    )?;
    Ok(generation)
}

pub(in crate::hub) fn session_generation(conn: &Connection) -> Option<i64> {
    conn.query_row(
        "SELECT desk_session_generation FROM state WHERE id=1",
        [],
        |r| r.get(0),
    )
    .optional()
    .ok()
    .flatten()
    .flatten()
}

/// Stamps a desk this process just created with the current generation.
const DESK_RECOVERY_HOLD: &str = "desk_inventory_recovery_hold";

pub(in crate::hub) fn hold_desk_inventory(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO settings(key,value) VALUES (?1,'held') ON CONFLICT(key) DO NOTHING",
        [DESK_RECOVERY_HOLD],
    )?;
    Ok(())
}

pub(in crate::hub) fn desk_inventory_held(conn: &Connection) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM settings WHERE key=?1)",
        [DESK_RECOVERY_HOLD],
        |r| r.get(0),
    )
}

pub(in crate::hub) fn stamp_created(
    tx: &Transaction<'_>,
    desk: WorkEnvironmentId,
    generation: Option<i64>,
) -> Result<(), WorkError> {
    if let Some(generation) = generation {
        tx.execute(
            "UPDATE work_environments SET created_gen=?2,confirmation_gen=?2 WHERE id=?1 AND created_gen IS NULL",
            params![desk.to_string(), generation],
        )
        .map_err(db)?;
    }
    Ok(())
}

fn custody(meta: &Connection, profile: ProfileId, work: WorkId, protected: bool) -> bool {
    protected
        || meta
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM work_record_media WHERE profile_id=?1 AND work_id=?2)",
                params![profile.to_string(), work.to_string()],
                |row| row.get(0),
            )
            .unwrap_or(true)
}

impl Hub {
    pub(super) fn require_writable_desk(
        &mut self,
        profile: ProfileId,
        id: WorkEnvironmentId,
    ) -> Result<(), WorkError> {
        let recovery = self.require_complete_desk_inventory().is_err();
        let kept = self.desk_spaces(profile);
        let conn = self.desk_conn(profile)?;
        let key = held::rowid(conn, id)?;
        if held::classify(conn, profile, key, |space| !kept.contains(&space), recovery)?.held() {
            return Err(WorkError::Unavailable);
        }
        Ok(())
    }

    fn desk_agent_clock(&self) -> Result<runtime_store::RuntimeClock, WorkError> {
        Ok(runtime_store::RuntimeClock {
            session: self.work_runtime_session,
            tick_ms: i64::try_from(self.work_runtime_epoch.elapsed().as_millis())
                .map_err(unavailable)?,
        })
    }

    pub(super) fn desk_spaces(&self, profile: ProfileId) -> HashSet<SpaceId> {
        self.session_scopes
            .iter()
            .filter(|(owner, _)| *owner == profile)
            .map(|(_, space)| *space)
            .collect()
    }

    pub(super) fn desk_conn(&mut self, profile: ProfileId) -> Result<&mut Connection, WorkError> {
        self.ensure_profile_conn(profile).map_err(unavailable)?;
        self.profiles
            .get_mut(&profile)
            .ok_or(WorkError::Unavailable)
    }

    fn desk_read_conn(&self, profile: ProfileId) -> Result<&Connection, WorkError> {
        self.profiles.get(&profile).ok_or(WorkError::Unavailable)
    }

    fn desk_files(&self) -> Option<(DeskPictureStore, std::path::PathBuf)> {
        Some((
            self.desk_pictures.clone()?,
            self.dir.as_ref()?.join("work-frames"),
        ))
    }

    pub(in crate::hub) fn reconcile_desk_inventory(&mut self) -> rusqlite::Result<()> {
        if self.pending_session_backup.is_some() || !self.degraded_profiles.is_empty() {
            return Ok(());
        }
        let Some(generation) = self.desk_session_generation else {
            return Ok(());
        };
        if !desk_inventory_held(&self.meta)? {
            return Ok(());
        };
        let profiles: Vec<_> = self.registry.iter().copied().collect();
        for profile in profiles {
            let kept = self.desk_spaces(profile);
            if let Some(dir) = self.dir.as_deref() {
                let path = dir.join(format!("profile-{profile}.sqlite"));
                if super::super::filesystem::open_inventory_database(&path)?.is_none() {
                    if ["desk-pictures", "work-frames", "media"]
                        .into_iter()
                        .any(|folder| {
                            match std::fs::symlink_metadata(
                                dir.join(folder).join(profile.to_string()),
                            ) {
                                Err(error) => error.kind() != std::io::ErrorKind::NotFound,
                                Ok(_) => true,
                            }
                        })
                    {
                        return Ok(());
                    }
                    continue;
                }
            }
            let conn = self.profile_conn(profile)?;
            let mut statement =
                conn.prepare("SELECT rowid FROM work_environments ORDER BY rowid LIMIT ?1")?;
            let mut rows = statement.query([MAX_DESKS_PER_PROFILE + 1])?;
            let mut checked = 0;
            while let Some(row) = rows.next()? {
                checked += 1;
                if checked > MAX_DESKS_PER_PROFILE
                    || held::classify(
                        conn,
                        profile,
                        row.get(0)?,
                        |space| !kept.contains(&space),
                        true,
                    )
                    .map_err(|_| rusqlite::Error::InvalidQuery)?
                    .held()
                {
                    return Ok(());
                }
            }
        }
        let tx = self.meta.transaction()?;
        tx.execute(
            "INSERT INTO settings(key,value) VALUES ('desk_inventory_reconciled_generation',?1)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            [generation.to_string()],
        )?;
        tx.execute("DELETE FROM settings WHERE key=?1", [DESK_RECOVERY_HOLD])?;
        tx.commit()?;
        let open_profiles: Vec<_> = self.profiles.keys().copied().collect();
        for profile in open_profiles {
            self.recheck_fetched_cleanup(profile);
            self.recheck_desk_works(profile);
        }
        Ok(())
    }

    pub(in crate::hub) fn require_complete_desk_inventory(&self) -> Result<(), WorkError> {
        if self.desk_inventory_on_hold().map_err(unavailable)? {
            return Err(WorkError::Unavailable);
        }
        Ok(())
    }

    fn desk_inventory(&self) -> Result<i64, WorkError> {
        self.require_complete_desk_inventory()?;
        self.desk_session_generation.ok_or(WorkError::Unavailable)
    }

    /// Host-only desk operations; the application admitted profile and Space.
    pub(super) fn desk(
        &mut self,
        profile: ProfileId,
        call: DeskCall,
        space_available: bool,
    ) -> Result<DeskReply, WorkError> {
        call.validate()?;
        match call {
            DeskCall::Threads {
                action:
                    zephium_core::work::threads::ThreadAction::List { .. }
                    | zephium_core::work::threads::ThreadAction::Ledger { .. },
                ..
            }
            | DeskCall::HeldList { .. }
            | DeskCall::Read { .. }
            | DeskCall::Contents { .. }
            | DeskCall::ContentsWithSummary { .. }
            | DeskCall::Canvas { .. }
            | DeskCall::AgentContext { .. }
            | DeskCall::AgentRead { .. }
            | DeskCall::AgentArtifact { .. }
            | DeskCall::AgentReplay { .. }
            | DeskCall::TabPages { .. }
            | DeskCall::PictureList { .. }
            | DeskCall::PictureRead { .. }
            | DeskCall::Find { .. }
            | DeskCall::OwnerOf { .. }
            | DeskCall::AgentOwnerOf { .. } => {}
            DeskCall::RecordContact { .. }
            | DeskCall::MapScroll { .. }
            | DeskCall::MapFrame { .. }
            | DeskCall::Threads { .. }
            | DeskCall::SearchFrom { .. }
            | DeskCall::AgentCreate { .. }
            | DeskCall::AgentRuntime { .. }
            | DeskCall::AgentAgain { .. }
            | DeskCall::AgentContinue { .. }
            | DeskCall::AgentCancelStart { .. }
            | DeskCall::AgentForget { .. }
            | DeskCall::CanvasView { .. }
            | DeskCall::CanvasAttachment { .. }
            | DeskCall::HeldDelete { .. }
            | DeskCall::HeldMove { .. }
            | DeskCall::SearchSave { .. }
            | DeskCall::ReconcileTabClaims { .. }
            | DeskCall::PageSave { .. }
            | DeskCall::PageBind { .. }
            | DeskCall::PageClose { .. }
            | DeskCall::PageDetach { .. }
            | DeskCall::PicturePut { .. }
            | DeskCall::TabPicturePut { .. }
            | DeskCall::Delete { .. }
            | DeskCall::DeleteSpace { .. }
            | DeskCall::ForgetMissingSpaces
            | DeskCall::Leave { .. }
            | DeskCall::RemoveUntouched { .. }
            | DeskCall::ImportFrames
            | DeskCall::Move { .. }
            | DeskCall::Merge { .. }
            | DeskCall::Archive { .. } => {
                self.profile_conn(profile).map_err(unavailable)?;
            }
        }
        match call {
            DeskCall::HeldList { after, limit } => {
                let recovery = self.require_complete_desk_inventory().is_err();
                let kept = self.desk_spaces(profile);
                held::list(
                    self.desk_conn(profile)?,
                    profile,
                    after,
                    limit,
                    recovery,
                    &kept,
                )
            }
            DeskCall::HeldDelete { key, expected } => {
                let recovery = self.require_complete_desk_inventory().is_err();
                let kept = self.desk_spaces(profile);
                let result = held::delete(
                    self.desk_conn(profile)?,
                    profile,
                    key,
                    expected,
                    recovery,
                    &kept,
                )?;
                if let Some(pictures) = &self.desk_pictures {
                    pictures.with_state(profile, |state| state.journal_due = true);
                }
                self.recheck_after_held_resolution(profile);
                Ok(DeskReply::Erased(result))
            }
            DeskCall::HeldMove {
                key,
                expected,
                space,
            } => {
                let kept = self.desk_spaces(profile);
                if !space_available || !kept.contains(&space) {
                    return Err(WorkError::NotFound);
                }
                let recovery = self.require_complete_desk_inventory().is_err();
                held::move_to(
                    self.desk_conn(profile)?,
                    profile,
                    key,
                    expected,
                    recovery,
                    &kept,
                    space,
                )?;
                self.recheck_after_held_resolution(profile);
                Ok(DeskReply::Saved)
            }
            DeskCall::Read { id } => {
                let media = self.confirmation_media(profile, id)?;
                let conn = self.profiles.get(&profile).ok_or(WorkError::Unavailable)?;
                read_record(conn, id, &media).map(|record| DeskReply::Desk(Box::new(record)))
            }
            DeskCall::Contents { id } | DeskCall::ContentsWithSummary { id } => {
                let conn = self.desk_read_conn(profile)?;
                let (space, pictures_dropped): (String, bool) = conn.query_row(
                    "SELECT space_id,pictures_dropped FROM work_environments WHERE id=?1 AND indexed=1",
                    [id.to_string()],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                ).optional().map_err(db)?.ok_or(WorkError::NotFound)?;
                let space = SpaceId::parse(&space)
                    .filter(|parsed| parsed.to_string() == space)
                    .ok_or(WorkError::Unavailable)?;
                let failed_body = DeskSearchBody::failed();
                let (searches, bad_searches) =
                    desk_search_rows(conn, id, |row| read_search_body(row, Some(&failed_body)))?;
                let (pages, bad_pages) = desk_pages(conn, id)?;
                let (pictures, held_pictures) = list_pictures(conn, id)?;
                let summary = if matches!(call, DeskCall::ContentsWithSummary { .. }) {
                    read_desk(conn, profile, id)
                        .ok()
                        .and_then(|snapshot| summary(conn, snapshot).ok())
                } else {
                    None
                };
                Ok(DeskReply::Contents(Box::new(DeskContents {
                    id,
                    space,
                    summary,
                    searches,
                    pages,
                    pictures,
                    pictures_dropped,
                    held_pictures,
                    unreadable: bad_searches.saturating_add(bad_pages),
                })))
            }
            DeskCall::Canvas { id, space } => {
                if !space_available || !self.desk_spaces(profile).contains(&space) {
                    return Err(WorkError::NotFound);
                }
                canvas::read(self.desk_conn(profile)?, profile, space, id)
            }
            DeskCall::CanvasView {
                id,
                space,
                expected,
                edit,
            } => {
                if !space_available || !self.desk_spaces(profile).contains(&space) {
                    return Err(WorkError::NotFound);
                }
                self.require_writable_desk(profile, id)?;
                let tx = self.desk_conn(profile)?.transaction().map_err(db)?;
                let result = canvas::view(&tx, profile, (space, id), expected, edit)?;
                tx.commit().map_err(|_| WorkError::OutcomeUnknown)?;
                Ok(result)
            }
            DeskCall::CanvasAttachment {
                id,
                space,
                command,
                edit,
                note,
            } => {
                if !space_available || !self.desk_spaces(profile).contains(&space) {
                    return Err(WorkError::NotFound);
                }
                self.require_writable_desk(profile, id)?;
                let tx = self.desk_conn(profile)?.transaction().map_err(db)?;
                let result = canvas::attachment(&tx, profile, (space, id), command, edit, note)?;
                tx.commit().map_err(|_| WorkError::OutcomeUnknown)?;
                Ok(result)
            }
            DeskCall::AgentReplay {
                environment,
                space,
                command,
                input,
            } => {
                if !space_available || !self.desk_spaces(profile).contains(&space) {
                    return Err(WorkError::NotFound);
                }
                agents::replay(
                    self.desk_conn(profile)?,
                    profile,
                    environment,
                    space,
                    command,
                    input,
                )
                .map(DeskReply::AgentReceipt)
            }
            call @ (DeskCall::AgentCreate { .. } | DeskCall::AgentAgain { .. }) => {
                let (environment, space, input, request) = match call {
                    DeskCall::AgentCreate {
                        environment,
                        space,
                        input,
                    } => (environment, space, input, agents::CreateRequest::Ask),
                    DeskCall::AgentAgain {
                        environment,
                        space,
                        input,
                        expected,
                        orphaned,
                        may_create,
                    } => (
                        environment,
                        space,
                        input,
                        agents::CreateRequest::Again {
                            expected,
                            orphaned,
                            may_create,
                        },
                    ),
                    _ => return Err(WorkError::Invalid),
                };
                if !space_available || !self.desk_spaces(profile).contains(&space) {
                    return Err(WorkError::NotFound);
                }
                self.require_writable_desk(profile, environment)?;
                let clock = self.desk_agent_clock()?;
                let tx = self.desk_conn(profile)?.transaction().map_err(db)?;
                let reply =
                    agents::create(&tx, profile, (environment, space), input, clock, request)?;
                tx.commit().map_err(|_| WorkError::OutcomeUnknown)?;
                Ok(reply)
            }
            DeskCall::AgentContinue {
                environment,
                space,
                work,
                command,
                expected,
                orphaned,
                may_create,
            } => {
                if !space_available || !self.desk_spaces(profile).contains(&space) {
                    return Err(WorkError::NotFound);
                }
                self.require_writable_desk(profile, environment)?;
                let clock = self.desk_agent_clock()?;
                let tx = self.desk_conn(profile)?.transaction().map_err(db)?;
                let reply = agents::continue_request(
                    &tx,
                    profile,
                    (environment, space),
                    (work, command),
                    (expected, orphaned, may_create),
                    clock,
                )?;
                tx.commit().map_err(|_| WorkError::OutcomeUnknown)?;
                Ok(reply)
            }
            DeskCall::AgentCancelStart {
                environment,
                space,
                work,
                command,
            } => {
                if !space_available || !self.desk_spaces(profile).contains(&space) {
                    return Err(WorkError::NotFound);
                }
                self.require_writable_desk(profile, environment)?;
                let session = self.work_runtime_session;
                let tx = self.desk_conn(profile)?.transaction().map_err(db)?;
                agents::require_objective(&tx, profile, environment, space, work)?;
                let cancelled = agents::cancel_start(&tx, work, Some(command), session)?;
                tx.commit().map_err(|_| WorkError::OutcomeUnknown)?;
                Ok(DeskReply::AgentStartCancelled(cancelled))
            }
            DeskCall::AgentRuntime {
                environment,
                space,
                work,
                command,
                expected,
                intent,
            } => {
                if !space_available || !self.desk_spaces(profile).contains(&space) {
                    return Err(WorkError::NotFound);
                }
                if !matches!(
                    intent,
                    runtime::WorkRuntimeIntent::Cancel {
                        intervention: None,
                        ..
                    } | runtime::WorkRuntimeIntent::AnswerStep { .. }
                        | runtime::WorkRuntimeIntent::DeclineAsk { .. }
                        | runtime::WorkRuntimeIntent::ApproveStep { .. }
                        | runtime::WorkRuntimeIntent::Steer { .. }
                ) {
                    return Err(WorkError::Invalid);
                }
                self.require_writable_desk(profile, environment)?;
                let clock = self.desk_agent_clock()?;
                let tx = self.desk_conn(profile)?.transaction().map_err(db)?;
                agents::require_objective(&tx, profile, environment, space, work)?;
                let (reply, write) = runtime_store::command_observed(
                    &tx,
                    profile,
                    clock,
                    work,
                    expected,
                    command,
                    runtime_store::RuntimeIntentInput {
                        intent,
                        context: None,
                    },
                    runtime_store::CommandOrigin::Desk,
                )?;
                let port::WorkReply::RuntimeCommand { projection, .. } = reply else {
                    return Err(WorkError::Invalid);
                };
                if write {
                    tx.commit().map_err(|_| WorkError::OutcomeUnknown)?;
                }
                Ok(DeskReply::AgentRuntime(projection))
            }
            DeskCall::AgentForget {
                environment,
                space,
                work,
                expected,
                orphaned,
            } => {
                if !space_available || !self.desk_spaces(profile).contains(&space) {
                    return Err(WorkError::NotFound);
                }
                self.require_complete_desk_inventory()?;
                self.require_writable_desk(profile, environment)?;
                let protected = self.protected_work_media();
                let clock = self.desk_agent_clock()?;
                let tx = self.desk_conn(profile)?.transaction().map_err(db)?;
                let retired = agents::forget(
                    &tx,
                    profile,
                    (environment, space),
                    work,
                    expected,
                    orphaned,
                    clock,
                )?;
                if retired {
                    record_media_cleanup(&tx, work, protected).map_err(db)?;
                }
                tx.commit().map_err(|_| WorkError::OutcomeUnknown)?;
                if retired {
                    self.resume_desk_works(profile);
                }
                Ok(DeskReply::Saved)
            }
            DeskCall::AgentRead {
                environment,
                space,
                work,
            } => {
                if !space_available || !self.desk_spaces(profile).contains(&space) {
                    return Err(WorkError::NotFound);
                }
                let clock = self.desk_agent_clock()?;
                agents::read(
                    self.desk_conn(profile)?,
                    profile,
                    environment,
                    space,
                    work,
                    clock,
                )
            }
            DeskCall::AgentArtifact {
                environment,
                space,
                work,
                execution,
                artifact,
            } => {
                if !space_available || !self.desk_spaces(profile).contains(&space) {
                    return Err(WorkError::NotFound);
                }
                let conn = self.desk_conn(profile)?;
                agents::require_objective(conn, profile, environment, space, work)?;
                let (run, value) =
                    runtime_store::read_artifact_fact(conn, profile, work, execution, artifact)?;
                let data = desk_kept_artifact(&run, &value).ok_or(WorkError::NotFound)?;
                Ok(DeskReply::AgentArtifact(Box::new(data.clone())))
            }
            DeskCall::AgentContext {
                environment,
                space,
                items,
            } => {
                if !space_available || !self.desk_spaces(profile).contains(&space) {
                    return Err(WorkError::NotFound);
                }
                validate_agent_context(
                    self.desk_conn(profile)?,
                    profile,
                    environment,
                    space,
                    &items,
                )?;
                Ok(DeskReply::Saved)
            }
            DeskCall::TabPages { live, limit } => {
                tab_pages(self.desk_conn(profile)?, profile, live, limit).map(DeskReply::TabPages)
            }
            DeskCall::ReconcileTabClaims { agreements } => {
                let conn = self.desk_conn(profile)?;
                let tx = conn.transaction().map_err(unavailable)?;
                let claims = reconcile_tab_claims(&tx, profile, agreements)?;
                tx.commit().map_err(|_| WorkError::OutcomeUnknown)?;
                Ok(DeskReply::TabClaims(claims))
            }
            DeskCall::RecordContact { moment, contact } => {
                let key: String = self
                    .desk_read_conn(profile)?
                    .query_row(
                        "SELECT desk FROM desk_moments WHERE id=?1",
                        [&moment],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(db)?
                    .ok_or(WorkError::NotFound)?;
                let desk = WorkEnvironmentId::parse(&key).ok_or(WorkError::Invalid)?;
                self.thread_action(
                    profile,
                    desk,
                    zephium_core::work::threads::ThreadAction::Contact { moment, contact },
                )
            }
            DeskCall::MapScroll {
                binding,
                tab,
                url,
                scroll,
            } => {
                if binding.profile != profile {
                    return Err(WorkError::Invalid);
                }
                self.require_writable_desk(profile, binding.desk)?;
                self.desk_write(profile, |tx| {
                    threads::require_frame_target(tx, binding, tab, &url)?;
                    tx.execute(
                        "UPDATE desk_pages SET scroll=?2 WHERE id=?1",
                        params![binding.page.to_string(), scroll],
                    )
                    .map_err(db)?;
                    content_written(tx, binding.desk)
                })
            }
            DeskCall::MapFrame {
                binding,
                tab,
                url,
                bytes,
                scroll,
            } => {
                if binding.profile != profile {
                    return Err(WorkError::Invalid);
                }
                self.require_writable_desk(profile, binding.desk)?;
                let name = threads::put_frame(
                    self.desk_conn(profile)?,
                    binding,
                    tab,
                    &url,
                    &bytes,
                    scroll,
                )?;
                Ok(DeskReply::PictureStored { name })
            }
            DeskCall::Threads { desk, action } => self.thread_action(profile, desk, action),
            DeskCall::SearchFrom {
                environment,
                search,
                source,
            } => {
                self.require_writable_desk(profile, environment)?;
                self.desk_write(profile, |tx| {
                    save_search_from(tx, environment, &search, Some(&source))
                })
            }
            DeskCall::SearchSave {
                environment,
                search,
            } => {
                self.require_writable_desk(profile, environment)?;
                self.desk_write(profile, |tx| save_search(tx, environment, &search))
            }
            DeskCall::PageSave { environment, page } => {
                self.require_writable_desk(profile, environment)?;
                self.desk_write(profile, |tx| save_page(tx, environment, &page))
            }
            DeskCall::PageBind {
                space,
                environment,
                page,
                existing,
            } => {
                self.require_writable_desk(profile, environment)?;
                self.desk_write(profile, |tx| {
                    let tab = page.tab.ok_or(WorkError::Invalid)?;
                    if existing {
                        require_tab_claim(tx, TabDesk { profile, space, desk: environment, page: page.id }, tab)?;
                    } else {
                        let in_space: bool = tx.query_row(
                            "SELECT EXISTS(SELECT 1 FROM work_environments WHERE id=?1 AND space_id=?2 AND indexed=1)",
                            params![environment.to_string(), space.to_string()],
                            |row| row.get(0),
                        ).map_err(db)?;
                        if !in_space {
                            return Err(WorkError::NotFound);
                        }
                    }
                    save_page(tx, environment, &page)
                })
            }
            DeskCall::PageDetach {
                environment,
                page,
                tab,
                closed_ms,
            } => self.desk_write(profile, |tx| {
                detach_page(tx, environment, page, tab, millis(closed_ms)?)
            }),
            DeskCall::PageClose {
                environment,
                page,
                closed_ms,
            } => self.desk_write(profile, |tx| close_page(tx, environment, page, closed_ms)),
            DeskCall::TabPicturePut {
                binding, ref key, ..
            } if binding.profile != profile || binding.desk != key.environment => {
                Err(WorkError::Invalid)
            }
            DeskCall::TabPicturePut { .. } | DeskCall::PicturePut { .. } => {
                let (key, mime, bytes) = match call {
                    DeskCall::TabPicturePut {
                        key,
                        mime,
                        bytes,
                        binding,
                        tab,
                    } => {
                        require_tab_claim(self.desk_conn(profile)?, binding, tab)?;
                        (key, mime, bytes)
                    }
                    DeskCall::PicturePut { key, mime, bytes } => (key, mime, bytes),
                    _ => return Err(WorkError::Invalid),
                };
                self.require_writable_desk(profile, key.environment)?;
                let (pictures, _) = self.desk_files().ok_or(WorkError::Unavailable)?;
                dimensions(mime, &bytes, MAX_DESK_PICTURE_DIMENSION)?;
                let name = DeskPictureName::of(&key.node)?;
                let node = key.node.key()?;
                if node.len() > MAX_PICTURE_NODE_BYTES {
                    return Err(WorkError::Capacity);
                }
                let allow_eviction = self.require_complete_desk_inventory().is_ok();
                let conn = self.desk_conn(profile)?;
                require_desk(conn, key.environment)?;
                if !node_on_desk(conn, profile, key.environment, &key.node)? {
                    return Err(WorkError::NotFound);
                }
                let write = PictureWrite {
                    desk: key.environment,
                    name: &name,
                    node: &node,
                    mime,
                    bytes: bytes.len(),
                    allow_eviction,
                };
                put_picture(&pictures, profile, conn, write, &bytes)?;
                Ok(DeskReply::PictureStored { name })
            }
            DeskCall::PictureRead { environment, name } => {
                if let Some(reply) =
                    threads::read_frame(self.desk_read_conn(profile)?, environment, &name)?
                {
                    return Ok(reply);
                }
                let (pictures, _) = self.desk_files().ok_or(WorkError::NotFound)?;
                let conn = self.desk_read_conn(profile)?;
                let (mime, size, version, node): (String, i64, i64, Option<String>) = conn
                    .query_row(
                        "SELECT mime,bytes,version,CASE WHEN length(CAST(node AS BLOB))<=?3 THEN node END FROM desk_pictures WHERE environment_id=?1 AND name=?2",
                        params![
                            environment.to_string(),
                            name.as_str(),
                            MAX_PICTURE_NODE_BYTES as i64
                        ],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                    )
                    .optional()
                    .map_err(db)?
                    .ok_or(WorkError::NotFound)?;
                bound_node(&name, node.as_deref()).ok_or(WorkError::Unavailable)?;
                let mime = DeskPictureMime::parse(&mime).ok_or(WorkError::Unavailable)?;
                let size = usize::try_from(size).map_err(unavailable)?;
                let version = u32::try_from(version).map_err(unavailable)?;
                let bytes = pictures
                    .read(profile, environment, &name, mime, version, size)
                    .ok_or(WorkError::NotFound)?;
                Ok(DeskReply::Picture {
                    mime,
                    bytes: DeskPictureBytes(bytes),
                })
            }
            DeskCall::PictureList { environment } => {
                let (pictures, held) = list_pictures(self.desk_read_conn(profile)?, environment)?;
                Ok(if held == 0 {
                    DeskReply::Pictures(pictures)
                } else {
                    DeskReply::PicturesWithHeld { pictures, held }
                })
            }
            DeskCall::Delete {
                id,
                space,
                expected,
            } => {
                if !space_available {
                    return Err(WorkError::NotFound);
                }
                let recovery = self.require_complete_desk_inventory().is_err();
                let kept = self.desk_spaces(profile);
                let conn = self.desk_conn(profile)?;
                let key = held::rowid(conn, id)?;
                if held::classify(
                    conn,
                    profile,
                    key,
                    |owner| recovery && !kept.contains(&owner),
                    recovery,
                )?
                .held()
                {
                    return Err(WorkError::Unavailable);
                }
                self.erase(
                    profile,
                    Doomed::One {
                        id,
                        space,
                        expected,
                    },
                )
            }
            DeskCall::DeleteSpace { space } => {
                // Removal follows the committed session: a Space the latest
                // save still holds is not removed, whoever asks.
                if space_available || self.session_scopes.contains(&(profile, space)) {
                    return Err(WorkError::Conflict);
                }
                if self.pending_session_backup.is_none()
                    && self.desk_session_generation.is_some()
                    && self.require_complete_desk_inventory().is_err()
                {
                    let held = self
                        .desk_conn(profile)?
                        .query_row(
                            "SELECT count(*) FROM work_environments WHERE space_id=?1",
                            [space.to_string()],
                            |row| row.get(0),
                        )
                        .map_err(db)?;
                    return Ok(DeskReply::Erased(DeskErasure {
                        held,
                        ..DeskErasure::default()
                    }));
                }
                let session = self.desk_inventory()?;
                self.erase(
                    profile,
                    Doomed::Space {
                        profile,
                        space,
                        session,
                    },
                )
            }
            DeskCall::ForgetMissingSpaces => {
                let session = self.desk_inventory()?;
                let kept: Vec<SpaceId> = self
                    .session_scopes
                    .iter()
                    .filter(|(owner, _)| *owner == profile)
                    .map(|(_, space)| *space)
                    .collect();
                // Without a restored session for this profile nothing is
                // known to be missing.
                if kept.is_empty() {
                    return Err(WorkError::Unavailable);
                }
                self.erase(
                    profile,
                    Doomed::Missing {
                        profile,
                        kept,
                        session,
                        opened: self.desk_open_generation.ok_or(WorkError::Unavailable)?,
                    },
                )
            }
            DeskCall::Leave { id } => {
                self.require_complete_desk_inventory()?;
                self.erase(
                    profile,
                    Doomed::Untouched {
                        profile,
                        only: Some(id),
                        keep: vec![],
                        older: None,
                    },
                )
            }
            DeskCall::RemoveUntouched { keep } => {
                self.require_complete_desk_inventory()?;
                let opened = self.desk_open_generation.ok_or(WorkError::Unavailable)?;
                self.erase(
                    profile,
                    Doomed::Untouched {
                        profile,
                        only: None,
                        keep,
                        older: Some(opened),
                    },
                )
            }
            DeskCall::Find {
                space,
                query,
                limit,
            } => {
                if !space_available {
                    return Err(WorkError::NotFound);
                }
                let conn = self.desk_conn(profile)?;
                let tx = conn.transaction().map_err(unavailable)?;
                find(&tx, profile, space, &query, limit)
            }
            DeskCall::OwnerOf { objective } => {
                let conn = self.desk_read_conn(profile)?;
                let id = conn.query_row(
                    "SELECT r.environment_id FROM work_environment_refs r JOIN work_environments e ON e.id=r.environment_id
                     WHERE e.indexed=1 AND r.kind='objective' AND r.target=?1
                     ORDER BY e.opened_ms DESC,e.id DESC LIMIT 1",
                    [objective.to_string()], |row| row.get::<_, String>(0),
                ).optional().map_err(db)?;
                let owner = id
                    .map(|id| WorkEnvironmentId::parse(&id).ok_or(WorkError::Unavailable))
                    .transpose()?;
                Ok(DeskReply::Owner(owner))
            }
            DeskCall::AgentOwnerOf { objective } => {
                owner_of(self.desk_read_conn(profile)?, objective).map(DeskReply::Owner)
            }
            DeskCall::ImportFrames => {
                self.require_complete_desk_inventory()?;
                self.import_frames(profile)
            }
            DeskCall::Move {
                command,
                space,
                from,
                to,
                items,
            } => self.desk_transfer(
                profile,
                space,
                command,
                from,
                to,
                transfer::Scope::Items(items),
                space_available,
            ),
            DeskCall::Merge {
                command,
                space,
                from,
                into,
            } => self.desk_transfer(
                profile,
                space,
                command,
                from,
                DeskDestination::Desk { id: into },
                transfer::Scope::All,
                space_available,
            ),
            DeskCall::Archive { command, space, id } => {
                if !space_available {
                    return Err(WorkError::NotFound);
                }
                self.require_writable_desk(profile, id)?;
                self.desk_write(profile, |tx| {
                    transfer::archive(tx, profile, space, command, id)
                })
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn desk_transfer(
        &mut self,
        profile: ProfileId,
        space: SpaceId,
        command: WorkCommandId,
        from: WorkEnvironmentId,
        to: DeskDestination,
        scope: transfer::Scope,
        space_available: bool,
    ) -> Result<DeskReply, WorkError> {
        if !space_available {
            return Err(WorkError::NotFound);
        }
        let merge = matches!(scope, transfer::Scope::All);
        self.require_writable_desk(profile, from)?;
        if let DeskDestination::Desk { id } = &to {
            self.require_writable_desk(profile, *id)?;
        }
        let conn = self.desk_conn(profile)?;
        let tx = conn.transaction().map_err(unavailable)?;
        let (moved, files) = transfer::transfer(
            &tx,
            profile,
            space,
            command,
            from,
            to,
            scope,
            merge,
            space_available,
        )?;
        tx.commit().map_err(|_| WorkError::OutcomeUnknown)?;
        if let (Some(pictures), Some(target)) = (&self.desk_pictures, moved.to) {
            for file in files {
                if let Some(bytes) = pictures.read(
                    profile,
                    from,
                    &file.name,
                    file.mime,
                    file.version,
                    file.bytes,
                ) {
                    if pictures
                        .write(profile, target, &file.name, file.mime, file.version, &bytes)
                        .is_ok()
                    {
                        let _ = pictures.remove(profile, from, &file.name, file.mime, file.version);
                    }
                }
            }
        }
        Ok(DeskReply::Moved(Box::new(moved)))
    }

    fn recheck_after_held_resolution(&mut self, profile: ProfileId) {
        let _ = self.reconcile_desk_inventory();
        if self.require_complete_desk_inventory().is_err() {
            return;
        }
        self.recheck_fetched_cleanup(profile);
        self.recheck_desk_works(profile);
    }

    fn desk_write(
        &mut self,
        profile: ProfileId,
        work: impl FnOnce(&Transaction<'_>) -> Result<(), WorkError>,
    ) -> Result<DeskReply, WorkError> {
        let conn = self.desk_conn(profile)?;
        let tx = conn.transaction().map_err(unavailable)?;
        work(&tx)?;
        tx.commit().map_err(|_| WorkError::OutcomeUnknown)?;
        Ok(DeskReply::Saved)
    }

    /// A foreground open is about to be applied: the age sweep waits so the
    /// desk being opened is fresh before any of its pictures are judged.
    pub(super) fn desk_opening(&mut self, profile: ProfileId) {
        if let Some(pictures) = &self.desk_pictures {
            pictures.with_state(profile, |state| state.sweep_held = true);
        }
    }

    /// The open was applied (or refused): its pictures are fresh again and
    /// the held sweep runs.
    pub(super) fn desk_opened(&mut self, profile: ProfileId) {
        if let Some(pictures) = &self.desk_pictures {
            pictures.with_state(profile, |state| {
                state.sweep_held = false;
                state.sweep_due = true;
            });
        }
        let _ = self.profile_conn(profile);
    }

    fn confirmation_media(
        &mut self,
        profile: ProfileId,
        desk: WorkEnvironmentId,
    ) -> Result<ConfirmedRecordMedia, WorkError> {
        let set = DeleteSet::load(self.desk_conn(profile)?, &[desk])?;
        if set.works.is_empty() {
            return Ok(ConfirmedRecordMedia::new());
        }
        self.exclusive_media_fingerprints(profile, &set.works)
    }

    fn erase(&mut self, profile: ProfileId, doomed: Doomed) -> Result<DeskReply, WorkError> {
        let _publication = crate::work_frames::publication_guard().map_err(unavailable)?;
        let files = self.desk_files();
        let media = match &doomed {
            Doomed::One { id, .. } => self.confirmation_media(profile, *id)?,
            _ => {
                let conn = self.desk_conn(profile)?;
                let (desks, _, _) =
                    select_doomed_with_media(conn, &doomed, &ConfirmedRecordMedia::new())?;
                if desks.is_empty() {
                    ConfirmedRecordMedia::new()
                } else {
                    let set = DeleteSet::load(conn, &desks)?;
                    self.exclusive_media_fingerprints(profile, &set.works)?
                }
            }
        };
        let protected = self.protected_work_media();
        let meta = &self.meta;
        let conn = self
            .profiles
            .get_mut(&profile)
            .ok_or(WorkError::Unavailable)?;
        let synchronous: i64 = conn
            .query_row("PRAGMA synchronous", [], |r| r.get(0))
            .map_err(unavailable)?;
        conn.pragma_update(None, "synchronous", "FULL")
            .map_err(unavailable)?;
        let committed = commit_erasure_with_media(conn, &doomed, &media, |work| {
            (custody(meta, profile, work, protected), protected).into()
        });
        if conn
            .pragma_update(None, "synchronous", synchronous)
            .is_err()
        {
            eprintln!("store: desk erasure durability setting not restored");
        }
        let mut erasure = committed?;
        if erasure.desks.is_empty() {
            return Ok(DeskReply::Erased(erasure));
        }
        #[cfg(test)]
        if STOP_AFTER_ERASURE_COMMIT.with(|stop| stop.replace(false)) {
            return Ok(DeskReply::Erased(erasure));
        }
        for desk in &erasure.desks {
            let files = files.as_ref().map(|(p, f)| (p, f.as_path()));
            if finish_files(files, profile, conn, *desk).is_err() {
                eprintln!("store: desk erasure files deferred");
            }
        }
        self.resume_desk_works(profile);
        if !erasure.media.is_empty() {
            if let Some(media) = &self.media {
                media.retry_orphan_scan(profile);
            }
        }
        let conn = self.desk_conn(profile)?;
        forget_finished(conn)?;
        erasure.files_pending = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM desk_erasure WHERE (files_done=0 OR works_done=0) AND environment_id IN (SELECT value FROM json_each(?1)))",
                [id_list(&erasure.desks)?],
                |r| r.get(0),
            )
            .map_err(db)?;
        if erasure.files_pending {
            if let Some(pictures) = &self.desk_pictures {
                pictures.with_state(profile, |state| state.journal_due = true);
            }
        }
        Ok(DeskReply::Erased(erasure))
    }

    /// Removes the protected record media of erased works one obligation at a
    /// time; an erasure's works are done when none of its obligations remain.
    /// A work that exists again belongs to a later Create and is left alone.
    pub(in crate::hub) fn resume_desk_works(&mut self, profile: ProfileId) {
        let due = self.profiles.get(&profile).and_then(|conn| {
            conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM desk_erasure WHERE works_done=0)
                     OR EXISTS(SELECT 1 FROM desk_record_media_cleanup)
                     OR EXISTS(SELECT 1 FROM desk_held_cleanup WHERE reason=0)",
                [],
                |row| row.get::<_, bool>(0),
            )
            .ok()
        });
        if due == Some(true) {
            self.resume_desk_works_turn(profile, true, true);
        }
    }

    pub(in crate::hub) fn recheck_desk_works(&mut self, profile: ProfileId) {
        self.desk_media_cursor.remove(&profile);
        self.desk_record_media_cursor.remove(&profile);
        let (mut erasures, mut records) = (true, true);
        while erasures || records {
            (erasures, records) = self.resume_desk_works_turn(profile, erasures, records);
        }
    }

    fn resume_desk_works_turn(
        &mut self,
        profile: ProfileId,
        erasures: bool,
        records: bool,
    ) -> (bool, bool) {
        if !self.profiles.contains_key(&profile) || self.require_complete_desk_inventory().is_err()
        {
            return (false, false);
        }
        if erasures {
            let protected = self.protected_work_media();
            let cursor = self.desk_media_cursor.get(&profile).cloned();
            let (desk_after, work_after) = cursor
                .as_ref()
                .map(|(desk, work)| (Some(desk), Some(work)))
                .unwrap_or_default();
            let pending = (|| {
                self.desk_conn(profile)?
                    .prepare_cached(
                        "SELECT CAST(w.environment_id AS BLOB),CAST(w.work_id AS BLOB),p.work_id IS NOT NULL,
                             CASE WHEN length(CAST(c.value AS BLOB))<=?5 THEN CAST(c.value AS BLOB) END
                         FROM desk_erasure_works w LEFT JOIN desk_protected_erasure p USING (environment_id,work_id)
                         LEFT JOIN settings c ON c.key='desk_record_media_confirmation-'||w.environment_id||'-'||w.work_id
                         WHERE w.media_done=0 AND (p.work_id IS NULL OR ?4)
                         AND (?1 IS NULL OR (w.environment_id,w.work_id)>(CAST(?1 AS TEXT),CAST(?2 AS TEXT)))
                         ORDER BY w.environment_id,w.work_id LIMIT ?3",
                    )
                    .map_err(db)?
                    .query_map(params![desk_after, work_after, MAX_DESKS_PER_ERASURE, protected, MAX_CONFIRMED_MEDIA_HEX_BYTES], |r| {
                        Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, Vec<u8>>(1)?, r.get::<_, bool>(2)?, r.get::<_, Option<Vec<u8>>>(3)?))
                    })
                    .map_err(db)?
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(db)
            })();
            let Ok(pending) = pending else {
                return (false, false);
            };
            if pending.len() >= MAX_DESKS_PER_ERASURE {
                if let Some((desk, work, _, _)) = pending.last() {
                    self.desk_media_cursor
                        .insert(profile, (desk.clone(), work.clone()));
                }
            } else {
                self.desk_media_cursor.remove(&profile);
            }
            for (desk, work, protected, proof) in pending {
                let proof = proof
                    .as_deref()
                    .and_then(|bytes| std::str::from_utf8(bytes).ok());
                let bytes = proof.and_then(hex_bytes);
                let scope = match (proof, bytes.as_deref().map(<[u8]>::as_chunks::<32>)) {
                    (Some("legacy"), _) => RecordMediaScope::Work,
                    (_, Some((rows, []))) if rows.is_sorted() => RecordMediaScope::Confirmed(rows),
                    _ => RecordMediaScope::Unknown,
                };
                let Some(id) = std::str::from_utf8(&work)
                    .ok()
                    .and_then(WorkId::parse)
                    .filter(|id| id.to_string().as_bytes() == work)
                else {
                    continue;
                };
                if canonical_desk_id(&desk).is_none()
                    || !self.purge_erased_work(profile, id, protected, scope)
                {
                    continue;
                }
                let released = self.desk_conn(profile).and_then(|conn| {
                    conn.execute(
                        "UPDATE desk_erasure_works SET media_done=1 WHERE environment_id=CAST(?1 AS TEXT) AND work_id=CAST(?2 AS TEXT)",
                        params![desk, work],
                    )
                    .map_err(db)
                });
                if released.is_err() {
                    eprintln!("store: desk erasure record media deferred");
                }
            }
        }
        self.recheck_uncertain_held_erasure(profile);
        if records {
            self.resume_record_media_cleanup(profile);
        }
        let marked = self.desk_conn(profile).and_then(|conn| {
            conn.execute(
                "UPDATE desk_erasure SET works_done=1 WHERE works_done=0 AND NOT EXISTS (SELECT 1 FROM desk_erasure_works w WHERE w.environment_id=desk_erasure.environment_id AND w.media_done=0)",
                [],
            )
            .map_err(db)?;
            forget_finished(conn)
        });
        if marked.is_err() {
            eprintln!("store: desk erasure record media deferred");
        }
        (
            erasures && self.desk_media_cursor.contains_key(&profile),
            records && self.desk_record_media_cursor.contains_key(&profile),
        )
    }

    fn recheck_uncertain_held_erasure(&mut self, profile: ProfileId) {
        let quiet = self.desk_conn(profile).and_then(|conn| {
            conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM desk_held_cleanup WHERE reason=0)
             AND NOT EXISTS(SELECT 1 FROM works)
             AND NOT EXISTS(SELECT 1 FROM user_resources WHERE kind IN ('media','object'))",
                [],
                |row| row.get::<_, bool>(0),
            )
            .map_err(db)
        });
        if quiet != Ok(true) {
            return;
        }
        let records_absent = |conn: &mut Connection| {
            conn.query_row(
                "SELECT NOT EXISTS(SELECT 1 FROM work_record_media WHERE profile_id=?1)",
                [profile.to_string()],
                |row| row.get::<_, bool>(0),
            )
            .map_err(|_| zephium_agentic::AgentWorkJournalError::Uncertain)
        };
        if records_absent(&mut self.meta) != Ok(true)
            || (self.protected_work_media()
                && self.with_record_media_connection(true, records_absent) != Ok(true))
        {
            return;
        }
        if let Some(root) = &self.dir {
            for folder in ["desk-pictures", "work-frames", "media"] {
                let root = root.join(folder);
                let owner = root.join(profile.to_string());
                if !real_directory(&root).is_ok_and(|exists| !exists || directory_empty(&owner)) {
                    return;
                }
            }
        }
        let _ = self.desk_conn(profile).and_then(|conn| {
            conn.execute_batch(
                "UPDATE desk_held_cleanup SET reason=1 WHERE reason=0;
                 DELETE FROM desk_held_cleanup WHERE reason=1 AND NOT EXISTS(
                    SELECT 1 FROM desk_erasure WHERE CAST(environment_id AS BLOB)=desk_held_cleanup.raw_id);",
            ).map_err(db)
        });
    }

    fn resume_record_media_cleanup(&mut self, profile: ProfileId) {
        let after = self.desk_record_media_cursor.get(&profile).cloned();
        let protected = self.protected_work_media();
        let Ok(pending) = self.desk_conn(profile).and_then(|conn| {
            conn.prepare_cached(
                "SELECT CAST(work_id AS BLOB),protected_media FROM desk_record_media_cleanup q
                 WHERE (q.protected_media=0 OR ?1)
                 AND (?3 IS NULL OR q.work_id>CAST(?3 AS TEXT))
                 AND NOT EXISTS(SELECT 1 FROM works w WHERE w.id=q.work_id)
                 ORDER BY work_id LIMIT ?2",
            )
            .map_err(db)?
            .query_map(params![protected, MAX_DESKS_PER_ERASURE, after], |r| {
                Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, bool>(1)?))
            })
            .map_err(db)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db)
        }) else {
            self.desk_record_media_cursor.remove(&profile);
            return;
        };
        if pending.len() == MAX_DESKS_PER_ERASURE {
            if let Some((last, _)) = pending.last() {
                self.desk_record_media_cursor.insert(profile, last.clone());
            }
        } else {
            self.desk_record_media_cursor.remove(&profile);
        }
        for (raw, protected) in pending {
            if let Some(work) = std::str::from_utf8(&raw).ok().and_then(WorkId::parse) {
                if self.purge_erased_work(profile, work, protected, RecordMediaScope::Work) {
                    let _ = self.desk_conn(profile).and_then(|conn| conn.execute(
                        "DELETE FROM desk_record_media_cleanup WHERE work_id=?1 AND protected_media=?2",
                        params![work.to_string(), protected],
                    ).map_err(db));
                }
            }
        }
    }

    /// Purges what an erased work left in the protected store, unless the
    /// work exists again. True when nothing of the erased work is left to do.
    fn purge_erased_work(
        &mut self,
        profile: ProfileId,
        work: WorkId,
        protected: bool,
        scope: RecordMediaScope<'_>,
    ) -> bool {
        let exists = self.desk_conn(profile).and_then(|conn| {
            conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM works WHERE id=?1)",
                [work.to_string()],
                |r| r.get::<_, bool>(0),
            )
            .map_err(db)
        });
        match exists {
            Ok(false) => self.settle_erased_record_media(profile, work, protected, scope),
            Ok(true) | Err(_) => false,
        }
    }

    /// A Work id about to be created again: what an erasure of the earlier
    /// work still owes is finished first, so it can never reach the new one.
    pub(super) fn fence_reused_work(
        &mut self,
        profile: ProfileId,
        work: WorkId,
    ) -> Result<(), WorkError> {
        let files = self.desk_files();
        let conn = self.desk_conn(profile)?;
        let (frames_pending, media_pending): (bool, bool) = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM desk_erasure_works w JOIN desk_erasure e USING(environment_id) WHERE w.work_id=?1 AND e.files_done=0),
                        (EXISTS(SELECT 1 FROM desk_erasure_works WHERE work_id=?1 AND media_done=0)
                          OR EXISTS(SELECT 1 FROM desk_record_media_cleanup WHERE work_id=?1))",
                [work.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(db)?;
        if frames_pending || media_pending {
            self.require_complete_desk_inventory()?;
        }
        if frames_pending {
            if let Some((_, frames)) = files {
                remove_frames(self.desk_conn(profile)?, &frames, profile, None, Some(work))
                    .map_err(unavailable)?;
            }
        }
        if media_pending {
            self.recheck_desk_works(profile);
            let still_pending = self.desk_conn(profile)?.query_row(
                "SELECT EXISTS(SELECT 1 FROM desk_erasure_works WHERE work_id=?1 AND media_done=0)
                     OR EXISTS(SELECT 1 FROM desk_record_media_cleanup WHERE work_id=?1)",
                [work.to_string()],
                |row| row.get::<_, bool>(0),
            ).map_err(db)?;
            if still_pending {
                return Err(WorkError::Unavailable);
            }
        }
        Ok(())
    }

    /// Copies frames of the old per-profile folder to every desk that holds
    /// their work, and removes an old frame only once each holder has a
    /// committed picture of it. A picture already on a desk is never
    /// replaced. Frames of a work that no longer exists are removed; frames
    /// of a live work that no desk holds, or whose picture cannot be used,
    /// stay where they are and are counted as kept.
    fn import_frames(&mut self, profile: ProfileId) -> Result<DeskReply, WorkError> {
        let (pictures, frames) = self.desk_files().ok_or(WorkError::Unavailable)?;
        let runtime_session = runtime_store::RuntimeClock {
            session: self.work_runtime_session,
            tick_ms: i64::try_from(self.work_runtime_epoch.elapsed().as_millis())
                .map_err(unavailable)?,
        };
        let conn = self.desk_conn(profile)?;
        let dir = frames.join(profile.to_string());
        let (mut moved, mut dropped, mut kept, mut acted) = (0_u16, 0_u16, 0_u16, 0_usize);
        let mut more = false;
        if !real_directory(&frames).map_err(unavailable)?
            || !real_directory(&dir).map_err(unavailable)?
        {
            return Ok(DeskReply::Imported {
                moved,
                dropped,
                kept,
                more,
            });
        }
        let filter = erased_work_filter(conn).map_err(db)?;
        let incomplete: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM work_environments WHERE indexed=0)",
                [],
                |row| row.get(0),
            )
            .map_err(db)?;
        let mut entries = std::fs::read_dir(&dir).map_err(unavailable)?;
        for entry in entries.by_ref().take(MAX_FRAME_SCAN) {
            let Ok(entry) = entry else {
                more = true;
                continue;
            };
            let Some((stem, record)) = frame_sidecar(&entry) else {
                kept = kept.saturating_add(u16::from(is_named_frame(&entry, ".json")));
                continue;
            };
            if acted == MAX_FRAMES_PER_IMPORT {
                more = true;
                break;
            }
            let live: bool = conn
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM works WHERE id=?1)",
                    [record.work.to_string()],
                    |r| r.get(0),
                )
                .map_err(db)?;
            let sidecar = entry.path();
            if incomplete {
                kept = kept.saturating_add(1);
                continue;
            }
            if !live {
                acted += 1;
                match remove_frame(&dir, &stem, &sidecar) {
                    Ok(()) => dropped = dropped.saturating_add(1),
                    Err(_) => more = true,
                }
                continue;
            }
            if requires_frame_custody(conn, record.work, &filter)?
                && !runtime_store::projection(conn, profile, record.work, runtime_session)
                    .is_ok_and(|projection| {
                        projection.executions.iter().any(|execution| {
                            execution.id == record.execution
                                && execution
                                    .attempts
                                    .iter()
                                    .any(|attempt| attempt.id == record.attempt)
                                && execution.steps.iter().any(|step| step.id == record.step)
                        })
                    })
            {
                kept = kept.saturating_add(1);
                continue;
            }
            let holders = match (owner_of(conn, record.work), holders_of(conn, record.work)) {
                (Ok(Some(owner)), Ok(holders)) if holders.as_slice() == [owner] => holders,
                _ => {
                    kept = kept.saturating_add(1);
                    continue;
                }
            };
            let source = legacy_pixels(&dir.join(format!("{stem}.png")));
            if matches!(source, LegacyFrame::Held) {
                kept = kept.saturating_add(1);
                continue;
            }
            acted += 1;
            let node = DeskPictureNode::Frame {
                attempt: record.attempt,
                step: record.step,
            };
            let name = DeskPictureName::of(&node)?;
            let node = node.key()?;
            let mut stored = true;
            for desk in &holders {
                match frame_destination(&pictures, profile, conn, *desk, &name)? {
                    FrameDestination::Readable => {}
                    FrameDestination::Absent => {
                        let LegacyFrame::Readable(bytes) = &source else {
                            stored = false;
                            continue;
                        };
                        let write = PictureWrite {
                            desk: *desk,
                            name: &name,
                            node: &node,
                            mime: DeskPictureMime::Png,
                            bytes: bytes.len(),
                            allow_eviction: true,
                        };
                        if put_picture(&pictures, profile, conn, write, bytes).is_err() {
                            stored = false;
                            more = true;
                        }
                    }
                    FrameDestination::Held => stored = false,
                }
            }
            for desk in &holders {
                stored &= matches!(
                    frame_destination(&pictures, profile, conn, *desk, &name)?,
                    FrameDestination::Readable
                );
            }
            if !stored {
                kept = kept.saturating_add(1);
                continue;
            }
            match remove_frame(&dir, &stem, &sidecar) {
                Ok(()) => moved = moved.saturating_add(1),
                Err(_) => more = true,
            }
        }
        Ok(DeskReply::Imported {
            moved,
            dropped,
            kept,
            more: more || entries.next().is_some(),
        })
    }
}

#[cfg(test)]
#[path = "desk/tests.rs"]
mod tests;
