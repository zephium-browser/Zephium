use super::*;

#[test]
fn profile_v44_reconciles_v43_rows_and_rolls_back_an_interruption() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profile-v43.sqlite");
    let migrations = crate::migrations::PROFILE;
    let v44 = migrations
        .iter()
        .position(|step| step.version == 44)
        .unwrap();
    let migrations = &migrations[..=v44];
    let mut conn = Connection::open(&path).unwrap();
    crate::migrations::apply(&mut conn, &migrations[..v44]).unwrap();

    let desk =
        WorkEnvironmentSnapshot::create(1.into(), P1.into(), 3.into(), "Original".into()).unwrap();
    let damaged =
        WorkEnvironmentSnapshot::create(2.into(), P1.into(), 3.into(), "Damaged".into()).unwrap();
    legacy(&conn, &desk);
    legacy(&conn, &damaged);
    conn.execute(
        "UPDATE work_environments SET body=CAST(X'FF' AS TEXT) WHERE id=?1",
        [damaged.id.to_string()],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO desk_searches VALUES ('0000000000000001',?1,'one','other','google',1,'{\"v\":1}')",
        [desk.id.to_string()],
    ).unwrap();
    conn.execute(
        "INSERT INTO desk_pages(id,environment_id,search_id,row_slot,row_entry,url,title,host,opened_ms)
         VALUES (?1,?2,'0000000000000001',0,'entry','https://example.com','Title','example.com',1)",
        params![DeskPageId::from(3).to_string(), desk.id.to_string()],
    ).unwrap();
    let usage = |conn: &Connection| -> i64 {
        conn.query_row("SELECT bytes FROM desk_payload_usage", [], |row| row.get(0))
            .unwrap()
    };
    let old_usage = usage(&conn);
    let journal = WorkEnvironmentId::from(4).to_string();
    conn.execute("INSERT INTO desk_erasure VALUES (?1,1,0,1)", [&journal])
        .unwrap();
    conn.execute(
        "INSERT INTO desk_erasure_works VALUES (?1,?2,0)",
        params![journal, WorkId::from(5).to_string()],
    )
    .unwrap();
    conn.execute_batch(
        "CREATE TEMP TRIGGER interrupted BEFORE UPDATE ON work_environments
         BEGIN SELECT RAISE(ABORT,'fixture interruption'); END;",
    )
    .unwrap();
    assert!(crate::migrations::apply(&mut conn, migrations).is_err());
    assert_eq!(
        crate::migrations::validate_current(&conn, &migrations[..v44]).unwrap(),
        43
    );
    assert_eq!(usage(&conn), old_usage);
    drop(conn);
    for _ in 0..2 {
        let mut conn = Connection::open(&path).unwrap();
        crate::migrations::apply(&mut conn, migrations).unwrap();
        assert_eq!(
            crate::migrations::validate_current(&conn, migrations).unwrap(),
            44
        );
        assert_eq!(usage(&conn), old_usage + 5);
        assert_eq!(
            conn.query_row(
                "SELECT hex(body),indexed FROM work_environments WHERE id=?1",
                [damaged.id.to_string()],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, bool>(1)?)),
            )
            .unwrap(),
            ("FF".into(), false),
        );
        assert!(!conn
            .query_row(
                "SELECT works_done FROM desk_erasure WHERE environment_id=?1",
                [&journal],
                |row| row.get::<_, bool>(0),
            )
            .unwrap());
    }
}

#[test]
fn recovered_scope_is_rechecked_before_a_durable_hold_is_released() {
    let (temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 4);
    hold_desk_inventory(&hub.meta).unwrap();
    hub.save(&sessions(&[(3, P1), (5, P2)])).unwrap();
    drop(hub);

    let mut hub = open(temp.path());
    assert!(desk_inventory_held(&hub.meta).unwrap());
    assert!(desk_row(&mut hub, P1, desk.id));
    hub.save(&sessions(&[(3, P1), (4, P1), (5, P2)])).unwrap();
    drop(hub);

    let hub = open(temp.path());
    assert!(!desk_inventory_held(&hub.meta).unwrap());
    let recorded: String = hub
        .meta
        .query_row(
            "SELECT value FROM settings WHERE key='desk_inventory_reconciled_generation'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(
        Some(recorded.parse::<i64>().unwrap()),
        hub.desk_session_generation
    );
}

#[test]
fn a_late_legacy_frame_stays_out_of_the_reused_works_desk() {
    let (temp, mut hub) = fixture();
    let work = objective(&mut hub, P1, 70);
    let desk = new_desk(&mut hub, P1, 3);
    let desk = add(
        &mut hub,
        &desk,
        WorkEnvironmentReference::Objective { objective: work.id },
    )
    .unwrap();
    assert_eq!(erased(delete_current(&mut hub, &desk)).works, vec![work.id]);
    drop(hub);

    let mut hub = open(temp.path());
    let replacement = objective(&mut hub, P1, 70);
    let new_desk = new_desk(&mut hub, P1, 3);
    let new_desk = add(
        &mut hub,
        &new_desk,
        WorkEnvironmentReference::Objective {
            objective: replacement.id,
        },
    )
    .unwrap();
    let source = crate::WorkFrameRecord {
        work: work.id,
        execution: 1.into(),
        attempt: 2.into(),
        step: 3.into(),
        url: "https://example.com/".into(),
        generation: 1,
        width: 3,
        height: 2,
    };
    let frames = crate::WorkFrameStore::new(root(&hub).join("work-frames"));
    let pixels = png(3, 2);
    frames.put(P1.into(), &source, &pixels).unwrap();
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
    assert!(entries.is_empty());
    assert_eq!(
        frames.read(P1.into(), source.attempt, source.step),
        Some(pixels)
    );
}

#[test]
fn a_retired_import_generation_refuses_opaque_equal_and_older_identities() {
    let (_temp, mut hub) = fixture();
    let ledger = ErasedRequests {
        receipts: Vec::new(),
        retired_generation: Some(100),
    };
    let conn = hub.profile_conn(P1.into()).unwrap();
    conn.execute(
        "INSERT INTO settings(key,value) VALUES (?1,?2)",
        params![ERASED_REQUESTS_KEY, serde_json::to_string(&ledger).unwrap()],
    )
    .unwrap();
    let generated = |time: u128| {
        format!(
            "media-admit-{}",
            zephium_core::ids::ResourceId::from(time << 80)
        )
    };
    for request in [
        "old-opaque-request".to_owned(),
        generated(99),
        generated(100),
    ] {
        assert!(matches!(
            erased_request(conn, &request).unwrap(),
            Some(ErasedRequest::Retired)
        ));
    }
    assert!(erased_request(conn, &generated(101)).unwrap().is_none());
}

#[test]
fn a_semantic_edit_refuses_the_combined_confirmation_ceiling() {
    let (_temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    sql(
        &mut hub,
        P1,
        "UPDATE work_environments SET content_writes=?1 WHERE id=?2",
        &[&(i64::MAX - 1), &desk.id.to_string()],
    );
    assert!(matches!(
        change(
            &mut hub,
            &desk,
            WorkEnvironmentEdit::Rename {
                title: "Changed".into()
            }
        ),
        Err(WorkError::Capacity)
    ));
    assert_eq!(erased(delete_current(&mut hub, &desk)).desks, vec![desk.id]);
}

#[test]
fn an_uncertain_desk_owner_leaves_a_recheckable_journal_entry() {
    let (temp, mut hub) = fixture();
    let work = objective(&mut hub, P1, 70);
    let source = new_desk(&mut hub, P1, 3);
    let source = add(
        &mut hub,
        &source,
        WorkEnvironmentReference::Objective { objective: work.id },
    )
    .unwrap();
    let uncertain = new_desk(&mut hub, P1, 4);
    sql(
        &mut hub,
        P1,
        "UPDATE work_environments SET indexed=0 WHERE id=?1",
        &[&uncertain.id.to_string()],
    );
    assert!(erased(delete_current(&mut hub, &source)).files_pending);
    drop(hub);

    let mut hub = open(temp.path());
    let conn = hub.profile_conn(P1.into()).unwrap();
    assert!(!held_refs(conn, &held_refs_key(source.id))
        .unwrap()
        .is_empty());
    assert!(work_exists(&mut hub, P1, work.id));
    add(
        &mut hub,
        &uncertain,
        WorkEnvironmentReference::Objective { objective: work.id },
    )
    .unwrap();
    let conn = hub.profile_conn(P1.into()).unwrap();
    assert!(held_refs(conn, &held_refs_key(source.id))
        .unwrap()
        .is_empty());
    assert!(work_exists(&mut hub, P1, work.id));
}
