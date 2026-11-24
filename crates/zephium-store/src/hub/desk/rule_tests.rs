use super::*;
use zephium_core::resources::{MediaImport, MediaOrigin, ResourceResponse};

fn listed(
    hub: &mut Hub,
    profile: u128,
    after: Option<i64>,
    limit: u16,
) -> (Vec<HeldDesk>, Option<i64>) {
    match call(hub, profile, DeskCall::HeldList { after, limit }).unwrap() {
        DeskReply::Held { desks, next } => (desks, next),
        _ => panic!("held desk page"),
    }
}

fn confirmation(hub: &mut Hub, desk: &WorkEnvironmentSnapshot) -> WorkRevision {
    match call(hub, profile_number(desk), DeskCall::Read { id: desk.id }).unwrap() {
        DeskReply::Desk(record) => record.revision,
        _ => panic!("desk record"),
    }
}

#[test]
fn refusal_preserves_generation_and_the_store_reopens_after_release() {
    let (temp, hub) = fixture();
    let generation = hub.desk_generation;
    let alias = temp.path().join(".");
    assert!(matches!(
        Hub::open(alias),
        Err(crate::StoreOpenError::AlreadyOpen)
    ));
    assert_eq!(session_generation(&hub.meta), generation);
    drop(hub);
    assert!(open(temp.path()).desk_generation > generation);
}

#[test]
fn automatic_missing_space_selection_compares_both_generations() {
    let (temp, mut hub) = fixture();
    let older = new_desk(&mut hub, P1, 4);
    let later = new_desk(&mut hub, P1, 6);
    hub.save(&sessions(&[(3, P1), (5, P2)])).unwrap();
    sql(&mut hub, P1, "UPDATE work_environments SET created_gen=(SELECT max(created_gen)+1 FROM work_environments),created_ms=1 WHERE id=?1",
        &[&later.id.to_string()]);
    sql(
        &mut hub,
        P1,
        "UPDATE work_environments SET created_ms=?1 WHERE id=?2",
        &[&i64::MAX, &older.id.to_string()],
    );
    assert!(erased(call(&mut hub, P1, DeskCall::ForgetMissingSpaces))
        .desks
        .is_empty());
    drop(hub);
    let mut hub = open(temp.path());
    assert_eq!(
        erased(call(&mut hub, P1, DeskCall::ForgetMissingSpaces)).desks,
        vec![older.id]
    );
    assert!(desk_row(&mut hub, P1, later.id));
}

#[test]
fn content_mutations_and_presentation_changes_use_the_same_confirmation_projection() {
    let (_temp, mut hub) = fixture();
    let original = new_desk(&mut hub, P1, 3);
    let first = confirmation(&mut hub, &original);
    let renamed = change(
        &mut hub,
        &original,
        WorkEnvironmentEdit::Rename {
            title: "Changed".into(),
        },
    )
    .unwrap();
    let renamed_token = confirmation(&mut hub, &renamed);
    assert_ne!(first, renamed_token);

    let file = pictured(&mut hub, &renamed, 9);
    let pictured_token = confirmation(&mut hub, &renamed);
    assert_ne!(pictured_token, renamed_token);
    assert!(file.exists());

    let saved_page = page(1, Some(9), "A page");
    call(
        &mut hub,
        P1,
        DeskCall::PageSave {
            environment: renamed.id,
            page: saved_page.clone(),
        },
    )
    .unwrap();
    let page_token = confirmation(&mut hub, &renamed);
    assert_ne!(page_token, pictured_token);
    call(
        &mut hub,
        P1,
        DeskCall::PageClose {
            environment: renamed.id,
            page: saved_page.id,
            closed_ms: saved_page.opened_ms,
        },
    )
    .unwrap();
    assert_eq!(confirmation(&mut hub, &renamed), page_token);
    assert_eq!(
        erased(delete_current(&mut hub, &renamed)).desks,
        vec![renamed.id]
    );
}

#[test]
fn profile_verification_rebuilds_the_lost_reference_before_a_destructive_decision() {
    let (temp, mut hub) = fixture();
    let work = objective(&mut hub, P1, 70);
    let desk = new_desk(&mut hub, P1, 3);
    let desk = add(
        &mut hub,
        &desk,
        WorkEnvironmentReference::Objective { objective: work.id },
    )
    .unwrap();
    sql(
        &mut hub,
        P1,
        "DELETE FROM work_environment_refs WHERE environment_id=?1",
        &[&desk.id.to_string()],
    );
    drop(hub);
    let mut hub = open(temp.path());
    hub.profile_conn(P1.into()).unwrap();
    assert!(
        matches!(call(&mut hub, P1, DeskCall::OwnerOf { objective: work.id }),
        Ok(DeskReply::Owner(Some(id))) if id == desk.id)
    );
    assert_eq!(erased(delete_current(&mut hub, &desk)).works, vec![work.id]);
}

#[test]
fn held_recovery_is_profile_scoped_paged_confirmed_and_resolvable() {
    let (_temp, mut hub) = fixture();
    let damaged = new_desk(&mut hub, P1, 3);
    let missing = new_desk(&mut hub, P1, 4);
    let foreign = new_desk(&mut hub, P2, 5);
    save_search_on(&mut hub, &damaged, 7, "bytes to discard");
    sql(
        &mut hub,
        P1,
        "UPDATE work_environments SET body=CAST(X'FF' AS TEXT) WHERE id=?1",
        &[&damaged.id.to_string()],
    );
    sql(
        &mut hub,
        P2,
        "UPDATE work_environments SET body=CAST(X'FF' AS TEXT) WHERE id=?1",
        &[&foreign.id.to_string()],
    );
    hold_desk_inventory(&hub.meta).unwrap();
    hub.save(&sessions(&[(3, P1), (5, P2)])).unwrap();

    for limit in [0, MAX_HELD_DESK_RESULTS as u16 + 1] {
        assert!(matches!(
            call(&mut hub, P1, DeskCall::HeldList { after: None, limit }),
            Err(WorkError::Invalid)
        ));
    }
    let (first, next) = listed(&mut hub, P1, None, 1);
    assert_eq!(first.len(), 1);
    let (second, final_cursor) = listed(&mut hub, P1, next, MAX_HELD_DESK_RESULTS as u16);
    assert_eq!(second.len(), 1);
    assert!(final_cursor.is_none());
    assert_eq!(first[0].reason, HeldDeskReason::UnreadableBody);
    assert_eq!(second[0].reason, HeldDeskReason::MissingSpace);
    assert_eq!(second[0].id, Some(missing.id));
    let damaged = &first[0];
    let missing = &second[0];

    assert!(matches!(
        call(
            &mut hub,
            P2,
            DeskCall::HeldDelete {
                key: damaged.key,
                expected: damaged.confirmation
            }
        ),
        Err(WorkError::Conflict | WorkError::NotFound)
    ));
    assert!(matches!(
        call(
            &mut hub,
            P1,
            DeskCall::HeldDelete {
                key: damaged.key,
                expected: WorkRevision::new(1).unwrap()
            }
        ),
        Err(WorkError::Conflict)
    ));
    assert!(matches!(
        call(
            &mut hub,
            P1,
            DeskCall::HeldMove {
                key: damaged.key,
                expected: damaged.confirmation,
                space: 3.into()
            }
        ),
        Err(WorkError::Unavailable)
    ));
    assert!(matches!(
        call(
            &mut hub,
            P1,
            DeskCall::HeldMove {
                key: missing.key,
                expected: missing.confirmation,
                space: 5.into()
            }
        ),
        Err(WorkError::NotFound)
    ));

    let still_held = erased(call_with(
        &mut hub,
        P1,
        DeskCall::DeleteSpace { space: 4.into() },
        false,
    ));
    assert_eq!(still_held.held, 1);
    assert!(still_held.desks.is_empty());
    assert!(matches!(
        call(
            &mut hub,
            P1,
            DeskCall::HeldMove {
                key: missing.key,
                expected: missing.confirmation,
                space: 3.into()
            }
        ),
        Ok(DeskReply::Saved)
    ));
    assert!(matches!(
        call(
            &mut hub,
            P1,
            DeskCall::HeldDelete {
                key: missing.key,
                expected: missing.confirmation
            }
        ),
        Err(WorkError::Conflict)
    ));
    let erasure = erased(call(
        &mut hub,
        P1,
        DeskCall::HeldDelete {
            key: damaged.key,
            expected: damaged.confirmation,
        },
    ));
    assert_eq!(erasure.desks, damaged.id.into_iter().collect::<Vec<_>>());
    assert!(erasure.files_pending);
    assert_eq!(count(&mut hub, P1, "SELECT count(*) FROM desk_searches"), 0);
    assert!(desk_inventory_held(&hub.meta).unwrap());
    let (foreign, _) = listed(&mut hub, P2, None, 1);
    let foreign = &foreign[0];
    erased(call(
        &mut hub,
        P2,
        DeskCall::HeldDelete {
            key: foreign.key,
            expected: foreign.confirmation,
        },
    ));
    assert!(!desk_inventory_held(&hub.meta).unwrap());
}

#[test]
fn damage_is_counted_and_isolated_by_desk_list_find_and_record_read() {
    let (_temp, mut hub) = fixture();
    let a = new_desk(&mut hub, P1, 3);
    let b = new_desk(&mut hub, P1, 3);
    save_search_on(&mut hub, &a, 1, "needle");
    save_search_on(&mut hub, &b, 2, "needle");
    save_search_on(&mut hub, &b, 3, "damaged");
    sql(
        &mut hub,
        P1,
        "UPDATE work_environments SET view=CAST(X'FF' AS TEXT) WHERE id=?1",
        &[&a.id.to_string()],
    );
    sql(
        &mut hub,
        P1,
        "UPDATE desk_searches SET text=CAST(X'FF' AS TEXT) WHERE id=?1",
        &[&SearchId(3).to_string()],
    );
    let DeskReply::Desk(record) = call(&mut hub, P1, DeskCall::Read { id: b.id }).unwrap() else {
        panic!("desk")
    };
    assert_eq!(record.unreadable, 1);
    let WorkEnvironmentReply::Page { works, held, .. } = environment(
        &mut hub,
        P1,
        WorkEnvironmentCall::List {
            space: b.space,
            after: None,
            limit: 1,
        },
    )
    .unwrap() else {
        panic!("page")
    };
    assert_eq!(held, 1);
    assert_eq!(works[0].unreadable, 1);
    let DeskReply::FoundWithHeld { matches, held } = call(
        &mut hub,
        P1,
        DeskCall::Find {
            space: b.space,
            query: "needle".into(),
            limit: 1,
        },
    )
    .unwrap() else {
        panic!("find")
    };
    assert_eq!(held, 1);
    assert_eq!(matches[0].id, b.id);
    assert_eq!(matches[0].unreadable, 1);
}

#[test]
fn every_scoped_work_retirement_fences_a_recreated_identity() {
    for via_desk in [false, true] {
        let (_temp, mut hub) = fixture();
        let work = objective(&mut hub, P1, 70);
        if via_desk {
            let desk = new_desk(&mut hub, P1, 3);
            let desk = add(
                &mut hub,
                &desk,
                WorkEnvironmentReference::Objective { objective: work.id },
            )
            .unwrap();
            assert_eq!(erased(delete_current(&mut hub, &desk)).works, vec![work.id]);
        } else {
            hub.work_document(
                work.profile,
                WorkRequest::Delete {
                    id: work.id,
                    expected: work.revision,
                },
            )
            .unwrap();
        }
        objective(&mut hub, P1, 70);
        let conn = hub.profile_conn(work.profile).unwrap();
        assert!(requires_frame_custody(conn, work.id, &erased_work_filter(conn).unwrap()).unwrap());
    }
}

fn import(hub: &mut Hub, request_id: String, url: &str, bytes: Vec<u8>) -> ResourceResponse {
    hub.import_media(
        P1.into(),
        MediaImport {
            request_id,
            name: "picture.png".into(),
            origin: MediaOrigin::Fetched {
                url: url.into(),
                observed_at: "2026-11-23".into(),
            },
            bytes: bytes.into(),
        },
    )
}

#[test]
fn publication_checks_the_returned_asset_on_replay_and_on_both_dedup_paths() {
    let (_temp, mut hub) = fixture();
    let pixels = png(3, 2);
    let original = "https://example.com/original.png";
    let alternate = "https://example.com/alternate.png";
    let id = hub.issue_fetched_request(P1.into()).unwrap();
    let ResourceResponse::Applied { record, .. } =
        import(&mut hub, id.clone(), original, pixels.clone())
    else {
        panic!("import")
    };
    let zephium_core::resources::ResourceContent::Media { asset } = record.draft.content else {
        panic!("media")
    };
    let store = hub.media.clone().unwrap();
    let path = store.blob_path(P1.into(), &asset.digest).unwrap();
    std::fs::remove_file(&path).unwrap();

    let refused = hub.issue_fetched_request(P1.into()).unwrap();
    assert!(matches!(
        import(&mut hub, refused, original, png(4, 4)),
        ResourceResponse::Error {
            error: zephium_core::resources::ResourceError::Unavailable
        }
    ));
    assert!(!path.exists());
    assert!(matches!(
        import(&mut hub, id, original, pixels.clone()),
        ResourceResponse::Applied { .. }
    ));
    std::fs::remove_file(&path).unwrap();
    let dedup = hub.issue_fetched_request(P1.into()).unwrap();
    assert!(matches!(import(&mut hub, dedup, alternate, pixels.clone()),
        ResourceResponse::Applied { record: stored, .. } if stored.id == record.id));
    assert_eq!(std::fs::read(path).unwrap(), pixels);
}

#[test]
fn saturated_history_admits_new_store_issued_generations_and_refuses_forgery() {
    let (temp, mut hub) = fixture();
    let mut ledger = Vec::new();
    for n in 0..MAX_ERASED_REQUESTS {
        ledger.push((format!("opaque-receipt-{n}"), "00".repeat(32)));
    }
    sql(
        &mut hub,
        P1,
        "INSERT INTO settings VALUES (?1,?2)",
        &[
            &ERASED_REQUESTS_KEY,
            &serde_json::to_string(&ledger).unwrap(),
        ],
    );
    let first = hub.issue_fetched_request(P1.into()).unwrap();
    let conn = hub.profile_conn(P1.into()).unwrap();
    let sequence = signed_request_generation(conn, &first).unwrap().unwrap();
    record_retired_media_sequence(conn, sequence).unwrap();
    drop(hub);
    let mut hub = open(temp.path());
    let second = hub.issue_fetched_request(P1.into()).unwrap();
    let conn = hub.profile_conn(P1.into()).unwrap();
    let forged = format!(
        "{MEDIA_SEQUENCE_PREFIX}{}-{}",
        sequence + 99,
        "00".repeat(32)
    );
    for request in [&first, &forged, &"unknown-old-request".to_owned()] {
        assert!(matches!(
            erased_request(conn, request).unwrap(),
            Some(ErasedRequest::Retired)
        ));
    }
    assert!(erased_request(conn, &second).unwrap().is_none());
}

#[cfg(not(feature = "work-execution"))]
#[test]
fn ordinary_metadata_cleanup_drains_with_default_features() {
    let (_temp, mut hub) = fixture();
    let work = objective(&mut hub, P1, 70);
    let desk = new_desk(&mut hub, P1, 3);
    let desk = add(
        &mut hub,
        &desk,
        WorkEnvironmentReference::Objective { objective: work.id },
    )
    .unwrap();
    super::adversarial_tests::seed_work_picture(&mut hub, &work);
    assert_eq!(
        super::adversarial_tests::protected_picture_count(&hub, &work),
        1
    );
    assert!(erased(delete_current(&mut hub, &desk))
        .works
        .contains(&work.id));
    assert_eq!(
        super::adversarial_tests::protected_picture_count(&hub, &work),
        0
    );
    assert_eq!(
        count(&mut hub, P1, "SELECT count(*) FROM desk_erasure_works"),
        0
    );
}

#[test]
fn find_admission_and_matching_use_the_same_terms() {
    let (_temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    let terms: Vec<_> = (0..MAX_DESK_FIND_TERMS)
        .map(|i| format!("word{i}"))
        .collect();
    save_search_on(&mut hub, &desk, 1, &terms.join(" "));
    for term_count in [
        MAX_DESK_FIND_TERMS - 1,
        MAX_DESK_FIND_TERMS,
        MAX_DESK_FIND_TERMS + 1,
    ] {
        let query = terms
            .iter()
            .cloned()
            .chain(["absent".to_owned()])
            .take(term_count)
            .collect::<Vec<_>>()
            .join(" - ");
        let reply = call(
            &mut hub,
            P1,
            DeskCall::Find {
                space: desk.space,
                query,
                limit: 1,
            },
        );
        if term_count <= MAX_DESK_FIND_TERMS {
            assert!(matches!(reply, Ok(DeskReply::Found(ref results)) if results.len() == 1));
        } else {
            assert!(matches!(reply, Err(WorkError::Capacity)));
        }
    }
}

#[test]
fn unresolved_frame_files_leave_an_obligation_until_evidence_returns() {
    let (_temp, mut hub) = fixture();
    let work = objective(&mut hub, P1, 70);
    let desk = new_desk(&mut hub, P1, 3);
    let desk = add(
        &mut hub,
        &desk,
        WorkEnvironmentReference::Objective { objective: work.id },
    )
    .unwrap();
    let root = root(&hub).join("work-frames");
    let store = crate::WorkFrameStore::new(root.clone());
    let frame = crate::WorkFrameRecord {
        work: work.id,
        execution: 1.into(),
        attempt: 2.into(),
        step: 3.into(),
        url: "https://example.com/".into(),
        generation: 1,
        width: 3,
        height: 2,
    };
    store.put(work.profile, &frame, &png(3, 2)).unwrap();
    let sidecar = root
        .join(work.profile.to_string())
        .join(format!("{}-{}.json", frame.attempt, frame.step));
    let evidence = std::fs::read(&sidecar).unwrap();
    std::fs::remove_file(&sidecar).unwrap();
    assert!(erased(delete_current(&mut hub, &desk)).files_pending);
    assert!(sidecar.with_extension("png").exists());

    std::fs::write(&sidecar, evidence).unwrap();
    hub.profile_conn(P1.into()).unwrap();
    assert!(!sidecar.with_extension("png").exists());
    assert!(!sidecar.exists());
    assert_eq!(count(&mut hub, P1, "SELECT count(*) FROM desk_erasure"), 0);
}
