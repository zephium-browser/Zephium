use super::*;
use zephium_core::resources::{ResourceContent, ResourceError};

fn missing_under_hold(hub: &mut Hub) {
    hold_desk_inventory(&hub.meta).unwrap();
    hub.save(&sessions(&[(3, P1), (5, P2)])).unwrap();
}

fn held_for(hub: &mut Hub, id: WorkEnvironmentId) -> HeldDesk {
    held_desks(hub)
        .into_iter()
        .find(|row| row.id == Some(id))
        .unwrap()
}

#[test]
fn held_confirmation_tracks_every_desk_cascade_projection() {
    type Change = fn(&mut Hub, &WorkEnvironmentSnapshot);
    fn save_page(hub: &mut Hub, desk: &WorkEnvironmentSnapshot, page: DeskPage) {
        call(
            hub,
            P1,
            DeskCall::PageSave {
                environment: desk.id,
                page,
            },
        )
        .unwrap();
    }
    let cases: [(&str, bool, Change); 13] = [
        ("search insert", true, |hub, desk| {
            save_search_on(hub, desk, 8, "new")
        }),
        ("search update", true, |hub, desk| {
            save_search_on(hub, desk, 7, "revision")
        }),
        ("search removal", true, |hub, desk| {
            sql(
                hub,
                P1,
                "DELETE FROM desk_searches WHERE environment_id=?1",
                &[&desk.id.to_string()],
            )
        }),
        ("page insert", true, |hub, desk| {
            save_page(hub, desk, page(1, Some(7), "first"))
        }),
        ("page update and rebind", true, |hub, desk| {
            let mut new = page(2, None, "edited");
            new.tab = Some(71.into());
            save_page(hub, desk, new);
        }),
        ("page removal", true, |hub, desk| {
            sql(
                hub,
                P1,
                "DELETE FROM desk_pages WHERE environment_id=?1",
                &[&desk.id.to_string()],
            )
        }),
        ("page close", false, |hub, desk| {
            let closing = page(2, None, "saved");
            call(
                hub,
                P1,
                DeskCall::PageClose {
                    environment: desk.id,
                    page: closing.id,
                    closed_ms: closing.opened_ms,
                },
            )
            .unwrap();
        }),
        ("picture insert", true, |hub, desk| {
            put(
                hub,
                desk,
                DeskPictureNode::Results {
                    search: SearchId(7),
                },
                png(3, 2),
            )
            .unwrap();
        }),
        ("picture replacement", true, |hub, desk| {
            put(
                hub,
                desk,
                DeskPictureNode::Results {
                    search: SearchId(7),
                },
                png(4, 3),
            )
            .unwrap();
        }),
        ("picture sweep", true, |hub, desk| {
            sql(
                hub,
                P1,
                "UPDATE work_environments SET opened_ms=0 WHERE id=?1",
                &[&desk.id.to_string()],
            );
            let pictures = hub.desk_pictures.clone().unwrap();
            sweep(
                &pictures,
                desk.profile,
                hub.profile_conn(desk.profile).unwrap(),
            )
            .unwrap();
        }),
        ("selection cascade", true, |hub, _| {
            new_desk(hub, P1, 4);
        }),
        ("checkpoint cascade", true, |hub, desk| {
            environment(
                hub,
                P1,
                WorkEnvironmentCall::Checkpoint {
                    id: desk.id,
                    expected: desk.view.revision,
                    view: desk.view.clone(),
                },
            )
            .unwrap();
        }),
        ("derived reference cascade", true, |hub, desk| {
            add(
                hub,
                desk,
                WorkEnvironmentReference::Search {
                    search: SearchId(7),
                },
            )
            .unwrap();
        }),
    ];
    for (name, changes, mutate) in cases {
        let (_temp, mut hub) = fixture();
        let desk = new_desk(&mut hub, P1, 4);
        save_search_on(&mut hub, &desk, 7, "saved");
        if matches!(
            name,
            "page update and rebind" | "page removal" | "page close"
        ) {
            save_page(&mut hub, &desk, page(2, None, "saved"));
        }
        if matches!(name, "picture replacement" | "picture sweep") {
            pictured(&mut hub, &desk, 7);
        }
        missing_under_hold(&mut hub);
        let before = held_for(&mut hub, desk.id);
        hub.save(&sessions(&[(3, P1), (4, P1), (5, P2)])).unwrap();
        mutate(&mut hub, &desk);
        missing_under_hold(&mut hub);
        let after = held_for(&mut hub, desk.id);
        assert_eq!(before.confirmation != after.confirmation, changes, "{name}");
        let deleted = call(
            &mut hub,
            P1,
            DeskCall::HeldDelete {
                key: before.key,
                expected: before.confirmation,
            },
        );
        if changes {
            assert!(matches!(deleted, Err(WorkError::Conflict)), "{name}");
        } else {
            assert_eq!(erased(deleted).desks, vec![desk.id], "{name}");
        }
    }
}

#[test]
fn fetched_confirmation_tracks_verified_holders_under_every_ownership_state() {
    for (scenario, held_delete, initially_shared) in [
        ("none", false, false),
        ("none", false, true),
        ("resource", false, false),
        ("resource", false, true),
        ("desk", false, false),
        ("desk", false, true),
        ("none", true, false),
        ("none", true, true),
        ("resource", true, false),
        ("resource", true, true),
        ("desk", true, false),
        ("desk", true, true),
        ("blob", false, false),
        ("blob", false, true),
        ("blob", true, false),
        ("blob", true, true),
    ] {
        let (_temp, mut hub) = fixture();
        let asset = imported(&mut hub);
        let reference = WorkEnvironmentReference::Resource {
            resource: ResourceId::parse(&asset.id).unwrap(),
        };
        let owner = new_desk(&mut hub, P1, 4);
        let owner = add(&mut hub, &owner, reference.clone()).unwrap();
        let other = new_desk(&mut hub, P1, 3);
        let blob_sibling = ResourceId::from(72).to_string();
        let other = if scenario == "blob" {
            if initially_shared {
                media(&mut hub, 72, 3, true, &[]);
            }
            other
        } else if initially_shared {
            add(&mut hub, &other, reference.clone()).unwrap()
        } else {
            other
        };
        match scenario {
            "resource" => sql(&mut hub, P1, "INSERT INTO user_resources(id,kind,revision,title,pinned,trashed,created_at,updated_at,body,search_text)
                VALUES (?1,'object',1,'pending',0,0,1,1,'{','')", &[&ResourceId::generate().to_string()]),
            "desk" => {
                let unknown = new_desk(&mut hub, P1, 3);
                sql(&mut hub, P1, "UPDATE work_environments SET indexed=0 WHERE id=?1", &[&unknown.id.to_string()]);
            }
            _ => {}
        }
        let before = if held_delete {
            missing_under_hold(&mut hub);
            held_for(&mut hub, owner.id)
        } else {
            HeldDesk {
                key: 0,
                id: Some(owner.id),
                space: Some(owner.space),
                title: None,
                reason: HeldDeskReason::MissingSpace,
                confirmation: read_confirmation(&mut hub, &owner).unwrap(),
            }
        };
        if scenario == "blob" {
            if initially_shared {
                sql(
                    &mut hub,
                    P1,
                    "DELETE FROM user_resources WHERE id=?1",
                    &[&blob_sibling],
                );
            } else {
                media(&mut hub, 72, 3, true, &[]);
            }
        } else if initially_shared {
            change(
                &mut hub,
                &other,
                WorkEnvironmentEdit::Remove {
                    element: other.elements[0].id,
                },
            )
            .unwrap();
        } else {
            add(&mut hub, &other, reference).unwrap();
        }
        let result = if held_delete {
            call(
                &mut hub,
                P1,
                DeskCall::HeldDelete {
                    key: before.key,
                    expected: before.confirmation,
                },
            )
        } else {
            delete_confirmed(&mut hub, &owner, before.confirmation)
        };
        assert!(
            matches!(result, Err(WorkError::Conflict)),
            "{scenario}, held={held_delete}, shared={initially_shared}"
        );
        assert_eq!(
            count(&mut hub, P1, "SELECT count(*) FROM desk_fetched_cleanup"),
            0
        );
    }
}

#[test]
fn deferred_deletes_confirmed_while_a_digest_was_shared_keep_its_final_holder() {
    for mislabeled_holder in [false, true] {
        let (_temp, mut hub) = fixture();
        let digest = media(&mut hub, 71, 3, true, &[]);
        assert_eq!(media(&mut hub, 72, 3, true, &[]), digest);
        let blob = hub
            .media_store()
            .unwrap()
            .blob_path(P1.into(), &digest)
            .unwrap();
        let uncertain = new_desk(&mut hub, P1, 4);
        sql(
            &mut hub,
            P1,
            "UPDATE work_environments SET indexed=0 WHERE id=?1",
            &[&uncertain.id.to_string()],
        );
        for id in [71, 72] {
            let desk = new_desk(&mut hub, P1, 3);
            let desk = add(
                &mut hub,
                &desk,
                WorkEnvironmentReference::Resource {
                    resource: ResourceId::from(id),
                },
            )
            .unwrap();
            assert_eq!(erased(delete_current(&mut hub, &desk)).desks, vec![desk.id]);
        }
        assert_eq!(
            count(&mut hub, P1, "SELECT count(*) FROM desk_fetched_cleanup"),
            2
        );
        if mislabeled_holder {
            sql(
                &mut hub,
                P1,
                "UPDATE user_resources SET kind='object' WHERE id=?1",
                &[&ResourceId::from(71).to_string()],
            );
        }
        let held = held_for(&mut hub, uncertain.id);
        assert!(matches!(
            call(
                &mut hub,
                P1,
                DeskCall::HeldMove {
                    key: held.key,
                    expected: held.confirmation,
                    space: 3.into(),
                }
            ),
            Ok(DeskReply::Saved)
        ));
        assert_eq!(
            count(&mut hub, P1, "SELECT count(*) FROM desk_fetched_cleanup"),
            1
        );
        assert_eq!(
            count(&mut hub, P1, "SELECT count(*) FROM user_resources"),
            if mislabeled_holder { 2 } else { 1 }
        );
        assert!(blob.is_file());
    }
}

#[test]
fn only_retained_fetched_receipts_change_the_pending_cleanup_fingerprint() {
    for (kind, retained) in [
        ("import", true),
        ("import-alias", true),
        ("replace", false),
        ("trash", false),
        ("restore", false),
    ] {
        for adding in [true, false] {
            let (_temp, mut hub) = fixture();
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
            let uncertain = new_desk(&mut hub, P1, 4);
            sql(
                &mut hub,
                P1,
                "UPDATE work_environments SET indexed=0 WHERE id=?1",
                &[&uncertain.id.to_string()],
            );
            let request = format!("receipt-{kind}");
            let insert_receipt = |hub: &mut Hub| {
                sql(hub, P1,
                    "INSERT INTO user_resource_receipts(request_id,digest,resource_id,revision,retained) VALUES (?1,zeroblob(32),?2,?3,?4)",
                    &[&request, &record.id, &record.revision.parse::<i64>().unwrap(), &retained],
                );
            };
            if !adding {
                insert_receipt(&mut hub);
            }
            assert_eq!(erased(delete_current(&mut hub, &desk)).desks, vec![desk.id]);
            assert_eq!(
                count(&mut hub, P1, "SELECT count(*) FROM desk_fetched_cleanup"),
                1
            );
            let profile = P1.into();
            let before =
                delete_set::fetched_fingerprint(hub.profile_conn(profile).unwrap(), &record.id)
                    .unwrap();
            if adding {
                insert_receipt(&mut hub);
            } else {
                sql(
                    &mut hub,
                    P1,
                    "DELETE FROM user_resource_receipts WHERE request_id=?1",
                    &[&request],
                );
            }
            let after =
                delete_set::fetched_fingerprint(hub.profile_conn(profile).unwrap(), &record.id)
                    .unwrap();
            assert_eq!(before != after, retained, "{kind}, adding={adding}");
            let held = held_for(&mut hub, uncertain.id);
            assert!(matches!(
                call(
                    &mut hub,
                    P1,
                    DeskCall::HeldMove {
                        key: held.key,
                        expected: held.confirmation,
                        space: desk.space,
                    }
                ),
                Ok(DeskReply::Saved)
            ));
            assert_eq!(
                count(&mut hub, P1, "SELECT count(*) FROM desk_fetched_cleanup"),
                i64::from(retained),
                "{kind}, adding={adding}"
            );
            assert_eq!(
                count(&mut hub, P1, "SELECT count(*) FROM user_resources"),
                i64::from(retained),
                "{kind}, adding={adding}"
            );
        }
    }
}

#[test]
fn every_automatic_damage_hold_is_personally_resolvable() {
    let cases = [
        (
            "identity",
            "UPDATE work_environments SET space_id=printf('!%025d',0) WHERE id=?1",
            HeldDeskReason::UnreadableIdentity,
        ),
        (
            "body",
            "UPDATE work_environments SET body=CAST(X'FF' AS TEXT) WHERE id=?1",
            HeldDeskReason::UnreadableBody,
        ),
        (
            "view",
            "UPDATE work_environments SET view=CAST(X'FF' AS TEXT) WHERE id=?1",
            HeldDeskReason::UnreadableView,
        ),
        (
            "verification",
            "UPDATE work_environments SET indexed=0 WHERE id=?1",
            HeldDeskReason::OwnershipConflict,
        ),
        (
            "generation",
            "UPDATE work_environments SET created_gen=NULL WHERE id=?1",
            HeldDeskReason::MissingSpace,
        ),
        (
            "search",
            "UPDATE desk_searches SET text=CAST(X'FF' AS TEXT) WHERE environment_id=?1",
            HeldDeskReason::UnreadableChildren,
        ),
        (
            "page",
            "UPDATE desk_pages SET title=CAST(X'FF' AS TEXT) WHERE environment_id=?1",
            HeldDeskReason::UnreadableChildren,
        ),
    ];
    for (name, damage, reason) in cases {
        let (_temp, mut hub) = fixture();
        let desk = new_desk(&mut hub, P1, 4);
        save_search_on(&mut hub, &desk, 7, "saved");
        call(
            &mut hub,
            P1,
            DeskCall::PageSave {
                environment: desk.id,
                page: page(2, None, "saved"),
            },
        )
        .unwrap();
        sql(&mut hub, P1, damage, &[&desk.id.to_string()]);
        if reason == HeldDeskReason::UnreadableChildren {
            save_search_on(&mut hub, &desk, 8, "healthy sibling");
            assert!(held_desks(&mut hub).is_empty(), "{name}");
        }
        hub.save(&sessions(&[(3, P1), (5, P2)])).unwrap();
        let target = Doomed::Missing {
            profile: desk.profile,
            kept: vec![3.into()],
            session: i64::MAX,
            opened: i64::MAX,
        };
        let conn = hub.profile_conn(desk.profile).unwrap();
        let tx = conn.transaction().unwrap();
        assert_eq!(
            select_doomed(&tx, &target).unwrap(),
            (vec![], false, 1),
            "{name}"
        );
        tx.rollback().unwrap();
        let held = held_for(&mut hub, desk.id);
        assert_eq!(held.reason, reason, "{name}");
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
            vec![desk.id],
            "{name}"
        );
    }
}

fn rotate_unsigned_alias(hub: &mut Hub) -> (ResourceRecord, String) {
    let record = imported(hub);
    let conn = hub.profile_conn(P1.into()).unwrap();
    let tx = conn.transaction().unwrap();
    let capacity = crate::hub::resources::MAX_RESOURCE_RECEIPTS;
    tx.execute(
        "WITH RECURSIVE ids(n) AS (VALUES(2) UNION ALL SELECT n+1 FROM ids WHERE n<?2)
         INSERT INTO user_resource_receipts(request_id,digest,resource_id,retained,revision)
         SELECT 'previous-fetch-alias-'||n,zeroblob(32),?1,1,1 FROM ids",
        params![record.id, capacity],
    )
    .unwrap();
    tx.commit().unwrap();
    let signed = hub.issue_fetched_request(P1.into()).unwrap();
    assert!(
        matches!(hub.import_media(P1.into(), fetched_import(&signed)),
        ResourceResponse::Applied { record: applied, .. } if applied.id == record.id)
    );
    (record, signed)
}

#[test]
fn rotating_unsigned_aliases_refuses_unsigned_replays_for_that_asset_across_reopen() {
    let (temp, mut hub) = fixture();
    let (record, signed) = rotate_unsigned_alias(&mut hub);
    drop(hub);
    let mut hub = open(temp.path());
    for request in [
        "first-picture-import",
        "previous-fetch-alias-2",
        "unseen-unsigned-alias",
    ] {
        assert!(
            matches!(
                hub.import_media(P1.into(), fetched_import(request)),
                ResourceResponse::Error {
                    error: ResourceError::NotFound
                }
            ),
            "{request}"
        );
    }
    assert!(
        matches!(hub.import_media(P1.into(), fetched_import(&signed)),
        ResourceResponse::Applied { record: kept, .. } if kept.id == record.id)
    );
    let mut unrelated = fetched_import("unrelated-unsigned-asset");
    unrelated.origin = MediaOrigin::Fetched {
        url: "https://example.com/another.png".into(),
        observed_at: "2026-11-23".into(),
    };
    unrelated.bytes = png(4, 4).into();
    assert!(matches!(
        hub.import_media(P1.into(), unrelated),
        ResourceResponse::Applied { .. }
    ));
}

#[test]
fn rotated_unsigned_and_signed_alias_replays_keep_the_asset_erased() {
    let (temp, mut hub) = fixture();
    let (record, signed) = rotate_unsigned_alias(&mut hub);
    let ResourceContent::Media { asset } = record.draft.content else {
        panic!("fetched asset")
    };
    let blob = hub
        .media_store()
        .unwrap()
        .blob_path(P1.into(), &asset.digest)
        .unwrap();
    let desk = new_desk(&mut hub, P1, 3);
    let desk = add(
        &mut hub,
        &desk,
        WorkEnvironmentReference::Resource {
            resource: ResourceId::parse(&record.id).unwrap(),
        },
    )
    .unwrap();
    assert_eq!(
        erased(delete_current(&mut hub, &desk)).media,
        vec![asset.digest]
    );
    drop(hub);
    let mut hub = open(temp.path());
    for request in ["first-picture-import", signed.as_str()] {
        assert!(
            matches!(
                hub.import_media(P1.into(), fetched_import(request)),
                ResourceResponse::Error {
                    error: ResourceError::NotFound
                }
            ),
            "{request}"
        );
        assert!(!blob.exists());
        assert_eq!(
            count(&mut hub, P1, "SELECT count(*) FROM user_resources"),
            0
        );
    }
}

#[test]
fn an_ordinary_reopen_preserves_a_verified_incarnation() {
    let (temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    let before = read_confirmation(&mut hub, &desk).unwrap();
    drop(hub);
    assert_eq!(
        read_confirmation(&mut open(temp.path()), &desk).unwrap(),
        before
    );
}

#[test]
fn pending_fetched_cleanup_keeps_new_holders_and_unconfirmed_content() {
    for adds_holder in [false, true] {
        let (_temp, mut hub) = fixture();
        let record = imported(&mut hub);
        let reference = WorkEnvironmentReference::Resource {
            resource: ResourceId::parse(&record.id).unwrap(),
        };
        let original = new_desk(&mut hub, P1, 3);
        let original = add(&mut hub, &original, reference.clone()).unwrap();
        let possible_holder = new_desk(&mut hub, P1, 3);
        let uncertain = new_desk(&mut hub, P1, 4);
        sql(
            &mut hub,
            P1,
            "UPDATE work_environments SET indexed=0 WHERE id=?1",
            &[&uncertain.id.to_string()],
        );
        assert_eq!(
            erased(delete_current(&mut hub, &original)).desks,
            vec![original.id]
        );
        assert_eq!(
            count(&mut hub, P1, "SELECT count(*) FROM desk_fetched_cleanup"),
            1
        );
        if adds_holder {
            add(&mut hub, &possible_holder, reference).unwrap();
        } else {
            sql(
                &mut hub,
                P1,
                "UPDATE user_resources SET title='new content' WHERE id=?1",
                &[&record.id],
            );
        }
        let held = held_for(&mut hub, uncertain.id);
        assert!(matches!(
            call(
                &mut hub,
                P1,
                DeskCall::HeldMove {
                    key: held.key,
                    expected: held.confirmation,
                    space: possible_holder.space,
                }
            ),
            Ok(DeskReply::Saved)
        ));
        assert_eq!(
            count(
                &mut hub,
                P1,
                "SELECT count(*) FROM user_resources WHERE kind='media'"
            ),
            1
        );
        assert_eq!(
            count(&mut hub, P1, "SELECT count(*) FROM desk_fetched_cleanup"),
            i64::from(!adds_holder)
        );
    }
}

#[test]
fn deferred_record_cleanup_cannot_erase_a_capture_outside_its_confirmation() {
    let (_temp, mut hub) = fixture();
    let work = objective(&mut hub, P1, 70);
    let desk = desk_with_objective(&mut hub, work.id);
    seed_work_picture(&mut hub, &work);
    STOP_AFTER_ERASURE_COMMIT.with(|stop| stop.set(true));
    assert!(erased(delete_current(&mut hub, &desk)).files_pending);
    seed_work_picture(&mut hub, &work);
    assert_eq!(protected_picture_count(&hub, &work), 2);
    call(&mut hub, P1, DeskCall::OwnerOf { objective: work.id }).unwrap();
    assert_eq!(protected_picture_count(&hub, &work), 1);
}
