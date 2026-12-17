use super::super::{environment_store as environment, read as read_objective};
use super::*;
use crate::hub::resources;
use zephium_core::ids::ResourceId;
use zephium_core::resources::ResourceContent;
use zephium_core::work::{
    artifact::WorkArtifactDataV1,
    environment::{
        valid_work_coordinates, WorkElementPlacement, WorkEnvironmentEdit, WorkEnvironmentElement,
        MAX_ENVIRONMENT_ELEMENTS, MIN_WORK_ELEMENT_HEIGHT, MIN_WORK_ELEMENT_WIDTH,
        WORK_PLACEMENT_DESK_ABSOLUTE,
    },
    objects::WorkListStyleV1,
};

type Reference = WorkEnvironmentReference;

fn selected(
    conn: &Connection,
    profile: ProfileId,
    space: SpaceId,
    id: WorkEnvironmentId,
) -> Result<WorkEnvironmentSnapshot, WorkError> {
    require_desk(conn, id)?;
    let snapshot = read_desk(conn, profile, id)?;
    if snapshot.space != space || snapshot.lifecycle != WorkLifecycle::Active {
        return Err(WorkError::NotFound);
    }
    let selected = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM work_environment_selection WHERE space_id=?1 AND environment_id=?2)",
        params![space.to_string(), id.to_string()],
        |row| row.get::<_, bool>(0),
    ).map_err(db)?;
    if !selected {
        return Err(WorkError::NotFound);
    }
    Ok(snapshot)
}

fn standalone(page: &DeskPage) -> bool {
    page.search.is_none() && page.parent.is_none() && page.agent.is_none()
}

pub(super) fn read(
    conn: &Connection,
    profile: ProfileId,
    space: SpaceId,
    id: WorkEnvironmentId,
) -> Result<DeskReply, WorkError> {
    let snapshot = selected(conn, profile, space, id)?;
    let points: HashMap<_, _> = snapshot
        .view
        .placements
        .iter()
        .filter(|place| place.revision == WORK_PLACEMENT_DESK_ABSOLUTE)
        .map(|place| {
            (
                place.element,
                DeskPoint {
                    x: place.x,
                    y: place.y,
                },
            )
        })
        .collect();
    let mut search_points = HashMap::new();
    let mut page_points = HashMap::new();
    let mut session_points = HashMap::new();
    let mut requests = Vec::new();
    let mut things = Vec::new();
    let mut title = conn
        .prepare_cached(
            "SELECT CASE WHEN length(CAST(title AS BLOB))<=?2 THEN title END
         FROM user_resources WHERE id=?1 AND kind='object' AND trashed=0",
        )
        .map_err(db)?;
    for element in snapshot.elements {
        let placement = points.get(&element.id).copied();
        match element.reference {
            Reference::Session { session } => {
                session_points.insert(session, placement);
            }
            Reference::Search { search } => {
                search_points.insert(search, placement);
            }
            Reference::DeskPage { page } => {
                page_points.insert(page, placement);
            }
            Reference::Objective { objective } if owner_of(conn, objective)? == Some(id) => {
                requests.push(DeskRequestPlacement {
                    request: objective,
                    placement,
                });
            }
            Reference::DeskResource {
                resource,
                resource_kind,
            } => {
                let title = if resource_kind == DeskThingKind::Note {
                    String::new()
                } else {
                    title
                        .query_row(
                            params![resource.to_string(), MAX_DESK_THING_TITLE_BYTES],
                            |row| row.get::<_, Option<String>>(0),
                        )
                        .optional()
                        .map_err(db)?
                        .flatten()
                        .unwrap_or_default()
                };
                things.push(DeskThing {
                    element: element.id,
                    kind: resource_kind,
                    resource,
                    title,
                    placement,
                });
            }
            _ => {}
        }
    }
    let searches = desk_searches(conn, id)?
        .0
        .into_iter()
        .map(|search| DeskSearchPlacement {
            search: search.id,
            placement: search_points.get(&search.id).copied().flatten(),
        })
        .collect();
    let pages = desk_pages(conn, id)?
        .0
        .into_iter()
        .filter(standalone)
        .map(|page| DeskPagePlacement {
            page: page.id,
            placement: page_points.get(&page.id).copied().flatten(),
        })
        .collect();
    Ok(DeskReply::Canvas(Box::new(DeskCanvas {
        id,
        sessions: conn
            .prepare_cached(
                "SELECT id FROM agent_sessions WHERE home_desk=?1 AND space=?2 ORDER BY id",
            )
            .map_err(db)?
            .query_map(params![id.to_string(), space.to_string()], |row| {
                let session: String = row.get(0)?;
                Ok(DeskSessionPlacement {
                    placement: session_points.remove(&session).flatten(),
                    session,
                })
            })
            .map_err(db)?
            .collect::<rusqlite::Result<_>>()
            .map_err(db)?,
        view_revision: snapshot.view.revision,
        searches,
        pages,
        requests,
        things,
    })))
}

fn add_element(
    current: &mut WorkEnvironmentSnapshot,
    reference: Reference,
) -> Result<WorkElementId, WorkError> {
    if current.elements.len() >= MAX_ENVIRONMENT_ELEMENTS
        || current
            .elements
            .iter()
            .filter(|element| !matches!(element.reference, Reference::Objective { .. }))
            .count()
            >= MAX_DESK_NON_REQUEST_ELEMENTS
    {
        return Err(WorkError::Capacity);
    }
    let id = WorkElementId::generate();
    current.elements.push(WorkEnvironmentElement {
        id,
        reference,
        area: None,
    });
    Ok(id)
}

/// An agent card as the desk draws it.
const AGENT_CARD: (i32, i32) = (296, 196);
/// What anything else on the desk is taken to cover when native has no size for it.
const OTHER_CARD: (i32, i32) = (360, 280);
/// The view a placement without the frame's word is centred in.
const VIEWPORT: (i32, i32) = (1280, 800);

type Rect = (i32, i32, i32, i32);

/// The nearest top-left to `want` where an agent card stands clear of `taken`, on an 8 px grid.
pub(super) fn free_spot(want: DeskPoint, taken: &[Rect]) -> DeskPoint {
    const GAP: i32 = 32;
    const STEP: i32 = 24;
    const RINGS: i32 = 40;
    let (width, height) = AGENT_CARD;
    let snap = |v: i32| (f64::from(v) / 8.0).round() as i32 * 8;
    let clear = |x: i32, y: i32| {
        taken.iter().all(|&(bx, by, bw, bh)| {
            x + width + GAP <= bx
                || bx + bw + GAP <= x
                || y + height + GAP <= by
                || by + bh + GAP <= y
        })
    };
    let at = |dx: i32, dy: i32| (snap(want.x + dx * STEP), snap(want.y + dy * STEP));
    let (x, y) = at(0, 0);
    if clear(x, y) {
        return DeskPoint { x, y };
    }
    for ring in 1..=RINGS {
        let mut best: Option<(i32, i32, i32)> = None;
        for i in -ring..=ring {
            for (dx, dy) in [(i, -ring), (i, ring), (-ring, i), (ring, i)] {
                let (x, y) = at(dx, dy);
                let distance = dx * dx + dy * dy;
                if clear(x, y) && best.is_none_or(|(d, _, _)| distance < d) {
                    best = Some((distance, x, y));
                }
            }
        }
        if let Some((_, x, y)) = best {
            return DeskPoint { x, y };
        }
    }
    let bottom = taken
        .iter()
        .map(|&(_, y, _, h)| y.saturating_add(h))
        .fold(want.y, i32::max);
    DeskPoint {
        x: snap(want.x),
        y: snap(bottom.saturating_add(GAP)),
    }
}

/// A just-started session's card on its home desk, in free room by `near`
/// (the frame's word) or else the middle of the saved view. Other agents'
/// cards are always kept clear; without the frame's word, so is everything
/// else native knows stands there. A full desk keeps the session homed but unplaced.
pub(super) fn place_session(
    tx: &Transaction<'_>,
    profile: ProfileId,
    id: WorkEnvironmentId,
    session: &str,
    near: Option<DeskPoint>,
) -> Result<Option<DeskPoint>, WorkError> {
    let mut current = read_desk(tx, profile, id)?;
    let reference = Reference::Session {
        session: session.into(),
    };
    if current.lifecycle != WorkLifecycle::Active
        || current.elements.iter().any(|e| e.reference == reference)
    {
        return Ok(None);
    }
    let agents: HashSet<_> = current
        .elements
        .iter()
        .filter(|e| matches!(e.reference, Reference::Session { .. }))
        .map(|e| e.id)
        .collect();
    let taken: Vec<Rect> = current
        .view
        .placements
        .iter()
        .filter(|p| p.revision == WORK_PLACEMENT_DESK_ABSOLUTE)
        .filter_map(|p| {
            if agents.contains(&p.element) {
                Some((p.x, p.y, AGENT_CARD.0, AGENT_CARD.1))
            } else if near.is_none() {
                Some((
                    p.x,
                    p.y,
                    OTHER_CARD.0.max(p.width.into()),
                    OTHER_CARD.1.max(p.height.into()),
                ))
            } else {
                None
            }
        })
        .collect();
    let want = near.unwrap_or_else(|| {
        let zoom = (f64::from(current.view.zoom_milli) / 1000.0).clamp(0.2, 2.0);
        let centre = |half: i32, at: i32| ((f64::from(half) - f64::from(at)) / zoom).round() as i32;
        DeskPoint {
            x: centre(VIEWPORT.0 / 2, current.view.x) - AGENT_CARD.0 / 2,
            y: centre(VIEWPORT.1 / 2, current.view.y) - AGENT_CARD.1 / 2,
        }
    });
    let spot = free_spot(want, &taken);
    if !valid_work_coordinates(spot.x, spot.y) {
        return Ok(None);
    }
    let element = match add_element(&mut current, reference) {
        Ok(element) => element,
        Err(WorkError::Capacity) => return Ok(None),
        Err(error) => return Err(error),
    };
    current
        .view
        .placements
        .push(absolute_placement(element, spot));
    current.revision = current.revision.next()?;
    current.view.revision = current.view.revision.next()?;
    environment::write(tx, &current, false)?;
    Ok(Some(spot))
}

fn absolute_placement(element: WorkElementId, point: DeskPoint) -> WorkElementPlacement {
    WorkElementPlacement {
        element,
        x: point.x,
        y: point.y,
        width: MIN_WORK_ELEMENT_WIDTH,
        height: MIN_WORK_ELEMENT_HEIGHT,
        revision: WORK_PLACEMENT_DESK_ABSOLUTE,
    }
}

fn resolve(
    conn: &Connection,
    current: &WorkEnvironmentSnapshot,
    thing: DeskThingRef,
    pages: &HashSet<DeskPageId>,
    searches: &HashSet<SearchId>,
) -> Result<(Reference, Option<WorkElementId>), WorkError> {
    let reference = match thing {
        DeskThingRef::Search { search } if searches.contains(&search) => {
            Reference::Search { search }
        }
        DeskThingRef::Page { page } if pages.contains(&page) => Reference::DeskPage { page },
        DeskThingRef::Request { request } if owner_of(conn, request)? == Some(current.id) => {
            read_objective(conn, current.profile, request)?;
            Reference::Objective { objective: request }
        }
        DeskThingRef::Session { session } => Reference::Session { session },
        DeskThingRef::Element { element } => {
            return current
                .elements
                .iter()
                .find(|entry| {
                    entry.id == element && matches!(entry.reference, Reference::DeskResource { .. })
                })
                .map(|entry| (entry.reference.clone(), Some(element)))
                .ok_or(WorkError::NotFound);
        }
        _ => return Err(WorkError::NotFound),
    };
    let element = current
        .elements
        .iter()
        .find(|entry| entry.reference == reference)
        .map(|entry| entry.id);
    if element.is_none() && matches!(reference, Reference::Objective { .. }) {
        return Err(WorkError::NotFound);
    }
    Ok((reference, element))
}

pub(super) fn view(
    tx: &Transaction<'_>,
    profile: ProfileId,
    (space, id): (SpaceId, WorkEnvironmentId),
    expected: WorkRevision,
    edit: DeskViewChange,
) -> Result<DeskReply, WorkError> {
    let mut current = selected(tx, profile, space, id)?;
    let digest = digest(("desk-view", space, &edit))?;
    let changes: Vec<_> = match edit {
        DeskViewChange::Place { changes } => changes
            .into_iter()
            .map(|change| {
                (
                    change.thing,
                    Some(DeskPoint {
                        x: change.x,
                        y: change.y,
                    }),
                )
            })
            .collect(),
        DeskViewChange::Tidy { things } => things.into_iter().map(|thing| (thing, None)).collect(),
    };
    for (thing, _) in &changes {
        if let DeskThingRef::Session { session } = thing {
            if WorkAreaId::parse(session).is_none() {
                return Err(WorkError::Invalid);
            }
            let home = tx
                .prepare_cached("SELECT home_desk FROM agent_sessions WHERE id=?1 AND space=?2")
                .map_err(db)?
                .query_row(params![session, space.to_string()], |r| {
                    r.get::<_, Option<String>>(0)
                })
                .optional()
                .map_err(db)?
                .flatten();
            if home.as_deref() != Some(&id.to_string()) {
                return Err(WorkError::NotFound);
            }
        }
    }
    let (view_revision, replayed) =
        environment::checkpoint_receipt(tx, &current, expected, &digest)?;
    if !replayed {
        let mut seen = BTreeSet::new();
        if changes.iter().any(|(thing, _)| !seen.insert(thing)) {
            return Err(WorkError::Invalid);
        }
        let mut searches = HashSet::new();
        if seen
            .iter()
            .any(|thing| matches!(thing, DeskThingRef::Search { .. }))
        {
            searches.extend(desk_searches(tx, id)?.0.into_iter().map(|search| search.id));
        }
        let mut pages = HashSet::new();
        if seen
            .iter()
            .any(|thing| matches!(thing, DeskThingRef::Page { .. }))
        {
            pages.extend(
                desk_pages(tx, id)?
                    .0
                    .into_iter()
                    .filter(standalone)
                    .map(|page| page.id),
            );
        }
        let count = current.elements.len();
        for (thing, point) in changes {
            let (reference, element) = resolve(tx, &current, thing, &pages, &searches)?;
            let element = match element {
                Some(element) => element,
                None if point.is_some() => add_element(&mut current, reference)?,
                None => continue,
            };
            current.view.placements.retain(|place| {
                place.element != element
                    || (point.is_none() && place.revision != WORK_PLACEMENT_DESK_ABSOLUTE)
            });
            if let Some(point) = point {
                current
                    .view
                    .placements
                    .push(absolute_placement(element, point));
            }
        }
        if current.elements.len() != count {
            current.revision = current.revision.next()?;
        }
        current.view.revision = view_revision;
        environment::record_checkpoint(tx, &current, expected, &digest)?;
    }
    Ok(DeskReply::CanvasApplied {
        view_revision,
        replayed,
    })
}

fn validate_resource(
    conn: &Connection,
    resource: ResourceId,
    kind: DeskThingKind,
    note: Result<bool, WorkError>,
) -> Result<(), WorkError> {
    if kind == DeskThingKind::Note && note? {
        return Ok(());
    }
    let record = resources::get(conn, &resource.to_string())
        .map_err(db)?
        .filter(|record| !record.trashed)
        .ok_or(WorkError::NotFound)?;
    let actual = match record.draft.content {
        ResourceContent::Object { object } => match object.data {
            WorkArtifactDataV1::List {
                style: WorkListStyleV1::Todo,
                ..
            } => Some(DeskThingKind::Checklist),
            WorkArtifactDataV1::Sheet { .. } => Some(DeskThingKind::Table),
            WorkArtifactDataV1::Plan { calendar: true, .. } => Some(DeskThingKind::Calendar),
            _ => None,
        },
        _ => None,
    };
    if actual != Some(kind) {
        return Err(WorkError::Invalid);
    }
    Ok(())
}

pub(super) fn attachment(
    tx: &Transaction<'_>,
    profile: ProfileId,
    (space, id): (SpaceId, WorkEnvironmentId),
    command: WorkCommandId,
    edit: DeskAttachmentEdit,
    note: Result<bool, WorkError>,
) -> Result<DeskReply, WorkError> {
    let mut current = selected(tx, profile, space, id)?;
    let digest = digest(("desk-attachment", space, id, &edit))?;
    if let Some((receipt_desk, _, view_revision)) =
        environment::command_receipt(tx, command, &digest)?
    {
        if receipt_desk != id {
            return Err(WorkError::Unavailable);
        }
        return Ok(DeskReply::CanvasApplied {
            view_revision,
            replayed: true,
        });
    }
    environment::require_command_capacity(tx)?;
    match edit {
        DeskAttachmentEdit::Add {
            resource_kind,
            resource,
            at,
        } => {
            if current.elements.iter().any(|element| {
                matches!(
                    element.reference,
                    Reference::Resource { resource: attached }
                        | Reference::DeskResource { resource: attached, .. } if attached == resource
                )
            }) {
                return Err(WorkError::Conflict);
            }
            validate_resource(tx, resource, resource_kind, note)?;
            let element = add_element(
                &mut current,
                Reference::DeskResource {
                    resource,
                    resource_kind,
                },
            )?;
            if let Some(point) = at {
                current
                    .view
                    .placements
                    .push(absolute_placement(element, point));
            }
            current.revision = current.revision.next()?;
            current.view.revision = current.view.revision.next()?;
        }
        DeskAttachmentEdit::Remove { element } => {
            if !current.elements.iter().any(|entry| {
                entry.id == element && matches!(entry.reference, Reference::DeskResource { .. })
            }) {
                return Err(WorkError::NotFound);
            }
            current = current.edit(
                WorkEnvironmentEdit::Remove { element },
                WorkElementId::generate(),
                WorkAreaId::generate(),
                WorkRelationId::generate(),
            )?;
        }
    }
    environment::write(tx, &current, false)?;
    environment::record_command(tx, command, &digest, &current)?;
    Ok(DeskReply::CanvasApplied {
        view_revision: current.view.revision,
        replayed: false,
    })
}

fn digest(input: impl serde::Serialize) -> Result<[u8; 32], WorkError> {
    let bytes = serde_json::to_vec(&input).map_err(|_| WorkError::Invalid)?;
    Ok(Sha256::digest(bytes).into())
}
