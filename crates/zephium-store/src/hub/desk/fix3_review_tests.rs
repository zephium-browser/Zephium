use super::*;
use zephium_core::resources::{
    MediaImport, MediaOrigin, ResourceCall, ResourceCommand, ResourceIntent, ResourceRecord,
    ResourceResponse,
};

fn held_desks(hub: &mut Hub) -> Vec<HeldDesk> {
    let DeskReply::Held { desks, next: None } = call(
        hub,
        P1,
        DeskCall::HeldList {
            after: None,
            limit: 8,
        },
    )
    .unwrap() else {
        panic!("expected one held-desk page");
    };
    desks
}

#[test]
fn a_held_confirmation_cannot_erase_a_search_added_between_recovery_holds() {
    let (_temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 4);
    let remove_space_under_hold = |hub: &mut Hub| {
        hold_desk_inventory(&hub.meta).unwrap();
        hub.save(&sessions(&[(3, P1), (5, P2)])).unwrap();
    };
    remove_space_under_hold(&mut hub);
    let first = held_desks(&mut hub).pop().unwrap();
    assert_eq!(first.reason, HeldDeskReason::MissingSpace);
    hub.save(&sessions(&[(3, P1), (4, P1), (5, P2)])).unwrap();
    assert!(held_desks(&mut hub).is_empty());
    save_search_on(&mut hub, &desk, 1, "new content");
    remove_space_under_hold(&mut hub);
    let result = call(
        &mut hub,
        P1,
        DeskCall::HeldDelete {
            key: first.key,
            expected: first.confirmation,
        },
    );
    let remaining = count(&mut hub, P1, "SELECT count(*) FROM desk_searches");
    assert_eq!((result.err(), remaining), (Some(WorkError::Conflict), 1));
}

#[test]
fn a_missing_space_desk_skipped_for_a_damaged_child_is_personally_resolvable() {
    let (temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 4);
    save_search_on(&mut hub, &desk, 7, "retained");
    sql(
        &mut hub,
        P1,
        "UPDATE desk_searches SET text=CAST(X'FF' AS TEXT)",
        &[],
    );
    hub.save(&sessions(&[(3, P1), (5, P2)])).unwrap();
    drop(hub);
    let mut hub = open(temp.path());
    let cleanup = erased(call(&mut hub, P1, DeskCall::ForgetMissingSpaces));
    assert_eq!(cleanup.held, 1);
    assert!(cleanup.desks.is_empty());
    let expected = read_confirmation(&mut hub, &desk).unwrap();
    assert!(call_with(
        &mut hub,
        P1,
        DeskCall::Delete {
            id: desk.id,
            space: desk.space,
            expected
        },
        false
    )
    .is_err());
    let held = held_desks(&mut hub)
        .into_iter()
        .find(|row| row.id == Some(desk.id));
    assert!(
        held.is_some(),
        "cleanup counted a held desk but recovery cannot find it"
    );
    let held = held.unwrap();
    assert_eq!(
        erased(call(
            &mut hub,
            P1,
            DeskCall::HeldDelete {
                key: held.key,
                expected: held.confirmation
            }
        ))
        .desks,
        vec![desk.id]
    );
}

#[test]
fn a_damaged_selection_does_not_hide_healthy_desks_in_the_space() {
    let (_temp, mut hub) = fixture();
    let healthy = new_desk(&mut hub, P1, 3);
    let other = new_desk(&mut hub, P1, 4);
    sql(
        &mut hub,
        P1,
        "UPDATE work_environment_selection SET environment_id=?1 WHERE space_id=?2",
        &[&other.id.to_string(), &healthy.space.to_string()],
    );
    let list = environment(
        &mut hub,
        P1,
        WorkEnvironmentCall::List {
            space: healthy.space,
            after: None,
            limit: 8,
        },
    );
    assert!(
        matches!(list, Ok(WorkEnvironmentReply::Page { works, selected:None, .. })
        if works.iter().any(|s| s.id == healthy.id)),
        "inconsistent selection hid the healthy desk"
    );
}

#[test]
fn deleting_an_exclusive_work_reconfirms_a_new_memory_source_link() {
    use zephium_core::work::personal::{WorkMemoryKindV1, WorkPersonalRequest};
    let (_temp, mut hub) = fixture();
    let work = objective(&mut hub, P1, 70);
    let desk = desk_with_objective(&mut hub, work.id);
    let expected = read_confirmation(&mut hub, &desk).unwrap();
    hub.work_document(
        P1.into(),
        WorkRequest::Personal(WorkPersonalRequest::Remember {
            id: WorkId::from(99).to_string(),
            text: "Use the weekly report".into(),
            kind: WorkMemoryKindV1::Preference,
            work: Some(work.id),
            execution: None,
            now_ms: 1,
        }),
    )
    .unwrap();
    assert_eq!(
        count(&mut hub, P1, "SELECT count(work) FROM work_memories"),
        1
    );
    let stale = delete_confirmed(&mut hub, &desk, expected);
    let remaining = count(&mut hub, P1, "SELECT count(work) FROM work_memories");
    assert_eq!((stale.err(), remaining), (Some(WorkError::Conflict), 1));
}

fn fetched_import(request: &str) -> MediaImport {
    MediaImport {
        request_id: request.into(),
        name: "sample.png".into(),
        origin: MediaOrigin::Fetched {
            url: "https://example.com/sample.png".into(),
            observed_at: "2026-11-23".into(),
        },
        bytes: png(3, 2).into(),
    }
}

fn imported(hub: &mut Hub) -> ResourceRecord {
    let ResourceResponse::Applied { record, .. } =
        hub.import_media(P1.into(), fetched_import("first-picture-import"))
    else {
        panic!("expected fetched fixture")
    };
    record
}

#[test]
fn a_shared_resource_outside_confirmation_survives_deferred_cleanup() {
    let (temp, mut hub) = fixture();
    let record = imported(&mut hub);
    let desk = new_desk(&mut hub, P1, 3);
    let desk = add(
        &mut hub,
        &desk,
        WorkEnvironmentReference::Resource {
            resource: ResourceId::parse(&record.id).unwrap(),
        },
    )
    .unwrap();
    let bad = ResourceId::generate().to_string();
    sql(&mut hub, P1, "INSERT INTO user_resources(id,kind,revision,title,pinned,trashed,created_at,updated_at,body,search_text)
        VALUES (?1,'object',1,'pending',0,0,1,1,'{','')", &[&bad]);
    let other = new_desk(&mut hub, P1, 4);
    let other = add(
        &mut hub,
        &other,
        WorkEnvironmentReference::Resource {
            resource: ResourceId::parse(&record.id).unwrap(),
        },
    )
    .unwrap();
    let expected = read_confirmation(&mut hub, &desk).unwrap();
    change(
        &mut hub,
        &other,
        WorkEnvironmentEdit::Remove {
            element: other.elements[0].id,
        },
    )
    .unwrap();
    let outcome = delete_confirmed(&mut hub, &desk, expected);
    if matches!(outcome, Err(WorkError::Conflict)) {
        return;
    }
    assert_eq!(erased(outcome).desks, vec![desk.id]);
    sql(
        &mut hub,
        P1,
        "DELETE FROM user_resources WHERE id=?1",
        &[&bad],
    );
    drop(hub);
    let mut hub = open(temp.path());
    assert!(
        matches!(
            hub.resource_call(P1.into(), ResourceCall::Get { id: record.id }),
            ResourceResponse::Record { .. }
        ),
        "deferred cleanup erased a resource that was shared when confirmed"
    );
}

#[test]
fn resolving_the_only_uncertain_desk_rechecks_exclusive_fetched_ownership() {
    let (temp, mut hub) = fixture();
    let record = imported(&mut hub);
    let desk = new_desk(&mut hub, P1, 3);
    let desk = add(
        &mut hub,
        &desk,
        WorkEnvironmentReference::Resource {
            resource: ResourceId::parse(&record.id).unwrap(),
        },
    )
    .unwrap();
    let other = new_desk(&mut hub, P1, 4);
    sql(
        &mut hub,
        P1,
        "UPDATE work_environments SET space_id=?1 WHERE id=?2",
        &[&desk.space.to_string(), &other.id.to_string()],
    );
    drop(hub);
    let mut hub = open(temp.path());
    let held = held_desks(&mut hub).pop().unwrap();
    assert_eq!(held.reason, HeldDeskReason::OwnershipConflict);
    assert_eq!(erased(delete_current(&mut hub, &desk)).desks, vec![desk.id]);
    assert!(matches!(
        call(
            &mut hub,
            P1,
            DeskCall::HeldMove {
                key: held.key,
                expected: held.confirmation,
                space: other.space
            }
        ),
        Ok(DeskReply::Saved)
    ));
    assert!(held_desks(&mut hub).is_empty());
    drop(hub);
    let mut hub = open(temp.path());
    for _ in 0..3 {
        call(
            &mut hub,
            P1,
            DeskCall::OwnerOf {
                objective: WorkId::from(70),
            },
        )
        .unwrap();
    }
    assert_eq!(count(&mut hub,P1,"SELECT count(*) FROM user_resources WHERE kind='media'"), 0,
        "the verified inventory has no owner, but the only journal check waits for a new owner or external deletion");
}

#[test]
fn a_full_live_ledger_of_opaque_fetch_aliases_allows_a_fresh_managed_import() {
    let (temp, mut hub) = fixture();
    let record = imported(&mut hub);
    // Every alias hashes the exact create command it would have received on import.
    let tx = hub.profile_conn(P1.into()).unwrap().transaction().unwrap();
    {
        let mut insert = tx.prepare("INSERT INTO user_resource_receipts(request_id,digest,resource_id,retained,revision) VALUES (?1,?2,?3,1,1)").unwrap();
        let mut command = ResourceCommand {
            version: 1,
            request_id: String::new(),
            intent: ResourceIntent::Create {
                draft: record.draft,
            },
        };
        for i in 1..100_000 {
            command.request_id = format!("previous-fetch-alias-{i}");
            let digest = Sha256::digest(serde_json::to_vec(&command).unwrap());
            insert
                .execute(params![command.request_id, &digest[..], record.id])
                .unwrap();
        }
    }
    tx.commit().unwrap();
    drop(hub);
    let mut hub = open(temp.path());
    let fresh = hub.issue_fetched_request(P1.into()).unwrap();
    assert_eq!(
        count(&mut hub, P1, "SELECT count(*) FROM user_resource_receipts"),
        100_000
    );
    let result = hub.import_media(P1.into(), fetched_import(&fresh));
    assert!(
        matches!(result, ResourceResponse::Applied { .. }),
        "a fresh store-issued import cannot rotate any of the retained aliases"
    );
}

#[test]
fn opening_the_previous_development_v44_preserves_its_registered_desk() {
    let (temp, mut conn) = registered_v41();
    let steps = crate::migrations::PROFILE;
    crate::migrations::apply(
        &mut conn,
        &steps[..steps.partition_point(|step| step.version < 44)],
    )
    .unwrap();
    let desk = WorkEnvironmentSnapshot::create(7.into(), P1.into(), 3.into(), "Earlier v44".into())
        .unwrap();
    legacy(&conn, &desk);
    let (common, _) = include_str!("../../desk_schema_v3.sql")
        .split_once("ALTER TABLE work_environments ADD COLUMN incarnation")
        .unwrap();
    let tx = conn.transaction().unwrap();
    tx.execute_batch(common).unwrap();
    tx.execute_batch("CREATE TRIGGER desk_objective_changed AFTER UPDATE OF objective_revision,objective ON works
WHEN NEW.objective_revision!=OLD.objective_revision OR NEW.objective!=OLD.objective
BEGIN
    SELECT CASE WHEN EXISTS(
        SELECT 1 FROM work_environment_refs r JOIN work_environments e ON e.id=r.environment_id
        WHERE r.kind='objective' AND r.target=NEW.id AND e.content_writes>=9223372036854775807-e.revision
    ) THEN RAISE(ABORT,'Desk confirmation capacity') END;
    UPDATE work_environments SET content_writes=content_writes+1
    WHERE id IN (SELECT environment_id FROM work_environment_refs WHERE kind='objective' AND target=NEW.id);
END;").unwrap();
    tx.execute_batch(DESK_PAYLOAD_GROWTH).unwrap();
    tx.execute_batch(
        "UPDATE work_environments SET confirmation_gen=created_gen; PRAGMA user_version=44;",
    )
    .unwrap();
    tx.commit().unwrap();
    let bytes = |conn: &Connection| {
        conn.query_row(
            "SELECT CAST(body AS BLOB) FROM work_environments",
            [],
            |row| row.get::<_, Vec<u8>>(0),
        )
        .unwrap()
    };
    let before = bytes(&conn);
    drop(conn);
    let mut hub = open(temp.path());
    let degraded = hub.degraded_profile_ids().contains(&P1.into());
    let accessible = environment(&mut hub, P1, WorkEnvironmentCall::Read { id: desk.id }).is_ok();
    assert_eq!(accessible, !degraded);
    eprintln!("previous v44 registered profile: degraded={degraded}, accessible={accessible}");
    drop(hub);
    let path = temp
        .path()
        .join(format!("profile-{}.sqlite", ProfileId::from(P1)));
    let preserved =
        Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    assert_eq!(bytes(&preserved), before);
}

#[test]
fn picture_list_distinguishes_a_damaged_row_from_an_empty_desk() {
    let (_temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    pictured(&mut hub, &desk, 7);
    sql(
        &mut hub,
        P1,
        "UPDATE desk_pictures SET node='{}' WHERE environment_id=?1",
        &[&desk.id.to_string()],
    );
    let DeskReply::Desk(record) = call(&mut hub, P1, DeskCall::Read { id: desk.id }).unwrap()
    else {
        panic!("expected desk")
    };
    assert_eq!(record.unreadable, 1);
    let result = call(
        &mut hub,
        P1,
        DeskCall::PictureList {
            environment: desk.id,
        },
    )
    .unwrap();
    assert!(
        !matches!(result, DeskReply::Pictures(items) if items.is_empty()),
        "standalone picture list discarded the held count"
    );
}

#[test]
fn restoring_the_same_v43_desk_after_erasure_requires_a_new_confirmation() {
    let (temp, mut conn) = registered_v41();
    let desk = WorkEnvironmentSnapshot::create(7.into(), P1.into(), 3.into(), "Stored desk".into())
        .unwrap();
    legacy(&conn, &desk);
    let steps = crate::migrations::PROFILE;
    crate::migrations::apply(
        &mut conn,
        &steps[..steps.partition_point(|step| step.version <= 43)],
    )
    .unwrap();
    let backup = temp.path().join("desk-backup.sqlite");
    conn.execute("VACUUM INTO ?1", [backup.to_str().unwrap()])
        .unwrap();
    drop(conn);

    let mut hub = open(temp.path());
    let first = read_confirmation(&mut hub, &desk).unwrap();
    assert_eq!(
        erased(delete_confirmed(&mut hub, &desk, first)).desks,
        vec![desk.id]
    );
    drop(hub);
    let profile_file = temp
        .path()
        .join(format!("profile-{}.sqlite", ProfileId::from(P1)));
    std::fs::copy(backup, profile_file).unwrap();
    let mut hub = open(temp.path());
    assert!(desk_row(&mut hub, P1, desk.id));
    let stale = delete_confirmed(&mut hub, &desk, first);
    assert_eq!(
        (stale.err(), desk_row(&mut hub, P1, desk.id)),
        (Some(WorkError::Conflict), true)
    );
}

#[path = "fix5_rule_tests.rs"]
mod fix5_rule_tests;
