use super::*;
use zephium_core::resources::{MediaImport, MediaOrigin, ResourceResponse};

fn record(hub: &mut Hub, desk: &WorkEnvironmentSnapshot) -> Box<DeskRecord> {
    let DeskReply::Desk(record) = call(hub, P1, DeskCall::Read { id: desk.id }).unwrap() else {
        panic!("desk record")
    };
    record
}

#[test]
fn expiring_a_repair_backup_does_not_confirm_the_missing_space() {
    let (temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 4);
    save_search_on(&mut hub, &desk, 1, "held across repair");
    let mut damaged = sessions(&[(3, P1), (4, P1), (5, P2)]);
    damaged.spaces[1].profile = 99.into();
    hub.meta
        .execute(
            "UPDATE session_snapshot SET data=?1",
            [serde_json::to_string(&damaged).unwrap()],
        )
        .unwrap();
    drop(hub);
    let mut hub = open(temp.path());
    assert!(hub.pending_session_backup.is_some());
    hub.save(&sessions(&[(3, P1), (5, P2)])).unwrap();
    assert_eq!(
        hub.meta
            .execute("UPDATE session_snapshot_backup SET saved_at=1", [])
            .unwrap(),
        1
    );
    drop(hub);
    let mut hub = open(temp.path());
    let _ = call(&mut hub, P1, DeskCall::ForgetMissingSpaces);
    assert!(
        desk_row(&mut hub, P1, desk.id),
        "the only intervening event was backup expiry"
    );
}

#[test]
fn a_new_objective_edit_changes_confirmation_for_its_last_desk() {
    let (_temp, mut hub) = fixture();
    let work = objective(&mut hub, P1, 70);
    let desk = desk_with_objective(&mut hub, work.id);
    let before = record(&mut hub, &desk).revision;
    edit_work(
        &mut hub,
        &work,
        WorkEdit::SetObjective {
            objective: "Revised objective".into(),
        },
    )
    .unwrap();
    assert_ne!(
        record(&mut hub, &desk).revision,
        before,
        "desk deletion also permanently deletes the revised objective"
    );
}

#[test]
fn saving_at_the_largest_delete_revision_keeps_the_desk_confirmable() {
    let (_temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    sql(
        &mut hub,
        P1,
        "UPDATE work_environments SET content_writes=?1 WHERE id=?2",
        &[&(i64::MAX - 1), &desk.id.to_string()],
    );
    let before = record(&mut hub, &desk).revision;
    let saved = call(
        &mut hub,
        P1,
        DeskCall::SearchSave {
            environment: desk.id,
            search: search(1, "last"),
        },
    );
    assert!(matches!(
        saved,
        Ok(DeskReply::Saved) | Err(WorkError::Capacity)
    ));
    let current = record(&mut hub, &desk);
    assert_eq!(
        current.revision != before,
        matches!(saved, Ok(DeskReply::Saved))
    );
    let counters: (i64, i64) = hub
        .profile_conn(P1.into())
        .unwrap()
        .query_row(
            "SELECT revision,content_writes FROM work_environments WHERE id=?1",
            [desk.id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(counters.0.checked_add(counters.1), Some(i64::MAX));
    assert!(
        delete_current(&mut hub, &desk).is_ok(),
        "a returned write disposition must leave a usable confirmation"
    );
}

#[test]
fn an_unreadable_search_counts_as_one_held_row_on_desk_read() {
    let (_temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    save_search_on(&mut hub, &desk, 1, "healthy");
    save_search_on(&mut hub, &desk, 2, "damaged");
    sql(
        &mut hub,
        P1,
        "UPDATE desk_searches SET text=CAST(X'FF' AS TEXT) WHERE id=?1",
        &[&SearchId(2).to_string()],
    );
    let read = record(&mut hub, &desk);
    assert_eq!((read.unreadable, read.searches.len()), (1, 1));
    assert_eq!(read.searches[0].id, SearchId(1));
}

#[test]
fn missing_space_batches_advance_past_a_full_page_of_held_ids() {
    let (_temp, mut hub) = fixture();
    let healthy = new_desk(&mut hub, P1, 4);
    sql(&mut hub, P1, "WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<?1)
        INSERT INTO work_environments(id,space_id,revision,view_revision,body,view,created_gen,indexed)
        SELECT printf('!%025d',i),?2,1,1,'{}','{}',0,0 FROM n",
        &[&(MAX_DESKS_PER_ERASURE as i64 + 1), &healthy.space.to_string()]);
    hub.save(&sessions(&[(3, P1), (5, P2)])).unwrap();
    for _ in 0..3 {
        let result = erased(call_with(
            &mut hub,
            P1,
            DeskCall::DeleteSpace {
                space: healthy.space,
            },
            false,
        ));
        if !result.more {
            break;
        }
    }
    assert!(
        !desk_row(&mut hub, P1, healthy.id),
        "held ids monopolized every batch"
    );
}

#[test]
fn a_missing_destination_file_keeps_the_usable_legacy_frame() {
    let (_temp, mut hub) = fixture();
    let work = objective(&mut hub, P1, 70);
    let desk = desk_with_objective(&mut hub, work.id);
    let source = frame(work.id, 1);
    let frames = crate::WorkFrameStore::new(root(&hub).join("work-frames"));
    let pixels = png(3, 2);
    frames.put(P1.into(), &source, &pixels).unwrap();
    let name = seed_committed_legacy_picture(&mut hub, &desk, &source, &pixels);
    std::fs::remove_file(picture_path(&hub, P1, desk.id, &name)).unwrap();
    let _ = call(&mut hub, P1, DeskCall::ImportFrames);
    assert_eq!(
        picture(&mut hub, desk.id, name).or_else(|| frames.read(
            P1.into(),
            source.attempt,
            source.step
        )),
        Some(pixels)
    );
}

#[test]
fn frame_import_retains_the_source_for_a_holder_with_an_incomplete_index() {
    let (_temp, mut hub) = fixture();
    let work = objective(&mut hub, P1, 70);
    let _indexed = desk_with_objective(&mut hub, work.id);
    let held = new_desk(&mut hub, P1, 4);
    share_legacy(&mut hub, &held, work.id);
    sql(
        &mut hub,
        P1,
        "UPDATE work_environments SET indexed=0 WHERE id=?1",
        &[&held.id.to_string()],
    );
    sql(
        &mut hub,
        P1,
        "DELETE FROM work_environment_refs WHERE environment_id=?1",
        &[&held.id.to_string()],
    );
    let frames = crate::WorkFrameStore::new(root(&hub).join("work-frames"));
    let source = frame(work.id, 1);
    let pixels = png(3, 2);
    frames.put(P1.into(), &source, &pixels).unwrap();
    let _ = call(&mut hub, P1, DeskCall::ImportFrames);
    let name = DeskPictureName::of(&frame_node(&source)).unwrap();
    assert_eq!(
        picture(&mut hub, held.id, name).or_else(|| frames.read(
            P1.into(),
            source.attempt,
            source.step
        )),
        Some(pixels)
    );
}

#[test]
fn file_cleanup_retries_a_transient_failure_after_the_first_pass() {
    let (temp, mut hub) = fixture();
    let work = objective(&mut hub, P1, 70);
    let desk = desk_with_objective(&mut hub, work.id);
    let frames = crate::WorkFrameStore::new(root(&hub).join("work-frames"));
    let source = frame(work.id, 1);
    frames.put(P1.into(), &source, &png(3, 2)).unwrap();
    let path = root(&hub)
        .join("work-frames")
        .join(desk.profile.to_string())
        .join(format!("{}-{}.png", source.attempt, source.step));
    let held = temp.path().join("held.png");
    std::fs::rename(&path, &held).unwrap();
    std::fs::create_dir(&path).unwrap();
    assert!(erased(delete_current(&mut hub, &desk)).files_pending);
    hub.profile_conn(P1.into()).unwrap();
    std::fs::remove_dir(&path).unwrap();
    std::fs::rename(held, &path).unwrap();
    for _ in 0..8 {
        hub.profile_conn(P1.into()).unwrap();
    }
    assert_eq!(count(&mut hub, P1, "SELECT count(*) FROM desk_erasure"), 0);
    assert!(!path.exists());
}

fn fetched(request: &str) -> MediaImport {
    MediaImport {
        request_id: request.into(),
        name: "fixture.png".into(),
        origin: MediaOrigin::Fetched {
            url: "https://example.com/fixture.png".into(),
            observed_at: "2026-11-23".into(),
        },
        bytes: png(3, 2).into(),
    }
}

#[test]
fn deduplicated_import_acknowledgments_retain_custody_of_both_request_ids() {
    let (_temp, mut hub) = fixture();
    let first = "fixture-first-import";
    let second = "fixture-second-import";
    let ResourceResponse::Applied { record, .. } = hub.import_media(P1.into(), fetched(first))
    else {
        panic!("first import")
    };
    let ResourceResponse::Applied { record: same, .. } =
        hub.import_media(P1.into(), fetched(second))
    else {
        panic!("second import")
    };
    assert_eq!(same.id, record.id);
    let desk = new_desk(&mut hub, P1, 3);
    let desk = add(
        &mut hub,
        &desk,
        WorkEnvironmentReference::Resource {
            resource: ResourceId::parse(&record.id).unwrap(),
        },
    )
    .unwrap();
    erased(delete_current(&mut hub, &desk));
    let conn = hub.profile_conn(P1.into()).unwrap();
    assert!(erased_request(conn, first).unwrap().is_some());
    assert!(
        erased_request(conn, second).unwrap().is_some(),
        "both import identities were acknowledged"
    );
}

#[test]
fn a_full_receipt_window_preserves_previous_erasure_guarantees() {
    let (_temp, mut hub) = fixture();
    let request = "fixture-new-import";
    let ResourceResponse::Applied { record, .. } = hub.import_media(P1.into(), fetched(request))
    else {
        panic!("import")
    };
    let desk = new_desk(&mut hub, P1, 3);
    let desk = add(
        &mut hub,
        &desk,
        WorkEnvironmentReference::Resource {
            resource: ResourceId::parse(&record.id).unwrap(),
        },
    )
    .unwrap();
    let prior: Vec<_> = (0..MAX_ERASED_REQUESTS)
        .map(|i| (format!("fixture-retired-{i}"), "00".repeat(32)))
        .collect();
    sql(
        &mut hub,
        P1,
        "INSERT INTO settings(key,value) VALUES (?1,?2)",
        &[
            &ERASED_REQUESTS_KEY,
            &serde_json::to_string(&prior).unwrap(),
        ],
    );
    let _ = delete_current(&mut hub, &desk);
    let conn = hub.profile_conn(P1.into()).unwrap();
    assert!(
        erased_request(conn, &prior[0].0).unwrap().is_some(),
        "an unrelated new erasure lost the oldest refusal"
    );
}

#[test]
fn a_full_journal_can_claim_an_entry_it_already_owns() {
    let (_temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    let expected = read_confirmation(&mut hub, &desk).unwrap();
    let conn = hub.profile_conn(P1.into()).unwrap();
    conn.execute(
        "WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<4095)
        INSERT INTO desk_erasure SELECT printf('%026d',i),1,0,0 FROM n",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO desk_erasure VALUES (?1,1,0,0)",
        [desk.id.to_string()],
    )
    .unwrap();
    let result = commit_erasure(
        conn,
        &Doomed::One {
            id: desk.id,
            space: desk.space,
            expected,
        },
        |_| false,
    );
    assert_eq!(
        result.unwrap().desks,
        vec![desk.id],
        "claiming an existing journal slot requires no growth"
    );
}

#[test]
fn v43_rollback_retry_and_second_open_preserve_v42_rows() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("upgrade.sqlite");
    let mut conn = Connection::open(&path).unwrap();
    let migrations = crate::migrations::PROFILE;
    let v43 = migrations.iter().position(|m| m.version == 43).unwrap();
    crate::migrations::apply(&mut conn, &migrations[..v43]).unwrap();
    let desk =
        WorkEnvironmentSnapshot::create(1.into(), P1.into(), 3.into(), "Original".into()).unwrap();
    legacy(&conn, &desk);
    conn.execute(
        "UPDATE work_environments SET body=CAST(X'ff' AS TEXT),indexed=0",
        [],
    )
    .unwrap();
    conn.execute_batch("CREATE TEMP TRIGGER interrupted BEFORE UPDATE ON work_environments BEGIN SELECT RAISE(ABORT,'interrupted'); END;").unwrap();
    assert!(crate::migrations::apply(&mut conn, migrations).is_err());
    assert_eq!(
        crate::migrations::validate_current(&conn, &migrations[..v43]).unwrap(),
        42
    );
    drop(conn);
    for _ in 0..2 {
        let mut conn = Connection::open(&path).unwrap();
        crate::migrations::apply(&mut conn, migrations).unwrap();
        assert_eq!(
            conn.query_row(
                "SELECT count(*),hex(body),indexed,created_gen FROM work_environments",
                [],
                |r| Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, bool>(2)?,
                    r.get::<_, i64>(3)?
                ))
            )
            .unwrap(),
            (1, "FF".into(), false, 0)
        );
    }
}

#[cfg(feature = "work-execution")]
fn assert_owned_media_readable(
    hub: &mut Hub,
    media: &zephium_core::work::media::WorkRecordMediaRefV1,
) {
    let read = hub.work_document(
        media.profile,
        WorkRequest::ReadRecordMedia {
            media: media.clone(),
        },
    );
    assert!(
        matches!(read, Ok(WorkReply::RecordMedia(bytes)) if bytes.0 == png(3, 2)),
        "the saved object's pixels must remain readable"
    );
}

#[cfg(feature = "work-execution")]
#[test]
fn a_saved_objects_picture_survives_reuse_of_its_source_work_id() {
    with_preserved_picture(|hub, work, _, media| {
        let replacement = objective(hub, P1, 70);
        assert_eq!(replacement.id, work.id);
        assert_owned_media_readable(hub, media);
    });
}

#[cfg(feature = "work-execution")]
#[test]
fn one_unreadable_object_does_not_hide_a_healthy_objects_picture() {
    with_preserved_picture(|hub, work, _, media| {
        sql(hub, P1, "INSERT INTO user_resources(id,kind,revision,title,pinned,trashed,created_at,updated_at,body,search_text) VALUES (?1,'object',1,'Damaged copy',0,0,1,1,?2,'')",
            &[&ResourceId::generate().to_string(), &format!("{{\"work\":\"{}\"", work.id)]);
        assert_owned_media_readable(hub, media);
    });
}

#[cfg(feature = "work-execution")]
#[test]
fn equivalent_json_encodings_keep_the_saved_objects_media_reference() {
    use zephium_core::resources::{ResourceCall, ResourceResponse};
    with_preserved_picture(|hub, work, id, media| {
        let original: String = hub
            .profile_conn(work.profile)
            .unwrap()
            .query_row("SELECT body FROM user_resources WHERE id=?1", [id], |r| {
                r.get(0)
            })
            .unwrap();
        let key = work.id.to_string();
        let (prefix, last) = key.split_at(key.len() - 1);
        let escaped = format!("{prefix}\\u{:04x}", last.as_bytes()[0]);
        let rewritten = original.replace(&key, &escaped);
        assert_ne!(original, rewritten);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&original).unwrap(),
            serde_json::from_str::<serde_json::Value>(&rewritten).unwrap()
        );
        sql(
            hub,
            P1,
            "UPDATE user_resources SET body=?1 WHERE id=?2",
            &[&rewritten, &id],
        );
        assert!(matches!(
            hub.resource_call(work.profile, ResourceCall::Get { id: id.into() }),
            ResourceResponse::Record { .. }
        ));
        assert_owned_media_readable(hub, media);
    });
}

#[cfg(feature = "work-execution")]
#[test]
fn blocked_record_media_cleanup_allows_an_independent_entry_to_drain() {
    let (_temp, mut hub) = fixture();
    let work = objective(&mut hub, P1, 70);
    seed_work_picture(&mut hub, &work);
    let desk = desk_with_objective(&mut hub, work.id);
    hub.meta.execute_batch("CREATE TEMP TRIGGER held_picture BEFORE DELETE ON work_record_media BEGIN SELECT RAISE(ABORT,'temporary refusal'); END;").unwrap();
    erased(delete_current(&mut hub, &desk));
    let other = WorkEnvironmentId::from(u128::MAX);
    let conn = hub.profile_conn(P1.into()).unwrap();
    conn.execute(
        "INSERT INTO desk_erasure VALUES (?1,1,1,0)",
        [other.to_string()],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO desk_erasure_works VALUES (?1,?2,0)",
        [other.to_string(), WorkId::from(71).to_string()],
    )
    .unwrap();
    for _ in 0..3 {
        hub.profile_conn(P1.into()).unwrap();
    }
    assert_eq!(protected_picture_count(&hub, &work), 1);
    let tail: bool = hub
        .profile_conn(P1.into())
        .unwrap()
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM desk_erasure WHERE environment_id=?1)",
            [other.to_string()],
            |r| r.get(0),
        )
        .unwrap();
    assert!(!tail, "the second entry has no protected rows to purge");
}

#[test]
fn an_erasure_claim_finishes_legacy_frame_obligations_beyond_the_live_work_cap() {
    let (_temp, mut hub) = fixture();
    let desk = WorkEnvironmentId::from(90);
    let frames = crate::WorkFrameStore::new(root(&hub).join("work-frames"));
    let source = frame(WorkId::from(u128::MAX), 1);
    frames.put(P1.into(), &source, &png(3, 2)).unwrap();
    let files = hub.desk_files().unwrap();
    let conn = hub.profile_conn(P1.into()).unwrap();
    conn.execute(
        "INSERT INTO desk_erasure VALUES (?1,1,0,1)",
        [desk.to_string()],
    )
    .unwrap();
    conn.execute(
        "WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<?2)
        INSERT INTO desk_erasure_works SELECT ?1,printf('%026d',i),1 FROM n",
        params![desk.to_string(), MAX_WORKS_PER_PROFILE],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO desk_erasure_works VALUES (?1,?2,1)",
        params![desk.to_string(), source.work.to_string()],
    )
    .unwrap();
    let done = finish_files(Some((&files.0, &files.1)), P1.into(), conn, desk).unwrap();
    assert!(
        !done
            || frames
                .read(P1.into(), source.attempt, source.step)
                .is_none(),
        "a completed file obligation still owns a frame"
    );
}

#[test]
fn a_reused_work_id_does_not_assign_a_previous_incarnations_frame() {
    let (_temp, mut hub) = fixture();
    let work = objective(&mut hub, P1, 70);
    let original = desk_with_objective(&mut hub, work.id);
    let frames = crate::WorkFrameStore::new(root(&hub).join("work-frames"));
    let source = frame(work.id, 1);
    frames.put(P1.into(), &source, &png(3, 2)).unwrap();
    STOP_AFTER_ERASURE_COMMIT.with(|stop| stop.set(true));
    erased(delete_current(&mut hub, &original));
    let replacement = objective(&mut hub, P1, 70);
    let new_desk = desk_with_objective(&mut hub, replacement.id);
    call(&mut hub, P1, DeskCall::ImportFrames).unwrap();
    let DeskReply::Pictures(entries) = call(
        &mut hub,
        P1,
        DeskCall::PictureList {
            environment: new_desk.id,
        },
    )
    .unwrap() else {
        panic!("picture list")
    };
    assert!(
        entries.is_empty(),
        "no frame was captured for the replacement work"
    );
}

#[test]
fn v42_completed_media_flags_are_reconciled_before_v43_discards_custody() {
    let mut conn = v41();
    let migrations = crate::migrations::PROFILE;
    let v43 = migrations.iter().position(|m| m.version == 43).unwrap();
    crate::migrations::apply(&mut conn, &migrations[..v43]).unwrap();
    let desk = WorkEnvironmentId::from(90).to_string();
    let work = WorkId::from(70).to_string();
    conn.execute("INSERT INTO desk_erasure VALUES (?1,1,0,1)", [&desk])
        .unwrap();
    conn.execute(
        "INSERT INTO desk_erasure_works VALUES (?1,?2)",
        params![desk, work],
    )
    .unwrap();
    crate::migrations::apply(&mut conn, migrations).unwrap();
    let guarded: bool = conn.query_row("SELECT e.works_done=0 AND w.media_done=0 FROM desk_erasure e JOIN desk_erasure_works w USING(environment_id)",[],|r|r.get(0)).unwrap();
    assert!(
        guarded,
        "the old default build could mark works_done without purging protected storage"
    );
}

#[test]
fn a_search_version_with_conflicting_duplicate_fields_cannot_replace_the_map() {
    let (_temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    save_search_on(&mut hub, &desk, 1, "saved");
    let mut replacement = search(1, "replacement");
    if let Ok(body) = DeskSearchBody::new(r#"{"v":0,"v":1}"#.into()) {
        replacement.body = body;
        let _ = call(
            &mut hub,
            P1,
            DeskCall::SearchSave {
                environment: desk.id,
                search: replacement,
            },
        );
    }
    assert_eq!(record(&mut hub, &desk).searches[0].text, "saved");
}

#[test]
fn a_degraded_restore_withholds_automatic_erasure_in_healthy_profiles() {
    let (temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 4);
    save_search_on(&mut hub, &desk, 1, "retained");
    hub.save(&sessions(&[(3, P1), (5, P2)])).unwrap();
    hub.profile_conn(P2.into())
        .unwrap()
        .pragma_update(None, "user_version", 99)
        .unwrap();
    drop(hub);
    let mut hub = open(temp.path());
    assert_eq!(hub.degraded_profile_ids(), vec![ProfileId::from(P2)]);
    let _ = call(&mut hub, P1, DeskCall::ForgetMissingSpaces);
    assert!(
        desk_row(&mut hub, P1, desk.id),
        "startup reported a degraded restore"
    );
}

#[test]
fn a_repaired_restore_withholds_empty_desk_tidying_too() {
    let (temp, mut hub) = fixture();
    let behind = new_desk(&mut hub, P1, 4);
    let _selected = new_desk(&mut hub, P1, 4);
    let mut damaged = sessions(&[(3, P1), (4, P1), (5, P2)]);
    damaged.spaces[1].profile = 99.into();
    hub.meta
        .execute(
            "UPDATE session_snapshot SET data=?1",
            [serde_json::to_string(&damaged).unwrap()],
        )
        .unwrap();
    drop(hub);
    let mut hub = open(temp.path());
    assert!(hub.pending_session_backup.is_some());
    let _ = call(&mut hub, P1, DeskCall::RemoveUntouched { keep: vec![] });
    assert!(
        desk_row(&mut hub, P1, behind.id),
        "all startup erasure needs a complete restore"
    );
}

#[test]
fn closing_a_saved_page_preserves_its_delete_confirmation() {
    let (_temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    let mut p = page(12, None, "Saved page");
    p.tab = Some(1.into());
    call(
        &mut hub,
        P1,
        DeskCall::PageSave {
            environment: desk.id,
            page: p.clone(),
        },
    )
    .unwrap();
    let before = record(&mut hub, &desk);
    call(
        &mut hub,
        P1,
        DeskCall::PageClose {
            environment: desk.id,
            page: p.id,
            closed_ms: p.opened_ms + 1,
        },
    )
    .unwrap();
    let after = record(&mut hub, &desk);
    assert_eq!(after.pages.len(), 1);
    assert_eq!(after.pages[0].id, p.id);
    assert_eq!(after.pages[0].closed_ms, Some(p.opened_ms + 1));
    assert_eq!(after.pages[0].tab, None);
    assert_eq!(after.revision, before.revision);
    let erasure = erased(call(
        &mut hub,
        P1,
        DeskCall::Delete {
            id: desk.id,
            space: desk.space,
            expected: before.revision,
        },
    ));
    assert_eq!(erasure.desks, vec![desk.id]);
    assert_eq!(count(&mut hub, P1, "SELECT count(*) FROM desk_pages"), 0);
}

#[test]
fn rebinding_a_tab_preserves_the_original_desks_delete_confirmation() {
    let (_temp, mut hub) = fixture();
    let old = new_desk(&mut hub, P1, 3);
    let new = new_desk(&mut hub, P1, 3);
    let mut p = page(12, None, "Saved page");
    p.tab = Some(1.into());
    call(
        &mut hub,
        P1,
        DeskCall::PageSave {
            environment: old.id,
            page: p.clone(),
        },
    )
    .unwrap();
    let before = record(&mut hub, &old);
    p.id = 13.into();
    call(
        &mut hub,
        P1,
        DeskCall::PageSave {
            environment: new.id,
            page: p,
        },
    )
    .unwrap();
    let after = record(&mut hub, &old);
    assert_eq!(after.pages.len(), 1);
    assert_eq!(after.pages[0].id, before.pages[0].id);
    assert_eq!(after.pages[0].tab, None);
    assert_eq!(after.revision, before.revision);
    let erasure = erased(call(
        &mut hub,
        P1,
        DeskCall::Delete {
            id: old.id,
            space: old.space,
            expected: before.revision,
        },
    ));
    assert_eq!(erasure.desks, vec![old.id]);
    let remaining = record(&mut hub, &new);
    assert_eq!(remaining.pages.len(), 1);
    assert_eq!(remaining.pages[0].id, DeskPageId::from(13));
    assert_eq!(remaining.pages[0].tab, Some(1.into()));
    assert_eq!(count(&mut hub, P1, "SELECT count(*) FROM desk_pages"), 1);
}

#[test]
fn a_migrated_desk_with_conflicting_space_ownership_stays_unindexed() {
    let mut conn = v41();
    let desk = WorkEnvironmentSnapshot::create(1.into(), P1.into(), 3.into(), "Saved desk".into())
        .unwrap();
    legacy(&conn, &desk);
    conn.execute(
        "UPDATE work_environments SET space_id=?1",
        [SpaceId::from(4).to_string()],
    )
    .unwrap();
    crate::migrations::apply(&mut conn, crate::migrations::PROFILE).unwrap();
    assert!(
        !conn
            .query_row(
                "SELECT indexed FROM work_environments WHERE id=?1",
                [desk.id.to_string()],
                |r| r.get::<_, bool>(0)
            )
            .unwrap(),
        "the normal desk reader rejects this identity mismatch"
    );
}

#[test]
fn generation_exhaustion_withholds_new_desks_from_automatic_erasure() {
    let (temp, hub) = fixture();
    hub.meta
        .execute("UPDATE state SET desk_generation=?1 WHERE id=1", [i64::MAX])
        .unwrap();
    drop(hub);
    let mut hub = open(temp.path());
    let fresh = new_desk(&mut hub, P1, 6);
    hub.save(&sessions(&[(3, P1), (5, P2)])).unwrap();
    let _ = call_with(
        &mut hub,
        P1,
        DeskCall::DeleteSpace { space: fresh.space },
        false,
    );
    assert!(desk_row(&mut hub, P1, fresh.id));
    erased(delete_current(&mut hub, &fresh));
}

#[test]
fn a_search_save_retry_after_desk_erasure_cannot_recreate_its_desk() {
    let (temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    save_search_on(&mut hub, &desk, 1, "saved");
    erased(delete_current(&mut hub, &desk));
    drop(hub);
    let mut hub = open(temp.path());
    let result = call(
        &mut hub,
        P1,
        DeskCall::SearchSave {
            environment: desk.id,
            search: search(1, "saved"),
        },
    );
    assert_eq!(result.unwrap_err(), WorkError::NotFound);
    assert_eq!(count(&mut hub, P1, "SELECT count(*) FROM desk_searches"), 0);
}

#[test]
fn reopening_before_erasure_keeps_the_identity_of_an_acknowledged_import() {
    let (temp, mut hub) = fixture();
    let request = "fixture-old-import";
    let ResourceResponse::Applied { record, .. } = hub.import_media(P1.into(), fetched(request))
    else {
        panic!("import")
    };
    let desk = new_desk(&mut hub, P1, 3);
    let desk = add(
        &mut hub,
        &desk,
        WorkEnvironmentReference::Resource {
            resource: ResourceId::parse(&record.id).unwrap(),
        },
    )
    .unwrap();
    sql(&mut hub,P1,"WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<1000)
        INSERT INTO user_resource_receipts(request_id,digest,retained,resource_id,revision) SELECT printf('fixture-receipt-%05d',i),zeroblob(32),0,?1,i+1 FROM n", &[&record.id]);
    drop(hub);
    let mut hub = open(temp.path());
    erased(delete_current(&mut hub, &desk));
    let conn = hub.profile_conn(P1.into()).unwrap();
    assert!(
        erased_request(conn, request).unwrap().is_some(),
        "the original create receipt must survive rotation while its resource is live"
    );
}

#[test]
fn a_prior_incarnations_delete_confirmation_is_not_reissued_on_restore() {
    let (temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    save_search_on(&mut hub, &desk, 1, "earlier");
    let first = record(&mut hub, &desk);
    STOP_AFTER_ERASURE_COMMIT.with(|stop| stop.set(true));
    erased(delete_current(&mut hub, &desk));
    drop(hub);
    let mut hub = open(temp.path());
    let generation = hub.desk_generation.unwrap();
    let conn = hub.profile_conn(P1.into()).unwrap();
    legacy(conn, &desk);
    conn.execute(
        "UPDATE work_environments SET created_gen=?1 WHERE id=?2",
        params![generation, desk.id.to_string()],
    )
    .unwrap();
    save_search_on(&mut hub, &desk, 2, "later");
    let tx = hub.profile_conn(P1.into()).unwrap().transaction().unwrap();
    let stale = select_doomed(
        &tx,
        &Doomed::One {
            id: desk.id,
            space: desk.space,
            expected: first.revision,
        },
    );
    assert!(
        matches!(stale, Err(WorkError::Conflict)) || stale.is_ok_and(|(ids, _, _)| ids.is_empty()),
        "a restored identity received the earlier incarnation's delete token"
    );
}

#[test]
fn row_entry_text_counts_against_the_page_payload_budget() {
    let (_temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    save_search_on(&mut hub, &desk, 1, "one");
    let mut p = page(1, Some(1), "item");
    p.row = Some(PageRow {
        slot: 0,
        entry: "x".into(),
    });
    call(
        &mut hub,
        P1,
        DeskCall::PageSave {
            environment: desk.id,
            page: p.clone(),
        },
    )
    .unwrap();
    let used = |hub: &mut Hub| count(hub, P1, "SELECT bytes FROM desk_payload_usage WHERE id=1");
    let before = used(&mut hub);
    p.row.as_mut().unwrap().entry = "x".repeat(MAX_DESK_ROW_ENTRY_BYTES);
    call(
        &mut hub,
        P1,
        DeskCall::PageSave {
            environment: desk.id,
            page: p,
        },
    )
    .unwrap();
    assert_eq!(
        used(&mut hub) - before,
        (MAX_DESK_ROW_ENTRY_BYTES - 1) as i64
    );
}

#[test]
fn an_unreadable_receipt_ledger_reports_uncertain_custody() {
    let (_temp, mut hub) = fixture();
    sql(
        &mut hub,
        P1,
        "INSERT INTO settings(key,value) VALUES (?1,'[')",
        &[&ERASED_REQUESTS_KEY],
    );
    assert!(
        erased_request(hub.profile_conn(P1.into()).unwrap(), "fixture-old-import").is_err(),
        "a storage decoding failure must not establish a negative lookup"
    );
}

#[test]
fn reopening_selects_the_committed_picture_and_reclaims_the_other_version() {
    let (temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    save_search_on(&mut hub, &desk, 1, "picture");
    let node = DeskPictureNode::Results {
        search: SearchId(1),
    };
    let original = png(3, 2);
    let replacement = png(4, 3);
    let name = put(&mut hub, &desk, node.clone(), original.clone()).unwrap();
    let (files, _) = hub.desk_files().unwrap();
    files
        .write(
            desk.profile,
            desk.id,
            &name,
            DeskPictureMime::Png,
            1,
            &replacement,
        )
        .unwrap();
    let pending = desk_dir(&hub, P1, desk.id).join(format!("{}.1.png", name.as_str()));
    assert!(pending.exists());
    drop(hub);
    let mut hub = open(temp.path());
    hub.profile_conn(P1.into()).unwrap();
    assert_eq!(
        picture(&mut hub, desk.id, name.clone()),
        Some(original.clone())
    );
    assert!(!pending.exists());
    put(&mut hub, &desk, node, replacement.clone()).unwrap();
    // The SQL pointer was committed, but retiring version zero was interrupted.
    files
        .write(
            desk.profile,
            desk.id,
            &name,
            DeskPictureMime::Png,
            0,
            &original,
        )
        .unwrap();
    drop(hub);
    let mut hub = open(temp.path());
    hub.profile_conn(P1.into()).unwrap();
    assert_eq!(picture(&mut hub, desk.id, name.clone()), Some(replacement));
    assert!(!picture_path(&hub, P1, desk.id, &name).exists());
}

#[test]
fn an_interrupted_frame_unlink_retires_the_remaining_sidecar_on_retry() {
    let (temp, mut hub) = fixture();
    let work = objective(&mut hub, P1, 70);
    let desk = desk_with_objective(&mut hub, work.id);
    let source = frame(work.id, 1);
    let frames = crate::WorkFrameStore::new(root(&hub).join("work-frames"));
    let pixels = png(3, 2);
    frames.put(P1.into(), &source, &pixels).unwrap();
    let name = seed_committed_legacy_picture(&mut hub, &desk, &source, &pixels);
    let sidecar = root(&hub)
        .join("work-frames")
        .join(desk.profile.to_string())
        .join(format!("{}-{}.json", source.attempt, source.step));
    std::fs::remove_file(sidecar.with_extension("png")).unwrap();
    drop(hub);
    let mut hub = open(temp.path());
    hub.profile_conn(P1.into()).unwrap();
    assert_eq!(picture(&mut hub, desk.id, name), Some(pixels));
    let _ = call(&mut hub, P1, DeskCall::ImportFrames);
    assert!(
        !sidecar.exists(),
        "all destination pixels were committed and the source PNG unlink had finished"
    );
}

#[test]
fn automatic_space_cleanup_retains_an_unindexed_legacy_body_for_recovery() {
    let (_temp, mut hub) = fixture();
    let healthy = new_desk(&mut hub, P1, 4);
    let damaged = WorkEnvironmentId::from(90);
    sql(&mut hub,P1,"INSERT INTO work_environments(id,space_id,revision,view_revision,body,view,indexed,created_gen)
        VALUES (?1,?2,1,1,CAST(X'ff' AS TEXT),'{}',0,0)", &[&damaged.to_string(),&healthy.space.to_string()]);
    hub.save(&sessions(&[(3, P1), (5, P2)])).unwrap();
    let _ = call_with(
        &mut hub,
        P1,
        DeskCall::DeleteSpace {
            space: healthy.space,
        },
        false,
    );
    assert!(!desk_row(&mut hub, P1, healthy.id));
    let held: Option<String> = hub
        .profile_conn(P1.into())
        .unwrap()
        .query_row(
            "SELECT hex(body) FROM work_environments WHERE id=?1",
            [damaged.to_string()],
            |r| r.get(0),
        )
        .optional()
        .unwrap();
    assert_eq!(
        held.as_deref(),
        Some("FF"),
        "the unreadable row was set aside by migration"
    );
}

#[test]
fn missing_space_tidy_requires_creation_before_the_process_open_generation() {
    let (_temp, mut hub) = fixture();
    hub.desk_epoch_ms = now_ms().unwrap() + 60_000;
    let desk = new_desk(&mut hub, P1, 6);
    save_search_on(&mut hub, &desk, 1, "current process");
    hub.save(&sessions(&[(3, P1), (4, P1), (5, P2), (8, P2)]))
        .unwrap();
    let _ = call(&mut hub, P1, DeskCall::ForgetMissingSpaces);
    assert!(
        desk_row(&mut hub, P1, desk.id),
        "another profile's save and a backward clock made this new desk eligible"
    );
}

#[cfg(feature = "work-execution")]
#[test]
fn repairing_the_last_uncertain_owner_resumes_record_media_cleanup() {
    let (temp, mut hub) = fixture();
    let work = objective(&mut hub, P1, 70);
    let desk = desk_with_objective(&mut hub, work.id);
    seed_work_picture(&mut hub, &work);
    let object = ResourceId::generate().to_string();
    sql(&mut hub,P1,"INSERT INTO user_resources(id,kind,revision,title,pinned,trashed,created_at,updated_at,body,search_text) VALUES (?1,'object',1,'Damaged object',0,0,1,1,?2,'')",
        &[&object,&format!("{{\"work\":\"{}\"", work.id)]);
    erased(delete_current(&mut hub, &desk));
    assert_eq!(protected_picture_count(&hub, &work), 1);
    sql(
        &mut hub,
        P1,
        "DELETE FROM user_resources WHERE id=?1",
        &[&object],
    );
    drop(hub);
    let mut hub = open(temp.path());
    hub.profile_conn(P1.into()).unwrap();
    let owed = count(
        &mut hub,
        P1,
        "SELECT count(*) FROM desk_erasure_works WHERE media_done=0",
    );
    assert!(
        protected_picture_count(&hub, &work) == 0 || owed > 0,
        "the picture has neither an owner nor a cleanup obligation"
    );
}
