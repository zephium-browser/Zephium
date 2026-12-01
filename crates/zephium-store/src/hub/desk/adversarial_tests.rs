use super::*;

fn desk_with_objective(hub: &mut Hub, work: WorkId) -> WorkEnvironmentSnapshot {
    let desk = new_desk(hub, P1, 3);
    add(
        hub,
        &desk,
        WorkEnvironmentReference::Objective { objective: work },
    )
    .unwrap()
}

fn frame(work: WorkId, number: u128) -> crate::WorkFrameRecord {
    crate::WorkFrameRecord {
        work,
        execution: 1.into(),
        attempt: number.into(),
        step: number.into(),
        url: "https://example.com/".into(),
        generation: 1,
        width: 3,
        height: 2,
    }
}

fn frame_node(record: &crate::WorkFrameRecord) -> DeskPictureNode {
    DeskPictureNode::Frame {
        attempt: record.attempt,
        step: record.step,
    }
}

fn picture(hub: &mut Hub, desk: WorkEnvironmentId, name: DeskPictureName) -> Option<Vec<u8>> {
    match call(
        hub,
        P1,
        DeskCall::PictureRead {
            environment: desk,
            name,
        },
    ) {
        Ok(DeskReply::Picture { bytes, .. }) => Some(bytes.0),
        Err(WorkError::NotFound) => None,
        other => panic!("unexpected picture read {other:?}"),
    }
}

fn seed_committed_legacy_picture(
    hub: &mut Hub,
    desk: &WorkEnvironmentSnapshot,
    record: &crate::WorkFrameRecord,
    pixels: &[u8],
) -> DeskPictureName {
    let node = frame_node(record);
    let name = DeskPictureName::of(&node).unwrap();
    let (pictures, _) = hub.desk_files().unwrap();
    put_picture(
        &pictures,
        desk.profile,
        hub.profile_conn(desk.profile).unwrap(),
        PictureWrite {
            desk: desk.id,
            name: &name,
            node: &node.key().unwrap(),
            mime: DeskPictureMime::Png,
            bytes: pixels.len(),
            allow_eviction: true,
        },
        pixels,
    )
    .unwrap();
    name
}

#[test]
fn legacy_shared_frame_survives_deleting_the_most_recent_owner() {
    let (_temp, mut hub) = fixture();
    let work = objective(&mut hub, P1, 70);
    let a = desk_with_objective(&mut hub, work.id);
    let b = new_desk(&mut hub, P1, 4);
    share_legacy(&mut hub, &b, work.id);
    let frames = crate::WorkFrameStore::new(root(&hub).join("work-frames"));
    let record = frame(work.id, 1);
    let pixels = png(3, 2);
    frames.put(P1.into(), &record, &pixels).unwrap();
    let DeskReply::Owner(Some(owner)) =
        call(&mut hub, P1, DeskCall::OwnerOf { objective: work.id }).unwrap()
    else {
        panic!("owner")
    };
    let (removed, kept) = if owner == a.id { (&a, &b) } else { (&b, &a) };
    let _ = call(&mut hub, P1, DeskCall::ImportFrames);
    erased(delete_current(&mut hub, removed));
    assert!(work_exists(&mut hub, P1, work.id));
    let name = DeskPictureName::of(&frame_node(&record)).unwrap();
    let surviving = picture(&mut hub, kept.id, name)
        .or_else(|| frames.read(P1.into(), record.attempt, record.step));
    assert_eq!(surviving, Some(pixels));
}

#[test]
fn a_legacy_cached_frame_does_not_change_what_a_delete_confirms() {
    let (_temp, mut hub) = fixture();
    let work = objective(&mut hub, P1, 70);
    let desk = desk_with_objective(&mut hub, work.id);
    let expected = read_confirmation(&mut hub, &desk).unwrap();
    let frames = crate::WorkFrameStore::new(root(&hub).join("work-frames"));
    frames
        .put(P1.into(), &frame(work.id, 1), &png(3, 2))
        .unwrap();
    assert_eq!(
        erased(delete_confirmed(&mut hub, &desk, expected)).works,
        vec![work.id]
    );
    assert!(frames.list(P1.into(), work.id).is_empty());
}

#[test]
fn a_new_protected_work_picture_requires_a_new_delete_confirmation() {
    let (_temp, mut hub) = fixture();
    let work = objective(&mut hub, P1, 70);
    let desk = desk_with_objective(&mut hub, work.id);
    let expected = read_confirmation(&mut hub, &desk).unwrap();
    seed_work_picture(&mut hub, &work);
    assert_eq!(
        delete_confirmed(&mut hub, &desk, expected).err(),
        Some(WorkError::Conflict)
    );
    assert_eq!(protected_picture_count(&hub, &work), 1);
    assert_eq!(erased(delete_current(&mut hub, &desk)).works, vec![work.id]);
    assert_eq!(protected_picture_count(&hub, &work), 0);
}

#[test]
fn live_legacy_frame_outside_new_dimension_limit_is_retained() {
    let (_temp, mut hub) = fixture();
    let work = objective(&mut hub, P1, 70);
    let desk = desk_with_objective(&mut hub, work.id);
    let frames = crate::WorkFrameStore::new(root(&hub).join("work-frames"));
    let mut record = frame(work.id, 1);
    record.width = MAX_DESK_PICTURE_DIMENSION + 1;
    record.height = 1;
    let pixels = png(record.width, record.height);
    frames.put(P1.into(), &record, &pixels).unwrap();
    let _ = call(&mut hub, P1, DeskCall::ImportFrames);
    let original = frames.read(P1.into(), record.attempt, record.step);
    let converted = picture(
        &mut hub,
        desk.id,
        DeskPictureName::of(&frame_node(&record)).unwrap(),
    );
    assert!(original == Some(pixels) || converted.is_some());
}

#[test]
fn frame_import_retries_a_refused_destination() {
    let (_temp, mut hub) = fixture();
    let work = objective(&mut hub, P1, 70);
    let desk = desk_with_objective(&mut hub, work.id);
    let frames = crate::WorkFrameStore::new(root(&hub).join("work-frames"));
    let record = frame(work.id, 1);
    frames.put(P1.into(), &record, &png(3, 2)).unwrap();
    hub.profile_conn(P1.into()).unwrap().execute_batch(
        "CREATE TEMP TRIGGER refuse_import BEFORE INSERT ON desk_pictures BEGIN SELECT RAISE(ABORT,'fixture'); END;"
    ).unwrap();
    let result = call(&mut hub, P1, DeskCall::ImportFrames);
    assert!(
        matches!(result, Err(_) | Ok(DeskReply::Imported { more: true, .. })),
        "import reported completion: {result:?}"
    );
    hub.profile_conn(P1.into())
        .unwrap()
        .execute_batch("DROP TRIGGER refuse_import")
        .unwrap();
    call(&mut hub, P1, DeskCall::ImportFrames).unwrap();
    assert!(picture(
        &mut hub,
        desk.id,
        DeskPictureName::of(&frame_node(&record)).unwrap()
    )
    .is_some());
}

#[test]
fn refused_picture_replacement_preserves_the_previous_pixels() {
    let (_temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    save_search_on(&mut hub, &desk, 7, "saved");
    let node = DeskPictureNode::Results {
        search: SearchId(7),
    };
    let original = png(3, 2);
    let name = put(&mut hub, &desk, node.clone(), original.clone()).unwrap();
    hub.profile_conn(P1.into()).unwrap().execute_batch(
        "CREATE TEMP TRIGGER refuse_replacement BEFORE UPDATE ON desk_pictures BEGIN SELECT RAISE(ABORT,'fixture'); END;"
    ).unwrap();
    assert!(put(&mut hub, &desk, node, png(30, 20)).is_err());
    assert_eq!(picture(&mut hub, desk.id, name), Some(original));
}

#[test]
fn open_refreshes_the_desk_before_its_first_retention_sweep() {
    let (temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    let path = pictured(&mut hub, &desk, 7);
    sql(
        &mut hub,
        P1,
        "UPDATE work_environments SET opened_ms=1 WHERE id=?1",
        &[&desk.id.to_string()],
    );
    drop(hub);
    let mut hub = open(temp.path());
    environment(&mut hub, P1, WorkEnvironmentCall::Open { id: desk.id }).unwrap();
    assert!(path.is_file(), "the first request opened this desk");
}

#[test]
fn a_newly_selected_desk_survives_a_stale_front_list() {
    let (_temp, mut hub) = fixture();
    let previous = new_desk(&mut hub, P1, 3);
    let current = new_desk(&mut hub, P1, 3);
    sql(
        &mut hub,
        P1,
        "UPDATE work_environments SET created_ms=1",
        &[],
    );
    environment(&mut hub, P1, WorkEnvironmentCall::Open { id: current.id }).unwrap();
    let _ = call(
        &mut hub,
        P1,
        DeskCall::RemoveUntouched {
            keep: vec![previous.id],
        },
    );
    assert!(desk_row(&mut hub, P1, current.id));
}

#[test]
fn a_repaired_session_does_not_authorize_missing_space_erasure() {
    let (temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 4);
    save_search_on(&mut hub, &desk, 7, "saved");
    sql(
        &mut hub,
        P1,
        "UPDATE work_environments SET created_ms=1",
        &[],
    );
    let mut partial = sessions(&[(3, P1), (4, P1), (5, P2)]);
    partial.spaces[1].profile = 99.into();
    hub.meta
        .execute(
            "UPDATE session_snapshot SET data=?1 WHERE id=1",
            [serde_json::to_string(&partial).unwrap()],
        )
        .unwrap();
    drop(hub);
    let mut hub = open(temp.path());
    assert!(hub.pending_session_backup.is_some());
    assert!(!hub.session_scopes.contains(&(P1.into(), 4.into())));
    let _ = call(&mut hub, P1, DeskCall::ForgetMissingSpaces);
    assert!(desk_row(&mut hub, P1, desk.id));
}

#[test]
fn a_backward_clock_does_not_age_a_desk_past_the_startup_boundary() {
    let (_temp, mut hub) = fixture();
    hub.desk_epoch_ms = now_ms().unwrap() + 60_000;
    let desk = new_desk(&mut hub, P1, 6);
    save_search_on(&mut hub, &desk, 7, "saved");
    let _ = call(&mut hub, P1, DeskCall::ForgetMissingSpaces);
    assert!(desk_row(&mut hub, P1, desk.id));
}

#[test]
fn a_delete_confirmed_before_a_new_search_preserves_that_search() {
    let (_temp, mut hub) = fixture();
    let old = new_desk(&mut hub, P1, 3);
    let expected = read_confirmation(&mut hub, &old).unwrap();
    save_search_on(&mut hub, &old, 7, "later work");
    assert_eq!(
        delete_confirmed(&mut hub, &old, expected).err(),
        Some(WorkError::Conflict)
    );
    assert!(desk_row(&mut hub, P1, old.id));
}

#[test]
fn file_cleanup_makes_progress_beyond_one_restart_batch() {
    let (temp, mut hub) = fixture();
    for n in 1..=MAX_DESKS_PER_ERASURE + 1 {
        let id = WorkEnvironmentId::from(n as u128);
        sql(&mut hub, P1, "INSERT INTO desk_erasure(environment_id,recorded_ms,files_done,works_done) VALUES (?1,1,0,1)", &[&id.to_string()]);
    }
    drop(hub);
    let mut hub = open(temp.path());
    for _ in 0..4 {
        hub.profile_conn(P1.into()).unwrap();
    }
    assert_eq!(count(&mut hub, P1, "SELECT count(*) FROM desk_erasure"), 0);
}

#[test]
fn a_desk_surviving_an_old_journal_can_still_be_explicitly_deleted() {
    let (_temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    let path = pictured(&mut hub, &desk, 7);
    sql(&mut hub, P1, "INSERT INTO desk_erasure(environment_id,recorded_ms,files_done,works_done) VALUES (?1,1,0,1)", &[&desk.id.to_string()]);
    erased(delete_current(&mut hub, &desk));
    assert!(!desk_row(&mut hub, P1, desk.id));
    assert!(!path.exists());
}

#[cfg(not(feature = "work-execution"))]
#[test]
fn a_build_without_work_execution_settles_ordinary_store_cleanup() {
    let (_temp, mut hub) = fixture();
    let gone = WorkEnvironmentId::from(90);
    let conn = hub.profile_conn(P1.into()).unwrap();
    conn.execute(
        "INSERT INTO desk_erasure(environment_id,recorded_ms,files_done,works_done) VALUES (?1,1,1,0)",
        [gone.to_string()],
    ).unwrap();
    conn.execute(
        "INSERT INTO desk_erasure_works(environment_id,work_id) VALUES (?1,?2)",
        [gone.to_string(), WorkId::from(70).to_string()],
    )
    .unwrap();
    hub.profile_conn(P1.into()).unwrap();
    assert_eq!(
        count(&mut hub, P1, "SELECT count(*) FROM desk_erasure_works"),
        0
    );
    assert_eq!(count(&mut hub, P1, "SELECT count(*) FROM desk_erasure"), 0);
}

#[test]
fn replaying_a_fetched_media_create_after_erasure_keeps_the_erasure() {
    use zephium_core::resources::{MediaImport, MediaOrigin, ResourceResponse};
    let (_temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    let import = MediaImport {
        request_id: "desk-image-request-0001".into(),
        name: "picture.png".into(),
        origin: MediaOrigin::Fetched {
            url: "https://example.com/picture.png".into(),
            observed_at: "2026-11-23".into(),
        },
        bytes: png(3, 2).into(),
    };
    let ResourceResponse::Applied { record, .. } = hub.import_media(P1.into(), import.clone())
    else {
        panic!("media import")
    };
    let desk = add(
        &mut hub,
        &desk,
        WorkEnvironmentReference::Resource {
            resource: ResourceId::parse(&record.id).unwrap(),
        },
    )
    .unwrap();
    erased(delete_current(&mut hub, &desk));
    assert_eq!(
        count(&mut hub, P1, "SELECT count(*) FROM user_resources"),
        0
    );
    let _ = hub.import_media(P1.into(), import);
    assert_eq!(
        count(&mut hub, P1, "SELECT count(*) FROM user_resources"),
        0
    );
}

fn seed_captured_pixels(
    hub: &mut Hub,
    media: &zephium_core::work::media::WorkRecordMediaRefV1,
    pixels: &[u8],
) {
    // Seed the storage result of native capture. The reader below checks the real
    // profile, run, attempt, step, metadata, digest and PNG before deletion.
    let mut run = [0_u8; 96];
    run[0] = 1;
    run[1] = zephium_agentic::AgentWorkDisposition::Succeeded as u8;
    run[15] = 3;
    run[16..32].copy_from_slice(&zephium_agentic::AgentWorkIncarnation::generate().bytes());
    run[32..48].copy_from_slice(&media.extraction.bytes());
    run[48..64].copy_from_slice(&media.attempt.bytes());
    let record = zephium_agentic::AgentWorkRecord::decode(run).unwrap();
    hub.meta
        .execute(
            "INSERT INTO agent_work_runs(run_key,record,terminal,result_profile,settled)
        VALUES (?1,?2,1,?3,(SELECT coalesce(max(settled),0)+1 FROM agent_work_runs))",
            params![
                record.key().as_slice(),
                record.as_bytes().as_slice(),
                media.profile.to_string()
            ],
        )
        .unwrap();
    hub.meta.execute("INSERT INTO agent_work_artifacts(run_key,profile_id,artifact_id,digest,body) VALUES (?1,?2,?3,?4,?5)",
        params![record.key().as_slice(), media.profile.to_string(), media.extraction.bytes().as_slice(), [0_u8;32].as_slice(), b"capture fixture".as_slice()]).unwrap();
    hub.meta.execute("INSERT INTO work_record_media(profile_id,work_id,execution_id,attempt_id,step_id,record_index,extraction_id,metadata,png) VALUES (?1,?2,?3,?4,?5,0,?6,?7,?8)",
        params![media.profile.to_string(), media.work.to_string(), media.execution.to_string(), media.attempt.to_string(), media.step.to_string(), media.extraction.bytes().as_slice(), serde_json::to_vec(&media).unwrap(), pixels]).unwrap();
}

#[cfg(feature = "work-execution")]
#[test]
fn the_native_picture_in_a_preserved_object_remains_readable() {
    with_preserved_picture(|_, _, _, _| {});
}

#[cfg(feature = "work-execution")]
fn with_preserved_picture(
    check: impl FnOnce(&mut Hub, &WorkSnapshot, &str, &zephium_core::work::media::WorkRecordMediaRefV1),
) {
    with_preserved_picture_using(delete_current, check);
}

#[cfg(feature = "work-execution")]
fn with_preserved_picture_using(
    erase: impl FnOnce(&mut Hub, &WorkEnvironmentSnapshot) -> Result<DeskReply, WorkError>,
    check: impl FnOnce(&mut Hub, &WorkSnapshot, &str, &zephium_core::work::media::WorkRecordMediaRefV1),
) {
    use sha2::{Digest, Sha256};
    use zephium_core::resources::*;
    use zephium_core::work::artifact::WorkArtifactV1;
    use zephium_core::work::media::{WorkRecordMediaOriginV1, WorkRecordMediaRefV1};
    use zephium_core::work::search::{WorkSearchProvider, PUBLIC_SEARCH_MODEL};

    let (_temp, mut hub) = fixture();
    let work = objective(&mut hub, P1, 70);
    let desk = desk_with_objective(&mut hub, work.id);
    let kept = new_desk(&mut hub, P1, 4);
    let command = |hub: &mut Hub, expected, intent| {
        hub.work_document(
            work.profile,
            WorkRequest::RuntimeCommand {
                id: work.id,
                expected,
                command: WorkCommandId::generate(),
                intent,
            },
        )
    };
    let WorkReply::AgentAdmitted {
        projection,
        receipt,
        ..
    } = command(
        &mut hub,
        work.revision,
        WorkRuntimeIntent::BeginAgent {
            grant: WorkAgentGrantV1 {
                no_usage_charge: false,
                draft: None,
                lead: None,
                provider: WorkSearchProvider::OpenAi,
                model: PUBLIC_SEARCH_MODEL.into(),
                max_turns: 8,
                max_steps: 24,
                browse_hops: 4,
                folders: vec![],
                accounts: vec![],
                private: false,
                skill: None,
                search_fallback: None,
            },
            limits: WorkExecutionLimits {
                model_tokens: 100_000,
                cost_micro_usd: 100_000,
                operations: 32,
                timeout_seconds: 120,
                max_workers: 2,
            },
        },
    )
    .unwrap()
    else {
        panic!("admitted")
    };
    let execution = receipt.execution;
    let attempt = WorkAttemptId::from(31);
    let node = projection.work.plan.as_ref().unwrap().draft.nodes[0].id;
    let revision = |hub: &mut Hub| {
        let WorkReply::Runtime(state) = hub
            .work_document(work.profile, WorkRequest::RuntimeRead { id: work.id })
            .unwrap()
        else {
            panic!("projection")
        };
        state.work.revision
    };
    let update = |hub: &mut Hub, update| {
        let expected = revision(hub);
        hub.work_document(
            work.profile,
            WorkRequest::RuntimeUpdate {
                id: work.id,
                expected,
                update,
            },
        )
        .unwrap()
    };
    update(
        &mut hub,
        WorkRuntimeUpdate::Begin {
            execution,
            attempt,
            node,
        },
    );
    let read_id = WorkStepId::from(32);
    let step = |id, kind, status, artifacts| WorkStepFact {
        id,
        kind,
        status,
        artifacts,
        turn: 1,
        model_fault: None,
        part: None,
        usage: None,
        evidence: None,
        note: None,
        measurements: None,
        local: None,
        account: None,
    };
    update(
        &mut hub,
        WorkRuntimeUpdate::BeginStep {
            execution,
            attempt,
            step: step(
                read_id,
                WorkStepKindV1::Read {
                    verbatim: None,
                    url: "https://example.com/".into(),
                    collection: None,
                    goal: None,
                },
                WorkStepStatus::Running,
                vec![],
            ),
            artifacts: vec![],
            evidence: None,
            file: None,
        },
    );
    let pixels = png(3, 2);
    let media = WorkRecordMediaRefV1 {
        profile: work.profile,
        work: work.id,
        execution,
        attempt,
        step: read_id,
        extraction: 33.into(),
        record: 0,
        source: "ab".repeat(32),
        digest: format!("{:x}", Sha256::digest(&pixels)),
        width: 3,
        height: 2,
        origin: WorkRecordMediaOriginV1::NativeCrop,
    };
    seed_captured_pixels(&mut hub, &media, &pixels);

    update(
        &mut hub,
        WorkRuntimeUpdate::SettleStep {
            execution,
            attempt,
            step: read_id,
            status: WorkStepStatus::Succeeded,
            usage: Some(WorkUsage::default()),
            artifacts: vec![],
            evidence: None,
            file: None,
            note: None,
            measurements: None,
        },
    );
    let artifact = WorkArtifactV1 {
        version: 1, id: 34.into(), execution, attempt, node, output: "Result".into(), title: "Saved picks".into(),
        data: serde_json::from_value(serde_json::json!({"kind":"picks","facet":"place","items":[{"name":"Lake","record_media":media,"media_attempted":true}]})).unwrap(),
        review: WorkOutputReview::SourceMappedNeedsReview, presentation: artifact::WorkArtifactPresentationV1::Automatic,
        evidence: vec![], general_knowledge: true, part: None, revises: None,
    };
    let artifact_id = artifact.id;
    update(
        &mut hub,
        WorkRuntimeUpdate::BeginStep {
            execution,
            attempt,
            step: step(
                35.into(),
                WorkStepKindV1::Publish,
                WorkStepStatus::Succeeded,
                vec![artifact_id],
            ),
            artifacts: vec![artifact],
            evidence: None,
            file: None,
        },
    );
    let current = revision(&mut hub);
    command(
        &mut hub,
        current,
        WorkRuntimeIntent::Cancel {
            execution,
            intervention: None,
        },
    )
    .unwrap();
    let copy = hub.resource_call(
        work.profile,
        ResourceCall::Mutate {
            command: Box::new(ResourceCommand {
                version: 1,
                request_id: "preserve-desk-picks-01".into(),
                intent: ResourceIntent::PreserveArtifact {
                    objective: work.id,
                    execution,
                    artifact: artifact_id,
                    basis: WorkObjectBasis::Original,
                    title: None,
                },
            }),
        },
    );
    let ResourceResponse::Applied { record: saved, .. } = copy else {
        panic!("artifact copy: {copy:?}")
    };
    add(
        &mut hub,
        &kept,
        WorkEnvironmentReference::Resource {
            resource: ResourceId::parse(&saved.id).unwrap(),
        },
    )
    .unwrap();
    let read = |hub: &mut Hub| {
        let ResourceResponse::Record { record } = hub.resource_call(
            work.profile,
            ResourceCall::Get {
                id: saved.id.clone(),
            },
        ) else {
            panic!("saved resource")
        };
        let ResourceContent::Object { object } = record.draft.content else {
            panic!("saved object")
        };
        let artifact::WorkArtifactDataV1::Picks { items, .. } = object.data else {
            panic!("saved picks")
        };
        let media = items[0].record_media.clone().unwrap();
        match hub.work_document(work.profile, WorkRequest::ReadRecordMedia { media }) {
            Ok(WorkReply::RecordMedia(content)) => Some(content.0),
            Err(WorkError::NotFound) => None,
            other => panic!("record picture: {other:?}"),
        }
    };
    assert_eq!(read(&mut hub), Some(pixels.clone()));
    assert_eq!(erased(erase(&mut hub, &desk)).works, vec![work.id]);
    assert_eq!(read(&mut hub), Some(pixels));
    check(&mut hub, &work, &saved.id, &media);
}

#[test]
fn a_frame_import_batch_cannot_acknowledge_more_than_the_profile_ceiling() {
    let (_temp, mut hub) = fixture();
    let work = objective(&mut hub, P1, 70);
    let _destination = desk_with_objective(&mut hub, work.id);
    // At the count boundary the decision depends only on row metadata.
    // No read or write of an existing picture is part of this import.
    for _ in 0..MAX_PROFILE_PICTURES.div_ceil(MAX_DESK_PICTURES) {
        let desk = new_desk(&mut hub, P1, 3);
        sql(
            &mut hub,
            P1,
            "WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<?2)
             INSERT INTO desk_pictures(environment_id,name,node,mime,bytes,seen_ms)
             SELECT ?1,printf('%032x',i),'{}','image/png',100,1 FROM n",
            &[&desk.id.to_string(), &(MAX_DESK_PICTURES as i64)],
        );
    }
    assert_eq!(
        count(&mut hub, P1, "SELECT count(*) FROM desk_pictures"),
        MAX_PROFILE_PICTURES as i64
    );
    let frames = crate::WorkFrameStore::new(root(&hub).join("work-frames"));
    let pixels = png(3, 2);
    for i in 0..=MAX_SWEEP_VICTIMS {
        frames
            .put(P1.into(), &frame(work.id, i as u128 + 1), &pixels)
            .unwrap();
    }
    let _ = call(&mut hub, P1, DeskCall::ImportFrames);
    // Inspect the committed result before another store request can sweep again.
    assert!(!over_ceiling(&hub.profiles[&P1.into()]).unwrap());
}

#[test]
fn an_unusable_search_body_cannot_replace_a_committed_map() {
    let (_temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    save_search_on(&mut hub, &desk, 7, "saved");
    if let Ok(body) = DeskSearchBody::new("[1]".into()) {
        let mut update = search(7, "saved");
        update.body = body;
        let _ = call(
            &mut hub,
            P1,
            DeskCall::SearchSave {
                environment: desk.id,
                search: update,
            },
        );
    }
    let DeskReply::Desk(record) = call(&mut hub, P1, DeskCall::Read { id: desk.id }).unwrap()
    else {
        panic!("desk")
    };
    assert_eq!(record.searches[0].body.as_str(), r#"{"v":1}"#);
}

#[test]
fn missing_space_cleanup_can_erase_valid_neighbors_of_an_unreadable_id() {
    let (temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 4);
    sql(
        &mut hub,
        P1,
        "UPDATE work_environments SET created_ms=1",
        &[],
    );
    sql(&mut hub, P1, "INSERT INTO work_environments(id,space_id,revision,view_revision,body,view,created_ms,indexed,created_gen) VALUES (?1,?2,1,1,'{}','{}',1,0,0)",
        &[&"not-a-ulid-but-twenty-six!", &desk.space.to_string()]);
    hub.save(&sessions(&[(3, P1), (5, P2)])).unwrap();
    drop(hub);
    let mut hub = open(temp.path());
    let _ = call(&mut hub, P1, DeskCall::ForgetMissingSpaces);
    assert!(!desk_row(&mut hub, P1, desk.id));
}

#[test]
fn a_legacy_picture_cannot_overwrite_a_newer_picture_of_the_same_frame() {
    let (_temp, mut hub) = fixture();
    let work = objective(&mut hub, P1, 70);
    let desk = desk_with_objective(&mut hub, work.id);
    let record = frame(work.id, 1);
    let frames = crate::WorkFrameStore::new(root(&hub).join("work-frames"));
    frames.put(P1.into(), &record, &png(3, 2)).unwrap();
    let newest = png(4, 3);
    let name = seed_committed_legacy_picture(&mut hub, &desk, &record, &newest);
    let _ = call(&mut hub, P1, DeskCall::ImportFrames);
    assert_eq!(picture(&mut hub, desk.id, name), Some(newest));
}

#[test]
fn migration_quarantines_a_non_utf8_desk_without_blocking_healthy_desks() {
    let mut conn = v41();
    let healthy =
        WorkEnvironmentSnapshot::create(1.into(), P1.into(), 3.into(), "Saved desk".into())
            .unwrap();
    legacy(&conn, &healthy);
    let damaged = WorkEnvironmentId::from(2);
    conn.execute("INSERT INTO work_environments(id,space_id,revision,view_revision,body,view) VALUES (?1,?2,1,1,CAST(X'ff' AS TEXT),'{}')",
        params![damaged.to_string(), healthy.space.to_string()]).unwrap();
    crate::migrations::apply(&mut conn, crate::migrations::PROFILE).unwrap();
    assert!(desk_exists(&conn, healthy.id).unwrap());
    assert_eq!(
        conn.query_row(
            "SELECT indexed,hex(body) FROM work_environments WHERE id=?1",
            [damaged.to_string()],
            |r| Ok((r.get::<_, bool>(0)?, r.get::<_, String>(1)?))
        )
        .unwrap(),
        (false, "FF".into())
    );
}

#[test]
fn v41_duplicate_unknown_and_max_size_bodies_keep_their_original_bytes() {
    let (temp, mut conn) = registered_v41();
    let mut desk =
        WorkEnvironmentSnapshot::create(1.into(), P1.into(), 3.into(), "Stored desk".into())
            .unwrap();
    desk.elements.push(WorkEnvironmentElement {
        id: 15.into(),
        area: None,
        reference: WorkEnvironmentReference::Objective {
            objective: 70.into(),
        },
    });
    let mut fixtures = Vec::new();
    for case in 0..4 {
        desk.id = (case + 1).into();
        legacy(&conn, &desk);
        let mut body = serde_json::to_value(&desk).unwrap();
        let text = match case {
            0 => {
                let elements = body["elements"].as_array_mut().unwrap();
                elements.push(elements[0].clone());
                body.to_string()
            }
            1 => {
                body["elements"][0]["reference"]["kind"] = "unknown".into();
                body.to_string()
            }
            2 => "{".into(),
            _ => {
                let mut valid = body.to_string();
                valid.push_str(&" ".repeat(
                    zephium_core::work::environment::MAX_ENVIRONMENT_BODY_BYTES - valid.len(),
                ));
                valid
            }
        };
        conn.execute(
            "UPDATE work_environments SET body=?2 WHERE id=?1",
            params![desk.id.to_string(), text],
        )
        .unwrap();
        fixtures.push((desk.id, text, case == 3));
    }
    crate::migrations::apply(&mut conn, crate::migrations::PROFILE).unwrap();
    assert!(fixtures.iter().all(|(id, original, _)| {
        conn.query_row(
            "SELECT body, indexed FROM work_environments WHERE id=?1",
            [id.to_string()],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, bool>(1)?)),
        )
        .is_ok_and(|(body, indexed)| &body == original && !indexed)
    }));
    drop(conn);
    let mut hub = open(temp.path());
    let conn = hub.profile_conn(P1.into()).unwrap();
    for (id, original, readable) in fixtures {
        let (body, indexed, refs): (String, bool, u32) = conn.query_row("SELECT body,indexed,(SELECT count(*) FROM work_environment_refs WHERE environment_id=?1) FROM work_environments WHERE id=?1",
            [id.to_string()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
        assert!(body == original);
        assert_eq!((indexed, refs), (readable, u32::from(readable)));
    }
}

#[test]
fn stale_space_removal_cannot_erase_a_space_in_the_latest_saved_session() {
    let (_temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 4);
    save_search_on(&mut hub, &desk, 7, "kept");
    assert!(hub.session_scopes.contains(&(desk.profile, desk.space)));
    let _ = call_with(
        &mut hub,
        P1,
        DeskCall::DeleteSpace { space: desk.space },
        false,
    );
    assert!(desk_row(&mut hub, P1, desk.id));
}

#[test]
fn a_successful_desk_edit_releases_the_migration_index_hold() {
    let mut conn = v41();
    let profile = ProfileId::from(P1);
    let mut desk =
        WorkEnvironmentSnapshot::create(1.into(), profile, 3.into(), "Older encoding".into())
            .unwrap();
    let letters = "a".repeat(3000);
    let edit = WorkEnvironmentEdit::Add {
        reference: WorkEnvironmentReference::Link {
            url: format!("https://example.com/{letters}"),
            title: "Link".into(),
        },
        area: None,
    };
    desk = desk.edit(edit, 2.into(), 3.into(), 4.into()).unwrap();
    legacy(&conn, &desk);
    let bytes = serde_json::to_string(&desk)
        .unwrap()
        .replace(&letters, &r"\u0061".repeat(3000));
    assert!(serde_json::from_str::<WorkEnvironmentSnapshot>(&bytes).unwrap() == desk);
    conn.execute("UPDATE work_environments SET body=?1", [&bytes])
        .unwrap();
    crate::migrations::apply(&mut conn, crate::migrations::PROFILE).unwrap();
    let tx = conn.transaction().unwrap();
    crate::hub::work_document::environment_store::apply(
        &tx,
        profile,
        WorkEnvironmentCall::Command {
            command: WorkCommandId::generate(),
            intent: WorkEnvironmentIntent::Edit {
                id: desk.id,
                expected: desk.revision,
                edit: WorkEnvironmentEdit::Rename {
                    title: "Edited".into(),
                },
            },
        },
        true,
        true,
        false,
    )
    .unwrap();
    tx.commit().unwrap();
    let indexed: bool = conn
        .query_row(
            "SELECT indexed FROM work_environments WHERE id=?1",
            [desk.id.to_string()],
            |r| r.get(0),
        )
        .unwrap();
    assert!(
        indexed,
        "a successful rewrite indexed every reference in this body"
    );
}

#[test]
fn a_failed_legacy_png_unlink_preserves_the_owner_for_retry() {
    let (temp, mut hub) = fixture();
    let work = objective(&mut hub, P1, 70);
    let desk = desk_with_objective(&mut hub, work.id);
    let frames = crate::WorkFrameStore::new(root(&hub).join("work-frames"));
    let record = frame(work.id, 1);
    frames.put(P1.into(), &record, &png(3, 2)).unwrap();
    let dir = root(&hub)
        .join("work-frames")
        .join(desk.profile.to_string());
    let file = dir.join(format!("{}-{}.png", record.attempt, record.step));
    let held = temp.path().join("held.png");
    // A directory at the file location supplies a deterministic unlink error
    // on both platforms; return the original file before retrying.
    std::fs::rename(&file, &held).unwrap();
    std::fs::create_dir(&file).unwrap();
    assert!(erased(delete_current(&mut hub, &desk)).files_pending);
    std::fs::remove_dir(&file).unwrap();
    std::fs::rename(held, &file).unwrap();
    drop(hub);
    let mut hub = open(temp.path());
    assert_eq!(count(&mut hub, P1, "SELECT count(*) FROM desk_erasure"), 0);
    assert!(
        !file.exists(),
        "journal completed with the erased work's PNG still present"
    );
}

pub(super) fn seed_work_picture(hub: &mut Hub, work: &WorkSnapshot) {
    use sha2::{Digest, Sha256};
    use zephium_core::work::media::*;
    let pixels = png(3, 2);
    let media = WorkRecordMediaRefV1 {
        profile: work.profile,
        work: work.id,
        execution: 2.into(),
        attempt: WorkAttemptId::generate(),
        step: 4.into(),
        extraction: WorkArtifactId::generate(),
        record: 0,
        source: "ab".repeat(32),
        digest: format!("{:x}", Sha256::digest(&pixels)),
        width: 3,
        height: 2,
        origin: WorkRecordMediaOriginV1::NativeCrop,
    };
    seed_captured_pixels(hub, &media, &pixels);
}

pub(super) fn protected_picture_count(hub: &Hub, work: &WorkSnapshot) -> usize {
    hub.meta
        .query_row(
            "SELECT count(*) FROM work_record_media WHERE profile_id=?1 AND work_id=?2",
            params![work.profile.to_string(), work.id.to_string()],
            |r| r.get(0),
        )
        .unwrap()
}

#[cfg(feature = "work-execution")]
#[test]
fn delayed_cleanup_cannot_purge_pictures_created_by_a_later_work() {
    let (_temp, mut hub) = fixture();
    let first = objective(&mut hub, P1, 70);
    let desk = desk_with_objective(&mut hub, first.id);
    seed_work_picture(&mut hub, &first);
    STOP_AFTER_ERASURE_COMMIT.with(|stop| stop.set(true));
    assert!(erased(delete_current(&mut hub, &desk)).files_pending);
    assert_eq!(protected_picture_count(&hub, &first), 1);
    let replacement = objective(&mut hub, P1, 70);
    assert_eq!(protected_picture_count(&hub, &first), 0);
    seed_work_picture(&mut hub, &replacement);
    assert_eq!(protected_picture_count(&hub, &replacement), 1);
    call(
        &mut hub,
        P1,
        DeskCall::OwnerOf {
            objective: replacement.id,
        },
    )
    .unwrap();
    assert_eq!(protected_picture_count(&hub, &replacement), 1);
}

#[cfg(not(feature = "work-execution"))]
#[test]
fn deleting_without_work_execution_keeps_custody_of_existing_record_media() {
    let (_temp, mut hub) = fixture();
    let work = objective(&mut hub, P1, 70);
    let desk = desk_with_objective(&mut hub, work.id);
    seed_work_picture(&mut hub, &work);
    assert_eq!(protected_picture_count(&hub, &work), 1);
    let _ = delete(&mut hub, &desk);
    let has_cleanup: bool = hub.profile_conn(work.profile).unwrap().query_row(
        "SELECT EXISTS(SELECT 1 FROM desk_erasure_works w JOIN desk_erasure e USING(environment_id) WHERE w.work_id=?1 AND e.works_done=0)",
        [work.id.to_string()], |r| r.get(0)).unwrap();
    assert!(
        work_exists(&mut hub, P1, work.id)
            || protected_picture_count(&hub, &work) == 0
            || has_cleanup
    );
}

#[test]
fn picture_reads_check_the_node_binding_used_by_the_picture_list() {
    let (_temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    save_search_on(&mut hub, &desk, 7, "first");
    save_search_on(&mut hub, &desk, 8, "second");
    let name = put(
        &mut hub,
        &desk,
        DeskPictureNode::Results {
            search: SearchId(7),
        },
        png(3, 2),
    )
    .unwrap();
    let other = DeskPictureNode::Results {
        search: SearchId(8),
    }
    .key()
    .unwrap();
    sql(
        &mut hub,
        P1,
        "UPDATE desk_pictures SET node=?3 WHERE environment_id=?1 AND name=?2",
        &[&desk.id.to_string(), &name.as_str(), &other],
    );
    let DeskReply::PicturesWithHeld {
        pictures: list,
        held,
    } = call(
        &mut hub,
        P1,
        DeskCall::PictureList {
            environment: desk.id,
        },
    )
    .unwrap()
    else {
        panic!("list")
    };
    assert!(list.is_empty());
    assert_eq!(held, 1);
    assert!(call(
        &mut hub,
        P1,
        DeskCall::PictureRead {
            environment: desk.id,
            name
        }
    )
    .is_err());
}

#[path = "fix_review_tests.rs"]
mod fix_review_tests;

#[path = "fix2_review_tests.rs"]
mod fix2_review_tests;

#[path = "fix3_review_tests.rs"]
mod fix3_review_tests;

#[cfg(feature = "work-execution")]
#[path = "accepted_limits.rs"]
mod accepted_limits;
