use super::*;
use zephium_core::work::threads::ThreadAction;

fn threads(hub: &mut Hub, desk: WorkEnvironmentId) -> Vec<zephium_core::work::threads::ThreadView> {
    match call(
        hub,
        P1,
        DeskCall::Threads {
            desk,
            action: ThreadAction::List {
                after: None,
                limit: 32,
            },
        },
    )
    .unwrap()
    {
        DeskReply::Threads(view) => view.threads,
        _ => panic!("threads"),
    }
}

fn move_to(
    hub: &mut Hub,
    command: WorkCommandId,
    from: WorkEnvironmentId,
    to: DeskDestination,
    items: Vec<DeskMoveItem>,
) -> Result<DeskMoved, WorkError> {
    match call(
        hub,
        P1,
        DeskCall::Move {
            command,
            space: 3.into(),
            from,
            to,
            items,
        },
    )? {
        DeskReply::Moved(moved) => Ok(*moved),
        _ => panic!("moved"),
    }
}

fn into(id: WorkEnvironmentId) -> DeskDestination {
    DeskDestination::Desk { id }
}

fn holder(hub: &mut Hub, table: &str, id: &str) -> String {
    let conn = hub.profile_conn(P1.into()).unwrap();
    conn.query_row(
        &format!("SELECT environment_id FROM {table} WHERE id=?1"),
        [id],
        |row| row.get(0),
    )
    .unwrap()
}

fn read(hub: &mut Hub, id: WorkEnvironmentId) -> WorkEnvironmentSnapshot {
    snapshot(environment(hub, P1, WorkEnvironmentCall::Read { id }).unwrap())
}

#[test]
fn a_thread_moves_with_its_pages_and_pictures_once_per_request() {
    let (_temp, mut hub) = fixture();
    let a = new_desk(&mut hub, P1, 3);
    let b = new_desk(&mut hub, P1, 3);
    save_search_on(&mut hub, &a, 1, "lisbon flights");
    save_search_on(&mut hub, &a, 2, "lisbon flights in may");
    save_search_on(&mut hub, &a, 3, "garden seeds");
    // A desk is one thread; the person splits the unrelated request off.
    call(
        &mut hub,
        P1,
        DeskCall::Threads {
            desk: a.id,
            action: ThreadAction::Split {
                moment: SearchId(3).to_string(),
            },
        },
    )
    .unwrap();
    let mut opened = page(11, Some(1), "Flights");
    opened.row = Some(PageRow {
        slot: 0,
        entry: "result-0".into(),
    });
    call(
        &mut hub,
        P1,
        DeskCall::PageSave {
            environment: a.id,
            page: opened,
        },
    )
    .unwrap();
    let picture = put(
        &mut hub,
        &a,
        DeskPictureNode::Results {
            search: SearchId(1),
        },
        png(3, 2),
    )
    .unwrap();
    let lisbon = threads(&mut hub, a.id)
        .into_iter()
        .find(|thread| thread.moments.len() == 2)
        .unwrap();
    let command = WorkCommandId::generate();
    let items = vec![DeskMoveItem::Thread { thread: lisbon.id }];
    let moved = move_to(&mut hub, command, a.id, into(b.id), items.clone()).unwrap();
    assert_eq!(moved.to, Some(b.id));
    assert!(!moved.replayed);
    assert_eq!(moved.searches, vec![SearchId(1), SearchId(2)]);
    let landed = threads(&mut hub, b.id);
    assert_eq!(landed.len(), 1);
    assert_eq!(landed[0].id, lisbon.id);
    assert_eq!(landed[0].moments.len(), 2);
    assert_eq!(landed[0].moments[1].pages.len(), 1);
    assert_eq!(threads(&mut hub, a.id).len(), 1);
    assert_eq!(
        holder(
            &mut hub,
            "desk_pages",
            &DeskPageId::from(11u128).to_string()
        ),
        b.id.to_string()
    );
    assert!(picture_path(&hub, P1, b.id, &picture).is_file());
    assert!(!picture_path(&hub, P1, a.id, &picture).exists());

    let again = move_to(&mut hub, command, a.id, into(b.id), items).unwrap();
    assert!(again.replayed);
    assert_eq!(threads(&mut hub, b.id).len(), 1);
    let other = vec![DeskMoveItem::Moment {
        moment: SearchId(3).to_string(),
    }];
    assert_eq!(
        move_to(&mut hub, command, a.id, into(b.id), other).err(),
        Some(WorkError::Conflict)
    );
}

#[test]
fn a_single_moment_moves_to_a_new_desk_and_back() {
    let (_temp, mut hub) = fixture();
    let a = new_desk(&mut hub, P1, 3);
    save_search_on(&mut hub, &a, 1, "rust browser");
    save_search_on(&mut hub, &a, 2, "rust browser memory");
    let moment = vec![DeskMoveItem::Moment {
        moment: SearchId(2).to_string(),
    }];
    let moved = move_to(
        &mut hub,
        WorkCommandId::generate(),
        a.id,
        DeskDestination::New {
            title: "Memory".into(),
        },
        moment.clone(),
    )
    .unwrap();
    let created = moved.to.unwrap();
    assert_eq!(read(&mut hub, created).title, "Memory");
    assert_eq!(threads(&mut hub, created)[0].moments.len(), 1);
    assert_eq!(threads(&mut hub, a.id)[0].moments.len(), 1);
    move_to(
        &mut hub,
        WorkCommandId::generate(),
        created,
        into(a.id),
        moment,
    )
    .unwrap();
    assert!(threads(&mut hub, created).is_empty());
    assert_eq!(
        threads(&mut hub, a.id)
            .iter()
            .map(|t| t.moments.len())
            .sum::<usize>(),
        2
    );
}

#[test]
fn cards_keep_their_place_beside_what_the_desk_holds() {
    let (_temp, mut hub) = fixture();
    let a = new_desk(&mut hub, P1, 3);
    let b = new_desk(&mut hub, P1, 3);
    let link = |n: u8| WorkEnvironmentReference::Link {
        url: format!("https://example.com/{n}"),
        title: format!("Link {n}"),
    };
    let a = add(&mut hub, &a, link(1)).unwrap();
    let b = add(&mut hub, &b, link(2)).unwrap();
    let element = a.elements[0].id;
    move_to(
        &mut hub,
        WorkCommandId::generate(),
        a.id,
        into(b.id),
        vec![DeskMoveItem::Element { element }],
    )
    .unwrap();
    let (a, b) = (read(&mut hub, a.id), read(&mut hub, b.id));
    assert!(a.elements.is_empty());
    assert_eq!(b.elements.len(), 2);
    assert!(b.elements.iter().any(|e| e.id == element));
}

#[test]
fn malformed_unknown_archived_and_running_moves_are_refused() {
    let (_temp, mut hub) = fixture();
    let a = new_desk(&mut hub, P1, 3);
    let b = new_desk(&mut hub, P1, 3);
    let elsewhere = new_desk(&mut hub, P1, 4);
    save_search_on(&mut hub, &a, 1, "lisbon");
    let moment = || {
        vec![DeskMoveItem::Moment {
            moment: SearchId(1).to_string(),
        }]
    };
    let id = WorkCommandId::generate;
    assert_eq!(
        move_to(&mut hub, id(), a.id, into(b.id), vec![]).err(),
        Some(WorkError::Invalid)
    );
    assert_eq!(
        move_to(&mut hub, id(), a.id, into(a.id), moment()).err(),
        Some(WorkError::Invalid)
    );
    let bad = vec![DeskMoveItem::Moment {
        moment: "not a moment".into(),
    }];
    assert_eq!(
        move_to(&mut hub, id(), a.id, into(b.id), bad).err(),
        Some(WorkError::Invalid)
    );
    let twice = [moment(), moment()].concat();
    assert_eq!(
        move_to(&mut hub, id(), a.id, into(b.id), twice).err(),
        Some(WorkError::Invalid)
    );
    let too_many = (1..=65)
        .map(|n| DeskMoveItem::Moment {
            moment: SearchId(n).to_string(),
        })
        .collect();
    assert_eq!(
        move_to(&mut hub, id(), a.id, into(b.id), too_many).err(),
        Some(WorkError::Capacity)
    );
    let unknown = WorkEnvironmentId::generate();
    assert_eq!(
        move_to(&mut hub, id(), a.id, into(unknown), moment()).err(),
        Some(WorkError::NotFound)
    );
    assert_eq!(
        move_to(&mut hub, id(), a.id, into(elsewhere.id), moment()).err(),
        Some(WorkError::NotFound)
    );
    let stranger = vec![DeskMoveItem::Moment {
        moment: SearchId(9).to_string(),
    }];
    assert_eq!(
        move_to(&mut hub, id(), a.id, into(b.id), stranger).err(),
        Some(WorkError::NotFound)
    );
    let thread = vec![DeskMoveItem::Thread {
        thread: ThreadId::generate(),
    }];
    assert_eq!(
        move_to(&mut hub, id(), a.id, into(b.id), thread).err(),
        Some(WorkError::NotFound)
    );

    call(
        &mut hub,
        P1,
        DeskCall::Archive {
            command: id(),
            space: 3.into(),
            id: b.id,
        },
    )
    .unwrap();
    assert_eq!(
        move_to(&mut hub, id(), a.id, into(b.id), moment()).err(),
        Some(WorkError::Conflict)
    );

    let running = running_objective(&mut hub, 70);
    let current = read(&mut hub, a.id);
    let a = add(
        &mut hub,
        &current,
        WorkEnvironmentReference::Objective {
            objective: running.id,
        },
    )
    .unwrap();
    let c = new_desk(&mut hub, P1, 3);
    let element = a
        .elements
        .iter()
        .find(|e| matches!(e.reference, WorkEnvironmentReference::Objective { .. }))
        .unwrap()
        .id;
    assert_eq!(
        move_to(
            &mut hub,
            id(),
            a.id,
            into(c.id),
            vec![DeskMoveItem::Element { element }]
        )
        .err(),
        Some(WorkError::Running)
    );
    assert_eq!(
        holder(&mut hub, "desk_searches", &SearchId(1).to_string()),
        a.id.to_string()
    );
}

#[test]
fn a_full_destination_refuses_the_move() {
    let (_temp, mut hub) = fixture();
    let a = new_desk(&mut hub, P1, 3);
    let b = new_desk(&mut hub, P1, 3);
    save_search_on(&mut hub, &a, 100, "one more");
    for n in 1..=MAX_DESK_SEARCHES as u64 {
        save_search_on(&mut hub, &b, n, &format!("search {n}"));
    }
    let items = vec![DeskMoveItem::Moment {
        moment: SearchId(100).to_string(),
    }];
    assert_eq!(
        move_to(&mut hub, WorkCommandId::generate(), a.id, into(b.id), items).err(),
        Some(WorkError::Capacity)
    );
}

#[test]
fn a_merge_lands_everything_on_the_other_desk_and_archives_the_first() {
    let (_temp, mut hub) = fixture();
    let a = new_desk(&mut hub, P1, 3);
    let b = new_desk(&mut hub, P1, 3);
    save_search_on(&mut hub, &a, 1, "lisbon flights");
    save_search_on(&mut hub, &a, 2, "garden seeds");
    save_search_on(&mut hub, &b, 3, "lisbon hotels");
    let merge = |hub: &mut Hub, command| {
        call(
            hub,
            P1,
            DeskCall::Merge {
                command,
                space: 3.into(),
                from: a.id,
                into: b.id,
            },
        )
    };
    let command = WorkCommandId::generate();
    merge(&mut hub, command).unwrap();
    assert!(threads(&mut hub, a.id).is_empty());
    let on_b: Vec<_> = threads(&mut hub, b.id)
        .into_iter()
        .flat_map(|t| t.moments)
        .map(|m| m.at)
        .collect();
    assert_eq!(on_b.len(), 3);
    let a_now = read(&mut hub, a.id);
    assert_eq!(a_now.lifecycle, WorkLifecycle::Archived);
    assert!(desk_row(&mut hub, P1, a.id));
    assert!(matches!(merge(&mut hub, command), Ok(DeskReply::Moved(m)) if m.replayed));
    assert_eq!(
        merge(&mut hub, WorkCommandId::generate()).err(),
        Some(WorkError::Conflict)
    );
    assert_eq!(
        call(
            &mut hub,
            P1,
            DeskCall::Merge {
                command: WorkCommandId::generate(),
                space: 3.into(),
                from: b.id,
                into: b.id,
            },
        )
        .err(),
        Some(WorkError::Invalid)
    );
}

#[test]
fn a_running_desk_is_never_merged_or_archived() {
    let (_temp, mut hub) = fixture();
    let a = new_desk(&mut hub, P1, 3);
    let b = new_desk(&mut hub, P1, 3);
    let running = running_objective(&mut hub, 71);
    let a = add(
        &mut hub,
        &a,
        WorkEnvironmentReference::Objective {
            objective: running.id,
        },
    )
    .unwrap();
    save_search_on(&mut hub, &a, 1, "kept");
    let archive = |hub: &mut Hub, command, id| {
        call(
            hub,
            P1,
            DeskCall::Archive {
                command,
                space: 3.into(),
                id,
            },
        )
    };
    assert_eq!(
        archive(&mut hub, WorkCommandId::generate(), a.id).err(),
        Some(WorkError::Running)
    );
    assert_eq!(
        call(
            &mut hub,
            P1,
            DeskCall::Merge {
                command: WorkCommandId::generate(),
                space: 3.into(),
                from: a.id,
                into: b.id,
            },
        )
        .err(),
        Some(WorkError::Running)
    );
    assert_eq!(read(&mut hub, a.id).lifecycle, WorkLifecycle::Active);
    assert_eq!(
        holder(&mut hub, "desk_searches", &SearchId(1).to_string()),
        a.id.to_string()
    );

    let command = WorkCommandId::generate();
    archive(&mut hub, command, b.id).unwrap();
    archive(&mut hub, command, b.id).unwrap();
    assert_eq!(read(&mut hub, b.id).lifecycle, WorkLifecycle::Archived);
    assert_eq!(
        archive(
            &mut hub,
            WorkCommandId::generate(),
            WorkEnvironmentId::generate()
        )
        .err(),
        Some(WorkError::NotFound)
    );
    let elsewhere = new_desk(&mut hub, P1, 4);
    assert_eq!(
        archive(&mut hub, WorkCommandId::generate(), elsewhere.id).err(),
        Some(WorkError::NotFound)
    );
}
