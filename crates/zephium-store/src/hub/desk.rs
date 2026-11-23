//! Desks on the profile connection: searches, pages, pictures, history and
//! erasure. Every erasure decides what goes from `work_environment_refs`
//! inside the transaction that deletes; files follow only after commit.
use super::environment_store::{read as read_desk, summary};
use super::{db, revision, runtime_store, Hub};
use crate::desk_pictures::{real_directory, remove_entry, DeskPictureStore, Found};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use std::collections::{BTreeSet, HashSet};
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
            WorkEnvironmentReference::Resource { resource } => ("resource", resource.to_string()),
            WorkEnvironmentReference::Browser { tab } => ("browser", tab.to_string()),
            WorkEnvironmentReference::Search { search } => ("search", search.to_string()),
            WorkEnvironmentReference::Folder { .. } | WorkEnvironmentReference::Link { .. } => {
                continue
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
    let wanted = element_refs(snapshot);
    let held = tx
        .prepare_cached("SELECT kind,target FROM work_environment_refs WHERE environment_id=?1")
        .map_err(db)?
        .query_map([&id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(db)?
        .collect::<Result<BTreeSet<_>, _>>()
        .map_err(db)?;
    let searches = tx
        .prepare_cached("SELECT id FROM desk_searches WHERE environment_id=?1")
        .map_err(db)?
        .query_map([&id], |r| r.get::<_, String>(0))
        .map_err(db)?
        .collect::<Result<HashSet<_>, _>>()
        .map_err(db)?;
    for (kind, target) in &held {
        let kept = wanted.contains(&(kind.clone(), target.clone()))
            || (kind == "search" && searches.contains(target));
        if !kept {
            tx.prepare_cached(
                "DELETE FROM work_environment_refs WHERE environment_id=?1 AND kind=?2 AND target=?3",
            )
            .map_err(db)?
            .execute(params![id, kind, target])
            .map_err(db)?;
        }
    }
    for (kind, target) in &wanted {
        if !held.contains(&(kind.clone(), target.clone())) {
            tx.prepare_cached(
                "INSERT INTO work_environment_refs(environment_id,kind,target) VALUES (?1,?2,?3)",
            )
            .map_err(db)?
            .execute(params![id, kind, target])
            .map_err(db)?;
        }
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
    tx: &Transaction<'_>,
    id: WorkEnvironmentId,
) -> Result<Vec<(i64, String)>, WorkError> {
    tx.prepare_cached(
        "SELECT asked_ms, CASE WHEN length(CAST(text AS BLOB))<=?2 THEN text ELSE '' END FROM desk_searches WHERE environment_id=?1 AND kind!='address' ORDER BY asked_ms,id LIMIT ?3",
    )
    .map_err(db)?
    .query_map(
        params![
            id.to_string(),
            MAX_DESK_SEARCH_TEXT_BYTES as i64,
            MAX_DESK_SEARCHES as i64
        ],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .map_err(db)?
    .collect::<Result<Vec<_>, _>>()
    .map_err(db)
}

/// (opened, searches, pages, pictures) of one desk.
pub(super) fn counts(
    tx: &Transaction<'_>,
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
    let mut texts = vec![title];
    texts.extend(
        tx.prepare_cached(
            "SELECT text FROM desk_searches WHERE environment_id=?1 UNION ALL SELECT title FROM desk_pages WHERE environment_id=?1",
        )
        .map_err(db)?
        .query_map([&key], |r| r.get::<_, String>(0))
        .map_err(db)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db)?,
    );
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
/// stored. A body that cannot be read keeps its desk, gets no references and
/// is marked unindexed, which makes every erasure keep all shared records.
pub(crate) fn backfill(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    let rows = tx
        .prepare(
            "SELECT CASE WHEN length(CAST(id AS BLOB))=26 THEN id END, CASE WHEN length(CAST(body AS BLOB))<=?1 THEN body END, rowid FROM work_environments ORDER BY rowid LIMIT ?2",
        )?
        .query_map(
            params![
                MAX_ENVIRONMENT_BODY_BYTES as i64,
                MAX_DESKS_PER_PROFILE as i64 + 1
            ],
            |r| {
                Ok((
                    r.get::<_, Option<String>>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            },
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > MAX_DESKS_PER_PROFILE {
        return Err(rusqlite::Error::InvalidQuery);
    }
    for (id, body, rowid) in rows {
        let id = id.as_deref().and_then(WorkEnvironmentId::parse);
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

fn desk_exists(conn: &Connection, id: WorkEnvironmentId) -> Result<bool, WorkError> {
    conn.prepare_cached("SELECT EXISTS(SELECT 1 FROM work_environments WHERE id=?1)")
        .map_err(db)?
        .query_row([id.to_string()], |r| r.get(0))
        .map_err(db)
}

fn picture_row(
    conn: &Connection,
    desk: WorkEnvironmentId,
    name: &DeskPictureName,
    mime: DeskPictureMime,
) -> Result<bool, WorkError> {
    conn.prepare_cached(
        "SELECT EXISTS(SELECT 1 FROM desk_pictures WHERE environment_id=?1 AND name=?2 AND mime=?3)",
    )
    .map_err(db)?
    .query_row(
        params![desk.to_string(), name.as_str(), mime.as_str()],
        |r| r.get(0),
    )
    .map_err(db)
}

fn dimensions(mime: DeskPictureMime, bytes: &[u8]) -> Result<(), WorkError> {
    let format = match mime {
        DeskPictureMime::Jpeg => image::ImageFormat::Jpeg,
        DeskPictureMime::Png => image::ImageFormat::Png,
    };
    let (width, height) = image::ImageReader::with_format(std::io::Cursor::new(bytes), format)
        .into_dimensions()
        .map_err(|_| WorkError::Invalid)?;
    if width == 0
        || height == 0
        || width > MAX_DESK_PICTURE_DIMENSION
        || height > MAX_DESK_PICTURE_DIMENSION
    {
        return Err(WorkError::Invalid);
    }
    Ok(())
}

fn node_on_desk(
    conn: &Connection,
    desk: WorkEnvironmentId,
    node: &DeskPictureNode,
) -> Result<bool, WorkError> {
    match node {
        DeskPictureNode::Results { search } | DeskPictureNode::Row { search, .. } => {
            search_on_desk(conn, desk, *search)
        }
        DeskPictureNode::Page { page } => page_on_desk(conn, desk, *page),
        // The application attests the frame; the run it came from is its own.
        DeskPictureNode::Frame { .. } => Ok(true),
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
}

fn picture_of(desk: &str, name: &str, mime: &str) -> Option<Picture> {
    Some(Picture {
        desk: WorkEnvironmentId::parse(desk)?,
        name: DeskPictureName::parse(name)?,
        mime: DeskPictureMime::parse(mime)?,
    })
}

/// Unlinks files whose rows are gone; a file that has a row stays.
fn unlink(pictures: &DeskPictureStore, profile: ProfileId, conn: &Connection, gone: &[Picture]) {
    for picture in gone {
        let held = picture_row(conn, picture.desk, &picture.name, picture.mime).unwrap_or(true);
        if !held
            && pictures
                .remove(profile, picture.desk, &picture.name, picture.mime)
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
    let mut victims: Vec<(String, String, String, i64)> = tx
        .prepare(
            "SELECT p.environment_id,p.name,p.mime,p.bytes FROM desk_pictures p JOIN work_environments e ON e.id=p.environment_id WHERE e.opened_ms<?1 ORDER BY p.seen_ms,p.environment_id,p.name LIMIT ?2",
        )
        .map_err(db)?
        .query_map(params![stale_before, MAX_SWEEP_VICTIMS as i64 + 1], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })
        .map_err(db)?
        .collect::<Result<_, _>>()
        .map_err(db)?;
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
    if !more {
        let (mut count, mut total): (i64, i64) = tx
            .query_row(
                "SELECT count(*),coalesce(sum(bytes),0) FROM desk_pictures",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(db)?;
        let over = |count: i64, total: i64| {
            count > MAX_PROFILE_PICTURES as i64 || total > MAX_PROFILE_PICTURE_BYTES as i64
        };
        if over(count, total) {
            let budget = MAX_SWEEP_VICTIMS - victims.len();
            let oldest: Vec<(String, String, String, i64)> = tx
                .prepare(
                    "SELECT environment_id,name,mime,bytes FROM desk_pictures ORDER BY seen_ms,environment_id,name LIMIT ?1",
                )
                .map_err(db)?
                .query_map([budget as i64], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
                })
                .map_err(db)?
                .collect::<Result<_, _>>()
                .map_err(db)?;
            for victim in oldest {
                if !over(count, total) {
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
            more = over(count, total);
        }
    }
    tx.commit().map_err(|_| WorkError::OutcomeUnknown)?;
    let gone: Vec<Picture> = victims
        .iter()
        .filter_map(|(desk, name, mime, _)| picture_of(desk, name, mime))
        .collect();
    unlink(pictures, profile, conn, &gone);
    Ok(more)
}

/// Old agent frames of works that no longer exist; frames of live works stay.
fn remove_frames(
    conn: &Connection,
    frames: &Path,
    profile: ProfileId,
    works: &[WorkId],
) -> std::io::Result<()> {
    if works.is_empty() {
        return Ok(());
    }
    let dir = frames.join(profile.to_string());
    if !real_directory(frames)? || !real_directory(&dir)? {
        return Ok(());
    }
    let mut gone = HashSet::new();
    for work in works {
        let live: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM works WHERE id=?1)",
                [work.to_string()],
                |r| r.get(0),
            )
            .map_err(std::io::Error::other)?;
        if !live {
            gone.insert(*work);
        }
    }
    let mut failed = false;
    for entry in std::fs::read_dir(&dir)?.take(MAX_FRAME_SCAN) {
        let entry = entry?;
        let Some((stem, record)) = frame_sidecar(&entry) else {
            continue;
        };
        if gone.contains(&record.work) {
            failed |= remove_entry(&dir.join(format!("{stem}.png"))).is_err();
            failed |= remove_entry(&entry.path()).is_err();
        }
    }
    if failed {
        return Err(std::io::Error::other("frame removal incomplete"));
    }
    Ok(())
}

/// A bounded, well-formed `<attempt>-<step>.json` sidecar of the old store.
fn frame_sidecar(entry: &std::fs::DirEntry) -> Option<(String, crate::WorkFrameRecord)> {
    let name = entry.file_name();
    let stem = name.to_str()?.strip_suffix(".json")?.to_owned();
    let meta = entry.metadata().ok()?;
    if !entry.file_type().ok()?.is_file() || meta.len() > MAX_FRAME_SIDECAR_BYTES {
        return None;
    }
    let bytes = std::fs::read(entry.path()).ok()?;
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
    if let Some((pictures, frames)) = files {
        let works = erased_works(conn, desk)?;
        let erased = pictures.erase_desk(profile, desk).is_ok();
        let framed = remove_frames(conn, frames, profile, &works).is_ok();
        if !erased || !framed {
            return Ok(false);
        }
    }
    conn.execute(
        "UPDATE desk_erasure SET files_done=1 WHERE environment_id=?1",
        [desk.to_string()],
    )
    .map_err(db)?;
    Ok(true)
}

fn erased_works(conn: &Connection, desk: WorkEnvironmentId) -> Result<Vec<WorkId>, WorkError> {
    conn.prepare_cached(
        "SELECT work_id FROM desk_erasure_works WHERE environment_id=?1 ORDER BY work_id LIMIT ?2",
    )
    .map_err(db)?
    .query_map(
        params![desk.to_string(), MAX_WORKS_PER_PROFILE as i64],
        |r| r.get::<_, String>(0),
    )
    .map_err(db)?
    .map(|row| {
        row.map_err(db)
            .and_then(|id| WorkId::parse(&id).ok_or(WorkError::Unavailable))
    })
    .collect()
}

fn forget_finished(conn: &Connection) -> Result<(), WorkError> {
    conn.execute(
        "DELETE FROM desk_erasure WHERE files_done=1 AND works_done=1",
        [],
    )
    .map_err(db)?;
    Ok(())
}

/// Store-turn upkeep on a profile connection: once per process the erasure
/// journal resumes and a sweep runs; each turn scans a bounded slice of the
/// picture folders. Failures wait for a later turn and log no path.
pub(in crate::hub) fn maintain(
    pictures: &DeskPictureStore,
    frames: &Path,
    profile: ProfileId,
    conn: &mut Connection,
) {
    let resume = pictures.with_state(profile, |state| {
        let first = !state.resumed;
        if first {
            state.resumed = true;
            state.sweep_due = true;
        }
        first
    });
    if resume {
        let resumed = (|| {
            let pending = conn
                .prepare(
                    "SELECT environment_id FROM desk_erasure WHERE files_done=0 ORDER BY recorded_ms,environment_id LIMIT ?1",
                )
                .map_err(db)?
                .query_map([MAX_DESKS_PER_ERASURE as i64], |r| r.get::<_, String>(0))
                .map_err(db)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(db)?;
            for desk in pending {
                let desk = WorkEnvironmentId::parse(&desk).ok_or(WorkError::Unavailable)?;
                finish_files(Some((pictures, frames)), profile, conn, desk)?;
            }
            forget_finished(conn)
        })();
        if resumed.is_err() {
            eprintln!("store: desk erasure resume deferred");
        }
    }
    if pictures.with_state(profile, |state| state.sweep_due) {
        match sweep(pictures, profile, conn) {
            Ok(more) => pictures.with_state(profile, |state| state.sweep_due = more),
            Err(_) => eprintln!("store: desk picture sweep deferred"),
        }
    }
    let rows: &Connection = conn;
    let judged = pictures.scan_turn(profile, |found| {
        let removable = match found {
            Found::Desk(desk) => desk_exists(rows, *desk).map(|exists| !exists),
            Found::File {
                desk, name, mime, ..
            } => picture_row(rows, *desk, name, *mime).map(|held| !held),
            Found::Temporary(_) => Ok(true),
        };
        removable.map_err(|_| std::io::Error::other("desk rows unavailable"))
    });
    if judged.is_err() {
        eprintln!("store: desk picture scan deferred");
    }
}

/// Which desks one erasure removes.
enum Doomed {
    One {
        id: WorkEnvironmentId,
        space: SpaceId,
        expected: WorkRevision,
    },
    Space(SpaceId),
    /// Spaces the restored session no longer has; desks made before this open.
    Missing {
        kept: Vec<SpaceId>,
        before_ms: i64,
    },
    Untouched {
        only: Option<WorkEnvironmentId>,
        keep: Vec<WorkEnvironmentId>,
        before_ms: Option<i64>,
    },
}

fn id_list<T: ToString>(ids: &[T]) -> Result<String, WorkError> {
    serde_json::to_string(&ids.iter().map(ToString::to_string).collect::<Vec<_>>())
        .map_err(|_| WorkError::Invalid)
}

fn ids_of(rows: Vec<String>) -> Result<Vec<WorkEnvironmentId>, WorkError> {
    rows.iter()
        .map(|id| WorkEnvironmentId::parse(id).ok_or(WorkError::Unavailable))
        .collect()
}

fn select_doomed(
    tx: &Transaction<'_>,
    doomed: &Doomed,
) -> Result<(Vec<WorkEnvironmentId>, bool), WorkError> {
    let limit = MAX_DESKS_PER_ERASURE as i64 + 1;
    let strings = |sql: &str, args: &[&dyn rusqlite::ToSql]| -> Result<Vec<String>, WorkError> {
        tx.prepare(sql)
            .map_err(db)?
            .query_map(args, |r| r.get::<_, String>(0))
            .map_err(db)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db)
    };
    let mut ids = match doomed {
        Doomed::One {
            id,
            space,
            expected,
        } => {
            let (stored_space, stored_revision): (String, i64) = tx
                .query_row(
                    "SELECT space_id,revision FROM work_environments WHERE id=?1",
                    [id.to_string()],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .map_err(db)?
                .ok_or(WorkError::NotFound)?;
            if stored_space != space.to_string() {
                return Err(WorkError::NotFound);
            }
            if stored_revision != expected.get() as i64 {
                return Err(WorkError::Conflict);
            }
            return Ok((vec![*id], false));
        }
        Doomed::Space(space) => ids_of(strings(
            "SELECT id FROM work_environments WHERE space_id=?1 ORDER BY id LIMIT ?2",
            &[&space.to_string(), &limit],
        )?)?,
        Doomed::Missing { kept, before_ms } => ids_of(strings(
            "SELECT id FROM work_environments WHERE space_id NOT IN (SELECT value FROM json_each(?1)) AND created_ms<?2 ORDER BY id LIMIT ?3",
            &[&id_list(kept)?, before_ms, &limit],
        )?)?,
        Doomed::Untouched {
            only,
            keep,
            before_ms,
        } => ids_of(strings(
            "SELECT id FROM work_environments e WHERE revision=1 AND indexed=1
                AND (?1 IS NULL OR id=?1) AND id NOT IN (SELECT value FROM json_each(?2))
                AND (?3 IS NULL OR created_ms<?3)
                AND CASE WHEN json_valid(body) THEN json_array_length(body,'$.elements')=0 AND json_array_length(body,'$.areas')=0 ELSE 0 END
                AND NOT EXISTS (SELECT 1 FROM work_environment_refs r WHERE r.environment_id=e.id)
                AND NOT EXISTS (SELECT 1 FROM desk_searches s WHERE s.environment_id=e.id)
                AND NOT EXISTS (SELECT 1 FROM desk_pages p WHERE p.environment_id=e.id)
                AND NOT EXISTS (SELECT 1 FROM desk_pictures p WHERE p.environment_id=e.id)
             ORDER BY id LIMIT ?4",
            &[&only.map(|id| id.to_string()), &id_list(keep)?, before_ms, &limit],
        )?)?,
    };
    let more = ids.len() > MAX_DESKS_PER_ERASURE;
    ids.truncate(MAX_DESKS_PER_ERASURE);
    Ok((ids, more))
}

/// The transaction of one erasure. What goes besides the desks is decided
/// here from reference rows: objectives and fetched media no other desk
/// references. While any other desk's references are unknown, nothing
/// shared goes at all.
fn commit_erasure(conn: &mut Connection, doomed: &Doomed) -> Result<DeskErasure, WorkError> {
    let tx = conn.transaction().map_err(unavailable)?;
    let (desks, more) = select_doomed(&tx, doomed)?;
    if desks.is_empty() {
        return Ok(DeskErasure::default());
    }
    let set = id_list(&desks)?;
    let unknown: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM work_environments WHERE indexed=0 AND id NOT IN (SELECT value FROM json_each(?1)))",
            [&set],
            |r| r.get(0),
        )
        .map_err(db)?;
    let mut works = vec![];
    let mut media = vec![];
    if !unknown {
        let exclusive = |kind: &str| -> Result<Vec<String>, WorkError> {
            tx.prepare(
                "SELECT DISTINCT r.target FROM work_environment_refs r WHERE r.kind=?2 AND r.environment_id IN (SELECT value FROM json_each(?1))
                 AND NOT EXISTS (SELECT 1 FROM work_environment_refs o WHERE o.kind=?2 AND o.target=r.target AND o.environment_id NOT IN (SELECT value FROM json_each(?1)))
                 ORDER BY r.target",
            )
            .map_err(db)?
            .query_map(params![set, kind], |r| r.get::<_, String>(0))
            .map_err(db)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db)
        };
        for target in exclusive("objective")? {
            let work = WorkId::parse(&target).ok_or(WorkError::Unavailable)?;
            let Some(current) = tx
                .query_row("SELECT revision FROM works WHERE id=?1", [&target], |r| {
                    r.get::<_, i64>(0)
                })
                .optional()
                .map_err(db)?
            else {
                continue;
            };
            runtime_store::require_idle(&tx, work, revision(current)?)?;
            tx.execute("DELETE FROM works WHERE id=?1", [&target])
                .map_err(db)?;
            works.push(work);
        }
        for target in exclusive("resource")? {
            let fetched: Option<Option<String>> = tx
                .query_row(
                    "SELECT json_extract(u.body,'$.content.asset.digest') FROM user_resources u
                     WHERE u.id=?1 AND u.kind='media' AND u.pinned=0
                       AND CASE WHEN json_valid(u.body) THEN json_extract(u.body,'$.content.asset.origin.kind')='fetched' ELSE 0 END
                       AND NOT EXISTS (SELECT 1 FROM user_resources x WHERE x.id!=u.id AND CASE WHEN json_valid(x.body) THEN EXISTS(SELECT 1 FROM json_each(x.body,'$.related') j WHERE j.value=u.id) ELSE 1 END)",
                    [&target],
                    |r| r.get(0),
                )
                .optional()
                .map_err(db)?;
            let Some(digest) = fetched else {
                continue;
            };
            tx.execute(
                "DELETE FROM user_resource_receipts WHERE resource_id=?1",
                [&target],
            )
            .map_err(db)?;
            tx.execute(
                "DELETE FROM user_resources WHERE id=?1 AND kind='media'",
                [&target],
            )
            .map_err(db)?;
            if let Some(digest) = digest.filter(|d| super::super::media::valid_digest(d)) {
                media.push(digest.to_ascii_lowercase());
            }
        }
    }
    let recorded = now_ms()?;
    for (index, desk) in desks.iter().enumerate() {
        let key = desk.to_string();
        if tx
            .execute("DELETE FROM work_environments WHERE id=?1", [&key])
            .map_err(db)?
            != 1
        {
            return Err(WorkError::Conflict);
        }
        let works_pending = index == 0 && !works.is_empty() && cfg!(feature = "work-execution");
        tx.execute(
            "INSERT INTO desk_erasure(environment_id,recorded_ms,files_done,works_done) VALUES (?1,?2,0,?3)",
            params![key, recorded, !works_pending],
        )
        .map_err(db)?;
    }
    for work in &works {
        tx.execute(
            "INSERT INTO desk_erasure_works(environment_id,work_id) VALUES (?1,?2)",
            params![desks[0].to_string(), work.to_string()],
        )
        .map_err(db)?;
    }
    tx.commit().map_err(|_| WorkError::OutcomeUnknown)?;
    Ok(DeskErasure {
        desks,
        works,
        media,
        files_pending: true,
        more,
    })
}

fn read_search(row: &rusqlite::Row<'_>) -> rusqlite::Result<Option<DeskSearch>> {
    let id: Option<String> = row.get(0)?;
    let text: Option<String> = row.get(1)?;
    let kind: String = row.get(2)?;
    let engine: String = row.get(3)?;
    let asked: i64 = row.get(4)?;
    let body: Option<String> = row.get(5)?;
    let parsed = (|| {
        let search = DeskSearch {
            id: SearchId::parse(&id?)?,
            text: text?,
            kind: parse_kind(&kind)?,
            engine: SearchEngine::from_id(&engine)?,
            asked_ms: stored_millis(asked)?,
            body: DeskSearchBody::new(body?).ok()?,
        };
        search.validate().ok().map(|()| search)
    })();
    Ok(parsed)
}

fn read_page(row: &rusqlite::Row<'_>) -> rusqlite::Result<Option<DeskPage>> {
    let id: String = row.get(0)?;
    let search: Option<String> = row.get(1)?;
    let parent: Option<String> = row.get(2)?;
    let slot: Option<i64> = row.get(3)?;
    let entry: Option<String> = row.get(4)?;
    let tab: Option<String> = row.get(5)?;
    let url: Option<String> = row.get(6)?;
    let title: Option<String> = row.get(7)?;
    let host: Option<String> = row.get(8)?;
    let opened: i64 = row.get(9)?;
    let closed: Option<i64> = row.get(10)?;
    let parsed = (|| {
        let page = DeskPage {
            id: DeskPageId::parse(&id)?,
            search: match search {
                Some(search) => Some(SearchId::parse(&search)?),
                None => None,
            },
            parent: match parent {
                Some(parent) => Some(DeskPageId::parse(&parent)?),
                None => None,
            },
            row: match (slot, entry) {
                (Some(slot), Some(entry)) => Some(PageRow {
                    slot: u8::try_from(slot).ok()?,
                    entry,
                }),
                (None, None) => None,
                _ => return None,
            },
            tab: match tab {
                Some(tab) => Some(ItemId::parse(&tab)?),
                None => None,
            },
            url: url?,
            title: title?,
            host: host?,
            opened_ms: stored_millis(opened)?,
            closed_ms: match closed {
                Some(closed) => Some(stored_millis(closed)?),
                None => None,
            },
        };
        page.validate().ok().map(|()| page)
    })();
    Ok(parsed)
}

fn read_record(conn: &Connection, id: WorkEnvironmentId) -> Result<DeskRecord, WorkError> {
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
    let searches = conn
        .prepare(
            "SELECT CASE WHEN length(CAST(id AS BLOB))=16 THEN id END, CASE WHEN length(CAST(text AS BLOB))<=?2 THEN text END, CAST(kind AS TEXT), CAST(engine AS TEXT), asked_ms, CASE WHEN length(CAST(body AS BLOB))<=?3 THEN body END FROM desk_searches WHERE environment_id=?1 ORDER BY asked_ms,id LIMIT ?4",
        )
        .map_err(db)?
        .query_map(
            params![
                key,
                MAX_DESK_SEARCH_TEXT_BYTES as i64,
                MAX_DESK_SEARCH_BODY_BYTES as i64,
                MAX_DESK_SEARCHES as i64
            ],
            read_search,
        )
        .map_err(db)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db)?;
    let pages = conn
        .prepare(
            "SELECT id,search_id,parent_id,row_slot,row_entry,tab_id, CASE WHEN length(CAST(url AS BLOB))<=?2 THEN url END, CASE WHEN length(CAST(title AS BLOB))<=?3 THEN title END, CASE WHEN length(CAST(host AS BLOB))<=?4 THEN host END, opened_ms,closed_ms FROM desk_pages WHERE environment_id=?1 ORDER BY opened_ms,id LIMIT ?5",
        )
        .map_err(db)?
        .query_map(
            params![
                key,
                MAX_DESK_PAGE_URL_BYTES as i64,
                MAX_DESK_PAGE_TITLE_BYTES as i64,
                MAX_DESK_PAGE_HOST_BYTES as i64,
                MAX_DESK_PAGES as i64
            ],
            read_page,
        )
        .map_err(db)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db)?;
    let missing = searches.iter().filter(|row| row.is_none()).count()
        + pages.iter().filter(|row| row.is_none()).count();
    let unreadable = u16::try_from(missing).unwrap_or(u16::MAX);
    let searches = searches.into_iter().flatten().collect();
    let pages = pages.into_iter().flatten().collect();
    Ok(DeskRecord {
        id,
        space: SpaceId::parse(&space).ok_or(WorkError::Unavailable)?,
        searches,
        pages,
        pictures_dropped: dropped,
        unreadable,
    })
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
        None => tx.execute(
            "INSERT INTO desk_searches(id,environment_id,text,kind,engine,asked_ms,body) VALUES (?1,?2,?3,?4,?5,?6,?7)",
            values,
        ),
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
    let values = params![
        id,
        key,
        page.search.map(|s| s.to_string()),
        page.parent.map(|p| p.to_string()),
        page.row.as_ref().map(|row| i64::from(row.slot)),
        page.row.as_ref().map(|row| row.entry.clone()),
        tab,
        page.url,
        page.title,
        page.host,
        millis(page.opened_ms)?,
        page.closed_ms.map(millis).transpose()?
    ];
    let changed = match holder(tx, "desk_pages", &id)? {
        Some(holder) if holder != key => return Err(WorkError::Conflict),
        Some(_) => tx.execute(
            "UPDATE desk_pages SET search_id=?3,parent_id=?4,row_slot=?5,row_entry=?6,tab_id=?7,url=?8,title=?9,host=?10,opened_ms=?11,closed_ms=?12 WHERE id=?1 AND environment_id=?2",
            values,
        ),
        None => tx.execute(
            "INSERT INTO desk_pages(id,environment_id,search_id,parent_id,row_slot,row_entry,tab_id,url,title,host,opened_ms,closed_ms) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
            values,
        ),
    }
    .map_err(db)?;
    if changed != 1 {
        return Err(WorkError::Conflict);
    }
    reindex(tx, environment, None)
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
) -> Result<Vec<DeskPictureEntry>, WorkError> {
    require_desk(conn, environment)?;
    let rows = conn
        .prepare(
            "SELECT name, CASE WHEN length(CAST(node AS BLOB))<=?2 THEN node END, mime, bytes, seen_ms FROM desk_pictures WHERE environment_id=?1 ORDER BY seen_ms DESC,name LIMIT ?3",
        )
        .map_err(db)?
        .query_map(
            params![
                environment.to_string(),
                MAX_PICTURE_NODE_BYTES as i64,
                MAX_DESK_PICTURES as i64
            ],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, i64>(4)?,
                ))
            },
        )
        .map_err(db)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db)?;
    Ok(rows
        .into_iter()
        .filter_map(|(name, node, mime, bytes, seen)| {
            let node: DeskPictureNode = crate::bounded_json::from_str(&node?).ok()?;
            let name = DeskPictureName::parse(&name)?;
            (DeskPictureName::of(&node).ok()? == name).then_some(())?;
            Some(DeskPictureEntry {
                node,
                name,
                mime: DeskPictureMime::parse(&mime)?,
                bytes: u32::try_from(bytes).ok()?,
                seen_ms: stored_millis(seen)?,
            })
        })
        .collect())
}

/// Desks of one Space whose title, searches or page titles hold every term.
fn find(
    tx: &Transaction<'_>,
    profile: ProfileId,
    space: SpaceId,
    query: &str,
    limit: u16,
) -> Result<Vec<zephium_core::work::environment::WorkEnvironmentSummary>, WorkError> {
    let terms: Vec<String> = query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|term| !term.is_empty())
        .take(MAX_DESK_FIND_TERMS)
        .map(|term| format!("\"{term}\"*"))
        .collect();
    if terms.is_empty() {
        return Ok(vec![]);
    }
    let ids = tx
        .prepare(
            "SELECT id FROM work_environments WHERE space_id=?2 AND id IN (SELECT environment FROM desk_fts WHERE desk_fts MATCH ?1) ORDER BY opened_ms DESC,id DESC LIMIT ?3",
        )
        .map_err(db)?
        .query_map(
            params![terms.join(" "), space.to_string(), i64::from(limit)],
            |r| r.get::<_, String>(0),
        )
        .map_err(db)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db)?;
    let mut found = vec![];
    for id in ids_of(ids)? {
        if let Ok(snapshot) = read_desk(tx, profile, id) {
            found.push(summary(tx, snapshot)?);
        }
    }
    Ok(found)
}

fn owner_of(conn: &Connection, objective: WorkId) -> Result<Option<WorkEnvironmentId>, WorkError> {
    conn.query_row(
        "SELECT r.environment_id FROM work_environment_refs r JOIN work_environments e ON e.id=r.environment_id WHERE r.kind='objective' AND r.target=?1 ORDER BY e.opened_ms DESC,e.id DESC LIMIT 1",
        [objective.to_string()],
        |r| r.get::<_, String>(0),
    )
    .optional()
    .map_err(db)?
    .map(|id| WorkEnvironmentId::parse(&id).ok_or(WorkError::Unavailable))
    .transpose()
}

/// Rows a picture write commits: the picture, and the oldest picture of the
/// same desk when the desk is full.
struct PictureWrite<'a> {
    desk: WorkEnvironmentId,
    name: &'a DeskPictureName,
    node: &'a str,
    mime: DeskPictureMime,
    bytes: usize,
}

/// Admits and writes one picture file, then commits its row. A file whose
/// row did not commit is removed again.
fn put_picture(
    pictures: &DeskPictureStore,
    profile: ProfileId,
    conn: &mut Connection,
    write: PictureWrite<'_>,
    content: &[u8],
) -> Result<bool, WorkError> {
    let key = write.desk.to_string();
    let previous: Option<String> = conn
        .query_row(
            "SELECT mime FROM desk_pictures WHERE environment_id=?1 AND name=?2",
            params![key, write.name.as_str()],
            |r| r.get(0),
        )
        .optional()
        .map_err(db)?;
    let victim: Option<(String, String)> = if previous.is_none() {
        conn.query_row(
            "SELECT name,mime FROM desk_pictures WHERE environment_id=?1 AND (SELECT count(*) FROM desk_pictures WHERE environment_id=?1)>=?2 ORDER BY seen_ms,name LIMIT 1",
            params![key, MAX_DESK_PICTURES as i64],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(db)?
    } else {
        None
    };
    pictures
        .write(profile, write.desk, write.name, write.mime, content)
        .map_err(unavailable)?;
    let committed = (|| {
        let tx = conn.transaction().map_err(unavailable)?;
        if let Some((name, _)) = &victim {
            tx.execute(
                "DELETE FROM desk_pictures WHERE environment_id=?1 AND name=?2",
                params![key, name],
            )
            .map_err(db)?;
        }
        tx.execute(
            "INSERT INTO desk_pictures(environment_id,name,node,mime,bytes,seen_ms) VALUES (?1,?2,?3,?4,?5,?6)
             ON CONFLICT(environment_id,name) DO UPDATE SET node=excluded.node,mime=excluded.mime,bytes=excluded.bytes,seen_ms=excluded.seen_ms",
            params![
                key,
                write.name.as_str(),
                write.node,
                write.mime.as_str(),
                write.bytes as i64,
                now_ms()?
            ],
        )
        .map_err(db)?;
        let over = over_ceiling(&tx)?;
        tx.commit().map_err(|_| WorkError::OutcomeUnknown)?;
        Ok(over)
    })();
    let mut gone = vec![];
    if committed.is_err() {
        gone.push(Picture {
            desk: write.desk,
            name: write.name.clone(),
            mime: write.mime,
        });
    }
    if let Some(old) = previous.as_deref().and_then(DeskPictureMime::parse) {
        if old != write.mime {
            gone.push(Picture {
                desk: write.desk,
                name: write.name.clone(),
                mime: old,
            });
        }
    }
    if let Some((name, mime)) = &victim {
        gone.extend(picture_of(&key, name, mime));
    }
    unlink(pictures, profile, conn, &gone);
    committed
}

impl Hub {
    fn desk_conn(&mut self, profile: ProfileId) -> Result<&mut Connection, WorkError> {
        self.profile_conn(profile).map_err(unavailable)
    }

    fn desk_files(&self) -> Option<(DeskPictureStore, std::path::PathBuf)> {
        Some((
            self.desk_pictures.clone()?,
            self.dir.as_ref()?.join("work-frames"),
        ))
    }

    /// Host-only desk operations; the application admitted profile and Space.
    pub(super) fn desk(
        &mut self,
        profile: ProfileId,
        call: DeskCall,
        space_available: bool,
    ) -> Result<DeskReply, WorkError> {
        call.validate()?;
        self.resume_desk_works(profile);
        let before_ms = self.desk_epoch_ms;
        match call {
            DeskCall::Read { id } => read_record(self.desk_conn(profile)?, id)
                .map(|record| DeskReply::Desk(Box::new(record))),
            DeskCall::SearchSave {
                environment,
                search,
            } => self.desk_write(profile, |tx| save_search(tx, environment, &search)),
            DeskCall::PageSave { environment, page } => {
                self.desk_write(profile, |tx| save_page(tx, environment, &page))
            }
            DeskCall::PageClose {
                environment,
                page,
                closed_ms,
            } => self.desk_write(profile, |tx| close_page(tx, environment, page, closed_ms)),
            DeskCall::PicturePut { key, mime, bytes } => {
                let (pictures, _) = self.desk_files().ok_or(WorkError::Unavailable)?;
                dimensions(mime, &bytes)?;
                let name = DeskPictureName::of(&key.node)?;
                let node = key.node.key()?;
                if node.len() > MAX_PICTURE_NODE_BYTES {
                    return Err(WorkError::Capacity);
                }
                let conn = self.desk_conn(profile)?;
                require_desk(conn, key.environment)?;
                if !node_on_desk(conn, key.environment, &key.node)? {
                    return Err(WorkError::NotFound);
                }
                let write = PictureWrite {
                    desk: key.environment,
                    name: &name,
                    node: &node,
                    mime,
                    bytes: bytes.len(),
                };
                if put_picture(&pictures, profile, conn, write, &bytes)? {
                    pictures.with_state(profile, |state| state.sweep_due = true);
                    match sweep(&pictures, profile, conn) {
                        Ok(more) => pictures.with_state(profile, |state| state.sweep_due = more),
                        Err(_) => eprintln!("store: desk picture sweep deferred"),
                    }
                }
                Ok(DeskReply::PictureStored { name })
            }
            DeskCall::PictureRead { environment, name } => {
                let (pictures, _) = self.desk_files().ok_or(WorkError::NotFound)?;
                let conn = self.desk_conn(profile)?;
                let (mime, size): (String, i64) = conn
                    .query_row(
                        "SELECT mime,bytes FROM desk_pictures WHERE environment_id=?1 AND name=?2",
                        params![environment.to_string(), name.as_str()],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()
                    .map_err(db)?
                    .ok_or(WorkError::NotFound)?;
                let mime = DeskPictureMime::parse(&mime).ok_or(WorkError::Unavailable)?;
                let size = usize::try_from(size).map_err(unavailable)?;
                let bytes = pictures
                    .read(profile, environment, &name, mime, size)
                    .ok_or(WorkError::NotFound)?;
                Ok(DeskReply::Picture {
                    mime,
                    bytes: DeskPictureBytes(bytes),
                })
            }
            DeskCall::PictureList { environment } => {
                list_pictures(self.desk_conn(profile)?, environment).map(DeskReply::Pictures)
            }
            DeskCall::Delete {
                id,
                space,
                expected,
            } => {
                if !space_available {
                    return Err(WorkError::NotFound);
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
                if space_available {
                    return Err(WorkError::Conflict);
                }
                self.erase(profile, Doomed::Space(space))
            }
            DeskCall::ForgetMissingSpaces => {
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
                self.erase(profile, Doomed::Missing { kept, before_ms })
            }
            DeskCall::Leave { id } => self.erase(
                profile,
                Doomed::Untouched {
                    only: Some(id),
                    keep: vec![],
                    before_ms: None,
                },
            ),
            DeskCall::RemoveUntouched { keep } => self.erase(
                profile,
                Doomed::Untouched {
                    only: None,
                    keep,
                    before_ms: Some(before_ms),
                },
            ),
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
                find(&tx, profile, space, &query, limit).map(DeskReply::Found)
            }
            DeskCall::OwnerOf { objective } => {
                owner_of(self.desk_conn(profile)?, objective).map(DeskReply::Owner)
            }
            DeskCall::ImportFrames => self.import_frames(profile),
        }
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

    /// A desk was opened: its pictures are fresh again and a sweep is due.
    pub(super) fn desk_opened(&mut self, profile: ProfileId) {
        if let Some(pictures) = &self.desk_pictures {
            pictures.with_state(profile, |state| state.sweep_due = true);
        }
        let _ = self.profile_conn(profile);
    }

    fn erase(&mut self, profile: ProfileId, doomed: Doomed) -> Result<DeskReply, WorkError> {
        let files = self.desk_files();
        let conn = self.desk_conn(profile)?;
        let synchronous: i64 = conn
            .query_row("PRAGMA synchronous", [], |r| r.get(0))
            .map_err(unavailable)?;
        conn.pragma_update(None, "synchronous", "FULL")
            .map_err(unavailable)?;
        let committed = commit_erasure(conn, &doomed);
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
                "SELECT EXISTS(SELECT 1 FROM desk_erasure WHERE environment_id IN (SELECT value FROM json_each(?1)))",
                [id_list(&erasure.desks)?],
                |r| r.get(0),
            )
            .map_err(db)?;
        Ok(DeskReply::Erased(erasure))
    }

    /// Removes the protected record media of erased works, then marks them done.
    fn resume_desk_works(&mut self, profile: ProfileId) {
        let pending = (|| {
            let conn = self.desk_conn(profile)?;
            let rows = conn
                .prepare_cached(
                    "SELECT environment_id FROM desk_erasure WHERE works_done=0 ORDER BY recorded_ms,environment_id LIMIT ?1",
                )
                .map_err(db)?
                .query_map([MAX_DESKS_PER_ERASURE as i64], |r| r.get::<_, String>(0))
                .map_err(db)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(db)?;
            let mut pending = vec![];
            for desk in ids_of(rows)? {
                pending.push((desk, erased_works(conn, desk)?));
            }
            Ok::<_, WorkError>(pending)
        })();
        let Ok(pending) = pending else {
            return;
        };
        for (desk, works) in pending {
            #[cfg(feature = "work-execution")]
            let done = {
                let mut done = true;
                for work in works {
                    done &= self.remove_record_media(profile, work);
                }
                done
            };
            #[cfg(not(feature = "work-execution"))]
            let done = {
                drop(works);
                true
            };
            if !done {
                eprintln!("store: desk erasure record media deferred");
                continue;
            }
            let marked = self.desk_conn(profile).and_then(|conn| {
                conn.execute(
                    "UPDATE desk_erasure SET works_done=1 WHERE environment_id=?1",
                    [desk.to_string()],
                )
                .map_err(db)?;
                forget_finished(conn)
            });
            if marked.is_err() {
                eprintln!("store: desk erasure record media deferred");
            }
        }
    }

    /// Moves frames of the old per-profile folder under the desk that holds
    /// their work. Frames of a work that no longer exists, or whose files
    /// are not a valid PNG, are removed; frames of a live work no desk holds
    /// stay where they are.
    fn import_frames(&mut self, profile: ProfileId) -> Result<DeskReply, WorkError> {
        let (pictures, frames) = self.desk_files().ok_or(WorkError::Unavailable)?;
        let conn = self.desk_conn(profile)?;
        let dir = frames.join(profile.to_string());
        let (mut moved, mut dropped, mut acted) = (0_u16, 0_u16, 0_usize);
        let mut more = false;
        let mut over = false;
        if !real_directory(&frames).map_err(unavailable)?
            || !real_directory(&dir).map_err(unavailable)?
        {
            return Ok(DeskReply::Imported {
                moved,
                dropped,
                more,
            });
        }
        for entry in std::fs::read_dir(&dir)
            .map_err(unavailable)?
            .take(MAX_FRAME_SCAN)
        {
            let Ok(entry) = entry else { continue };
            let Some((stem, record)) = frame_sidecar(&entry) else {
                continue;
            };
            if acted == MAX_FRAMES_PER_IMPORT {
                more = true;
                break;
            }
            let png = dir.join(format!("{stem}.png"));
            let sidecar = entry.path();
            let live: bool = conn
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM works WHERE id=?1)",
                    [record.work.to_string()],
                    |r| r.get(0),
                )
                .map_err(db)?;
            let owner = owner_of(conn, record.work)?;
            if owner.is_none() && live {
                continue;
            }
            acted += 1;
            let content = std::fs::symlink_metadata(&png)
                .ok()
                .filter(|meta| {
                    meta.file_type().is_file() && meta.len() <= MAX_DESK_PICTURE_BYTES as u64
                })
                .and_then(|_| std::fs::read(&png).ok())
                .filter(|bytes| {
                    bytes.len() <= MAX_DESK_PICTURE_BYTES
                        && DeskPictureMime::sniff(bytes) == Some(DeskPictureMime::Png)
                        && dimensions(DeskPictureMime::Png, bytes).is_ok()
                });
            let stored = match (owner, content) {
                (Some(desk), Some(content)) => {
                    let node = DeskPictureNode::Frame {
                        attempt: record.attempt,
                        step: record.step,
                    };
                    let name = DeskPictureName::of(&node)?;
                    let node = node.key()?;
                    let write = PictureWrite {
                        desk,
                        name: &name,
                        node: &node,
                        mime: DeskPictureMime::Png,
                        bytes: content.len(),
                    };
                    match put_picture(&pictures, profile, conn, write, &content) {
                        Ok(crossed) => {
                            over |= crossed;
                            true
                        }
                        Err(_) => continue,
                    }
                }
                _ => false,
            };
            let removed = remove_entry(&png).is_ok() && remove_entry(&sidecar).is_ok();
            if !removed {
                eprintln!("store: old frame removal deferred");
            }
            if stored {
                moved += 1;
            } else {
                dropped += 1;
            }
        }
        if over {
            pictures.with_state(profile, |state| state.sweep_due = true);
            match sweep(&pictures, profile, conn) {
                Ok(again) => pictures.with_state(profile, |state| state.sweep_due = again),
                Err(_) => eprintln!("store: desk picture sweep deferred"),
            }
        }
        Ok(DeskReply::Imported {
            moved,
            dropped,
            more,
        })
    }
}

#[cfg(test)]
#[path = "desk/tests.rs"]
mod tests;
