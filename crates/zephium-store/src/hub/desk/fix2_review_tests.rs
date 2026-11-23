use super::*;
use zephium_core::resources::{MediaImport, MediaOrigin, ResourceResponse};

fn confirmation(hub: &mut Hub, desk: &WorkEnvironmentSnapshot) -> WorkRevision {
    let DeskReply::Desk(record) = call(hub, P1, DeskCall::Read { id: desk.id }).unwrap() else {
        panic!("expected a readable desk")
    };
    record.revision
}

fn profile_at_43(path: &Path) -> Connection {
    let mut conn = Connection::open(path).unwrap();
    let steps = crate::migrations::PROFILE;
    crate::migrations::apply(
        &mut conn,
        &steps[..steps.partition_point(|step| step.version <= 43)],
    )
    .unwrap();
    conn
}

fn legacy_snapshot() -> WorkEnvironmentSnapshot {
    WorkEnvironmentSnapshot::create(7.into(), P1.into(), 3.into(), "Desk".into()).unwrap()
}

#[test]
fn a_saturated_v43_ledger_requires_generation_proof_on_first_open() {
    let temp = tempfile::tempdir().unwrap();
    let mut conn = profile_at_43(&temp.path().join("profile.sqlite"));
    let receipts: Vec<_> = (0..MAX_ERASED_REQUESTS)
        .map(|i| (format!("previous-import-{i}"), "00".repeat(32)))
        .collect();
    conn.execute(
        "INSERT INTO settings VALUES (?1,?2)",
        params![
            ERASED_REQUESTS_KEY,
            serde_json::to_string(&receipts).unwrap()
        ],
    )
    .unwrap();
    crate::migrations::apply(&mut conn, crate::migrations::PROFILE).unwrap();
    assert!(matches!(
        erased_request(&conn, "unproven-import"),
        Err(_) | Ok(Some(ErasedRequest::Retired))
    ));
}

#[test]
fn a_new_plan_on_the_last_desk_requires_new_confirmation() {
    let (_temp, mut hub) = fixture();
    let work = objective(&mut hub, P1, 70);
    let desk = desk_with_objective(&mut hub, work.id);
    let before = confirmation(&mut hub, &desk);
    let revised = edit_work(&mut hub, &work, WorkEdit::ReplaceDraft { draft: draft() }).unwrap();
    assert!(revised.plan.is_some());
    assert_ne!(before, confirmation(&mut hub, &desk));
}

fn fetched_resource(hub: &mut Hub) -> ResourceId {
    let import = MediaImport {
        request_id: "shared-desk-import".into(),
        name: "fixture.png".into(),
        origin: MediaOrigin::Fetched {
            url: "https://example.com/fixture.png".into(),
            observed_at: "2026-11-23".into(),
        },
        bytes: png(3, 2).into(),
    };
    let ResourceResponse::Applied { record, .. } = hub.import_media(P1.into(), import) else {
        panic!("expected fetched fixture")
    };
    ResourceId::parse(&record.id).unwrap()
}

#[test]
fn becoming_the_last_holder_of_fetched_media_requires_new_confirmation() {
    let (_temp, mut hub) = fixture();
    let media = WorkEnvironmentReference::Resource {
        resource: fetched_resource(&mut hub),
    };
    let left = new_desk(&mut hub, P1, 3);
    let left = add(&mut hub, &left, media.clone()).unwrap();
    let right = new_desk(&mut hub, P1, 4);
    let right = add(&mut hub, &right, media).unwrap();
    let before = confirmation(&mut hub, &left);
    change(
        &mut hub,
        &right,
        WorkEnvironmentEdit::Remove {
            element: right.elements[0].id,
        },
    )
    .unwrap();
    assert_ne!(before, confirmation(&mut hub, &left));
}

#[test]
fn confirmed_content_from_two_normally_stamped_incarnations_has_distinct_tokens() {
    let (_temp, mut hub) = fixture();
    let first = new_desk(&mut hub, P1, 3);
    let first = change(
        &mut hub,
        &first,
        WorkEnvironmentEdit::Rename {
            title: "Old name".into(),
        },
    )
    .unwrap();
    let before = confirmation(&mut hub, &first);
    erased(delete_current(&mut hub, &first));
    hub.save(&sessions(&[(3, P1), (4, P1), (5, P2)])).unwrap();
    let generation = hub.desk_generation;
    let conn = hub.profile_conn(P1.into()).unwrap();
    let tx = conn.transaction().unwrap();
    let mut replacement = first.clone();
    replacement.title = "Different name".into();
    legacy(&tx, &replacement);
    tx.execute(
        "UPDATE work_environments SET created_ms=?1 WHERE id=?2",
        params![now_ms().unwrap(), first.id.to_string()],
    )
    .unwrap();
    stamp_created(&tx, first.id, generation).unwrap();
    tx.commit().unwrap();
    assert_ne!(before, confirmation(&mut hub, &replacement));
}

#[test]
fn one_unreadable_search_does_not_block_saving_its_healthy_neighbor() {
    let (_temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    save_search_on(&mut hub, &desk, 1, "healthy");
    save_search_on(&mut hub, &desk, 2, "held");
    sql(
        &mut hub,
        P1,
        "UPDATE desk_searches SET text=CAST(X'FF' AS TEXT) WHERE id=?1",
        &[&SearchId(2).to_string()],
    );
    let update = call(
        &mut hub,
        P1,
        DeskCall::SearchSave {
            environment: desk.id,
            search: search(1, "updated"),
        },
    );
    assert!(
        matches!(update, Ok(DeskReply::Saved)),
        "healthy write disposition {:?}",
        update.err()
    );
    let DeskReply::Desk(record) = call(&mut hub, P1, DeskCall::Read { id: desk.id }).unwrap()
    else {
        panic!("desk")
    };
    assert_eq!(record.unreadable, 1);
    assert!(record
        .searches
        .iter()
        .any(|search| search.text == "updated"));
}

#[test]
fn admitting_a_search_on_a_quarantined_desk_leaves_an_explicit_erasure_path() {
    let (_temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    sql(
        &mut hub,
        P1,
        "UPDATE work_environments SET body=CAST(X'FF' AS TEXT),indexed=0 WHERE id=?1",
        &[&desk.id.to_string()],
    );
    let saved = call(
        &mut hub,
        P1,
        DeskCall::SearchSave {
            environment: desk.id,
            search: search(1, "new"),
        },
    );
    if matches!(saved, Ok(DeskReply::Saved)) {
        assert!(
            delete_current(&mut hub, &desk).is_ok(),
            "store accepted new content but cannot erase it by confirmation"
        );
    } else {
        assert!(saved.is_err());
    }
}

#[test]
fn missing_space_inventory_is_current_across_two_open_stores() {
    let (temp, mut seed) = fixture();
    let desk = new_desk(&mut seed, P1, 4);
    save_search_on(&mut seed, &desk, 1, "retained");
    seed.save(&sessions(&[(3, P1), (5, P2)])).unwrap();
    drop(seed);
    let mut earlier = open(temp.path());
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "hub::work_document::desk_store::tests::adversarial_tests::fix2_review_tests::restore_space_in_child", "--ignored"])
        .env("ZEPHIUM_R3_FIXTURE", temp.path())
        .output().unwrap();
    assert!(
        child.status.success(),
        "child did not observe the expected lock refusal"
    );
    assert!(desk_row(&mut earlier, P1, desk.id));
}

#[test]
#[ignore = "runs in the temporary directory supplied by the two-process inventory test"]
fn restore_space_in_child() {
    let path = std::env::var_os("ZEPHIUM_R3_FIXTURE").unwrap();
    assert!(matches!(
        Hub::open(std::path::PathBuf::from(path)),
        Err(crate::StoreOpenError::AlreadyOpen)
    ));
}

#[test]
fn a_corrected_wall_clock_allows_old_missing_desks_to_drain() {
    let (temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 4);
    save_search_on(&mut hub, &desk, 1, "old");
    let ahead = now_ms().unwrap() + 365 * 24 * 60 * 60 * 1000;
    sql(
        &mut hub,
        P1,
        "UPDATE work_environments SET created_ms=?1 WHERE id=?2",
        &[&ahead, &desk.id.to_string()],
    );
    hub.save(&sessions(&[(3, P1), (5, P2)])).unwrap();
    drop(hub);
    for _ in 0..2 {
        let mut reopened = open(temp.path());
        call(&mut reopened, P1, DeskCall::ForgetMissingSpaces).unwrap();
    }
    assert!(!desk_row(&mut open(temp.path()), P1, desk.id));
}

#[test]
fn v44_derives_payload_usage_from_retained_rows() {
    let temp = tempfile::tempdir().unwrap();
    let mut conn = profile_at_43(&temp.path().join("profile.sqlite"));
    let desk = legacy_snapshot();
    legacy(&conn, &desk);
    conn.execute("INSERT INTO desk_searches VALUES ('0000000000000001',?1,'one','other','google',1,'{\"v\":1}')",[desk.id.to_string()]).unwrap();
    conn.execute("UPDATE desk_payload_usage SET bytes=0", [])
        .unwrap();
    crate::migrations::apply(&mut conn, crate::migrations::PROFILE).unwrap();
    let (usage, actual): (i64, i64) = conn
        .query_row(
            "SELECT bytes, (SELECT sum(length(CAST(text AS BLOB)) + length(CAST(body AS BLOB)))
                        FROM desk_searches) FROM desk_payload_usage",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(usage, actual);
}

#[test]
fn v44_rechecks_the_index_against_the_desk_it_marks_verified() {
    let temp = tempfile::tempdir().unwrap();
    let mut conn = profile_at_43(&temp.path().join("profile.sqlite"));
    let mut desk = legacy_snapshot();
    let work = WorkId::from(70);
    legacy_work(&conn, work, 1);
    desk.elements.push(WorkEnvironmentElement {
        id: WorkElementId::generate(),
        reference: WorkEnvironmentReference::Objective { objective: work },
        area: None,
    });
    legacy(&conn, &desk);
    crate::migrations::apply(&mut conn, crate::migrations::PROFILE).unwrap();
    let verified_without_owner: bool = conn
        .query_row(
            "SELECT indexed AND NOT EXISTS(
            SELECT 1 FROM work_environment_refs
            WHERE environment_id=?1 AND kind='objective' AND target=?2)
         FROM work_environments WHERE id=?1",
            params![desk.id.to_string(), work.to_string()],
            |row| row.get(0),
        )
        .unwrap();
    assert!(!verified_without_owner);
}

#[test]
fn a_verified_v44_desk_matches_the_owning_profile_file() {
    let (temp, hub) = fixture();
    drop(hub);
    let path = temp
        .path()
        .join(format!("profile-{}.sqlite", ProfileId::from(P1)));
    assert!(!path.exists());
    let conn = profile_at_43(&path);
    let mut desk = legacy_snapshot();
    desk.profile = P2.into();
    legacy(&conn, &desk);
    drop(conn);
    let mut hub = open(temp.path());
    let conn = hub.profile_conn(P1.into()).unwrap();
    let indexed: bool = conn
        .query_row(
            "SELECT indexed FROM work_environments WHERE id=?1",
            [desk.id.to_string()],
            |r| r.get(0),
        )
        .unwrap();
    assert!(!indexed);
}

#[test]
fn a_v44_row_with_an_unreadable_persisted_view_is_held() {
    let temp = tempfile::tempdir().unwrap();
    let mut conn = profile_at_43(&temp.path().join("profile.sqlite"));
    let desk = legacy_snapshot();
    legacy(&conn, &desk);
    conn.execute("UPDATE work_environments SET view=CAST(X'FF' AS TEXT)", [])
        .unwrap();
    crate::migrations::apply(&mut conn, crate::migrations::PROFILE).unwrap();
    let (indexed, bytes): (bool, String) = conn
        .query_row("SELECT indexed,hex(view) FROM work_environments", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    assert_eq!((indexed, bytes), (false, "FF".into()));
}

#[cfg(feature = "work-execution")]
#[test]
fn removing_the_last_saved_picture_reference_releases_the_pixels() {
    use zephium_core::resources::{ResourceCall, ResourceCommand, ResourceContent, ResourceIntent};
    with_preserved_picture_using(delete_current, |hub, work, id, _| {
        let ResourceResponse::Record { mut record } =
            hub.resource_call(work.profile, ResourceCall::Get { id: id.into() })
        else {
            panic!("saved object")
        };
        let ResourceContent::Object { object } = &mut record.draft.content else {
            panic!("object")
        };
        let artifact::WorkArtifactDataV1::Picks { items, .. } = &mut object.data else {
            panic!("picks")
        };
        assert!(items[0].record_media.take().is_some());
        object.provenance = None;
        let replaced = hub.resource_call(
            work.profile,
            ResourceCall::Mutate {
                command: Box::new(ResourceCommand {
                    version: 1,
                    request_id: "remove-saved-picture".into(),
                    intent: ResourceIntent::Replace {
                        id: id.into(),
                        expected_revision: record.revision,
                        draft: record.draft,
                    },
                }),
            },
        );
        assert!(
            matches!(replaced, ResourceResponse::Applied { .. }),
            "expected the edited object to be saved"
        );
        let directory = root(hub);
        drop(std::mem::replace(hub, Hub::in_memory().unwrap()));
        let mut reopened = open(&directory);
        for _ in 0..3 {
            call(&mut reopened, P1, DeskCall::OwnerOf { objective: work.id }).unwrap();
        }
        assert_eq!(protected_picture_count(&reopened, work), 0);
    });
}

#[test]
fn a_search_with_unreadable_text_leaves_other_desks_listable() {
    let (_temp, mut hub) = fixture();
    let held = new_desk(&mut hub, P1, 3);
    let healthy = new_desk(&mut hub, P1, 3);
    save_search_on(&mut hub, &held, 1, "held");
    sql(
        &mut hub,
        P1,
        "UPDATE desk_searches SET text=CAST(X'FF' AS TEXT) WHERE id=?1",
        &[&SearchId(1).to_string()],
    );
    let page = environment(
        &mut hub,
        P1,
        WorkEnvironmentCall::List {
            space: healthy.space,
            after: None,
            limit: 10,
        },
    );
    assert!(
        matches!(page, Ok(WorkEnvironmentReply::Page { works,.. }) if works.iter().any(|desk| desk.id==healthy.id))
    );
}

#[test]
fn new_desks_observe_a_concurrent_store_open_generation() {
    let (temp, mut writer) = fixture();
    assert!(matches!(
        Hub::open(temp.path().into()),
        Err(crate::StoreOpenError::AlreadyOpen)
    ));
    let desk = new_desk(&mut writer, P1, 4);
    let stamped: i64 = writer
        .profile_conn(P1.into())
        .unwrap()
        .query_row(
            "SELECT created_gen FROM work_environments WHERE id=?1",
            [desk.id.to_string()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(stamped, writer.desk_generation.unwrap());
    assert!(desk_row(&mut writer, P1, desk.id));
}

#[test]
fn work_deleted_directly_still_requires_incarnation_evidence_on_reuse() {
    let (_temp, mut hub) = fixture();
    let work = objective(&mut hub, P1, 70);
    hub.work_document(
        work.profile,
        WorkRequest::Delete {
            id: work.id,
            expected: work.revision,
        },
    )
    .unwrap();
    let replacement = objective(&mut hub, P1, 70);
    let conn = hub.profile_conn(work.profile).unwrap();
    assert!(
        requires_frame_custody(conn, replacement.id, &erased_work_filter(conn).unwrap()).unwrap()
    );
}

#[test]
fn uncertain_related_resource_leaves_a_recheckable_media_obligation() {
    let (temp, mut hub) = fixture();
    let resource = fetched_resource(&mut hub);
    let desk = new_desk(&mut hub, P1, 3);
    let desk = add(
        &mut hub,
        &desk,
        WorkEnvironmentReference::Resource { resource },
    )
    .unwrap();
    let held = ResourceId::generate().to_string();
    sql(&mut hub, P1,
        "INSERT INTO user_resources(id,kind,revision,title,pinned,trashed,created_at,updated_at,body,search_text)
         VALUES (?1,'object',1,'held',0,0,1,1,'{','')",
        &[&held]);
    erased(delete_current(&mut hub, &desk));
    assert_eq!(
        count(
            &mut hub,
            P1,
            "SELECT count(*) FROM user_resources WHERE kind='media'"
        ),
        1
    );
    sql(
        &mut hub,
        P1,
        "DELETE FROM user_resources WHERE id=?1",
        &[&held],
    );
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
    let conn = hub.profile_conn(P1.into()).unwrap();
    let pending: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM desk_erasure WHERE environment_id=?1)",
            [desk.id.to_string()],
            |r| r.get(0),
        )
        .unwrap();
    let retained: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM user_resources WHERE id=?1)",
            [resource.to_string()],
            |r| r.get(0),
        )
        .unwrap();
    assert!(
        !retained || pending,
        "retained unowned media has no journal entry"
    );
}

#[test]
fn a_legacy_png_without_a_sidecar_does_not_settle_frame_cleanup() {
    let (_temp, mut hub) = fixture();
    let work = objective(&mut hub, P1, 70);
    let desk = desk_with_objective(&mut hub, work.id);
    let record = frame(work.id, 1);
    let dir = root(&hub).join("work-frames");
    let store = crate::WorkFrameStore::new(dir.clone());
    store.put(work.profile, &record, &png(3, 2)).unwrap();
    std::fs::remove_file(
        dir.join(work.profile.to_string())
            .join(format!("{}-{}.json", record.attempt, record.step)),
    )
    .unwrap();
    let finished = erased(delete_current(&mut hub, &desk));
    assert!(
        finished.files_pending
            || store
                .read(work.profile, record.attempt, record.step)
                .is_none()
    );
}

#[test]
fn discovering_a_repair_holds_inventory_before_the_next_session_save() {
    let (temp, first) = fixture();
    let mut damaged = sessions(&[(3, P1), (4, P1), (5, P2)]);
    damaged.spaces[1].profile = 99.into();
    first
        .meta
        .execute(
            "UPDATE session_snapshot SET data=?1",
            [serde_json::to_string(&damaged).unwrap()],
        )
        .unwrap();
    assert!(matches!(
        Hub::open(temp.path().into()),
        Err(crate::StoreOpenError::AlreadyOpen)
    ));
    drop(first);
    let repaired = open(temp.path());
    assert!(repaired.pending_session_backup.is_some());
    assert!(
        desk_inventory_held(&repaired.meta).unwrap(),
        "the detecting store has not persisted the recovery hold"
    );
}

#[test]
fn changing_content_during_a_tab_rebind_advances_the_destination_confirmation() {
    let (_temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    let mut saved = page(8, None, "Original");
    saved.tab = Some(1.into());
    call(
        &mut hub,
        P1,
        DeskCall::PageSave {
            environment: desk.id,
            page: saved.clone(),
        },
    )
    .unwrap();
    let before = confirmation(&mut hub, &desk);
    saved.tab = Some(2.into());
    saved.title = "Revised".into();
    saved.url = "https://example.com/revised".into();
    call(
        &mut hub,
        P1,
        DeskCall::PageSave {
            environment: desk.id,
            page: saved,
        },
    )
    .unwrap();
    assert_ne!(before, confirmation(&mut hub, &desk));
}

#[test]
fn an_interruption_in_v44_on_the_v42_upgrade_restarts_from_v43() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profile.sqlite");
    let steps = crate::migrations::PROFILE;
    let mut conn = Connection::open(&path).unwrap();
    crate::migrations::apply(
        &mut conn,
        &steps[..steps.partition_point(|m| m.version <= 42)],
    )
    .unwrap();
    let desk = legacy_snapshot();
    legacy(&conn, &desk);
    conn.execute_batch(
        "CREATE TEMP TRIGGER pause_v44 BEFORE UPDATE OF confirmation_gen ON work_environments
        BEGIN SELECT RAISE(ABORT,'fixture stop'); END;",
    )
    .unwrap();
    assert!(crate::migrations::apply(&mut conn, steps).is_err());
    assert_eq!(
        crate::migrations::validate_current(&conn, steps).unwrap(),
        43
    );
    drop(conn);
    for _ in 0..2 {
        let mut conn = Connection::open(&path).unwrap();
        crate::migrations::apply(&mut conn, steps).unwrap();
        assert_eq!(
            crate::migrations::validate_current(&conn, steps).unwrap(),
            44
        );
        let (id, body): (String, String) = conn
            .query_row("SELECT id,body FROM work_environments", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!(id, desk.id.to_string());
        assert!(body == serde_json::to_string(&desk).unwrap());
    }
}

#[test]
fn an_acknowledged_fetched_import_has_readable_pixels_after_blob_loss() {
    let (_temp, mut hub) = fixture();
    let profile = P1.into();
    let pixels = png(3, 2);
    let import = MediaImport {
        request_id: "original-picture-import".into(),
        name: "image.png".into(),
        origin: MediaOrigin::Fetched {
            url: "https://example.com/fixture.png".into(),
            observed_at: "2026-11-23".into(),
        },
        bytes: pixels.clone().into(),
    };
    let ResourceResponse::Applied { record, .. } = hub.import_media(profile, import.clone()) else {
        panic!("first import")
    };
    let digest = format!("{:x}", Sha256::digest(&pixels));
    let files = hub.media.as_ref().unwrap().clone();
    assert!(files.read(profile, &digest, pixels.len()).as_deref() == Some(pixels.as_slice()));
    std::fs::remove_file(files.blob_path(profile, &digest).unwrap()).unwrap();
    let retry = MediaImport {
        request_id: "renewed-picture-import".into(),
        ..import
    };
    if let ResourceResponse::Applied { record: next, .. } = hub.import_media(profile, retry) {
        assert_eq!(record.id, next.id);
        assert!(
            files.read(profile, &digest, pixels.len()).as_deref() == Some(pixels.as_slice()),
            "applied import has no readable matching blob"
        );
    }
}

#[test]
fn a_find_query_over_the_term_limit_cannot_return_a_partial_match() {
    let (_temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    let terms = (0..MAX_DESK_FIND_TERMS)
        .map(|i| format!("term{i}"))
        .collect::<Vec<_>>()
        .join(" ");
    save_search_on(&mut hub, &desk, 1, &terms);
    let result = call(
        &mut hub,
        P1,
        DeskCall::Find {
            space: desk.space,
            query: format!("{terms} absent"),
            limit: 1,
        },
    );
    match result {
        Ok(DeskReply::Found(found)) => assert!(found.is_empty()),
        Err(WorkError::Capacity | WorkError::Invalid) => {}
        _ => panic!("expected a term limit refusal or full query results"),
    }
}
