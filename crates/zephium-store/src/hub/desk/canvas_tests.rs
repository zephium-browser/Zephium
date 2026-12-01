use super::*;
use zephium_core::resources::{
    ResourceCall, ResourceCommand, ResourceContent, ResourceDraft, ResourceIntent,
    ResourceResponse, WorkObjectV1,
};
use zephium_core::work::{
    artifact::WorkArtifactDataV1,
    environment::{
        WorkElementPlacement, WorkEnvironmentView, WorkRelationKind, MAX_WORK_COORDINATE,
        WORK_PLACEMENT_LANE, WORK_PLACEMENT_LEGACY, WORK_PLACEMENT_PIN,
    },
    objects::{WorkListStyleV1, WorkSheetColumnKindV1, WorkSheetColumnV1},
};

fn view(
    hub: &mut Hub,
    desk: &WorkEnvironmentSnapshot,
    expected: WorkRevision,
    edit: DeskViewChange,
) -> Result<DeskReply, WorkError> {
    call(
        hub,
        profile_number(desk),
        DeskCall::CanvasView {
            id: desk.id,
            space: desk.space,
            expected,
            edit,
        },
    )
}

fn place(thing: DeskThingRef, x: i32, y: i32) -> DeskViewChange {
    DeskViewChange::Place {
        changes: vec![DeskPlacementChange { thing, x, y }],
    }
}

fn applied(result: Result<DeskReply, WorkError>, is_replay: bool) -> WorkRevision {
    let DeskReply::CanvasApplied {
        view_revision,
        replayed,
    } = result.unwrap()
    else {
        panic!("canvas receipt")
    };
    assert_eq!(replayed, is_replay);
    view_revision
}

fn contents(hub: &mut Hub, desk: &WorkEnvironmentSnapshot) -> DeskCanvas {
    let DeskReply::Canvas(value) = call(
        hub,
        profile_number(desk),
        DeskCall::Canvas {
            id: desk.id,
            space: desk.space,
        },
    )
    .unwrap() else {
        panic!("canvas projection")
    };
    *value
}

fn state(hub: &mut Hub, desk: &WorkEnvironmentSnapshot) -> WorkEnvironmentSnapshot {
    snapshot(
        environment(
            hub,
            profile_number(desk),
            WorkEnvironmentCall::Read { id: desk.id },
        )
        .unwrap(),
    )
}

fn attach(
    hub: &mut Hub,
    desk: &WorkEnvironmentSnapshot,
    command: WorkCommandId,
    edit: DeskAttachmentEdit,
    note: Result<bool, WorkError>,
) -> Result<DeskReply, WorkError> {
    call(
        hub,
        profile_number(desk),
        DeskCall::CanvasAttachment {
            id: desk.id,
            space: desk.space,
            command,
            edit,
            note,
        },
    )
}

fn save_page(hub: &mut Hub, desk: &WorkEnvironmentSnapshot, page: DeskPage) {
    assert!(matches!(
        call(
            hub,
            profile_number(desk),
            DeskCall::PageSave {
                environment: desk.id,
                page
            }
        ),
        Ok(DeskReply::Saved)
    ));
}

fn add_edit(resource_kind: DeskThingKind, resource: ResourceId) -> DeskAttachmentEdit {
    DeskAttachmentEdit::Add {
        resource_kind,
        resource,
        at: None,
    }
}

#[test]
fn add_places_the_element_in_one_revision_and_replays_the_original_revision() {
    let (_dir, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    let initial = contents(&mut hub, &desk).view_revision;
    let at = DeskPoint {
        x: MAX_WORK_COORDINATE,
        y: -MAX_WORK_COORDINATE,
    };
    let edit = DeskAttachmentEdit::Add {
        resource_kind: DeskThingKind::Note,
        resource: 99.into(),
        at: Some(at),
    };
    let command = WorkCommandId::generate();
    let revision = applied(
        attach(&mut hub, &desk, command, edit.clone(), Ok(true)),
        false,
    );
    let added = contents(&mut hub, &desk);
    assert_eq!(revision, initial.next().unwrap());
    assert_eq!(added.view_revision, revision);
    assert_eq!(added.things.len(), 1);
    assert_eq!(added.things[0].placement, Some(at));

    let element = added.things[0].element;
    let moved = applied(
        view(
            &mut hub,
            &desk,
            revision,
            place(DeskThingRef::Element { element }, 12, 13),
        ),
        false,
    );
    assert_eq!(
        applied(attach(&mut hub, &desk, command, edit, Ok(true)), true),
        revision
    );
    assert!(matches!(
        attach(
            &mut hub,
            &desk,
            command,
            add_edit(DeskThingKind::Note, 99.into()),
            Ok(true)
        ),
        Err(WorkError::Conflict)
    ));
    let current = contents(&mut hub, &desk);
    assert_eq!(current.view_revision, moved);
    assert_eq!(current.things.len(), 1);
    assert_eq!(
        current.things[0].placement,
        Some(DeskPoint { x: 12, y: 13 })
    );
}

#[test]
fn add_refuses_an_out_of_bounds_position_without_writing() {
    let (_dir, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    let revision = contents(&mut hub, &desk).view_revision;
    let command = WorkCommandId::generate();
    let edit = DeskAttachmentEdit::Add {
        resource_kind: DeskThingKind::Note,
        resource: 99.into(),
        at: Some(DeskPoint {
            x: MAX_WORK_COORDINATE + 1,
            y: 0,
        }),
    };
    assert!(matches!(
        attach(&mut hub, &desk, command, edit, Ok(true)),
        Err(WorkError::Invalid)
    ));
    let current = contents(&mut hub, &desk);
    assert_eq!(current.view_revision, revision);
    assert!(current.things.is_empty());
    applied(
        attach(
            &mut hub,
            &desk,
            command,
            add_edit(DeskThingKind::Note, 99.into()),
            Ok(true),
        ),
        false,
    );
}

fn create_object(hub: &mut Hub, profile: u128, data: WorkArtifactDataV1) -> ResourceId {
    let ResourceResponse::Applied { record, .. } = hub.resource_call(
        profile.into(),
        ResourceCall::Mutate {
            command: Box::new(ResourceCommand {
                version: 1,
                request_id: WorkCommandId::generate().to_string(),
                intent: ResourceIntent::Create {
                    draft: ResourceDraft {
                        title: "Owned block".into(),
                        pinned: false,
                        content: ResourceContent::Object {
                            object: WorkObjectV1 {
                                version: 1,
                                data,
                                evidence: vec![],
                                provenance: None,
                            },
                        },
                        related: vec![],
                    },
                },
            }),
        },
    ) else {
        panic!("owned block")
    };
    ResourceId::parse(&record.id).unwrap()
}

fn checklist() -> WorkArtifactDataV1 {
    WorkArtifactDataV1::List {
        style: WorkListStyleV1::Todo,
        items: vec![],
    }
}

#[test]
fn placement_survives_restart_replays_and_reuses_materialized_elements() {
    let (dir, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    let search = DeskThingRef::Search {
        search: SearchId(70),
    };
    let page = DeskThingRef::Page { page: 71.into() };
    save_search_on(&mut hub, &desk, 70, "Search");
    save_page(&mut hub, &desk, super::page(71, None, "Page"));
    let initial = contents(&mut hub, &desk);
    assert_eq!(initial.searches[0].placement, None);
    assert_eq!(initial.pages[0].placement, None);
    assert!(state(&mut hub, &desk).elements.is_empty());

    let first = place(search.clone(), -MAX_WORK_COORDINATE, MAX_WORK_COORDINATE);
    let rev = applied(
        view(&mut hub, &desk, initial.view_revision, first.clone()),
        false,
    );
    let element = state(&mut hub, &desk).elements[0].id;
    drop(hub);
    let mut hub = open(dir.path());
    let readback = contents(&mut hub, &desk);
    assert_eq!(
        readback.searches[0].placement,
        Some(DeskPoint {
            x: -MAX_WORK_COORDINATE,
            y: MAX_WORK_COORDINATE
        })
    );
    assert_eq!(
        applied(view(&mut hub, &desk, initial.view_revision, first), true),
        rev
    );
    assert!(matches!(
        view(
            &mut hub,
            &desk,
            initial.view_revision,
            place(search.clone(), 5, 6)
        ),
        Err(WorkError::Conflict)
    ));
    let rev = applied(
        view(&mut hub, &desk, rev, place(search.clone(), 5, 6)),
        false,
    );
    let materialized = state(&mut hub, &desk);
    assert_eq!(materialized.elements.len(), 1);
    assert_eq!(materialized.elements[0].id, element);

    let rev = applied(
        view(&mut hub, &desk, rev, place(page.clone(), -7, 8)),
        false,
    );
    let readback = contents(&mut hub, &desk);
    assert_eq!(
        readback.searches[0].placement,
        Some(DeskPoint { x: 5, y: 6 })
    );
    assert_eq!(readback.pages[0].placement, Some(DeskPoint { x: -7, y: 8 }));
    let tidy = DeskViewChange::Tidy {
        things: vec![search, page],
    };
    let tidied = applied(view(&mut hub, &desk, rev, tidy.clone()), false);
    assert_eq!(applied(view(&mut hub, &desk, rev, tidy), true), tidied);
    let readback = contents(&mut hub, &desk);
    assert_eq!(readback.searches[0].placement, None);
    assert_eq!(readback.pages[0].placement, None);
    assert_eq!(state(&mut hub, &desk).elements.len(), 2);
}

#[test]
fn work_checkpoint_repairs_an_existing_desk_placement() {
    let (_dir, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    save_search_on(&mut hub, &desk, 1, "Search");
    let search = DeskThingRef::Search {
        search: SearchId(1),
    };
    applied(
        view(&mut hub, &desk, desk.view.revision, place(search, 5, 6)),
        false,
    );
    let before = state(&mut hub, &desk).view;
    let mut repaired = before.clone();
    repaired.placements[0].x = 80;
    repaired.placements[0].width = 360;
    let checkpoint = |hub: &mut Hub, view: WorkEnvironmentView| {
        environment(
            hub,
            P1,
            WorkEnvironmentCall::Checkpoint {
                id: desk.id,
                expected: view.revision,
                view,
            },
        )
    };
    let mut duplicate = repaired.clone();
    duplicate.placements.push(repaired.placements[0].clone());
    assert!(matches!(
        checkpoint(&mut hub, duplicate),
        Err(WorkError::Invalid)
    ));
    assert!(state(&mut hub, &desk).view.placements == before.placements);

    checkpoint(&mut hub, repaired.clone()).unwrap();
    assert!(state(&mut hub, &desk).view.placements == repaired.placements);
    assert_eq!(
        contents(&mut hub, &desk).searches[0].placement,
        Some(DeskPoint { x: 80, y: 6 })
    );
    let mut legacy = state(&mut hub, &desk).view;
    legacy.placements[0].revision = WORK_PLACEMENT_LEGACY;
    legacy.placements[0].x = 0;
    checkpoint(&mut hub, legacy).unwrap();
    assert!(state(&mut hub, &desk).view.placements == repaired.placements);
}

#[test]
fn invalid_or_unowned_placement_batches_change_nothing() {
    let (_dir, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    let other_desk = new_desk(&mut hub, P1, 4);
    let foreign = new_desk(&mut hub, P2, 5);
    for (desk, id) in [(&desk, 1), (&other_desk, 2), (&foreign, 3)] {
        save_search_on(&mut hub, desk, id, "Search");
    }
    save_page(&mut hub, &desk, super::page(4, Some(1), "Result page"));
    save_page(&mut hub, &other_desk, super::page(5, None, "Other Space"));
    save_page(&mut hub, &foreign, super::page(6, None, "Other profile"));
    let revision = contents(&mut hub, &desk).view_revision;
    erased(delete_current(&mut hub, &foreign));
    sql(
        &mut hub,
        P1,
        "UPDATE work_environments SET indexed=0 WHERE id=?1",
        &[&other_desk.id.to_string()],
    );
    let local = DeskThingRef::Search {
        search: SearchId(1),
    };
    let change = |thing| DeskPlacementChange { thing, x: 1, y: 2 };
    for thing in [
        DeskThingRef::Search {
            search: SearchId(2),
        },
        DeskThingRef::Search {
            search: SearchId(3),
        },
        DeskThingRef::Page { page: 4.into() },
        DeskThingRef::Page { page: 5.into() },
        DeskThingRef::Page { page: 6.into() },
        DeskThingRef::Request { request: 9.into() },
        DeskThingRef::Element { element: 10.into() },
    ] {
        assert!(matches!(
            view(
                &mut hub,
                &desk,
                revision,
                DeskViewChange::Place {
                    changes: vec![change(local.clone()), change(thing)]
                }
            ),
            Err(WorkError::NotFound)
        ));
    }
    for invalid in [
        place(local.clone(), MAX_WORK_COORDINATE + 1, 0),
        place(local.clone(), 0, -MAX_WORK_COORDINATE - 1),
        DeskViewChange::Place {
            changes: vec![change(local.clone()), change(local.clone())],
        },
        DeskViewChange::Tidy { things: vec![] },
    ] {
        assert!(matches!(
            view(&mut hub, &desk, revision, invalid),
            Err(WorkError::Invalid)
        ));
    }
    for over in [
        DeskViewChange::Place {
            changes: vec![change(local.clone()); MAX_DESK_PLACEMENT_CHANGES + 1],
        },
        DeskViewChange::Tidy {
            things: vec![local.clone(); MAX_DESK_PLACEMENT_CHANGES + 1],
        },
    ] {
        assert!(matches!(
            view(&mut hub, &desk, revision, over),
            Err(WorkError::Capacity)
        ));
    }
    assert!(state(&mut hub, &desk).elements.is_empty());
    assert_eq!(contents(&mut hub, &desk).view_revision, revision);
    sql(
        &mut hub,
        P1,
        "UPDATE work_environments SET indexed=0 WHERE id=?1",
        &[&desk.id.to_string()],
    );
    assert!(matches!(
        view(&mut hub, &desk, revision, place(local.clone(), 1, 2)),
        Err(WorkError::Unavailable)
    ));
}

#[test]
fn attachments_validate_owner_and_kind_replay_and_keep_the_resource_on_remove() {
    let (_dir, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    let foreign = create_object(&mut hub, P2, checklist());
    let checklist = create_object(&mut hub, P1, checklist());
    let command = WorkCommandId::generate();
    assert!(matches!(
        attach(
            &mut hub,
            &desk,
            command,
            add_edit(DeskThingKind::Checklist, foreign),
            Ok(false)
        ),
        Err(WorkError::NotFound)
    ));
    assert!(matches!(
        attach(
            &mut hub,
            &desk,
            command,
            add_edit(DeskThingKind::Table, checklist),
            Ok(false)
        ),
        Err(WorkError::Invalid)
    ));
    assert!(matches!(
        attach(
            &mut hub,
            &desk,
            command,
            add_edit(DeskThingKind::Note, 99.into()),
            Ok(false)
        ),
        Err(WorkError::NotFound)
    ));
    let edit = add_edit(DeskThingKind::Checklist, checklist);
    let rev = applied(
        attach(&mut hub, &desk, command, edit.clone(), Ok(false)),
        false,
    );
    assert_eq!(
        applied(
            attach(&mut hub, &desk, command, edit.clone(), Ok(false)),
            true
        ),
        rev
    );
    assert!(matches!(
        attach(&mut hub, &desk, 101.into(), edit, Ok(false)),
        Err(WorkError::Conflict)
    ));
    let result = contents(&mut hub, &desk);
    assert_eq!(result.things.len(), 1);
    assert_eq!(result.things[0].resource, checklist);
    assert_eq!(result.things[0].kind, DeskThingKind::Checklist);
    assert_eq!(result.things[0].title, "Owned block");
    let element = result.things[0].element;
    let note_id = ResourceId::from(102);
    let note = add_edit(DeskThingKind::Note, note_id);
    let rev = applied(
        attach(&mut hub, &desk, 103.into(), note.clone(), Ok(true)),
        false,
    );
    assert_eq!(
        applied(
            attach(
                &mut hub,
                &desk,
                103.into(),
                note,
                Err(WorkError::Unavailable)
            ),
            true
        ),
        rev
    );
    let note_element = contents(&mut hub, &desk).things[1].element;
    let rev = applied(
        view(
            &mut hub,
            &desk,
            rev,
            place(DeskThingRef::Element { element }, 12, 13),
        ),
        false,
    );
    assert_eq!(
        contents(&mut hub, &desk).things[0].placement,
        Some(DeskPoint { x: 12, y: 13 })
    );
    let current = state(&mut hub, &desk);
    change(
        &mut hub,
        &current,
        WorkEnvironmentEdit::Relate {
            from: element,
            to: note_element,
            relation: WorkRelationKind::Uses,
        },
    )
    .unwrap();

    let remove = DeskAttachmentEdit::Remove { element };
    let removed = applied(
        attach(&mut hub, &desk, 104.into(), remove.clone(), Ok(false)),
        false,
    );
    assert_eq!(removed, rev.next().unwrap());
    assert_eq!(
        applied(attach(&mut hub, &desk, 104.into(), remove, Ok(false)), true),
        removed
    );
    let stored = state(&mut hub, &desk);
    assert!(stored.view.placements.is_empty() && stored.relations.is_empty());
    assert_eq!(stored.elements.len(), 1);
    assert!(matches!(
        hub.resource_call(
            P1.into(),
            ResourceCall::Get {
                id: checklist.to_string()
            }
        ),
        ResourceResponse::Record { .. }
    ));
}

#[test]
fn other_owned_block_shapes_match_only_their_declared_kind() {
    let (_dir, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    let sheet = WorkArtifactDataV1::Sheet {
        columns: vec![WorkSheetColumnV1 {
            label: "Name".into(),
            kind: WorkSheetColumnKindV1::Text,
            unit: None,
            currency: None,
            best: None,
        }],
        rows: vec![],
        note: None,
    };
    let plan = |calendar| WorkArtifactDataV1::Plan {
        steps: vec![],
        total: None,
        checkable: false,
        calendar,
    };
    for (kind, data) in [
        (DeskThingKind::Table, sheet),
        (DeskThingKind::Calendar, plan(true)),
    ] {
        let id = create_object(&mut hub, P1, data);
        applied(
            attach(
                &mut hub,
                &desk,
                WorkCommandId::generate(),
                add_edit(kind, id),
                Ok(false),
            ),
            false,
        );
    }
    let timeline = create_object(&mut hub, P1, plan(false));
    assert!(matches!(
        attach(
            &mut hub,
            &desk,
            WorkCommandId::generate(),
            add_edit(DeskThingKind::Calendar, timeline),
            Ok(false)
        ),
        Err(WorkError::Invalid)
    ));
    let value = contents(&mut hub, &desk);
    assert_eq!(
        value
            .things
            .iter()
            .map(|thing| thing.kind)
            .collect::<Vec<_>>(),
        [DeskThingKind::Table, DeskThingKind::Calendar]
    );
}

#[test]
fn materialization_and_add_reserve_the_request_slots_and_legacy_overage_stays_readable() {
    let (_dir, mut hub) = fixture();
    let mut desk = new_desk(&mut hub, P1, 3);
    save_search_on(&mut hub, &desk, 74, "Search");
    save_page(&mut hub, &desk, super::page(75, None, "Page"));
    desk.elements.extend(
        (0..MAX_DESK_NON_REQUEST_ELEMENTS - 1).map(|n| WorkEnvironmentElement {
            id: (n as u128 + 1).into(),
            reference: WorkEnvironmentReference::Browser {
                tab: (n as u128 + 1).into(),
            },
            area: None,
        }),
    );
    let conn = hub.profile_conn(P1.into()).unwrap();
    let tx = conn.transaction().unwrap();
    super::super::super::environment_store::write(&tx, &desk, false).unwrap();
    tx.commit().unwrap();
    let search = DeskThingRef::Search {
        search: SearchId(74),
    };
    let rev = applied(
        view(&mut hub, &desk, desk.view.revision, place(search, 5, 5)),
        false,
    );
    let added_at_cap = add_edit(DeskThingKind::Note, 76.into());
    assert!(matches!(
        attach(&mut hub, &desk, 77.into(), added_at_cap, Ok(true)),
        Err(WorkError::Capacity)
    ));
    assert!(matches!(
        view(
            &mut hub,
            &desk,
            rev,
            place(DeskThingRef::Page { page: 75.into() }, 5, 5)
        ),
        Err(WorkError::Capacity)
    ));

    let mut full = state(&mut hub, &desk);
    for n in 1..=MAX_DESK_AGENTS {
        let work = objective(&mut hub, P1, n as u128);
        full = add(
            &mut hub,
            &full,
            WorkEnvironmentReference::Objective { objective: work.id },
        )
        .unwrap();
    }
    assert_eq!(
        full.elements.len(),
        zephium_core::work::environment::MAX_ENVIRONMENT_ELEMENTS
    );
    assert_eq!(contents(&mut hub, &desk).requests.len(), MAX_DESK_AGENTS);

    let mut legacy = new_desk(&mut hub, P1, 4);
    legacy.elements.extend(
        full.elements.into_iter().filter(|element| {
            matches!(element.reference, WorkEnvironmentReference::Browser { .. })
        }),
    );
    for n in 0..2 {
        legacy.elements.push(WorkEnvironmentElement {
            id: (2000 + n).into(),
            reference: WorkEnvironmentReference::Browser {
                tab: (2000 + n).into(),
            },
            area: None,
        });
    }
    assert!(legacy.elements.len() > MAX_DESK_NON_REQUEST_ELEMENTS);
    let conn = hub.profile_conn(P1.into()).unwrap();
    let tx = conn.transaction().unwrap();
    super::super::super::environment_store::write(&tx, &legacy, false).unwrap();
    tx.commit().unwrap();
    assert_eq!(
        contents(&mut hub, &legacy).view_revision,
        legacy.view.revision
    );
    assert!(state(&mut hub, &legacy) == legacy);
}

#[test]
fn request_forget_and_desk_erasure_clear_geometry_and_relations() {
    let (_dir, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    save_page(&mut hub, &desk, super::page(500, None, "Page"));
    let work = objective(&mut hub, P1, 501);
    let with_work = add(
        &mut hub,
        &desk,
        WorkEnvironmentReference::Objective { objective: work.id },
    )
    .unwrap();
    let request = DeskThingRef::Request { request: work.id };
    let rev = applied(
        view(
            &mut hub,
            &desk,
            with_work.view.revision,
            place(request.clone(), 70, 80),
        ),
        false,
    );
    let rev = applied(
        view(
            &mut hub,
            &desk,
            rev,
            place(DeskThingRef::Page { page: 500.into() }, 90, 100),
        ),
        false,
    );
    assert_eq!(
        contents(&mut hub, &desk).requests[0].placement,
        Some(DeskPoint { x: 70, y: 80 })
    );
    let current = state(&mut hub, &desk);
    let request_element = current.elements[0].id;
    let page_element = current.elements[1].id;
    change(
        &mut hub,
        &current,
        WorkEnvironmentEdit::Relate {
            from: request_element,
            to: page_element,
            relation: WorkRelationKind::Uses,
        },
    )
    .unwrap();
    assert!(matches!(
        attach(
            &mut hub,
            &desk,
            502.into(),
            DeskAttachmentEdit::Remove {
                element: request_element
            },
            Ok(false)
        ),
        Err(WorkError::NotFound)
    ));
    assert!(matches!(
        attach(
            &mut hub,
            &desk,
            503.into(),
            DeskAttachmentEdit::Remove {
                element: page_element
            },
            Ok(false)
        ),
        Err(WorkError::NotFound)
    ));
    assert!(matches!(
        call(
            &mut hub,
            P1,
            DeskCall::AgentForget {
                environment: desk.id,
                space: desk.space,
                work: work.id,
                expected: work.revision,
                orphaned: vec![],
            }
        ),
        Ok(DeskReply::Saved)
    ));
    let remaining = state(&mut hub, &desk);
    assert_eq!(remaining.view.revision, rev.next().unwrap());
    assert_eq!(remaining.elements.len(), 1);
    assert_eq!(remaining.view.placements[0].element, page_element);
    assert!(remaining.relations.is_empty());
    assert!(matches!(
        view(
            &mut hub,
            &desk,
            remaining.view.revision,
            place(request, 1, 2)
        ),
        Err(WorkError::NotFound)
    ));
    assert!(contents(&mut hub, &desk).requests.is_empty());

    save_search_on(&mut hub, &desk, 504, "Search");
    let rev = applied(
        view(
            &mut hub,
            &desk,
            remaining.view.revision,
            place(
                DeskThingRef::Search {
                    search: SearchId(504),
                },
                1,
                2,
            ),
        ),
        false,
    );
    let block = create_object(&mut hub, P1, checklist());
    applied(
        attach(
            &mut hub,
            &desk,
            505.into(),
            add_edit(DeskThingKind::Checklist, block),
            Ok(false),
        ),
        false,
    );
    let current = state(&mut hub, &desk);
    change(
        &mut hub,
        &current,
        WorkEnvironmentEdit::Relate {
            from: current.elements[1].id,
            to: current.elements[2].id,
            relation: WorkRelationKind::Uses,
        },
    )
    .unwrap();
    assert_eq!(erased(delete_current(&mut hub, &desk)).desks, vec![desk.id]);
    assert!(matches!(
        view(
            &mut hub,
            &desk,
            rev,
            place(DeskThingRef::Page { page: 500.into() }, 1, 2)
        ),
        Err(WorkError::NotFound)
    ));
    for table in [
        "work_environments",
        "desk_pages",
        "desk_searches",
        "work_environment_refs",
        "work_environment_checkpoints",
    ] {
        assert_eq!(
            count(&mut hub, P1, &format!("SELECT count(*) FROM {table}")),
            0,
            "{table}"
        );
    }
    assert!(matches!(
        hub.resource_call(
            P1.into(),
            ResourceCall::Get {
                id: block.to_string()
            }
        ),
        ResourceResponse::Record { .. }
    ));
}

#[test]
fn an_unrelated_desk_write_preserves_shipped_work_row_bytes() {
    let (_dir, mut hub) = fixture();
    let mut legacy = new_desk(&mut hub, P1, 4);
    for (n, revision) in [
        WORK_PLACEMENT_LEGACY,
        WORK_PLACEMENT_LANE,
        WORK_PLACEMENT_PIN,
    ]
    .into_iter()
    .enumerate()
    {
        let element = WorkElementId::from(n as u128 + 1);
        legacy.elements.push(WorkEnvironmentElement {
            id: element,
            reference: WorkEnvironmentReference::Browser {
                tab: (n as u128 + 1).into(),
            },
            area: None,
        });
        legacy.view.placements.push(WorkElementPlacement {
            element,
            x: 8,
            y: 9,
            width: 300,
            height: 180,
            revision,
        });
    }
    let row = |hub: &mut Hub| {
        hub.profile_conn(P1.into())
            .unwrap()
            .query_row(
                "SELECT body,view FROM work_environments WHERE id=?1",
                [legacy.id.to_string()],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )
            .unwrap()
    };
    let conn = hub.profile_conn(P1.into()).unwrap();
    let tx = conn.transaction().unwrap();
    super::super::super::environment_store::write(&tx, &legacy, false).unwrap();
    tx.commit().unwrap();
    sql(
        &mut hub,
        P1,
        "UPDATE work_environments SET view=?2 WHERE id=?1",
        &[
            &legacy.id.to_string(),
            &serde_json::to_string_pretty(&legacy.view).unwrap(),
        ],
    );
    let before = row(&mut hub);
    let desk = new_desk(&mut hub, P1, 3);
    save_search_on(&mut hub, &desk, 1, "Search");
    applied(
        view(
            &mut hub,
            &desk,
            desk.view.revision,
            place(
                DeskThingRef::Search {
                    search: SearchId(1),
                },
                3,
                4,
            ),
        ),
        false,
    );
    assert!(state(&mut hub, &legacy) == legacy);
    assert_eq!(row(&mut hub), before);
}

#[test]
fn a_new_agent_card_takes_the_nearest_free_room() {
    use super::super::canvas::free_spot;
    let want = DeskPoint { x: 96, y: 96 };
    assert_eq!(free_spot(want, &[]), want);
    assert_eq!(
        free_spot(DeskPoint { x: 3, y: 5 }, &[]),
        DeskPoint { x: 0, y: 8 }
    );
    let card = (96, 96, 296, 196);
    let spot = free_spot(want, &[card]);
    assert!(
        spot.x >= 96 + 296 + 32
            || spot.x + 296 + 32 <= 96
            || spot.y >= 96 + 196 + 32
            || spot.y + 196 + 32 <= 96
    );
    let wall: Vec<_> = (-60..=60)
        .flat_map(|i| (-60..=60).map(move |j| (i * 100, j * 100, 100, 100)))
        .collect();
    let below = free_spot(want, &wall);
    assert!(below.y >= 6100 + 32 && below.x == 96);
}
