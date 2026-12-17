//! Moving threads, moments and cards between desks, merging desks and
//! archiving one. Each request is one transaction with a replay receipt;
//! picture files follow the rows only after commit.
use super::super::environment_store as environment;
use super::*;
use zephium_core::work::environment::{
    WorkEnvironmentCall, WorkEnvironmentEdit, WorkEnvironmentElement, WorkEnvironmentIntent,
    WorkEnvironmentReply, MAX_ENVIRONMENT_ELEMENTS, WORK_PLACEMENT_DESK_ABSOLUTE,
};
use zephium_core::work::threads::valid_moment;

/// Room left between what a desk already holds and cards that arrive on it.
const ARRIVAL_GAP: i32 = 480;

pub(super) enum Scope {
    Items(Vec<DeskMoveItem>),
    All,
}

/// A picture whose row went to the other desk; its file follows after commit.
pub(super) struct Carried {
    pub name: DeskPictureName,
    pub mime: DeskPictureMime,
    pub version: u32,
    pub bytes: usize,
}

fn json<T: serde::Serialize>(values: &[T]) -> Result<String, WorkError> {
    serde_json::to_string(values).map_err(|_| WorkError::Invalid)
}

fn strings(
    tx: &Transaction<'_>,
    sql: &str,
    args: impl rusqlite::Params,
) -> Result<Vec<String>, WorkError> {
    let mut statement = tx.prepare_cached(sql).map_err(db)?;
    let rows = statement
        .query_map(args, |row| row.get::<_, String>(0))
        .map_err(db)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db)?;
    Ok(rows)
}

fn moment_of(
    element: &WorkEnvironmentReference,
    tx: &Transaction<'_>,
    desk: &str,
) -> Result<Option<String>, WorkError> {
    Ok(match element {
        WorkEnvironmentReference::Search { search } => Some(search.to_string()),
        WorkEnvironmentReference::Objective { objective }
        | WorkEnvironmentReference::Artifact { objective, .. }
        | WorkEnvironmentReference::Subject { objective, .. }
        | WorkEnvironmentReference::Finding { objective, .. }
        | WorkEnvironmentReference::Source { objective, .. } => Some(objective.to_string()),
        WorkEnvironmentReference::DeskPage { page } => tx
            .query_row(
                "SELECT coalesce(search_id,substr(agent_origin,1,26)) FROM desk_pages WHERE environment_id=?1 AND id=?2",
                params![desk, page.to_string()],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()
            .map_err(db)?
            .flatten(),
        _ => None,
    })
}

/// Whether an element belongs to what moves: its moment, its page or itself.
fn travels(
    reference: &WorkEnvironmentReference,
    searches: &BTreeSet<String>,
    works: &BTreeSet<String>,
    pages: &BTreeSet<String>,
) -> bool {
    match reference {
        WorkEnvironmentReference::Search { search } => searches.contains(&search.to_string()),
        WorkEnvironmentReference::DeskPage { page } => pages.contains(&page.to_string()),
        WorkEnvironmentReference::Objective { objective }
        | WorkEnvironmentReference::Artifact { objective, .. }
        | WorkEnvironmentReference::Subject { objective, .. }
        | WorkEnvironmentReference::Finding { objective, .. }
        | WorkEnvironmentReference::Source { objective, .. } => {
            works.contains(&objective.to_string())
        }
        _ => false,
    }
}

/// Spine things are laid out by time on their new desk; only cards keep a hand placement.
fn spine(reference: &WorkEnvironmentReference) -> bool {
    !matches!(
        reference,
        WorkEnvironmentReference::Session { .. }
            | WorkEnvironmentReference::DeskResource { .. }
            | WorkEnvironmentReference::Link { .. }
            | WorkEnvironmentReference::Folder { .. }
            | WorkEnvironmentReference::Resource { .. }
            | WorkEnvironmentReference::Browser { .. }
    )
}

fn require_idle(tx: &Transaction<'_>, works: &BTreeSet<String>) -> Result<(), WorkError> {
    let mut statement = tx
        .prepare_cached("SELECT revision FROM works WHERE id=?1")
        .map_err(db)?;
    let mut found = Vec::with_capacity(works.len());
    for id in works {
        let Some(work) = WorkId::parse(id) else {
            continue;
        };
        if let Some(current) = statement
            .query_row([id], |row| row.get::<_, i64>(0))
            .optional()
            .map_err(db)?
        {
            found.push(Ok((work, revision(current)?)));
        }
    }
    require_idle_desk_works(tx, found)
}

/// Works the desk holds, by reference or by its own agent commands.
fn desk_works(tx: &Transaction<'_>, desk: &str) -> Result<BTreeSet<String>, WorkError> {
    Ok(strings(
        tx,
        "SELECT target FROM work_environment_refs WHERE environment_id=?1 AND kind='objective'
         UNION SELECT work_id FROM desk_agent_commands WHERE environment_id=?1 AND work_id IS NOT NULL
         LIMIT ?2",
        params![desk, MAX_DESK_AGENT_COMMANDS as i64],
    )?
    .into_iter()
    .collect())
}

fn new_thread_id() -> String {
    ThreadId::generate().to_string()
}

#[allow(clippy::too_many_arguments)]
pub(super) fn transfer(
    tx: &Transaction<'_>,
    profile: ProfileId,
    space: SpaceId,
    command: WorkCommandId,
    from: WorkEnvironmentId,
    to: DeskDestination,
    scope: Scope,
    archive: bool,
    space_available: bool,
) -> Result<(DeskMoved, Vec<Carried>), WorkError> {
    let request = match &scope {
        Scope::Items(items) => serde_json::to_vec(&("move", from, &to, items)),
        Scope::All => serde_json::to_vec(&("merge", from, &to)),
    }
    .map_err(|_| WorkError::Invalid)?;
    let digest = Sha256::digest(request).to_vec();
    if let Some((id, _, _)) = environment::command_receipt(tx, command, &digest)? {
        return Ok((
            DeskMoved {
                to: Some(id),
                replayed: true,
                ..DeskMoved::default()
            },
            Vec::new(),
        ));
    }
    environment::require_command_capacity(tx)?;
    let mut source = environment::read(tx, profile, from)?;
    if source.space != space {
        return Err(WorkError::NotFound);
    }
    if source.lifecycle != WorkLifecycle::Active {
        return Err(WorkError::Conflict);
    }
    let (mut target, created) = match &to {
        DeskDestination::Desk { id } => {
            if *id == from {
                return Err(WorkError::Invalid);
            }
            let target = environment::read(tx, profile, *id)?;
            if target.space != space {
                return Err(WorkError::NotFound);
            }
            if target.lifecycle != WorkLifecycle::Active {
                return Err(WorkError::Conflict);
            }
            (target, false)
        }
        DeskDestination::New { title } => {
            if !space_available {
                return Err(WorkError::NotFound);
            }
            let fresh = WorkEnvironmentSnapshot::create(
                WorkEnvironmentId::generate(),
                profile,
                space,
                title.clone(),
            )?;
            (fresh, true)
        }
    };
    let (a, b) = (from.to_string(), target.id.to_string());

    // What moves: whole threads, single moments, and cards.
    let mut whole = BTreeSet::new();
    let mut moments = BTreeSet::new();
    let mut cards = BTreeSet::new();
    let mut unthreaded = BTreeSet::new();
    match &scope {
        Scope::All => {
            whole.extend(strings(
                tx,
                "SELECT id FROM desk_threads WHERE desk=?1",
                [&a],
            )?);
            moments.extend(strings(
                tx,
                "SELECT id FROM desk_moments WHERE desk=?1",
                [&a],
            )?);
            cards.extend(source.elements.iter().map(|element| element.id));
        }
        Scope::Items(items) => {
            for item in items {
                match item {
                    DeskMoveItem::Thread { thread } => {
                        let found = strings(
                            tx,
                            "SELECT m.id FROM desk_moments m JOIN desk_threads t ON t.id=m.thread
                             WHERE t.id=?1 AND t.desk=?2",
                            params![thread.to_string(), a],
                        )?;
                        if found.is_empty() {
                            return Err(WorkError::NotFound);
                        }
                        whole.insert(thread.to_string());
                        moments.extend(found);
                    }
                    DeskMoveItem::Moment { moment } => {
                        if !valid_moment(moment) {
                            return Err(WorkError::Invalid);
                        }
                        let exists: bool = tx
                            .query_row(
                                "SELECT EXISTS(SELECT 1 FROM desk_moments WHERE desk=?1 AND id=?2)",
                                params![a, moment],
                                |row| row.get(0),
                            )
                            .map_err(db)?;
                        if !exists {
                            return Err(WorkError::NotFound);
                        }
                        moments.insert(moment.clone());
                    }
                    DeskMoveItem::Element { element } => {
                        let found = source
                            .elements
                            .iter()
                            .find(|one| one.id == *element)
                            .ok_or(WorkError::NotFound)?;
                        match moment_of(&found.reference, tx, &a)? {
                            Some(moment) if valid_moment(&moment) => {
                                let threaded: bool = tx
                                    .query_row(
                                        "SELECT EXISTS(SELECT 1 FROM desk_moments WHERE desk=?1 AND id=?2)",
                                        params![a, moment],
                                        |row| row.get(0),
                                    )
                                    .map_err(db)?;
                                if threaded {
                                    moments.insert(moment);
                                } else {
                                    unthreaded.insert(moment);
                                }
                            }
                            _ => {
                                cards.insert(*element);
                            }
                        }
                    }
                }
            }
        }
    }
    let mut searches: BTreeSet<String> = moments
        .iter()
        .chain(&unthreaded)
        .filter(|id| SearchId::parse(id).is_some())
        .cloned()
        .collect();
    let mut works: BTreeSet<String> = moments
        .iter()
        .chain(&unthreaded)
        .filter(|id| WorkId::parse(id).is_some())
        .cloned()
        .collect();
    let loose: BTreeSet<String> = source
        .elements
        .iter()
        .filter(|element| cards.contains(&element.id))
        .filter_map(|element| match element.reference {
            WorkEnvironmentReference::DeskPage { page } => Some(page.to_string()),
            _ => None,
        })
        .collect();
    if matches!(scope, Scope::All) {
        searches.extend(strings(
            tx,
            "SELECT id FROM desk_searches WHERE environment_id=?1",
            [&a],
        )?);
        works.extend(desk_works(tx, &a)?);
    }
    require_idle(tx, &works)?;
    let pages: BTreeSet<String> = strings(
        tx,
        "WITH RECURSIVE moved(id) AS (
            SELECT id FROM desk_pages WHERE environment_id=?1 AND (?5 OR
              search_id IN (SELECT value FROM json_each(?2)) OR
              substr(agent_origin,1,26) IN (SELECT value FROM json_each(?3)) OR
              id IN (SELECT value FROM json_each(?4)))
            UNION SELECT p.id FROM desk_pages p JOIN moved m ON p.parent_id=m.id WHERE p.environment_id=?1)
         SELECT id FROM moved",
        params![
            a,
            json(&searches.iter().collect::<Vec<_>>())?,
            json(&works.iter().collect::<Vec<_>>())?,
            json(&loose.iter().collect::<Vec<_>>())?,
            matches!(scope, Scope::All),
        ],
    )?
    .into_iter()
    .collect();
    let (pages_json, searches_json, works_json) = (
        json(&pages.iter().collect::<Vec<_>>())?,
        json(&searches.iter().collect::<Vec<_>>())?,
        json(&works.iter().collect::<Vec<_>>())?,
    );
    // A page that rode along with a search it does not belong to would break its key.
    let stray: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM desk_pages WHERE environment_id=?1 AND id IN (SELECT value FROM json_each(?2))
             AND search_id IS NOT NULL AND search_id NOT IN (SELECT value FROM json_each(?3)))",
            params![a, pages_json, searches_json],
            |row| row.get(0),
        )
        .map_err(db)?;
    if stray {
        return Err(WorkError::Conflict);
    }
    let held: (usize, usize) = tx
        .query_row(
            "SELECT (SELECT count(*) FROM desk_searches WHERE environment_id=?1),
                    (SELECT count(*) FROM desk_pages WHERE environment_id=?1)",
            [&b],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(db)?;
    if held.0 + searches.len() > MAX_DESK_SEARCHES || held.1 + pages.len() > MAX_DESK_PAGES {
        return Err(WorkError::Capacity);
    }

    // Bodies: elements leave the source with their relations and decisions.
    let carried: BTreeSet<WorkElementId> = source
        .elements
        .iter()
        .filter(|element| {
            cards.contains(&element.id) || travels(&element.reference, &searches, &works, &pages)
        })
        .map(|element| element.id)
        .collect();
    let placed = |snapshot: &WorkEnvironmentSnapshot, id: WorkElementId| {
        snapshot
            .view
            .placements
            .iter()
            .find(|place| place.element == id && place.revision == WORK_PLACEMENT_DESK_ABSOLUTE)
            .cloned()
    };
    let arriving: Vec<_> = source
        .elements
        .iter()
        .filter(|element| carried.contains(&element.id))
        .cloned()
        .collect();
    let kept_cards: Vec<_> = arriving
        .iter()
        .filter(|element| !spine(&element.reference))
        .filter_map(|element| placed(&source, element.id))
        .collect();
    let edge = target
        .view
        .placements
        .iter()
        .filter(|place| place.revision == WORK_PLACEMENT_DESK_ABSOLUTE)
        .map(|place| (place.x.saturating_add(i32::from(place.width)), place.y))
        .fold(None, |edge: Option<(i32, i32)>, (x, y)| {
            Some(edge.map_or((x, y), |(ex, ey)| (ex.max(x), ey.min(y))))
        });
    let shift = match (edge, kept_cards.iter().map(|p| (p.x, p.y)).min()) {
        (Some((right, top)), Some((left, first))) => (
            right.saturating_add(ARRIVAL_GAP).saturating_sub(left),
            top.saturating_sub(first),
        ),
        _ => (0, 0),
    };
    let references: BTreeSet<_> = target
        .elements
        .iter()
        .map(|e| e.reference.clone())
        .collect();
    for element in &arriving {
        if references.contains(&element.reference) {
            continue;
        }
        if target.elements.len() >= MAX_ENVIRONMENT_ELEMENTS {
            return Err(WorkError::Capacity);
        }
        target.elements.push(WorkEnvironmentElement {
            area: None,
            ..element.clone()
        });
        if !spine(&element.reference) {
            if let Some(mut place) = placed(&source, element.id) {
                place.x = place.x.saturating_add(shift.0);
                place.y = place.y.saturating_add(shift.1);
                target.view.placements.push(place);
            }
        }
    }
    let present: BTreeSet<_> = target.elements.iter().map(|e| e.id).collect();
    for relation in &source.relations {
        if carried.contains(&relation.from)
            && carried.contains(&relation.to)
            && present.contains(&relation.from)
            && present.contains(&relation.to)
            && !target.relations.iter().any(|r| r.id == relation.id)
        {
            target.relations.push(relation.clone());
        }
    }
    for decision in &source.decisions {
        if carried.contains(&decision.element)
            && present.contains(&decision.element)
            && !target
                .decisions
                .iter()
                .any(|d| d.element == decision.element)
        {
            target.decisions.push(decision.clone());
        }
    }
    source.elements.retain(|e| !carried.contains(&e.id));
    source
        .view
        .placements
        .retain(|p| !carried.contains(&p.element));
    source
        .relations
        .retain(|r| !carried.contains(&r.from) && !carried.contains(&r.to));
    source.decisions.retain(|d| !carried.contains(&d.element));
    source.normalize_focus();
    target.normalize_focus();
    source.revision = source.revision.next()?;
    source.view.revision = source.view.revision.next()?;
    if !created {
        target.revision = target.revision.next()?;
        target.view.revision = target.view.revision.next()?;
    }
    if archive {
        source.lifecycle = WorkLifecycle::Archived;
    }

    // Rows: keys change together, so foreign keys are checked at commit.
    tx.pragma_update(None, "defer_foreign_keys", true)
        .map_err(db)?;
    environment::write(tx, &target, created)?;
    let sessions: Vec<_> = arriving
        .iter()
        .filter_map(|e| match &e.reference {
            WorkEnvironmentReference::Session { session } => Some(session),
            _ => None,
        })
        .collect();
    if matches!(scope, Scope::All) || !sessions.is_empty() {
        tx.execute("UPDATE agent_sessions SET home_desk=?2 WHERE home_desk=?1 AND (?3 OR id IN (SELECT value FROM json_each(?4)))",params![a,b,matches!(scope,Scope::All),json(&sessions)?]).map_err(db)?;
        tx.execute("DELETE FROM agent_links WHERE desk=?1 AND
            (SELECT home_desk FROM agent_sessions WHERE id=source)<>(SELECT home_desk FROM agent_sessions WHERE id=target)",[&a]).map_err(db)?;
        tx.execute("UPDATE agent_sessions SET attention=json_quote('asked') WHERE id IN (SELECT target FROM agent_links WHERE desk=?1 AND state IN ('passing','reviewing','returning')) AND home_desk=?2", params![a,b]).map_err(db)?;
        tx.execute("UPDATE agent_links SET desk=?2,state=CASE WHEN state IN ('passing','reviewing','returning') THEN 'needs_you' ELSE state END WHERE desk=?1 AND source IN (SELECT id FROM agent_sessions WHERE home_desk=?2)",params![a,b]).map_err(db)?;
        if tx
            .query_row(
                "SELECT count(*) FROM agent_links WHERE desk=?1",
                [&b],
                |r| r.get::<_, usize>(0),
            )
            .map_err(db)?
            > 16
        {
            return Err(WorkError::Capacity);
        }
    }
    tx.execute(
        "UPDATE desk_searches SET environment_id=?2 WHERE environment_id=?1 AND id IN (SELECT value FROM json_each(?3))",
        params![a, b, searches_json],
    )
    .map_err(db)?;
    tx.execute(
        "UPDATE desk_pages SET environment_id=?2,
           parent_id=CASE WHEN parent_id IN (SELECT value FROM json_each(?3)) THEN parent_id END
         WHERE environment_id=?1 AND id IN (SELECT value FROM json_each(?3))",
        params![a, b, pages_json],
    )
    .map_err(db)?;
    tx.execute(
        "UPDATE desk_pages SET parent_id=NULL WHERE environment_id=?1 AND parent_id IN (SELECT value FROM json_each(?2))",
        params![a, pages_json],
    )
    .map_err(db)?;
    tx.execute(
        "UPDATE desk_agent_commands SET environment_id=?2 WHERE environment_id=?1 AND work_id IN (SELECT value FROM json_each(?3))",
        params![a, b, works_json],
    )
    .map_err(db)?;
    let mut thread_of = tx
        .prepare_cached("SELECT thread FROM desk_moments WHERE desk=?1 AND id=?2")
        .map_err(db)?;
    let mut fresh: HashMap<String, String> = HashMap::new();
    for moment in &moments {
        let thread: String = thread_of
            .query_row(params![a, moment], |row| row.get(0))
            .map_err(db)?;
        if whole.contains(&thread) {
            continue;
        }
        let next = match fresh.get(&thread) {
            Some(next) => next.clone(),
            None => {
                let next = new_thread_id();
                tx.execute(
                    "INSERT INTO desk_threads(id,desk,title,created,updated)
                     SELECT ?3,?2,title,created,updated FROM desk_threads WHERE id=?1",
                    params![thread, b, next],
                )
                .map_err(db)?;
                fresh.insert(thread, next.clone());
                next
            }
        };
        tx.execute(
            "UPDATE desk_moments SET desk=?2,thread=?3 WHERE desk=?1 AND id=?4",
            params![a, b, next, moment],
        )
        .map_err(db)?;
    }
    drop(thread_of);
    let whole_json = json(&whole.iter().collect::<Vec<_>>())?;
    tx.execute(
        "UPDATE desk_threads SET desk=?2 WHERE desk=?1 AND id IN (SELECT value FROM json_each(?3))",
        params![a, b, whole_json],
    )
    .map_err(db)?;
    tx.execute(
        "UPDATE desk_moments SET desk=?2 WHERE desk=?1 AND thread IN (SELECT value FROM json_each(?3))",
        params![a, b, whole_json],
    )
    .map_err(db)?;
    // A moment never keeps a source on another desk.
    tx.execute(
        "UPDATE desk_moments SET source=NULL WHERE source IS NOT NULL AND desk!=(SELECT s.desk FROM desk_moments s WHERE s.id=desk_moments.source)
         AND desk IN (?1,?2)",
        params![a, b],
    )
    .map_err(db)?;
    tx.execute(
        "DELETE FROM desk_threads WHERE desk=?1 AND NOT EXISTS(SELECT 1 FROM desk_moments WHERE thread=desk_threads.id)",
        [&a],
    )
    .map_err(db)?;
    tx.execute(
        "UPDATE desk_threads SET updated=(SELECT max(at) FROM desk_moments WHERE thread=desk_threads.id)
         WHERE desk IN (?1,?2) AND EXISTS(SELECT 1 FROM desk_moments WHERE thread=desk_threads.id)",
        params![a, b],
    )
    .map_err(db)?;
    environment::write(tx, &source, false)?;
    if archive {
        tx.execute(
            "DELETE FROM work_environment_selection WHERE environment_id=?1",
            [&a],
        )
        .map_err(db)?;
    }
    index_refs(tx, &target)?;
    index_refs(tx, &source)?;
    reindex(tx, target.id, None)?;
    reindex(tx, from, None)?;
    content_written(tx, target.id)?;
    content_written(tx, from)?;

    // Pictures go where their node now lives.
    let rows: Vec<(String, String, String, i64, i64)> = {
        let mut statement = tx
            .prepare_cached(
                "SELECT name,node,mime,bytes,version FROM desk_pictures WHERE environment_id=?1",
            )
            .map_err(db)?;
        let rows = statement
            .query_map([&a], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            })
            .map_err(db)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(db)?;
        rows
    };
    let mut files = Vec::new();
    for (name, node, mime, bytes, version) in rows {
        let Some(parsed) = DeskPictureName::parse(&name) else {
            continue;
        };
        let Some(node) = bound_node(&parsed, Some(&node)) else {
            continue;
        };
        if node_on_desk(tx, profile, from, &node)? || !node_on_desk(tx, profile, target.id, &node)?
        {
            continue;
        }
        let taken = tx
            .execute(
                "UPDATE OR IGNORE desk_pictures SET environment_id=?2 WHERE environment_id=?1 AND name=?3",
                params![a, b, name],
            )
            .map_err(db)?;
        if taken == 0 {
            tx.execute(
                "DELETE FROM desk_pictures WHERE environment_id=?1 AND name=?2",
                params![a, name],
            )
            .map_err(db)?;
            continue;
        }
        if let (Some(mime), Ok(version), Ok(bytes)) = (
            DeskPictureMime::parse(&mime),
            u32::try_from(version),
            usize::try_from(bytes),
        ) {
            files.push(Carried {
                name: parsed,
                mime,
                version,
                bytes,
            });
        }
    }

    environment::record_command(tx, command, &digest, &target)?;
    let tabs = {
        let mut statement = tx
            .prepare_cached(
                "SELECT id,tab_id FROM desk_pages WHERE environment_id=?1 AND id IN (SELECT value FROM json_each(?2))
                 AND tab_id IS NOT NULL AND closed_ms IS NULL",
            )
            .map_err(db)?;
        let rows = statement
            .query_map(params![b, pages_json], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(db)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(db)?;
        rows.into_iter()
            .filter_map(|(page, tab)| Some((ItemId::parse(&tab)?, DeskPageId::parse(&page)?)))
            .collect()
    };
    Ok((
        DeskMoved {
            to: Some(target.id),
            replayed: false,
            tabs,
            searches: searches
                .iter()
                .filter_map(|id| SearchId::parse(id))
                .collect(),
        },
        files,
    ))
}

/// Sets an idle desk aside through its own lifecycle edit, so a replay is a receipt.
pub(super) fn archive(
    tx: &Transaction<'_>,
    profile: ProfileId,
    space: SpaceId,
    command: WorkCommandId,
    id: WorkEnvironmentId,
) -> Result<(), WorkError> {
    let snapshot = environment::read(tx, profile, id)?;
    if snapshot.space != space {
        return Err(WorkError::NotFound);
    }
    require_idle(tx, &desk_works(tx, &id.to_string())?)?;
    let pending: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM desk_agent_starts WHERE environment_id=?1 AND state='pending')",
            [id.to_string()],
            |row| row.get(0),
        )
        .map_err(db)?;
    if pending {
        return Err(WorkError::Running);
    }
    if snapshot.lifecycle == WorkLifecycle::Archived {
        return Ok(());
    }
    match environment::apply(
        tx,
        profile,
        WorkEnvironmentCall::Command {
            command,
            intent: WorkEnvironmentIntent::Edit {
                id,
                expected: snapshot.revision,
                edit: WorkEnvironmentEdit::SetLifecycle {
                    lifecycle: WorkLifecycle::Archived,
                },
            },
        },
        true,
        true,
        true,
    )? {
        (WorkEnvironmentReply::Applied { .. }, _) => Ok(()),
        _ => Err(WorkError::Unavailable),
    }
}
