use rusqlite::Connection;
use std::io::Cursor;
use std::sync::mpsc;
use std::time::Duration;
use zephium_core::ids::{ProfileId, ResourceId, SpaceId};
use zephium_core::ports::store::Store;
use zephium_core::profiles::ProfileKind;
use zephium_core::resources::{
    MediaImport, MediaOrigin, ResourceCall, ResourceCommand, ResourceContent, ResourceDone,
    ResourceIntent, ResourceRecord, ResourceResponse,
};
use zephium_core::session::{PersistedProfile, PersistedSpace, SessionState};
use zephium_core::work::desk::{DeskCall, DeskReply};
use zephium_core::work::environment::{
    WorkEnvironmentCall, WorkEnvironmentEdit, WorkEnvironmentIntent, WorkEnvironmentReference,
    WorkEnvironmentReply, WorkEnvironmentSnapshot,
};
use zephium_core::work::port::{WorkReply, WorkRequest};
use zephium_core::work::{WorkCommandId, WorkError};
use zephium_store::{MediaStore, SqliteStore};

fn resource(send: impl FnOnce(ResourceDone)) -> ResourceResponse {
    let (tx, rx) = mpsc::channel();
    send(Box::new(move |reply| tx.send(reply).unwrap()));
    rx.recv_timeout(Duration::from_secs(30)).unwrap()
}

fn work(store: &SqliteStore, request: WorkRequest) -> Result<WorkReply, WorkError> {
    let (tx, rx) = mpsc::channel();
    store
        .work_document(
            1.into(),
            request,
            Box::new(move |reply| tx.send(reply).unwrap()),
        )
        .unwrap();
    rx.recv_timeout(Duration::from_secs(30)).unwrap()
}

fn environment(store: &SqliteStore, intent: WorkEnvironmentIntent) -> WorkEnvironmentSnapshot {
    let reply = work(
        store,
        WorkRequest::Environment {
            call: WorkEnvironmentCall::Command {
                command: WorkCommandId::generate(),
                intent,
            },
            space_available: true,
            browser_available: true,
            note_available: false,
        },
    );
    let WorkReply::Environment(WorkEnvironmentReply::Applied { snapshot, .. }) = reply.unwrap()
    else {
        panic!("environment command did not apply")
    };
    *snapshot
}

fn desk(store: &SqliteStore, call: DeskCall) -> DeskReply {
    let WorkReply::Desk(reply) = work(
        store,
        WorkRequest::Desk {
            call,
            space_available: true,
        },
    )
    .unwrap() else {
        panic!("expected desk reply")
    };
    reply
}

fn save_spaces(store: &SqliteStore, spaces: &[SpaceId]) {
    let profile = ProfileId::from(1);
    store.save_session(SessionState {
        profiles: vec![PersistedProfile {
            id: profile,
            name: "Personal".into(),
            kind: ProfileKind::Default,
        }],
        spaces: spaces
            .iter()
            .map(|&id| PersistedSpace {
                id,
                profile,
                name: "Desk".into(),
                look: Default::default(),
            })
            .collect(),
        active_space: spaces.first().copied(),
        ..SessionState::default()
    });
    store.load_session();
}

fn import_image(store: &SqliteStore, request: &str) -> ResourceRecord {
    let profile = ProfileId::from(1);
    let mut bytes = Cursor::new(Vec::new());
    image::RgbaImage::new(3, 2)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    let import = MediaImport {
        request_id: request.into(),
        name: "sample.png".into(),
        origin: MediaOrigin::Fetched {
            url: "https://example.com/sample.png".into(),
            observed_at: "2026-11-23".into(),
        },
        bytes: bytes.into_inner().into(),
    };
    let ResourceResponse::Applied { record, .. } =
        resource(|done| store.import_media(profile, import, done))
    else {
        panic!("expected imported media")
    };
    record
}

fn trash_or_restore(
    store: &SqliteStore,
    record: &ResourceRecord,
    request: &str,
    trash: bool,
) -> ResourceRecord {
    let profile = ProfileId::from(1);
    let id = record.id.clone();
    let expected_revision = record.revision.clone();
    let intent = if trash {
        ResourceIntent::Trash {
            id,
            expected_revision,
        }
    } else {
        ResourceIntent::Restore {
            id,
            expected_revision,
        }
    };
    let command = Box::new(ResourceCommand {
        version: 1,
        request_id: request.into(),
        intent,
    });
    let ResourceResponse::Applied {
        record: updated, ..
    } = resource(|done| store.resource_call(profile, ResourceCall::Mutate { command }, done))
    else {
        panic!("expected settled edit")
    };
    updated
}

fn attach_to_new_desk(
    store: &SqliteStore,
    space: SpaceId,
    record: &ResourceRecord,
) -> WorkEnvironmentSnapshot {
    let owner = environment(
        store,
        WorkEnvironmentIntent::Create {
            space,
            title: "Owner".into(),
        },
    );
    environment(
        store,
        WorkEnvironmentIntent::Edit {
            id: owner.id,
            expected: owner.revision,
            edit: WorkEnvironmentEdit::Add {
                area: None,
                reference: WorkEnvironmentReference::Resource {
                    resource: ResourceId::parse(&record.id).unwrap(),
                },
            },
        },
    )
}

#[test]
fn acknowledging_a_settled_edit_cannot_strand_a_confirmed_fetched_erasure() {
    for acknowledge in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let profile = ProfileId::from(1);
        let space = 3.into();
        let db = temp.path().join(format!("profile-{profile}.sqlite"));
        let store = SqliteStore::open(temp.path()).unwrap();
        save_spaces(&store, &[space]);
        let record = import_image(&store, "confirmed-image-import");
        let trashed = trash_or_restore(&store, &record, "trash-fetched-image", true);
        let record = trash_or_restore(&store, &trashed, "restore-fetched-image", false);
        let owner = attach_to_new_desk(&store, space, &record);
        drop(store);

        let neighbor = ResourceId::generate().to_string();
        let conn = Connection::open(&db).unwrap();
        conn.execute("INSERT INTO user_resources(id,kind,revision,title,pinned,trashed,created_at,updated_at,body,search_text)
                      VALUES (?1,'object',1,'pending',0,0,1,1,'{','')", [&neighbor]).unwrap();
        drop(conn);
        let store = SqliteStore::open(temp.path()).unwrap();
        let DeskReply::Desk(read) = desk(&store, DeskCall::Read { id: owner.id }) else {
            panic!("expected desk confirmation")
        };
        let DeskReply::Erased(erased) = desk(
            &store,
            DeskCall::Delete {
                id: owner.id,
                space,
                expected: read.revision,
            },
        ) else {
            panic!("expected committed erasure")
        };
        assert_eq!(erased.desks, vec![owner.id]);
        if acknowledge {
            assert!(matches!(
                resource(|done| store.resource_call(
                    profile,
                    ResourceCall::Acknowledge {
                        request_id: "restore-fetched-image".into()
                    },
                    done
                )),
                ResourceResponse::Acknowledged
            ));
        }
        drop(store);

        let conn = Connection::open(&db).unwrap();
        let count = |conn: &Connection, sql: &str, key: &str| {
            conn.query_row(sql, [key], |r| r.get::<_, i64>(0)).unwrap()
        };
        let queued = "SELECT count(*) FROM desk_fetched_cleanup WHERE resource_id=?1";
        assert_eq!(count(&conn, queued, &record.id), 1);
        assert_eq!(
            count(
                &conn,
                "SELECT count(*) FROM user_resource_receipts WHERE request_id=?1",
                "restore-fetched-image"
            ),
            i64::from(!acknowledge)
        );
        assert_eq!(
            conn.execute("DELETE FROM user_resources WHERE id=?1", [&neighbor])
                .unwrap(),
            1
        );
        drop(conn);
        for _ in 0..2 {
            let store = SqliteStore::open(temp.path()).unwrap();
            resource(|done| {
                store.resource_call(
                    profile,
                    ResourceCall::Get {
                        id: record.id.clone(),
                    },
                    done,
                )
            });
        }
        let conn = Connection::open(&db).unwrap();
        assert_eq!(
            (
                count(
                    &conn,
                    "SELECT count(*) FROM user_resources WHERE id=?1",
                    &record.id
                ),
                count(&conn, queued, &record.id)
            ),
            (0, 0),
            "acknowledge={acknowledge}"
        );
    }
}

#[test]
fn held_delete_cannot_unlink_a_blob_shared_when_the_person_confirmed() {
    let temp = tempfile::tempdir().unwrap();
    let profile = ProfileId::from(1);
    let (live_space, missing_space) = (3.into(), 4.into());
    let store = SqliteStore::open(temp.path()).unwrap();
    save_spaces(&store, &[live_space, missing_space]);
    let first = import_image(&store, "first-shared-blob-import");
    let hidden = trash_or_restore(&store, &first, "trash-first-shared-blob", true);
    let second = import_image(&store, "second-shared-blob-import");
    let first = trash_or_restore(&store, &hidden, "restore-first-shared-blob", false);
    assert_ne!(first.id, second.id);
    let ResourceContent::Media { asset } = &first.draft.content else {
        panic!("media")
    };
    let ResourceContent::Media { asset: other } = &second.draft.content else {
        panic!("media")
    };
    assert_eq!(asset.digest, other.digest);
    let blob = MediaStore::new(temp.path().join("media"))
        .blob_path(profile, &asset.digest)
        .unwrap();
    let held_owner = attach_to_new_desk(&store, missing_space, &first);
    let other_owner = attach_to_new_desk(&store, live_space, &second);
    drop(store);
    let conn = Connection::open(temp.path().join(format!("profile-{profile}.sqlite"))).unwrap();
    assert_eq!(
        conn.execute(
            "UPDATE work_environments SET created_gen=NULL WHERE id=?1",
            [held_owner.id.to_string()]
        )
        .unwrap(),
        1
    );
    drop(conn);
    let store = SqliteStore::open(temp.path()).unwrap();
    save_spaces(&store, &[live_space]);
    let DeskReply::Held { desks, .. } = desk(
        &store,
        DeskCall::HeldList {
            after: None,
            limit: 8,
        },
    ) else {
        panic!("held list")
    };
    let token = desks
        .into_iter()
        .find(|desk| desk.id == Some(held_owner.id))
        .unwrap();
    let DeskReply::Desk(read) = desk(&store, DeskCall::Read { id: other_owner.id }) else {
        panic!("other confirmation")
    };
    let DeskReply::Erased(erased) = desk(
        &store,
        DeskCall::Delete {
            id: other_owner.id,
            space: live_space,
            expected: read.revision,
        },
    ) else {
        panic!("other erasure")
    };
    assert_eq!(erased.desks, vec![other_owner.id]);
    assert!(blob.is_file());
    let result = work(
        &store,
        WorkRequest::Desk {
            call: DeskCall::HeldDelete {
                key: token.key,
                expected: token.confirmation,
            },
            space_available: true,
        },
    );
    assert!(matches!(
        result,
        Ok(WorkReply::Desk(DeskReply::Erased(_))) | Err(WorkError::Conflict)
    ));
    drop(store);
    let store = SqliteStore::open(temp.path()).unwrap();
    resource(|done| store.resource_call(profile, ResourceCall::Get { id: first.id }, done));
    assert!(
        blob.is_file(),
        "the held token issued while two resources shared the pixels erased the final copy"
    );
}
