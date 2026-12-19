use super::super::tests::{draft, edit as edit_work, session};
use super::*;
use std::path::PathBuf;
use zephium_core::ids::ResourceId;
use zephium_core::session::{PersistedSpace, SessionState};
use zephium_core::work::environment::{
    WorkEnvironmentCall, WorkEnvironmentEdit, WorkEnvironmentElement, WorkEnvironmentIntent,
    WorkEnvironmentReply,
};
use zephium_core::work::port::{WorkReply, WorkRequest};
use zephium_core::work::runtime::*;

#[path = "transfer_tests.rs"]
mod transfer_tests;

const P1: u128 = 1;
const P2: u128 = 2;

fn sessions(spaces: &[(u128, u128)]) -> SessionState {
    SessionState {
        spaces: spaces
            .iter()
            .map(|(id, profile)| PersistedSpace {
                id: (*id).into(),
                profile: (*profile).into(),
                name: "Desk".into(),
                look: Default::default(),
            })
            .collect(),
        active_space: spaces.first().map(|(id, _)| (*id).into()),
        ..session()
    }
}

fn open(dir: &Path) -> Hub {
    Hub::open(dir.to_path_buf()).unwrap()
}

fn fixture() -> (tempfile::TempDir, Hub) {
    let temp = tempfile::tempdir().unwrap();
    let mut hub = open(temp.path());
    hub.save(&sessions(&[(3, P1), (4, P1), (5, P2)])).unwrap();
    (temp, hub)
}

fn root(hub: &Hub) -> PathBuf {
    hub.dir.clone().unwrap()
}

fn environment(
    hub: &mut Hub,
    profile: u128,
    call: WorkEnvironmentCall,
) -> Result<WorkEnvironmentReply, WorkError> {
    match hub.work_document(
        profile.into(),
        WorkRequest::Environment {
            call,
            space_available: true,
            browser_available: true,
            note_available: false,
        },
    )? {
        WorkReply::Environment(reply) => Ok(reply),
        _ => panic!("environment reply"),
    }
}

fn snapshot(reply: WorkEnvironmentReply) -> WorkEnvironmentSnapshot {
    match reply {
        WorkEnvironmentReply::Applied { snapshot, .. }
        | WorkEnvironmentReply::Snapshot { snapshot } => *snapshot,
        _ => panic!("snapshot"),
    }
}

fn new_desk(hub: &mut Hub, profile: u128, space: u128) -> WorkEnvironmentSnapshot {
    snapshot(
        environment(
            hub,
            profile,
            WorkEnvironmentCall::Command {
                command: WorkCommandId::generate(),
                intent: WorkEnvironmentIntent::Create {
                    space: space.into(),
                    title: "Manual Work".into(),
                },
            },
        )
        .unwrap(),
    )
}

fn profile_number(desk: &WorkEnvironmentSnapshot) -> u128 {
    if desk.profile == ProfileId::from(P2) {
        P2
    } else {
        P1
    }
}

fn change(
    hub: &mut Hub,
    desk: &WorkEnvironmentSnapshot,
    edit: WorkEnvironmentEdit,
) -> Result<WorkEnvironmentSnapshot, WorkError> {
    environment(
        hub,
        profile_number(desk),
        WorkEnvironmentCall::Command {
            command: WorkCommandId::generate(),
            intent: WorkEnvironmentIntent::Edit {
                id: desk.id,
                expected: desk.revision,
                edit,
            },
        },
    )
    .map(snapshot)
}

fn add(
    hub: &mut Hub,
    desk: &WorkEnvironmentSnapshot,
    reference: WorkEnvironmentReference,
) -> Result<WorkEnvironmentSnapshot, WorkError> {
    change(
        hub,
        desk,
        WorkEnvironmentEdit::Add {
            reference,
            area: None,
        },
    )
}

fn call_with(
    hub: &mut Hub,
    profile: u128,
    call: DeskCall,
    space_available: bool,
) -> Result<DeskReply, WorkError> {
    match hub.work_document(
        profile.into(),
        WorkRequest::Desk {
            call,
            space_available,
        },
    )? {
        WorkReply::Desk(reply) => Ok(reply),
        _ => panic!("desk reply"),
    }
}

fn call(hub: &mut Hub, profile: u128, call: DeskCall) -> Result<DeskReply, WorkError> {
    call_with(hub, profile, call, true)
}

fn erased(reply: Result<DeskReply, WorkError>) -> DeskErasure {
    match reply.unwrap() {
        DeskReply::Erased(erasure) => erasure,
        _ => panic!("erasure"),
    }
}

fn delete(hub: &mut Hub, desk: &WorkEnvironmentSnapshot) -> Result<DeskReply, WorkError> {
    delete_confirmed(hub, desk, desk.revision)
}

fn delete_confirmed(
    hub: &mut Hub,
    desk: &WorkEnvironmentSnapshot,
    expected: WorkRevision,
) -> Result<DeskReply, WorkError> {
    call(
        hub,
        profile_number(desk),
        DeskCall::Delete {
            id: desk.id,
            space: desk.space,
            expected,
        },
    )
}

fn read_confirmation(
    hub: &mut Hub,
    desk: &WorkEnvironmentSnapshot,
) -> Result<WorkRevision, WorkError> {
    let DeskReply::Desk(record) = call(hub, profile_number(desk), DeskCall::Read { id: desk.id })?
    else {
        panic!("record")
    };
    Ok(record.revision)
}

fn delete_current(hub: &mut Hub, desk: &WorkEnvironmentSnapshot) -> Result<DeskReply, WorkError> {
    let expected = read_confirmation(hub, desk)?;
    delete_confirmed(hub, desk, expected)
}

fn objective(hub: &mut Hub, profile: u128, id: u128) -> WorkSnapshot {
    match hub
        .work_document(
            profile.into(),
            WorkRequest::Create {
                id: id.into(),
                objective: "Compare implementation choices".into(),
                author: WorkAuthor::User,
            },
        )
        .unwrap()
    {
        WorkReply::Snapshot(work) => *work,
        _ => panic!("work"),
    }
}

/// An objective with an approved run that has not finished.
fn running_objective(hub: &mut Hub, id: u128) -> WorkSnapshot {
    let work = objective(hub, P1, id);
    let planned = edit_work(hub, &work, WorkEdit::ReplaceDraft { draft: draft() }).unwrap();
    let plan = planned.plan.as_ref().unwrap();
    let limits = WorkExecutionLimits {
        model_tokens: 8000,
        cost_micro_usd: 10000,
        operations: 32,
        timeout_seconds: 300,
        max_workers: 1,
    };
    let spec = WorkExecutionSpec {
        request: None,
        context: None,
        plan_revision: plan.revision,
        limits,
        nodes: plan
            .draft
            .nodes
            .iter()
            .map(|node| WorkNodeExecutionSpec {
                node: node.id,
                parent: None,
                capability: WorkCapability::Synthesize,
                limits,
            })
            .collect(),
    };
    hub.work_document(
        planned.profile,
        WorkRequest::RuntimeCommand {
            id: planned.id,
            expected: planned.revision,
            command: WorkCommandId::generate(),
            intent: WorkRuntimeIntent::Approve { spec },
        },
    )
    .unwrap();
    planned
}

fn executions(hub: &mut Hub, work: WorkId) -> i64 {
    hub.profile_conn(P1.into())
        .unwrap()
        .query_row(
            "SELECT count(*) FROM work_executions WHERE work_id=?1",
            [work.to_string()],
            |r| r.get(0),
        )
        .unwrap()
}

fn work_exists(hub: &mut Hub, profile: u128, work: WorkId) -> bool {
    hub.profile_conn(profile.into())
        .unwrap()
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM works WHERE id=?1)",
            [work.to_string()],
            |r| r.get(0),
        )
        .unwrap()
}

fn desk_row(hub: &mut Hub, profile: u128, desk: WorkEnvironmentId) -> bool {
    desk_exists(hub.profile_conn(profile.into()).unwrap(), desk).unwrap()
}

fn sql(hub: &mut Hub, profile: u128, statement: &str, args: &[&dyn rusqlite::ToSql]) {
    hub.profile_conn(profile.into())
        .unwrap()
        .execute(statement, args)
        .unwrap();
}

fn count(hub: &mut Hub, profile: u128, query: &str) -> i64 {
    hub.profile_conn(profile.into())
        .unwrap()
        .query_row(query, [], |r| r.get(0))
        .unwrap()
}

fn search(id: u64, text: &str) -> DeskSearch {
    DeskSearch {
        id: SearchId(id),
        text: text.into(),
        kind: SearchKind::Other,
        engine: SearchEngine::DuckDuckGo,
        asked_ms: 1_000 + id,
        body: DeskSearchBody::new(r#"{"v":1}"#.into()).unwrap(),
    }
}

fn page(id: u128, search: Option<u64>, title: &str) -> DeskPage {
    DeskPage {
        pinned: false,
        scroll: 0,
        agent: None,
        id: DeskPageId::from(id),
        search: search.map(SearchId),
        parent: None,
        row: None,
        tab: None,
        url: format!("https://example.com/{id}"),
        title: title.into(),
        host: "example.com".into(),
        opened_ms: 50,
        closed_ms: None,
    }
}

fn save_search_on(hub: &mut Hub, desk: &WorkEnvironmentSnapshot, id: u64, text: &str) {
    assert!(matches!(
        call(
            hub,
            profile_number(desk),
            DeskCall::SearchSave {
                environment: desk.id,
                search: search(id, text),
            },
        ),
        Ok(DeskReply::Saved)
    ));
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::RgbImage::new(width, height)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    bytes.into_inner()
}

fn put(
    hub: &mut Hub,
    desk: &WorkEnvironmentSnapshot,
    node: DeskPictureNode,
    bytes: Vec<u8>,
) -> Result<DeskPictureName, WorkError> {
    match call(
        hub,
        profile_number(desk),
        DeskCall::PicturePut {
            key: DeskPictureKey {
                environment: desk.id,
                node,
            },
            mime: DeskPictureMime::Png,
            bytes,
        },
    )? {
        DeskReply::PictureStored { name } => Ok(name),
        _ => panic!("stored"),
    }
}

/// A search on the desk and a picture of its results.
fn pictured(hub: &mut Hub, desk: &WorkEnvironmentSnapshot, search_id: u64) -> PathBuf {
    save_search_on(hub, desk, search_id, "ramen near the station");
    let name = put(
        hub,
        desk,
        DeskPictureNode::Results {
            search: SearchId(search_id),
        },
        png(3, 2),
    )
    .unwrap();
    let path = picture_path(hub, profile_number(desk), desk.id, &name);
    assert!(path.is_file());
    path
}

fn desk_dir(hub: &Hub, profile: u128, desk: WorkEnvironmentId) -> PathBuf {
    root(hub)
        .join("desk-pictures")
        .join(ProfileId::from(profile).to_string())
        .join(desk.to_string())
}

fn picture_path(
    hub: &Hub,
    profile: u128,
    desk: WorkEnvironmentId,
    name: &DeskPictureName,
) -> PathBuf {
    desk_dir(hub, profile, desk).join(format!("{}.png", name.as_str()))
}

fn media(hub: &mut Hub, id: u128, width: u32, fetched: bool, related: &[ResourceId]) -> String {
    use sha2::{Digest, Sha256};
    let height = 2;
    let content = png(width, height);
    let digest = format!("{:x}", Sha256::digest(&content));
    hub.media
        .as_ref()
        .unwrap()
        .put(P1.into(), &digest, &content)
        .unwrap();
    let origin = if fetched {
        serde_json::json!({"kind":"fetched","url":"https://example.com/a.png","observed_at":"2026-11-23"})
    } else {
        serde_json::json!({"kind":"imported"})
    };
    let body = serde_json::json!({
        "title":"Picture","pinned":false,
        "content":{"kind":"media","asset":{"version":1,"kind":"image","mime":"image/png","bytes":content.len(),"digest":digest,"name":"a.png","origin":origin,"width":width,"height":height}},
        "related":related.iter().map(ToString::to_string).collect::<Vec<_>>()
    });
    sql(
        hub,
        P1,
        "INSERT INTO user_resources(id,kind,revision,title,pinned,trashed,created_at,updated_at,body,search_text) VALUES (?1,'media',1,'Picture',0,0,1,1,?2,'')",
        &[&ResourceId::from(id).to_string(), &body.to_string()],
    );
    digest
}

fn resource(hub: &mut Hub, id: u128) -> bool {
    hub.profile_conn(P1.into())
        .unwrap()
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM user_resources WHERE id=?1)",
            [ResourceId::from(id).to_string()],
            |r| r.get(0),
        )
        .unwrap()
}

/// What a release before desks could store: two desks holding one objective.
fn share_legacy(hub: &mut Hub, desk: &WorkEnvironmentSnapshot, work: WorkId) {
    let mut body = desk.clone();
    body.elements.push(WorkEnvironmentElement {
        id: WorkElementId::generate(),
        reference: WorkEnvironmentReference::Objective { objective: work },
        area: None,
    });
    body.view = Default::default();
    sql(
        hub,
        profile_number(desk),
        "UPDATE work_environments SET body=?2 WHERE id=?1",
        &[&desk.id.to_string(), &serde_json::to_string(&body).unwrap()],
    );
    sql(
        hub,
        profile_number(desk),
        "INSERT INTO work_environment_refs(environment_id,kind,target) VALUES (?1,'objective',?2)",
        &[&desk.id.to_string(), &work.to_string()],
    );
}

#[test]
fn deleting_one_of_two_desks_sharing_an_objective_keeps_it_its_runs_and_the_other_desk() {
    let (_temp, mut hub) = fixture();
    let a = new_desk(&mut hub, P1, 3);
    let b = new_desk(&mut hub, P1, 3);
    let shared = running_objective(&mut hub, 60);
    let a = add(
        &mut hub,
        &a,
        WorkEnvironmentReference::Objective {
            objective: shared.id,
        },
    )
    .unwrap();
    share_legacy(&mut hub, &b, shared.id);
    let a_picture = pictured(&mut hub, &a, 7);
    let b_picture = pictured(&mut hub, &b, 8);
    let b_bytes = std::fs::read(&b_picture).unwrap();
    let runs = executions(&mut hub, shared.id);
    assert_eq!(runs, 1);

    let erasure = erased(delete_current(&mut hub, &a));
    assert_eq!(erasure.desks, vec![a.id]);
    assert!(erasure.works.is_empty() && erasure.media.is_empty());
    assert!(!erasure.files_pending && !erasure.more);
    assert!(work_exists(&mut hub, P1, shared.id));
    assert_eq!(executions(&mut hub, shared.id), runs);
    assert!(!desk_row(&mut hub, P1, a.id) && desk_row(&mut hub, P1, b.id));
    assert!(!a_picture.exists() && !desk_dir(&hub, P1, a.id).exists());
    assert_eq!(std::fs::read(&b_picture).unwrap(), b_bytes);
    assert!(matches!(
        call(&mut hub, P1, DeskCall::OwnerOf { objective: shared.id }),
        Ok(DeskReply::Owner(Some(owner))) if owner == b.id
    ));
}

#[test]
fn an_exclusive_objective_goes_with_its_desk_and_a_running_one_refuses_everything() {
    let (_temp, mut hub) = fixture();
    let idle = objective(&mut hub, P1, 61);
    let a = new_desk(&mut hub, P1, 3);
    let a = add(
        &mut hub,
        &a,
        WorkEnvironmentReference::Objective { objective: idle.id },
    )
    .unwrap();
    let erasure = erased(delete_current(&mut hub, &a));
    assert_eq!(erasure.works, vec![idle.id]);
    assert!(!work_exists(&mut hub, P1, idle.id));
    assert_eq!(count(&mut hub, P1, "SELECT count(*) FROM desk_erasure"), 0);

    let running = running_objective(&mut hub, 62);
    let c = new_desk(&mut hub, P1, 3);
    let c = add(
        &mut hub,
        &c,
        WorkEnvironmentReference::Objective {
            objective: running.id,
        },
    )
    .unwrap();
    let picture = pictured(&mut hub, &c, 9);
    assert_eq!(delete_current(&mut hub, &c).err(), Some(WorkError::Running));
    assert!(desk_row(&mut hub, P1, c.id));
    assert!(work_exists(&mut hub, P1, running.id));
    assert_eq!(executions(&mut hub, running.id), 1);
    assert!(picture.is_file());
    assert_eq!(count(&mut hub, P1, "SELECT count(*) FROM desk_erasure"), 0);
    assert_eq!(
        count(
            &mut hub,
            P1,
            "SELECT count(*) FROM desk_searches WHERE id='0000000000000009'"
        ),
        1
    );
}

#[test]
fn a_corrupt_run_refuses_ordinary_and_held_deletion() {
    let (_temp, mut hub) = fixture();
    let work = running_objective(&mut hub, 62);
    let desk = new_desk(&mut hub, P1, 3);
    let desk = add(
        &mut hub,
        &desk,
        WorkEnvironmentReference::Objective { objective: work.id },
    )
    .unwrap();
    let picture = pictured(&mut hub, &desk, 9);
    sql(
        &mut hub,
        P1,
        "UPDATE work_executions SET body='{}' WHERE work_id=?1",
        &[&work.id.to_string()],
    );
    assert_eq!(
        delete_current(&mut hub, &desk).err(),
        Some(WorkError::CorruptRun)
    );
    let intent = hold_desk_with_unreadable_body(&mut hub, desk.id);
    assert_eq!(
        call(&mut hub, P1, intent).err(),
        Some(WorkError::CorruptRun)
    );
    assert!(desk_row(&mut hub, P1, desk.id));
    assert_eq!(executions(&mut hub, work.id), 1);
    assert!(picture.is_file());
    assert_eq!(count(&mut hub, P1, "SELECT count(*) FROM desk_erasure"), 0);
}

fn hold_desk_with_unreadable_body(hub: &mut Hub, id: WorkEnvironmentId) -> DeskCall {
    sql(
        hub,
        P1,
        "UPDATE work_environments SET indexed=0,body='{}' WHERE id=?1",
        &[&id.to_string()],
    );
    let DeskReply::Held { desks, .. } = call(
        hub,
        P1,
        DeskCall::HeldList {
            after: None,
            limit: 1,
        },
    )
    .unwrap() else {
        panic!("held desk list");
    };
    let held = &desks[0];
    assert_eq!(held.id, Some(id));
    DeskCall::HeldDelete {
        key: held.key,
        expected: held.confirmation,
    }
}

#[test]
fn a_running_work_refuses_held_desk_deletion() {
    let (_temp, mut hub) = fixture();
    let work = running_objective(&mut hub, 62);
    let desk = new_desk(&mut hub, P1, 3);
    let desk = add(
        &mut hub,
        &desk,
        WorkEnvironmentReference::Objective { objective: work.id },
    )
    .unwrap();
    let picture = pictured(&mut hub, &desk, 9);
    let intent = hold_desk_with_unreadable_body(&mut hub, desk.id);
    assert_eq!(call(&mut hub, P1, intent).err(), Some(WorkError::Running));
    assert!(desk_row(&mut hub, P1, desk.id));
    assert_eq!(executions(&mut hub, work.id), 1);
    assert!(picture.is_file());
    assert_eq!(count(&mut hub, P1, "SELECT count(*) FROM desk_erasure"), 0);
}

#[test]
fn only_fetched_media_no_one_else_holds_goes_and_imported_media_and_folders_stay() {
    let (temp, mut hub) = fixture();
    let a = new_desk(&mut hub, P1, 3);
    let b = new_desk(&mut hub, P1, 3);
    let only = media(&mut hub, 71, 3, true, &[]);
    let shared = media(&mut hub, 72, 4, true, &[]);
    let imported = media(&mut hub, 73, 5, false, &[]);
    let linked = media(&mut hub, 74, 6, true, &[]);
    media(&mut hub, 75, 7, false, &[ResourceId::from(74)]);
    let folder = temp.path().join("granted");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("plan.txt"), b"kept").unwrap();
    let mut desk = a.clone();
    for id in [71, 72, 73, 74] {
        desk = add(
            &mut hub,
            &desk,
            WorkEnvironmentReference::Resource {
                resource: ResourceId::from(id),
            },
        )
        .unwrap();
    }
    desk = add(
        &mut hub,
        &desk,
        WorkEnvironmentReference::Folder {
            path: folder.to_string_lossy().into_owned(),
            name: "granted".into(),
        },
    )
    .unwrap();
    add(
        &mut hub,
        &b,
        WorkEnvironmentReference::Resource {
            resource: ResourceId::from(72),
        },
    )
    .unwrap();
    let blob = |hub: &Hub, digest: &str| {
        hub.media
            .as_ref()
            .unwrap()
            .blob_path(P1.into(), digest)
            .unwrap()
    };
    let erasure = erased(delete_current(&mut hub, &desk));
    assert_eq!(erasure.media, vec![only.clone()]);
    assert!(!resource(&mut hub, 71));
    for kept in [72, 73, 74, 75] {
        assert!(resource(&mut hub, kept), "{kept}");
    }
    hub.profile_conn(P1.into()).unwrap();
    assert!(!blob(&hub, &only).exists());
    for kept in [&shared, &imported, &linked] {
        assert!(blob(&hub, kept).is_file());
    }
    assert_eq!(std::fs::read(folder.join("plan.txt")).unwrap(), b"kept");
}

#[test]
fn another_profiles_directory_with_the_same_desk_name_survives() {
    let (_temp, mut hub) = fixture();
    let a = new_desk(&mut hub, P1, 3);
    pictured(&mut hub, &a, 7);
    let other = desk_dir(&hub, P2, a.id);
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(
        other.join("0123456789abcdef0123456789abcdef.png"),
        b"theirs",
    )
    .unwrap();
    erased(delete_current(&mut hub, &a));
    assert!(!desk_dir(&hub, P1, a.id).exists());
    assert_eq!(
        std::fs::read(other.join("0123456789abcdef0123456789abcdef.png")).unwrap(),
        b"theirs"
    );
}

#[cfg(unix)]
#[test]
fn a_linked_desk_directory_fails_closed_and_stays_journaled() {
    let (temp, mut hub) = fixture();
    let a = new_desk(&mut hub, P1, 3);
    let picture = pictured(&mut hub, &a, 7);
    let name = picture.file_name().unwrap().to_owned();
    let outside = temp.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join(&name), b"outside").unwrap();
    let dir = desk_dir(&hub, P1, a.id);
    std::fs::remove_dir_all(&dir).unwrap();
    std::os::unix::fs::symlink(&outside, &dir).unwrap();
    let erasure = erased(delete_current(&mut hub, &a));
    assert!(erasure.files_pending);
    assert!(!desk_row(&mut hub, P1, a.id));
    assert_eq!(std::fs::read(outside.join(&name)).unwrap(), b"outside");
    assert!(std::fs::symlink_metadata(&dir)
        .unwrap()
        .file_type()
        .is_symlink());
    hub.desk_pictures.as_ref().unwrap().restart_scan(P1.into());
    hub.profile_conn(P1.into()).unwrap();
    drop(hub);
    let mut hub = open(temp.path());
    hub.profile_conn(P1.into()).unwrap();
    assert_eq!(std::fs::read(outside.join(&name)).unwrap(), b"outside");
    assert_eq!(count(&mut hub, P1, "SELECT count(*) FROM desk_erasure"), 1);
}

#[test]
fn a_crash_between_commit_and_unlink_completes_on_reopen() {
    let (temp, mut hub) = fixture();
    let count = |hub: &Hub, profile, query| {
        hub.profiles[&ProfileId::from(profile)]
            .query_row(query, [], |r| r.get::<_, i64>(0))
            .unwrap()
    };
    let idle = objective(&mut hub, P1, 63);
    let a = new_desk(&mut hub, P1, 3);
    let a = add(
        &mut hub,
        &a,
        WorkEnvironmentReference::Objective { objective: idle.id },
    )
    .unwrap();
    let picture = pictured(&mut hub, &a, 7);
    let frames = crate::WorkFrameStore::new(root(&hub).join("work-frames"));
    let record = crate::WorkFrameRecord {
        work: idle.id,
        execution: 1.into(),
        attempt: 2.into(),
        step: 3.into(),
        url: "https://example.com/".into(),
        generation: 1,
        width: 3,
        height: 2,
    };
    frames.put(P1.into(), &record, &png(3, 2)).unwrap();
    #[cfg(feature = "work-execution")]
    adversarial_tests::seed_work_picture(&mut hub, &idle);
    STOP_AFTER_ERASURE_COMMIT.with(|stop| stop.set(true));
    let erasure = erased(delete_current(&mut hub, &a));
    assert!(erasure.files_pending);
    assert!(picture.is_file());
    assert_eq!(frames.list(P1.into(), idle.id).len(), 1);
    assert_eq!(count(&hub, P1, "SELECT count(*) FROM desk_erasure"), 1);
    assert_eq!(
        count(
            &hub,
            P1,
            "SELECT count(*) FROM desk_erasure_works WHERE media_done=0"
        ),
        usize::from(cfg!(feature = "work-execution")) as i64
    );
    drop(hub);
    let mut hub = open(temp.path());
    hub.profile_conn(P1.into()).unwrap();
    assert!(!picture.exists() && !desk_dir(&hub, P1, a.id).exists());
    assert!(frames.list(P1.into(), idle.id).is_empty());
    #[cfg(feature = "work-execution")]
    assert_eq!(adversarial_tests::protected_picture_count(&hub, &idle), 0);
    assert_eq!(count(&hub, P1, "SELECT count(*) FROM desk_erasure"), 0);
}

fn pending_record_cleanup(hub: &mut Hub, desk: &WorkEnvironmentSnapshot) -> WorkSnapshot {
    let work = objective(hub, P1, 80);
    let desk = add(
        hub,
        desk,
        WorkEnvironmentReference::Objective { objective: work.id },
    )
    .unwrap();
    adversarial_tests::seed_work_picture(hub, &work);
    hub.meta
        .execute_batch(
            "CREATE TEMP TRIGGER pause_record_cleanup BEFORE DELETE ON work_record_media
         BEGIN SELECT RAISE(ABORT,'test cleanup paused'); END;",
        )
        .unwrap();
    assert!(erased(delete_current(hub, &desk)).files_pending);
    assert_eq!(adversarial_tests::protected_picture_count(hub, &work), 1);
    hub.meta
        .execute_batch("DROP TRIGGER pause_record_cleanup")
        .unwrap();
    work
}

#[test]
fn a_desk_write_retries_pending_cleanup() {
    let (_temp, mut hub) = fixture();
    let kept = new_desk(&mut hub, P1, 3);
    let erased = new_desk(&mut hub, P1, 3);
    let work = pending_record_cleanup(&mut hub, &erased);

    save_search_on(&mut hub, &kept, 1, "saved");

    assert_eq!(adversarial_tests::protected_picture_count(&hub, &work), 0);
}

#[test]
fn opening_a_desk_retries_pending_cleanup() {
    let (_temp, mut hub) = fixture();
    let kept = new_desk(&mut hub, P1, 3);
    let erased = new_desk(&mut hub, P1, 3);
    let work = pending_record_cleanup(&mut hub, &erased);

    environment(&mut hub, P1, WorkEnvironmentCall::Open { id: kept.id }).unwrap();

    assert_eq!(adversarial_tests::protected_picture_count(&hub, &work), 0);
}

#[test]
fn a_profile_maintenance_turn_retries_pending_cleanup() {
    let (_temp, mut hub) = fixture();
    let erased = new_desk(&mut hub, P1, 3);
    let work = pending_record_cleanup(&mut hub, &erased);

    hub.profile_conn(P1.into()).unwrap();

    assert_eq!(adversarial_tests::protected_picture_count(&hub, &work), 0);
}

#[test]
fn repeated_desk_reads_leave_pending_cleanup_and_write_nothing() {
    let (_temp, mut hub) = fixture();
    let kept = new_desk(&mut hub, P1, 3);
    let picture = pictured(&mut hub, &kept, 7);
    let name = DeskPictureName::of(&DeskPictureNode::Results {
        search: SearchId(7),
    })
    .unwrap();
    let erased = new_desk(&mut hub, P1, 3);
    let work = pending_record_cleanup(&mut hub, &erased);
    let changes = |hub: &Hub| {
        (
            hub.meta.total_changes(),
            hub.profiles[&kept.profile].total_changes(),
        )
    };
    let before = changes(&hub);

    for _ in 0..1_000 {
        assert!(matches!(
            call(
                &mut hub,
                P1,
                DeskCall::PictureRead {
                    environment: kept.id,
                    name: name.clone(),
                }
            ),
            Ok(DeskReply::Picture { .. })
        ));
        assert!(matches!(
            call(&mut hub, P1, DeskCall::Contents { id: kept.id }),
            Ok(DeskReply::Contents(_))
        ));
    }

    assert_eq!(changes(&hub), before);
    assert_eq!(adversarial_tests::protected_picture_count(&hub, &work), 1);
    assert!(picture.is_file());
}

#[test]
fn the_sweep_keeps_recent_desks_and_never_removes_a_file_that_has_a_row() {
    let (_temp, mut hub) = fixture();
    let old = new_desk(&mut hub, P1, 3);
    let recent = new_desk(&mut hub, P1, 3);
    let edge = new_desk(&mut hub, P1, 3);
    let old_picture = pictured(&mut hub, &old, 7);
    let recent_picture = pictured(&mut hub, &recent, 8);
    let edge_picture = pictured(&mut hub, &edge, 9);
    let now = now_ms().unwrap();
    let retention = DESK_PICTURE_RETENTION_MS as i64;
    sql(
        &mut hub,
        P1,
        "UPDATE work_environments SET opened_ms=?2 WHERE id=?1",
        &[&old.id.to_string(), &(now - retention - 60_000)],
    );
    sql(
        &mut hub,
        P1,
        "UPDATE work_environments SET opened_ms=?2 WHERE id=?1",
        &[&edge.id.to_string(), &(now - retention + 60_000)],
    );
    let stray = desk_dir(&hub, P1, recent.id).join("fedcba9876543210fedcba9876543210.png");
    std::fs::write(&stray, b"stray").unwrap();
    let temporary = desk_dir(&hub, P1, recent.id).join(".fedcba9876543210fedcba9876543210.1.2.tmp");
    std::fs::write(&temporary, b"partial").unwrap();
    let unknown = desk_dir(&hub, P1, recent.id).join("notes.txt");
    std::fs::write(&unknown, b"unknown").unwrap();
    let orphan = desk_dir(&hub, P1, WorkEnvironmentId::from(999));
    std::fs::create_dir_all(&orphan).unwrap();
    std::fs::write(
        orphan.join("fedcba9876543210fedcba9876543210.png"),
        b"orphan",
    )
    .unwrap();
    hub.desk_pictures.as_ref().unwrap().restart_scan(P1.into());
    environment(&mut hub, P1, WorkEnvironmentCall::Open { id: recent.id }).unwrap();
    assert!(!old_picture.exists());
    assert!(recent_picture.is_file() && edge_picture.is_file());
    assert!(!stray.exists() && !temporary.exists() && !orphan.exists());
    assert!(unknown.is_file());
    let record = |hub: &mut Hub, desk: &WorkEnvironmentSnapshot| match call(
        hub,
        P1,
        DeskCall::Read { id: desk.id },
    )
    .unwrap()
    {
        DeskReply::Desk(record) => record,
        _ => panic!("record"),
    };
    assert!(record(&mut hub, &old).pictures_dropped);
    assert!(!record(&mut hub, &edge).pictures_dropped);
    assert_eq!(count(&mut hub, P1, "SELECT count(*) FROM desk_pictures"), 2);
    assert_eq!(record(&mut hub, &old).searches.len(), 1);
}

#[test]
fn a_full_desk_or_profile_gives_up_its_least_recently_seen_picture() {
    let (_temp, mut hub) = fixture();
    let a = new_desk(&mut hub, P1, 3);
    save_search_on(&mut hub, &a, 7, "ramen");
    let raw = |hub: &mut Hub, desk: WorkEnvironmentId, first: usize, rows: usize, bytes: usize| {
        sql(
            hub,
            P1,
            "INSERT INTO desk_pictures(environment_id,name,node,mime,bytes,seen_ms) WITH RECURSIVE n(i) AS (VALUES(0) UNION ALL SELECT i+1 FROM n WHERE i<?3-1) SELECT ?1,printf('%032x',?2+i),'{}','image/png',?4,?2+i+1 FROM n",
            &[&desk.to_string(), &(first as i64), &(rows as i64), &(bytes as i64)],
        );
    };
    raw(&mut hub, a.id, 0, MAX_DESK_PICTURES, 10);
    let results = DeskPictureNode::Results {
        search: SearchId(7),
    };
    put(&mut hub, &a, results.clone(), png(3, 2)).unwrap();
    let oldest = format!("{:032x}", 0);
    assert_eq!(
        count(&mut hub, P1, "SELECT count(*) FROM desk_pictures"),
        MAX_DESK_PICTURES as i64
    );
    assert_eq!(
        count(
            &mut hub,
            P1,
            &format!("SELECT count(*) FROM desk_pictures WHERE name='{oldest}'")
        ),
        0
    );

    sql(&mut hub, P1, "DELETE FROM desk_pictures", &[]);
    let mut desks = vec![];
    for number in 0..(MAX_PROFILE_PICTURES / MAX_DESK_PICTURES) {
        let desk = new_desk(&mut hub, P1, 3);
        raw(
            &mut hub,
            desk.id,
            number * MAX_DESK_PICTURES,
            MAX_DESK_PICTURES,
            1,
        );
        desks.push(desk);
    }
    assert_eq!(
        count(&mut hub, P1, "SELECT count(*) FROM desk_pictures"),
        MAX_PROFILE_PICTURES as i64
    );
    put(&mut hub, &a, results.clone(), png(3, 2)).unwrap();
    assert_eq!(
        count(&mut hub, P1, "SELECT count(*) FROM desk_pictures"),
        MAX_PROFILE_PICTURES as i64
    );
    assert_eq!(
        count(&mut hub, P1, "SELECT min(seen_ms) FROM desk_pictures"),
        2
    );

    sql(&mut hub, P1, "DELETE FROM desk_pictures", &[]);
    let size = MAX_DESK_PICTURE_BYTES;
    let fit = MAX_PROFILE_PICTURE_BYTES as usize / size;
    raw(&mut hub, desks[0].id, 0, fit, size);
    put(&mut hub, &a, results, png(3, 2)).unwrap();
    assert_eq!(
        count(&mut hub, P1, "SELECT count(*) FROM desk_pictures"),
        fit as i64
    );
    assert!(
        count(&mut hub, P1, "SELECT sum(bytes) FROM desk_pictures")
            <= MAX_PROFILE_PICTURE_BYTES as i64
    );
}

#[test]
fn startup_tidying_needs_a_restored_session_and_deletes_only_missing_spaces() {
    let (temp, mut hub) = fixture();
    let kept = new_desk(&mut hub, P1, 3);
    let gone = new_desk(&mut hub, P1, 4);
    let theirs = new_desk(&mut hub, P2, 5);
    drop(hub);
    let mut hub = open(temp.path());
    let young = new_desk(&mut hub, P1, 4);
    sql(
        &mut hub,
        P1,
        "UPDATE work_environments SET created_ms=1 WHERE id IN (?1,?2,?3)",
        &[
            &gone.id.to_string(),
            &kept.id.to_string(),
            &young.id.to_string(),
        ],
    );
    hub.save(&sessions(&[(3, P1), (5, P2)])).unwrap();

    hub.recovery_required = Some("fixture".into());
    assert_eq!(
        call(&mut hub, P1, DeskCall::ForgetMissingSpaces).err(),
        Some(WorkError::Unavailable)
    );
    hub.recovery_required = None;
    hub.degraded_profiles.insert(P1.into());
    assert_eq!(
        call(&mut hub, P1, DeskCall::ForgetMissingSpaces).err(),
        Some(WorkError::ProfileUnavailable)
    );
    hub.degraded_profiles.clear();
    let scopes = std::mem::take(&mut hub.session_scopes);
    assert_eq!(
        call(&mut hub, P1, DeskCall::ForgetMissingSpaces).err(),
        Some(WorkError::Unavailable)
    );
    hub.session_scopes = scopes;
    for desk in [&kept, &gone, &young] {
        assert!(desk_row(&mut hub, P1, desk.id));
    }

    let erasure = erased(call(&mut hub, P1, DeskCall::ForgetMissingSpaces));
    assert_eq!(erasure.desks, vec![gone.id]);
    assert!(desk_row(&mut hub, P1, kept.id) && desk_row(&mut hub, P1, young.id));
    assert!(desk_row(&mut hub, P2, theirs.id));
    drop(hub);
    let mut hub = open(temp.path());
    assert_eq!(
        erased(call(&mut hub, P1, DeskCall::ForgetMissingSpaces)).desks,
        vec![young.id]
    );
    assert!(desk_row(&mut hub, P1, kept.id));
}

#[test]
fn unregistered_profiles_are_refused_and_write_nothing() {
    let (_temp, mut hub) = fixture();
    let a = new_desk(&mut hub, P1, 3);
    for refused in [
        DeskCall::Read { id: a.id },
        DeskCall::ImportFrames,
        DeskCall::ForgetMissingSpaces,
        DeskCall::RemoveUntouched { keep: vec![] },
        DeskCall::PicturePut {
            key: DeskPictureKey {
                environment: a.id,
                node: DeskPictureNode::Results {
                    search: SearchId(7),
                },
            },
            mime: DeskPictureMime::Png,
            bytes: png(3, 2),
        },
    ] {
        assert_eq!(
            call(&mut hub, 9, refused).err(),
            Some(WorkError::ProfileUnavailable)
        );
    }
    assert!(!root(&hub)
        .join("desk-pictures")
        .join(ProfileId::from(9).to_string())
        .exists());
    assert!(!root(&hub)
        .join(format!("profile-{}.sqlite", ProfileId::from(9)))
        .exists());
}

#[test]
fn untouched_desks_are_removed_and_anything_done_keeps_a_desk() {
    let (temp, mut hub) = fixture();
    let left = new_desk(&mut hub, P1, 3);
    let searched = new_desk(&mut hub, P1, 3);
    save_search_on(&mut hub, &searched, 7, "ramen");
    let renamed = new_desk(&mut hub, P1, 3);
    change(
        &mut hub,
        &renamed,
        WorkEnvironmentEdit::Rename {
            title: "Trip".into(),
        },
    )
    .unwrap();
    assert_eq!(
        erased(call(&mut hub, P1, DeskCall::Leave { id: left.id })).desks,
        vec![left.id]
    );
    for kept in [&searched, &renamed] {
        assert!(erased(call(&mut hub, P1, DeskCall::Leave { id: kept.id }))
            .desks
            .is_empty());
    }
    let front = new_desk(&mut hub, P1, 3);
    let behind = new_desk(&mut hub, P1, 3);
    // Only desks from an earlier process start are old enough.
    drop(hub);
    let mut hub = open(temp.path());
    let fresh = new_desk(&mut hub, P1, 3);
    sql(
        &mut hub,
        P1,
        "UPDATE work_environments SET created_ms=1 WHERE id IN (?1,?2)",
        &[&front.id.to_string(), &behind.id.to_string()],
    );
    let erasure = erased(call(
        &mut hub,
        P1,
        DeskCall::RemoveUntouched {
            keep: vec![front.id],
        },
    ));
    assert_eq!(erasure.desks, vec![behind.id]);
    for kept in [&front, &fresh, &searched, &renamed] {
        assert!(desk_row(&mut hub, P1, kept.id));
    }
}

#[test]
fn find_matches_titles_searches_and_page_titles_in_one_space() {
    let (_temp, mut hub) = fixture();
    let a = new_desk(&mut hub, P1, 3);
    let b = new_desk(&mut hub, P1, 4);
    save_search_on(&mut hub, &a, 7, "Tokyo ramen");
    save_search_on(&mut hub, &b, 8, "Tokyo ramen");
    call(
        &mut hub,
        P1,
        DeskCall::PageSave {
            environment: a.id,
            page: page(30, Some(7), "Ichiran Shibuya"),
        },
    )
    .unwrap();
    let found = |hub: &mut Hub, query: &str, available: bool| match call_with(
        hub,
        P1,
        DeskCall::Find {
            space: 3.into(),
            query: query.into(),
            limit: 8,
        },
        available,
    ) {
        Ok(DeskReply::Found(found)) => Ok(found.iter().map(|s| s.id).collect::<Vec<_>>()),
        Ok(_) => panic!("found"),
        Err(error) => Err(error),
    };
    assert!(found(&mut hub, "ram", true) == Ok(vec![a.id]));
    assert!(found(&mut hub, "ichiran tokyo", true) == Ok(vec![a.id]));
    assert!(found(&mut hub, "manual", true) == Ok(vec![a.id]));
    assert!(found(&mut hub, "osaka", true) == Ok(vec![]));
    assert!(found(&mut hub, "\"*) OR (", true) == Ok(vec![]));
    assert!(found(&mut hub, "ram", false) == Err(WorkError::NotFound));
    erased(delete_current(&mut hub, &a));
    assert!(found(&mut hub, "ram", true) == Ok(vec![]));
    assert_eq!(
        count(
            &mut hub,
            P1,
            &format!("SELECT count(*) FROM desk_fts WHERE environment='{}'", a.id)
        ),
        0
    );
}

#[test]
fn history_lists_the_most_recently_opened_desk_first_with_what_it_holds() {
    let (_temp, mut hub) = fixture();
    let first = new_desk(&mut hub, P1, 3);
    let second = new_desk(&mut hub, P1, 3);
    save_search_on(&mut hub, &first, 7, "ramen");
    call(
        &mut hub,
        P1,
        DeskCall::PageSave {
            environment: first.id,
            page: page(30, Some(7), "Ichiran"),
        },
    )
    .unwrap();
    sql(
        &mut hub,
        P1,
        "UPDATE work_environments SET opened_ms=10",
        &[],
    );
    environment(&mut hub, P1, WorkEnvironmentCall::Open { id: first.id }).unwrap();
    let list = |hub: &mut Hub, after| {
        environment(
            hub,
            P1,
            WorkEnvironmentCall::List {
                space: 3.into(),
                after,
                limit: 1,
            },
        )
    };
    let Ok(WorkEnvironmentReply::Page { works, next, .. }) = list(&mut hub, None) else {
        panic!("page")
    };
    assert!(works[0].id == first.id);
    assert_eq!((works[0].searches, works[0].pages), (1, 1));
    assert!(!works[0].empty && works[0].requests == vec!["ramen".to_owned()]);
    assert!(works[0].opened_ms.parse::<i64>().unwrap() > 10);
    let Ok(WorkEnvironmentReply::Page { works, next, .. }) = list(&mut hub, next) else {
        panic!("page")
    };
    assert!(works[0].id == second.id);
    assert!(works[0].empty && next.is_none());
    assert_eq!(
        list(&mut hub, Some(WorkEnvironmentId::from(999))).err(),
        Some(WorkError::Conflict)
    );
}

#[test]
fn an_objective_belongs_to_one_desk_and_its_owner_is_found() {
    let (_temp, mut hub) = fixture();
    let work = objective(&mut hub, P1, 64);
    let a = new_desk(&mut hub, P1, 3);
    let b = new_desk(&mut hub, P1, 3);
    add(
        &mut hub,
        &a,
        WorkEnvironmentReference::Objective { objective: work.id },
    )
    .unwrap();
    assert_eq!(
        add(
            &mut hub,
            &b,
            WorkEnvironmentReference::Objective { objective: work.id },
        )
        .err(),
        Some(WorkError::Conflict)
    );
    assert!(matches!(
        call(&mut hub, P1, DeskCall::OwnerOf { objective: work.id }),
        Ok(DeskReply::Owner(Some(owner))) if owner == a.id
    ));
    assert!(matches!(
        call(
            &mut hub,
            P1,
            DeskCall::OwnerOf {
                objective: 65.into()
            }
        ),
        Ok(DeskReply::Owner(None))
    ));
    let searched = WorkEnvironmentReference::Search {
        search: SearchId(77),
    };
    assert_eq!(
        add(&mut hub, &b, searched.clone()).err(),
        Some(WorkError::NotFound)
    );
    save_search_on(&mut hub, &b, 77, "ramen");
    add(&mut hub, &b, searched).unwrap();
}

#[test]
fn old_frames_move_under_their_desk_and_orphans_go() {
    let (_temp, mut hub) = fixture();
    let owned = objective(&mut hub, P1, 66);
    let loose = objective(&mut hub, P1, 67);
    let a = new_desk(&mut hub, P1, 3);
    add(
        &mut hub,
        &a,
        WorkEnvironmentReference::Objective {
            objective: owned.id,
        },
    )
    .unwrap();
    let frames = crate::WorkFrameStore::new(root(&hub).join("work-frames"));
    let record = |work: WorkId, n: u128| crate::WorkFrameRecord {
        work,
        execution: 1.into(),
        attempt: n.into(),
        step: (n + 100).into(),
        url: "https://example.com/".into(),
        generation: 1,
        width: 3,
        height: 2,
    };
    frames
        .put(P1.into(), &record(owned.id, 1), &png(3, 2))
        .unwrap();
    frames
        .put(P1.into(), &record(owned.id, 5), &png(5, 2))
        .unwrap();
    frames
        .put(P1.into(), &record(owned.id, 2), b"not a png")
        .unwrap();
    frames
        .put(P1.into(), &record(99.into(), 3), &png(3, 2))
        .unwrap();
    frames
        .put(P1.into(), &record(loose.id, 4), &png(3, 2))
        .unwrap();
    let DeskReply::Imported {
        moved,
        dropped,
        kept,
        more,
    } = call(&mut hub, P1, DeskCall::ImportFrames).unwrap()
    else {
        panic!("imported")
    };
    // The unusable frame of a held, live work stays where it was.
    assert_eq!((moved, dropped, kept, more), (2, 1, 2, false));
    let unusable = root(&hub)
        .join("work-frames")
        .join(ProfileId::from(P1).to_string())
        .join(format!(
            "{}-{}.json",
            WorkAttemptId::from(2),
            WorkStepId::from(102)
        ));
    assert!(unusable.is_file());
    assert!(frames.list(P1.into(), 99.into()).is_empty());
    assert_eq!(frames.list(P1.into(), loose.id).len(), 1);
    let DeskReply::Pictures(pictures) =
        call(&mut hub, P1, DeskCall::PictureList { environment: a.id }).unwrap()
    else {
        panic!("pictures")
    };
    assert_eq!(pictures.len(), 2);
    for (attempt, step, width) in [(1, 101, 3), (5, 105, 5)] {
        let node = DeskPictureNode::Frame {
            attempt: attempt.into(),
            step: step.into(),
        };
        let entry = pictures.iter().find(|entry| entry.node == node).unwrap();
        let DeskReply::Picture { bytes, .. } = call(
            &mut hub,
            P1,
            DeskCall::PictureRead {
                environment: a.id,
                name: entry.name.clone(),
            },
        )
        .unwrap() else {
            panic!("picture");
        };
        assert_eq!(bytes.0, png(width, 2));
    }
}

#[test]
fn searches_and_pages_are_bounded_typed_and_held_by_one_desk() {
    let (_temp, mut hub) = fixture();
    let a = new_desk(&mut hub, P1, 3);
    let b = new_desk(&mut hub, P1, 3);
    let save = |hub: &mut Hub, desk: WorkEnvironmentId, id: u64| {
        call(
            hub,
            P1,
            DeskCall::SearchSave {
                environment: desk,
                search: search(id, "ramen"),
            },
        )
        .err()
    };
    assert_eq!(
        save(&mut hub, WorkEnvironmentId::from(999), 1),
        Some(WorkError::NotFound)
    );
    for id in 1..=MAX_DESK_SEARCHES as u64 {
        assert_eq!(save(&mut hub, a.id, id), None);
    }
    assert_eq!(save(&mut hub, a.id, 1), None);
    assert_eq!(save(&mut hub, a.id, 100), Some(WorkError::Capacity));
    assert_eq!(save(&mut hub, b.id, 1), Some(WorkError::Conflict));
    let put_page = |hub: &mut Hub, desk: WorkEnvironmentId, page: DeskPage| {
        call(
            hub,
            P1,
            DeskCall::PageSave {
                environment: desk,
                page,
            },
        )
        .err()
    };
    assert_eq!(
        put_page(&mut hub, b.id, page(1, Some(1), "x")),
        Some(WorkError::NotFound)
    );
    let mut child = page(2, None, "child");
    child.parent = Some(DeskPageId::from(1));
    assert_eq!(
        put_page(&mut hub, a.id, child.clone()),
        Some(WorkError::NotFound)
    );
    for id in 1..MAX_DESK_PAGES as u128 {
        let mut value = page(id + u128::from(id > 1), Some(1), "page");
        value.tab = (id == 1).then(|| ItemId::from(5));
        assert_eq!(put_page(&mut hub, a.id, value), None);
    }
    assert_eq!(put_page(&mut hub, a.id, child), None);
    assert_eq!(
        put_page(&mut hub, a.id, page(999, None, "over")),
        Some(WorkError::Capacity)
    );
    assert_eq!(
        put_page(&mut hub, b.id, page(1, None, "moved")),
        Some(WorkError::Conflict)
    );
    let mut other = page(3, None, "takes the tab");
    other.tab = Some(ItemId::from(5));
    assert_eq!(put_page(&mut hub, a.id, other), None);
    assert_eq!(
        count(
            &mut hub,
            P1,
            "SELECT count(*) FROM desk_pages WHERE tab_id IS NOT NULL"
        ),
        1
    );
    let close = |hub: &mut Hub, desk: WorkEnvironmentId, page: u128, at: u64| {
        call(
            hub,
            P1,
            DeskCall::PageClose {
                environment: desk,
                page: DeskPageId::from(page),
                closed_ms: at,
            },
        )
        .err()
    };
    assert_eq!(close(&mut hub, a.id, 3, 49), Some(WorkError::Invalid));
    assert_eq!(close(&mut hub, b.id, 3, 60), Some(WorkError::NotFound));
    assert_eq!(close(&mut hub, a.id, 3, 60), None);
    sql(
        &mut hub,
        P1,
        "UPDATE desk_searches SET body='{\"x\":1}' WHERE id='0000000000000002'",
        &[],
    );
    let DeskReply::Desk(record) = call(&mut hub, P1, DeskCall::Read { id: a.id }).unwrap() else {
        panic!("record")
    };
    assert_eq!(record.searches.len(), MAX_DESK_SEARCHES - 1);
    assert_eq!(record.pages.len(), MAX_DESK_PAGES);
    assert_eq!(record.unreadable, 1);
    assert!(record.space == a.space);
    let closed = record
        .pages
        .iter()
        .find(|p| p.id == DeskPageId::from(3))
        .unwrap();
    assert_eq!(closed.closed_ms, Some(60));
    assert!(closed.tab.is_none());

    sql(
        &mut hub,
        P1,
        "UPDATE desk_payload_usage SET bytes=?1-4",
        &[&(MAX_DESK_PAYLOAD_BYTES as i64)],
    );
    assert_eq!(
        put_page(&mut hub, b.id, page(500, None, "too much")),
        Some(WorkError::Capacity)
    );
    assert_eq!(
        call(&mut hub, P1, DeskCall::Read { id: 999.into() }).err(),
        Some(WorkError::NotFound)
    );
}

#[test]
fn pictures_are_checked_named_by_node_and_read_back_exactly() {
    let (_temp, mut hub) = fixture();
    let a = new_desk(&mut hub, P1, 3);
    let results = DeskPictureNode::Results {
        search: SearchId(7),
    };
    assert_eq!(
        put(&mut hub, &a, results.clone(), png(3, 2)).err(),
        Some(WorkError::NotFound)
    );
    save_search_on(&mut hub, &a, 7, "ramen");
    assert_eq!(
        put(
            &mut hub,
            &a,
            results.clone(),
            png(MAX_DESK_PICTURE_DIMENSION + 1, 1)
        )
        .err(),
        Some(WorkError::Invalid)
    );
    assert!(put(
        &mut hub,
        &a,
        results.clone(),
        png(MAX_DESK_PICTURE_DIMENSION, 1)
    )
    .is_ok());
    let mut truncated = png(3, 2);
    truncated.truncate(12);
    assert_eq!(
        put(&mut hub, &a, results.clone(), truncated).err(),
        Some(WorkError::Invalid)
    );
    assert_eq!(
        put(
            &mut hub,
            &a,
            DeskPictureNode::Page {
                page: DeskPageId::from(1)
            },
            png(3, 2)
        )
        .err(),
        Some(WorkError::NotFound)
    );
    let ghost = WorkEnvironmentSnapshot {
        id: 999.into(),
        ..a.clone()
    };
    assert_eq!(
        put(&mut hub, &ghost, results.clone(), png(3, 2)).err(),
        Some(WorkError::NotFound)
    );
    let name = put(&mut hub, &a, results.clone(), png(4, 4)).unwrap();
    assert_eq!(name, DeskPictureName::of(&results).unwrap());
    let read = |hub: &mut Hub| {
        call(
            hub,
            P1,
            DeskCall::PictureRead {
                environment: a.id,
                name: name.clone(),
            },
        )
    };
    let Ok(DeskReply::Picture { mime, bytes }) = read(&mut hub) else {
        panic!("picture")
    };
    assert_eq!((mime, bytes.0), (DeskPictureMime::Png, png(4, 4)));
    let mut jpeg = std::io::Cursor::new(Vec::new());
    image::RgbImage::new(4, 4)
        .write_to(&mut jpeg, image::ImageFormat::Jpeg)
        .unwrap();
    call(
        &mut hub,
        P1,
        DeskCall::PicturePut {
            key: DeskPictureKey {
                environment: a.id,
                node: results,
            },
            mime: DeskPictureMime::Jpeg,
            bytes: jpeg.into_inner(),
        },
    )
    .unwrap();
    // Each replacement is a new version; the replaced files are gone.
    assert!(!picture_path(&hub, P1, a.id, &name).exists());
    assert!(!desk_dir(&hub, P1, a.id)
        .join(format!("{}.1.png", name.as_str()))
        .exists());
    let jpeg_path = desk_dir(&hub, P1, a.id).join(format!("{}.2.jpg", name.as_str()));
    assert!(jpeg_path.is_file());
    std::fs::write(&jpeg_path, b"\xff\xd8\xff").unwrap();
    assert_eq!(read(&mut hub).err(), Some(WorkError::NotFound));
    let DeskReply::Pictures(pictures) =
        call(&mut hub, P1, DeskCall::PictureList { environment: a.id }).unwrap()
    else {
        panic!("pictures")
    };
    assert_eq!(pictures.len(), 1);
    assert_eq!(pictures[0].mime, DeskPictureMime::Jpeg);
}

#[test]
fn deletion_refuses_stale_revisions_other_spaces_and_live_spaces() {
    let (_temp, mut hub) = fixture();
    let a = new_desk(&mut hub, P1, 3);
    let stale = read_confirmation(&mut hub, &a).unwrap();
    let renamed = change(
        &mut hub,
        &a,
        WorkEnvironmentEdit::Rename {
            title: "Trip".into(),
        },
    )
    .unwrap();
    assert_eq!(
        delete_confirmed(&mut hub, &a, stale).err(),
        Some(WorkError::Conflict)
    );
    let expected = read_confirmation(&mut hub, &renamed).unwrap();
    let elsewhere = WorkEnvironmentSnapshot {
        space: 4.into(),
        ..renamed.clone()
    };
    assert_eq!(
        delete_confirmed(&mut hub, &elsewhere, expected).err(),
        Some(WorkError::NotFound)
    );
    assert_eq!(
        call_with(
            &mut hub,
            P1,
            DeskCall::Delete {
                id: renamed.id,
                space: renamed.space,
                expected,
            },
            false,
        )
        .err(),
        Some(WorkError::NotFound)
    );
    assert_eq!(
        call_with(
            &mut hub,
            P1,
            DeskCall::DeleteSpace { space: 3.into() },
            true
        )
        .err(),
        Some(WorkError::Conflict)
    );
    assert!(desk_row(&mut hub, P1, a.id));
    assert_eq!(delete_confirmed(&mut hub, &renamed, expected).err(), None);
    assert_eq!(
        delete_confirmed(&mut hub, &renamed, expected).err(),
        Some(WorkError::NotFound)
    );
}

#[test]
fn a_space_is_erased_a_batch_at_a_time() {
    let (_temp, mut hub) = fixture();
    for _ in 0..=MAX_DESKS_PER_ERASURE {
        new_desk(&mut hub, P1, 4);
    }
    let other = new_desk(&mut hub, P1, 3);
    // The Space is removed in a committed session before its desks go.
    hub.save(&sessions(&[(3, P1), (5, P2)])).unwrap();
    let space = |hub: &mut Hub| {
        erased(call_with(
            hub,
            P1,
            DeskCall::DeleteSpace { space: 4.into() },
            false,
        ))
    };
    let first = space(&mut hub);
    assert_eq!(first.desks.len(), MAX_DESKS_PER_ERASURE);
    assert!(first.more);
    let second = space(&mut hub);
    assert_eq!(second.desks.len(), 1);
    assert!(!second.more);
    assert!(desk_row(&mut hub, P1, other.id));
    assert_eq!(
        count(&mut hub, P1, "SELECT count(*) FROM work_environments"),
        1
    );
}

#[test]
fn a_profile_holds_at_most_2048_desks() {
    let mut hub = Hub::in_memory().unwrap();
    hub.save(&sessions(&[(3, P1)])).unwrap();
    sql(
        &mut hub,
        P1,
        "WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<?1) INSERT INTO work_environments(id,space_id,revision,view_revision,body,view) SELECT printf('7%025d',i),'00000000000000000000000003',1,1,'{}','{}' FROM n",
        &[&(MAX_DESKS_PER_PROFILE as i64 - 1)],
    );
    new_desk(&mut hub, P1, 3);
    assert_eq!(
        environment(
            &mut hub,
            P1,
            WorkEnvironmentCall::Command {
                command: WorkCommandId::generate(),
                intent: WorkEnvironmentIntent::Create {
                    space: 3.into(),
                    title: "One more".into(),
                },
            },
        )
        .err(),
        Some(WorkError::Capacity)
    );
}

fn v41() -> Connection {
    migrate_to_v41(Connection::open_in_memory().unwrap())
}

fn registered_v41() -> (tempfile::TempDir, Connection) {
    let (temp, hub) = fixture();
    drop(hub);
    let path = temp
        .path()
        .join(format!("profile-{}.sqlite", ProfileId::from(P1)));
    (temp, migrate_to_v41(Connection::open(path).unwrap()))
}

fn migrate_to_v41(mut conn: Connection) -> Connection {
    conn.pragma_update(None, "foreign_keys", true).unwrap();
    let at = crate::migrations::PROFILE
        .iter()
        .position(|m| m.version == 42)
        .unwrap();
    crate::migrations::apply(&mut conn, &crate::migrations::PROFILE[..at]).unwrap();
    conn
}

fn legacy(conn: &Connection, desk: &WorkEnvironmentSnapshot) {
    let mut body = desk.clone();
    body.view = Default::default();
    conn.execute(
        "INSERT INTO work_environments(id,space_id,revision,view_revision,body,view) VALUES (?1,?2,?3,1,?4,?5)",
        params![
            desk.id.to_string(),
            desk.space.to_string(),
            desk.revision.get() as i64,
            serde_json::to_string(&body).unwrap(),
            serde_json::to_string(&desk.view).unwrap()
        ],
    )
    .unwrap();
}

fn legacy_work(conn: &Connection, id: WorkId, updated: i64) {
    conn.execute("INSERT INTO works(id, schema_version, revision, status, objective, created_unix_ms, updated_unix_ms, lifecycle, objective_revision, context_revision, objective_author) VALUES (?1, 2, 1, 'draft', 'Old objective', 1, ?2, 'active', 1, 1, 'user')", params![id.to_string(), updated]).unwrap();
    conn.execute("INSERT INTO work_events(work_id, revision, kind, recorded_unix_ms, author) VALUES (?1, 1, 'created', 1, 'user')", [id.to_string()]).unwrap();
}

type DeskRow = (String, i64, i64, bool, bool);

#[test]
fn v42_derives_references_times_and_find_rows_from_every_v41_desk() {
    use crate::migrations::{apply, validate_current, PROFILE};

    let (temp, mut conn) = registered_v41();
    let shared: WorkId = 80.into();
    legacy_work(&conn, shared, 5_000_000);
    let desk = |id: u128, title: &str, elements: Vec<WorkEnvironmentReference>| {
        let mut desk = WorkEnvironmentSnapshot::create(
            WorkEnvironmentId::from(id),
            P1.into(),
            3.into(),
            title.into(),
        )
        .unwrap();
        desk.elements = elements
            .into_iter()
            .map(|reference| WorkEnvironmentElement {
                id: WorkElementId::generate(),
                reference,
                area: None,
            })
            .collect();
        desk
    };
    let a = desk(
        (1_000_u128 << 80) | 1,
        "Kyoto trip",
        vec![
            WorkEnvironmentReference::Objective { objective: shared },
            WorkEnvironmentReference::Resource {
                resource: ResourceId::from(5),
            },
            WorkEnvironmentReference::Browser {
                tab: ItemId::from(6),
            },
        ],
    );
    let b = desk(
        (2_000_u128 << 80) | 2,
        "Second desk",
        vec![WorkEnvironmentReference::Objective { objective: shared }],
    );
    legacy(&conn, &a);
    legacy(&conn, &b);
    let malformed = WorkEnvironmentId::from((3_000_u128 << 80) | 3);
    conn.execute(
        "INSERT INTO work_environments(id,space_id,revision,view_revision,body,view) VALUES (?1,'00000000000000000000000003',1,1,'{\"not\":\"a desk\"}','{}')",
        [malformed.to_string()],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO work_environments(id,space_id,revision,view_revision,body,view) VALUES ('not-a-ulid-but-twenty-six!','00000000000000000000000003',1,1,'[[[[','{}')",
        [],
    )
    .unwrap();
    let v42 = &PROFILE[..PROFILE.partition_point(|migration| migration.version <= 42)];
    apply(&mut conn, v42).unwrap();
    assert_eq!(validate_current(&conn, v42).unwrap(), 42);
    let refs = |conn: &Connection| {
        conn.prepare("SELECT environment_id,kind,target FROM work_environment_refs ORDER BY 1,2,3")
            .unwrap()
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    };
    let rows = |conn: &Connection| -> Vec<DeskRow> {
        conn.prepare("SELECT id,created_ms,opened_ms,indexed,pictures_dropped FROM work_environments ORDER BY id")
            .unwrap()
            .query_map([], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    };
    let derived = refs(&conn);
    assert_eq!(
        derived,
        vec![
            (
                a.id.to_string(),
                "browser".to_owned(),
                ItemId::from(6).to_string()
            ),
            (a.id.to_string(), "objective".to_owned(), shared.to_string()),
            (
                a.id.to_string(),
                "resource".to_owned(),
                ResourceId::from(5).to_string()
            ),
            (b.id.to_string(), "objective".to_owned(), shared.to_string()),
        ]
    );
    let stored = rows(&conn);
    assert_eq!(
        stored,
        vec![
            (a.id.to_string(), 1_000, 5_000_000, true, false),
            (b.id.to_string(), 2_000, 5_000_000, true, false),
            (malformed.to_string(), 3_000, 3_000, false, false),
            ("not-a-ulid-but-twenty-six!".to_owned(), 0, 0, false, false),
        ]
    );
    let finds = |conn: &Connection, term: &str| -> i64 {
        conn.query_row(
            "SELECT count(*) FROM desk_fts WHERE desk_fts MATCH ?1",
            [term],
            |r| r.get(0),
        )
        .unwrap()
    };
    assert_eq!(finds(&conn, "kyoto"), 1);
    let tx = conn.transaction().unwrap();
    backfill(&tx).unwrap();
    tx.commit().unwrap();
    assert_eq!(refs(&conn), derived);
    assert_eq!(rows(&conn), stored);
    assert_eq!(finds(&conn, "kyoto"), 1);

    apply(&mut conn, PROFILE).unwrap();
    assert_eq!(
        validate_current(&conn, PROFILE).unwrap(),
        PROFILE.last().unwrap().version
    );
    assert_eq!(refs(&conn), derived);
    assert!(rows(&conn).iter().all(|(_, _, _, indexed, _)| !indexed));
    assert_eq!(finds(&conn, "kyoto"), 1);
    drop(conn);

    let mut hub = open(temp.path());
    let conn = hub.profile_conn(P1.into()).unwrap();
    assert_eq!(refs(conn), derived);
    assert_eq!(rows(conn), stored);
    assert_eq!(finds(conn, "kyoto"), 1);
}

#[test]
fn an_unreadable_desk_makes_every_erasure_keep_shared_records() {
    let (_temp, mut hub) = fixture();
    let work = objective(&mut hub, P1, 68);
    let a = new_desk(&mut hub, P1, 3);
    let a = add(
        &mut hub,
        &a,
        WorkEnvironmentReference::Objective { objective: work.id },
    )
    .unwrap();
    let unreadable = new_desk(&mut hub, P1, 3);
    sql(
        &mut hub,
        P1,
        "UPDATE work_environments SET body='{}',indexed=0 WHERE id=?1",
        &[&unreadable.id.to_string()],
    );
    let erasure = erased(delete_current(&mut hub, &a));
    assert_eq!(erasure.desks, vec![a.id]);
    assert!(erasure.works.is_empty());
    assert!(work_exists(&mut hub, P1, work.id));
    assert!(desk_row(&mut hub, P1, unreadable.id));
}

#[test]
fn a_journal_entry_never_removes_the_directory_of_a_desk_that_exists() {
    let (temp, mut hub) = fixture();
    let a = new_desk(&mut hub, P1, 3);
    let picture = pictured(&mut hub, &a, 7);
    sql(
        &mut hub,
        P1,
        "INSERT INTO desk_erasure(environment_id,recorded_ms,files_done,works_done) VALUES (?1,1,0,1)",
        &[&a.id.to_string()],
    );
    drop(hub);
    let mut hub = open(temp.path());
    assert!(picture.is_file());
    assert!(desk_row(&mut hub, P1, a.id));
    assert_eq!(count(&mut hub, P1, "SELECT count(*) FROM desk_erasure"), 1);
}

#[test]
fn a_desk_with_a_journal_entry_is_deleted_when_the_delete_confirms_it() {
    let (_temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    let path = pictured(&mut hub, &desk, 7);
    sql(
        &mut hub,
        P1,
        "INSERT INTO desk_erasure(environment_id,recorded_ms,files_done,works_done) VALUES (?1,1,1,1)",
        &[&desk.id.to_string()],
    );
    assert_eq!(delete(&mut hub, &desk).unwrap_err(), WorkError::Conflict);
    let erasure = erased(delete_current(&mut hub, &desk));
    assert_eq!(erasure.desks, vec![desk.id]);
    assert!(!desk_row(&mut hub, P1, desk.id));
    assert!(!path.exists());
    assert_eq!(count(&mut hub, P1, "SELECT count(*) FROM desk_erasure"), 0);
}

#[test]
fn a_picture_or_view_write_does_not_change_what_a_delete_confirms() {
    let (_temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    save_search_on(&mut hub, &desk, 7, "saved");
    let DeskReply::Desk(record) = call(&mut hub, P1, DeskCall::Read { id: desk.id }).unwrap()
    else {
        panic!("record")
    };
    put(
        &mut hub,
        &desk,
        DeskPictureNode::Results {
            search: SearchId(7),
        },
        png(3, 2),
    )
    .unwrap();
    environment(&mut hub, P1, WorkEnvironmentCall::Open { id: desk.id }).unwrap();
    let erasure = erased(call(
        &mut hub,
        P1,
        DeskCall::Delete {
            id: desk.id,
            space: desk.space,
            expected: record.revision,
        },
    ));
    assert_eq!(erasure.desks, vec![desk.id]);
}

#[test]
fn a_selected_desk_survives_tidying_with_an_empty_front_list_after_a_restart() {
    let (temp, mut hub) = fixture();
    let behind = new_desk(&mut hub, P1, 3);
    let selected = new_desk(&mut hub, P1, 3);
    drop(hub);
    let mut hub = open(temp.path());
    environment(&mut hub, P1, WorkEnvironmentCall::Open { id: selected.id }).unwrap();
    sql(
        &mut hub,
        P1,
        "UPDATE work_environments SET created_ms=1",
        &[],
    );
    let erasure = erased(call(
        &mut hub,
        P1,
        DeskCall::RemoveUntouched { keep: vec![] },
    ));
    assert_eq!(erasure.desks, vec![behind.id]);
    assert!(desk_row(&mut hub, P1, selected.id));
    assert!(
        erased(call(&mut hub, P1, DeskCall::Leave { id: selected.id }))
            .desks
            .is_empty()
    );
}

#[test]
fn a_repaired_session_does_not_authorize_deleting_its_space() {
    let (temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 4);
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
    assert_eq!(
        call_with(
            &mut hub,
            P1,
            DeskCall::DeleteSpace { space: desk.space },
            false
        )
        .unwrap_err(),
        WorkError::Unavailable
    );
    assert_eq!(
        call(&mut hub, P1, DeskCall::ForgetMissingSpaces).unwrap_err(),
        WorkError::Unavailable
    );
    assert!(desk_row(&mut hub, P1, desk.id));
}

#[test]
fn a_repaired_session_keeps_its_hold_across_an_automatic_save_and_restart() {
    let (temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 4);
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
    hub.save(&sessions(&[(3, P1), (5, P2)])).unwrap();
    drop(hub);
    let mut hub = open(temp.path());
    assert_eq!(
        call(&mut hub, P1, DeskCall::ForgetMissingSpaces).unwrap_err(),
        WorkError::Unavailable
    );
    assert!(desk_row(&mut hub, P1, desk.id));
}

#[test]
fn a_desk_in_an_unsaved_space_waits_for_a_session_saved_after_it() {
    let (temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 6);
    drop(hub);
    let mut hub = open(temp.path());
    assert!(erased(call(&mut hub, P1, DeskCall::ForgetMissingSpaces))
        .desks
        .is_empty());
    assert!(desk_row(&mut hub, P1, desk.id));
    hub.save(&sessions(&[(3, P1), (4, P1), (5, P2)])).unwrap();
    assert_eq!(
        erased(call(&mut hub, P1, DeskCall::ForgetMissingSpaces)).desks,
        vec![desk.id]
    );
}

#[test]
fn tidying_sets_aside_an_unreadable_id_and_still_removes_its_neighbours() {
    let (temp, mut hub) = fixture();
    let old = new_desk(&mut hub, P1, 3);
    drop(hub);
    let mut hub = open(temp.path());
    let fresh = new_desk(&mut hub, P1, 3);
    sql(&mut hub, P1, "INSERT INTO work_environments(id,space_id,revision,view_revision,body,view,created_ms,indexed,created_gen) VALUES (CAST(X'ff' || ?1 AS TEXT),?2,1,1,'{\"elements\":[],\"areas\":[]}','{}',1,1,0)",
        &[&"a".repeat(25), &old.space.to_string()]);
    sql(
        &mut hub,
        P1,
        "UPDATE work_environments SET created_ms=1",
        &[],
    );
    let erasure = erased(call(
        &mut hub,
        P1,
        DeskCall::RemoveUntouched {
            keep: vec![fresh.id],
        },
    ));
    assert_eq!((erasure.desks, erasure.held), (vec![old.id], 1));
    assert_eq!(
        count(&mut hub, P1, "SELECT count(*) FROM work_environments"),
        2
    );
}

#[test]
fn a_new_request_after_an_erasure_is_admitted_and_a_changed_replay_conflicts() {
    use zephium_core::resources::{MediaImport, MediaOrigin, ResourceError, ResourceResponse};
    let (_temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    let import = |request: &str, bytes: Vec<u8>| MediaImport {
        request_id: request.into(),
        name: "picture.png".into(),
        origin: MediaOrigin::Fetched {
            url: "https://example.com/picture.png".into(),
            observed_at: "2026-11-23".into(),
        },
        bytes: bytes.into(),
    };
    let ResourceResponse::Applied { record, .. } =
        hub.import_media(P1.into(), import("desk-image-request-0001", png(3, 2)))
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
    assert!(matches!(
        hub.import_media(P1.into(), import("desk-image-request-0001", png(4, 2))),
        ResourceResponse::Error {
            error: ResourceError::Conflict
        }
    ));
    assert!(matches!(
        hub.import_media(P1.into(), import("desk-image-request-0002", png(3, 2))),
        ResourceResponse::Applied { .. }
    ));
    assert_eq!(
        count(&mut hub, P1, "SELECT count(*) FROM user_resources"),
        1
    );
}

#[test]
fn a_replacement_that_cannot_take_a_new_version_keeps_the_picture() {
    let (_temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    save_search_on(&mut hub, &desk, 7, "saved");
    let node = DeskPictureNode::Results {
        search: SearchId(7),
    };
    let name = put(&mut hub, &desk, node.clone(), png(3, 2)).unwrap();
    sql(
        &mut hub,
        P1,
        "UPDATE desk_pictures SET version=4294967295",
        &[],
    );
    assert_eq!(
        put(&mut hub, &desk, node, png(4, 2)),
        Err(WorkError::Capacity)
    );
    assert_eq!(
        count(
            &mut hub,
            P1,
            &format!(
                "SELECT version FROM desk_pictures WHERE name='{}'",
                name.as_str()
            )
        ),
        4_294_967_295
    );
}

#[test]
fn a_small_picture_makes_room_under_the_profile_byte_ceiling() {
    let (_temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    save_search_on(&mut hub, &desk, 7, "saved");
    let rows = (MAX_PROFILE_PICTURE_BYTES / MAX_DESK_PICTURE_BYTES as u64) as i64;
    sql(
        &mut hub,
        P1,
        "INSERT INTO desk_pictures(environment_id,name,node,mime,bytes,seen_ms) WITH RECURSIVE n(i) AS (VALUES(0) UNION ALL SELECT i+1 FROM n WHERE i<?2-1) SELECT ?1,printf('%032x',i),'{}','image/png',?3,i+1 FROM n",
        &[&desk.id.to_string(), &rows, &(MAX_DESK_PICTURE_BYTES as i64)],
    );
    put(
        &mut hub,
        &desk,
        DeskPictureNode::Results {
            search: SearchId(7),
        },
        png(1, 1),
    )
    .unwrap();
    assert_eq!(
        count(&mut hub, P1, "SELECT count(*) FROM desk_pictures"),
        rows
    );
    assert_eq!(
        count(
            &mut hub,
            P1,
            &format!("SELECT count(*) FROM desk_pictures WHERE name='{:032x}'", 0)
        ),
        0
    );
    assert!(
        count(&mut hub, P1, "SELECT sum(bytes) FROM desk_pictures")
            <= MAX_PROFILE_PICTURE_BYTES as i64
    );
}

#[cfg(feature = "work-execution")]
fn seed_record_media(
    hub: &mut Hub,
    work: WorkId,
    records: &[u16],
) -> Vec<zephium_core::work::media::WorkRecordMediaRefV1> {
    use zephium_core::work::media::{WorkRecordMediaOriginV1, WorkRecordMediaRefV1};
    let mut run = [0_u8; 96];
    run[0] = 1;
    run[1] = zephium_agentic::AgentWorkDisposition::Succeeded as u8;
    run[15] = 3;
    run[16..32].copy_from_slice(&zephium_agentic::AgentWorkIncarnation::generate().bytes());
    run[47] = 1;
    run[63] = 1;
    let run = zephium_agentic::AgentWorkRecord::decode(run).unwrap();
    let profile = ProfileId::from(P1);
    let extraction = zephium_core::work::WorkArtifactId::from(33);
    hub.meta.execute("INSERT INTO agent_work_runs(run_key,record,terminal,result_profile,settled) VALUES (?1,?2,1,?3,1)",
        params![run.key().as_slice(), run.as_bytes().as_slice(), profile.to_string()]).unwrap();
    hub.meta.execute("INSERT INTO agent_work_artifacts(run_key,profile_id,artifact_id,digest,body) VALUES (?1,?2,?3,?4,?5)",
        params![run.key().as_slice(), profile.to_string(), extraction.bytes().as_slice(), [0_u8; 32].as_slice(), b"capture fixture".as_slice()]).unwrap();
    records
        .iter()
        .map(|&record| {
            let media = WorkRecordMediaRefV1 {
                profile,
                work,
                execution: 30.into(),
                attempt: 31.into(),
                step: 32.into(),
                extraction,
                record,
                source: "ab".repeat(32),
                digest: "cd".repeat(32),
                width: 3,
                height: 2,
                origin: WorkRecordMediaOriginV1::NativeCrop,
            };
            hub.meta.execute("INSERT INTO work_record_media(profile_id,work_id,execution_id,attempt_id,step_id,record_index,extraction_id,metadata,png) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
                params![profile.to_string(), work.to_string(), media.execution.to_string(), media.attempt.to_string(), media.step.to_string(), record, extraction.bytes().as_slice(), serde_json::to_vec(&media).unwrap(), png(3, 2)]).unwrap();
            media
        })
        .collect()
}

#[cfg(feature = "work-execution")]
#[test]
fn an_edited_copy_keeps_the_pictures_it_shows_wherever_it_moved_them() {
    let (_temp, mut hub) = fixture();
    let work = WorkId::from(70);
    let media = seed_record_media(&mut hub, work, &[0, 1, 2]);
    let edited = serde_json::json!({
        "version": 1,
        "data": {"kind": "table", "sections": [{"rows": [{"cells": [{"record_media": media[2]}]}]}]},
        "revises": {"basis": "user", "work": work.to_string()},
    });
    sql(&mut hub, P1, "INSERT INTO user_resources(id,kind,revision,title,pinned,trashed,created_at,updated_at,body,search_text) VALUES (?1,'object',1,'Edited picks',0,0,1,1,?2,'')",
        &[&ResourceId::generate().to_string(), &edited.to_string()]);
    let rows = |hub: &Hub| -> Vec<i64> {
        let mut statement = hub
            .meta
            .prepare("SELECT record_index FROM work_record_media ORDER BY record_index")
            .unwrap();
        statement
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    };
    assert!(hub.remove_record_media(P1.into(), work));
    assert_eq!(rows(&hub), vec![2]);
    sql(
        &mut hub,
        P1,
        "UPDATE user_resources SET body=?1",
        &[&format!("{{\"broken\": \"{work}\"")],
    );
    assert!(hub.remove_record_media(P1.into(), work));
    assert_eq!(
        rows(&hub),
        vec![2],
        "an unreadable copy keeps what it may show"
    );
    sql(&mut hub, P1, "DELETE FROM user_resources", &[]);
    assert!(hub.remove_record_media(P1.into(), work));
    assert!(rows(&hub).is_empty());
}

#[path = "adversarial_tests.rs"]
mod adversarial_tests;

#[path = "reconciliation_tests.rs"]
mod reconciliation_tests;

#[path = "rule_tests.rs"]
mod rule_tests;

#[test]
fn desk_actor_refuses_private_profile_rows_and_picture_files() {
    let (directory, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    let private = 88_u128;
    let search = search(1, "private fixture");
    for request in [
        DeskCall::SearchSave {
            environment: desk.id,
            search,
        },
        DeskCall::PicturePut {
            key: DeskPictureKey {
                environment: desk.id,
                node: DeskPictureNode::Results {
                    search: SearchId(1),
                },
            },
            mime: DeskPictureMime::Png,
            bytes: png(1, 1),
        },
    ] {
        assert!(matches!(
            call(&mut hub, private, request),
            Err(WorkError::ProfileUnavailable)
        ));
    }
    let profile = ProfileId::from(private);
    assert!(!directory
        .path()
        .join(format!("profile-{profile}.sqlite"))
        .exists());
    assert!(!directory.path().join("desk-pictures").exists());
    let DeskReply::Contents(contents) =
        call(&mut hub, P1, DeskCall::Contents { id: desk.id }).unwrap()
    else {
        panic!("desk contents");
    };
    assert!(contents.searches.is_empty());
    assert!(contents.pictures.is_empty());
}

#[test]
fn a_successful_picture_write_clears_the_dropped_flag() {
    let (_directory, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    save_search_on(&mut hub, &desk, 1, "fixture");
    hub.desk_conn(P1.into())
        .unwrap()
        .execute(
            "UPDATE work_environments SET pictures_dropped=1 WHERE id=?1",
            [desk.id.to_string()],
        )
        .unwrap();
    put(
        &mut hub,
        &desk,
        DeskPictureNode::Results {
            search: SearchId(1),
        },
        png(1, 1),
    )
    .unwrap();
    let DeskReply::Contents(contents) =
        call(&mut hub, P1, DeskCall::Contents { id: desk.id }).unwrap()
    else {
        panic!("desk contents");
    };
    assert!(!contents.pictures_dropped);
    assert_eq!(contents.pictures.len(), 1);
}

#[test]
fn restoring_tab_pages_never_assigns_one_logical_tab_to_two_desks() {
    let (_directory, mut hub) = fixture();
    let first = new_desk(&mut hub, P1, 3);
    let second = new_desk(&mut hub, P1, 3);
    let tab = ItemId::from(0xabcd);
    for (id, desk) in [(1, first.id), (2, second.id)] {
        let mut value = page(id, None, "Page");
        value.tab = (id == 1).then_some(tab);
        call(
            &mut hub,
            P1,
            DeskCall::PageSave {
                environment: desk,
                page: value,
            },
        )
        .unwrap();
    }
    // The database index compares stored text. Both spellings decode to the same tab.
    hub.desk_conn(P1.into())
        .unwrap()
        .execute(
            "UPDATE desk_pages SET tab_id=?1 WHERE id=?2",
            params![
                tab.to_string().to_ascii_lowercase(),
                DeskPageId::from(2).to_string()
            ],
        )
        .unwrap();
    if let Ok(DeskReply::TabPages(records)) = call(
        &mut hub,
        P1,
        DeskCall::TabPages {
            live: vec![tab],
            limit: MAX_DESK_TAB_PAGES,
        },
    ) {
        let owners: Vec<_> = records
            .pages
            .iter()
            .filter(|record| record.page.tab == Some(tab))
            .collect();
        assert!(
            owners.len() <= 1,
            "two durable desks claimed the same restored tab"
        );
        assert!(owners.iter().all(|record| record.desk == first.id));
    }
}

#[test]
fn tab_page_limits_count_only_live_canonical_unambiguous_claims() {
    let (_directory, mut hub) = fixture();
    let first = new_desk(&mut hub, P1, 3).id;
    let second = new_desk(&mut hub, P1, 4).id;
    for (id, desk) in [(1, first), (2, first), (3, first), (4, second)] {
        let mut value = page(id, None, "Page");
        value.tab = Some(ItemId::from(id + 0xabc));
        call(
            &mut hub,
            P1,
            DeskCall::PageSave {
                environment: desk,
                page: value,
            },
        )
        .unwrap();
    }
    let first_tab = ItemId::from(1 + 0xabc);
    let other = ItemId::from(4 + 0xabc);
    let get = |hub: &mut Hub, live, limit| {
        let DeskReply::TabPages(result) =
            call(hub, P1, DeskCall::TabPages { live, limit }).unwrap()
        else {
            panic!("expected a roster");
        };
        result
    };
    let exact = get(&mut hub, vec![first_tab, other], 2);
    assert_eq!(exact.pages.len(), 2);
    assert!(!exact.truncated);
    assert_eq!(exact.unreadable, 0);
    let partial = get(&mut hub, vec![first_tab, other], 1);
    assert_eq!(partial.pages.len(), 1);
    assert!(partial.truncated);

    hub.desk_conn(P1.into())
        .unwrap()
        .execute(
            "UPDATE desk_pages SET tab_id=?1 WHERE id=?2",
            params![
                first_tab.to_string().to_ascii_lowercase(),
                DeskPageId::from(4).to_string()
            ],
        )
        .unwrap();
    let ambiguous = get(&mut hub, vec![first_tab, other], 1);
    assert!(ambiguous.pages.is_empty());
    assert_eq!(ambiguous.unreadable, 1);
    assert!(!ambiguous.truncated);
    let DeskReply::Contents(contents) =
        call(&mut hub, P1, DeskCall::Contents { id: second }).unwrap()
    else {
        panic!("expected desk contents");
    };
    assert!(contents.pages.is_empty());
    assert_eq!(contents.unreadable, 1);
    let saved: String = hub
        .desk_conn(P1.into())
        .unwrap()
        .query_row(
            "SELECT tab_id FROM desk_pages WHERE id=?",
            [DeskPageId::from(4).to_string()],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(saved, first_tab.to_string().to_ascii_lowercase());
}

#[test]
fn a_delayed_detach_cannot_close_a_reopened_page() {
    let (_directory, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3).id;
    let mut saved = page(1, None, "Page");
    let old = ItemId::from(14);
    let new = ItemId::from(15);
    saved.tab = Some(new);
    call(
        &mut hub,
        P1,
        DeskCall::PageSave {
            environment: desk,
            page: saved.clone(),
        },
    )
    .unwrap();
    for tab in [old, new, new] {
        call(
            &mut hub,
            P1,
            DeskCall::PageDetach {
                environment: desk,
                page: saved.id,
                tab,
                closed_ms: saved.opened_ms + 1,
            },
        )
        .unwrap();
        let (pages, _) = desk_pages(hub.desk_conn(P1.into()).unwrap(), desk).unwrap();
        if tab == old {
            assert_eq!(pages[0], saved);
        } else {
            assert_eq!(pages[0].tab, None);
            assert_eq!(pages[0].closed_ms, Some(saved.opened_ms + 1));
            assert_eq!(pages[0].url, saved.url);
        }
    }
}

#[test]
fn tab_roster_counts_an_oversized_unpaired_row_entry_as_unreadable() {
    let (_directory, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3).id;
    let tab = ItemId::from(13);
    let mut saved = page(1, None, "Page");
    saved.tab = Some(tab);
    call(
        &mut hub,
        P1,
        DeskCall::PageSave {
            environment: desk,
            page: saved,
        },
    )
    .unwrap();
    let conn = hub.desk_conn(P1.into()).unwrap();
    conn.pragma_update(None, "ignore_check_constraints", true)
        .unwrap();
    conn.execute(
        "UPDATE desk_pages SET row_slot=NULL,row_entry=?1 WHERE environment_id=?2",
        params!["x".repeat(MAX_DESK_ROW_ENTRY_BYTES + 1), desk.to_string()],
    )
    .unwrap();
    conn.pragma_update(None, "ignore_check_constraints", false)
        .unwrap();
    let (pages, unreadable) = desk_pages(conn, desk).unwrap();
    assert!(pages.is_empty());
    assert_eq!(unreadable, 1);
    let DeskReply::TabPages(roster) = call(
        &mut hub,
        P1,
        DeskCall::TabPages {
            live: vec![tab],
            limit: 1,
        },
    )
    .unwrap() else {
        panic!("expected tab roster");
    };
    assert_eq!(roster.unreadable, u32::from(unreadable));
    assert!(roster.pages.is_empty());
}

#[test]
fn a_stale_claim_with_an_unreadable_title_is_detached_without_changing_the_page() {
    let (_directory, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3).id;
    let mut kept = page(1, None, "Page");
    kept.tab = Some(ItemId::from(14));
    call(
        &mut hub,
        P1,
        DeskCall::PageSave {
            environment: desk,
            page: kept.clone(),
        },
    )
    .unwrap();
    let damaged = "x".repeat(MAX_DESK_PAGE_TITLE_BYTES + 1);
    let conn = hub.desk_conn(P1.into()).unwrap();
    conn.pragma_update(None, "ignore_check_constraints", true)
        .unwrap();
    conn.execute(
        "UPDATE desk_pages SET title=?1 WHERE environment_id=?2",
        params![damaged, desk.to_string()],
    )
    .unwrap();
    conn.pragma_update(None, "ignore_check_constraints", false)
        .unwrap();
    assert!(matches!(
        call(
            &mut hub,
            P1,
            DeskCall::ReconcileTabClaims {
                agreements: Vec::new()
            }
        ),
        Ok(DeskReply::TabClaims(claims)) if claims.agreements.is_empty()
    ));
    let (tab, title, address): (Option<String>, String, String) = hub
        .desk_conn(P1.into())
        .unwrap()
        .query_row(
            "SELECT tab_id,title,url FROM desk_pages WHERE environment_id=?1 AND id=?2",
            params![desk.to_string(), kept.id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(title, damaged);
    assert_eq!(address, kept.url);
    assert!(tab.is_none());
    let DeskReply::Contents(contents) =
        call(&mut hub, P1, DeskCall::Contents { id: desk }).unwrap()
    else {
        panic!("expected desk contents");
    };
    assert_eq!(contents.unreadable, 1);
    assert!(contents.pages.is_empty());
}

#[test]
fn a_refused_search_is_absent_from_a_recreated_desk() {
    let (_directory, mut hub) = fixture();
    let old = new_desk(&mut hub, P1, 3);
    let incarnation = |hub: &mut Hub| -> String {
        hub.profile_conn(P1.into())
            .unwrap()
            .query_row(
                "SELECT incarnation FROM work_environments WHERE id=?1",
                [old.id.to_string()],
                |row| row.get(0),
            )
            .unwrap()
    };
    let original = incarnation(&mut hub);
    erased(delete_current(&mut hub, &old));
    assert!(matches!(
        call(
            &mut hub,
            P1,
            DeskCall::SearchSave {
                environment: old.id,
                search: search(91, "From the old desk")
            }
        ),
        Err(WorkError::NotFound)
    ));
    let generation = hub.desk_generation;
    let tx = hub.profile_conn(P1.into()).unwrap().transaction().unwrap();
    super::super::environment_store::write(&tx, &old, true).unwrap();
    stamp_created(&tx, old.id, generation).unwrap();
    tx.commit().unwrap();
    assert_ne!(incarnation(&mut hub), original);
    environment(&mut hub, P1, WorkEnvironmentCall::Open { id: old.id }).unwrap();
    let DeskReply::Contents(contents) =
        call(&mut hub, P1, DeskCall::Contents { id: old.id }).unwrap()
    else {
        panic!("expected replacement desk contents");
    };
    assert!(contents.searches.iter().all(|s| s.id != SearchId(91)));
}

#[test]
fn reconcile_preserves_only_agreeing_live_claims_and_keeps_the_saved_pages() {
    for (case, local, durable) in [
        ("agree", true, true),
        ("store only", false, true),
        ("session only", true, false),
        ("neither", false, false),
    ] {
        let (_directory, mut hub) = fixture();
        let desk = new_desk(&mut hub, P1, 3);
        let mut saved = page(1, None, "Original title");
        let tab = ItemId::from(14);
        saved.tab = durable.then_some(tab);
        call(
            &mut hub,
            P1,
            DeskCall::PageSave {
                environment: desk.id,
                page: saved.clone(),
            },
        )
        .unwrap();
        let identity = TabDesk {
            profile: P1.into(),
            space: desk.space,
            desk: desk.id,
            page: saved.id,
        };
        let DeskReply::TabClaims(result) = call(
            &mut hub,
            P1,
            DeskCall::ReconcileTabClaims {
                agreements: local.then_some((tab, identity)).into_iter().collect(),
            },
        )
        .unwrap() else {
            panic!("expected reconciled claims");
        };
        assert_eq!(
            result.agreements,
            (local && durable)
                .then_some((tab, identity))
                .into_iter()
                .collect::<Vec<_>>(),
            "{case}"
        );
        let DeskReply::Contents(contents) =
            call(&mut hub, P1, DeskCall::Contents { id: desk.id }).unwrap()
        else {
            panic!("expected desk contents");
        };
        assert_eq!(contents.pages.len(), 1, "{case}");
        let retained = &contents.pages[0];
        assert_eq!(retained.id, saved.id, "{case}");
        assert_eq!(retained.title, saved.title, "{case}");
        assert_eq!(retained.url, saved.url, "{case}");
        assert_eq!(retained.tab, (local && durable).then_some(tab), "{case}");
    }
}

#[test]
fn reconcile_refuses_more_claim_rows_than_the_profile_can_hold() {
    let mut conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(&format!(
        "CREATE TABLE work_environments(id TEXT, space_id TEXT, indexed INTEGER);
         INSERT INTO work_environments VALUES('desk','space',1);
         CREATE VIEW desk_pages AS
           WITH RECURSIVE rows(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM rows WHERE n<{})
           SELECT 'desk' AS environment_id, 'invalid' AS id, 'invalid' AS tab_id, NULL AS search_id, NULL AS row_slot, NULL AS parent_id, 0 AS pinned FROM rows;",
        MAX_DESK_CLAIMS + 1
    ))
    .unwrap();
    let tx = conn.transaction().unwrap();
    assert!(matches!(
        reconcile_tab_claims(&tx, P1.into(), Vec::new()),
        Err(WorkError::Capacity)
    ));
}

#[test]
fn agent_objective_limit_is_enforced_on_desk_edits() {
    let (_temp, mut hub) = fixture();
    let mut desk = new_desk(&mut hub, P1, 3);
    for id in 1..=MAX_DESK_AGENTS {
        let work = objective(&mut hub, P1, id as u128);
        desk = add(
            &mut hub,
            &desk,
            WorkEnvironmentReference::Objective { objective: work.id },
        )
        .unwrap();
    }
    let work = objective(&mut hub, P1, MAX_DESK_AGENTS as u128 + 1);
    assert_eq!(
        add(
            &mut hub,
            &desk,
            WorkEnvironmentReference::Objective { objective: work.id }
        )
        .err(),
        Some(WorkError::Capacity),
    );
    assert_eq!(
        count(
            &mut hub,
            P1,
            "SELECT count(*) FROM work_environment_refs WHERE kind='objective'"
        ),
        MAX_DESK_AGENTS as i64,
    );
}

#[test]
fn agent_context_checks_the_current_profile_space_and_nodes() {
    let (_temp, mut hub) = fixture();
    let a = new_desk(&mut hub, P1, 3);
    let b = new_desk(&mut hub, P1, 4);
    let c = new_desk(&mut hub, P2, 5);
    save_search_on(&mut hub, &a, 1, "context");
    save_search_on(&mut hub, &b, 2, "context");
    save_search_on(&mut hub, &c, 3, "context");
    let check = |hub: &mut Hub, space: u128, ids: Vec<u64>| {
        call(
            hub,
            P1,
            DeskCall::AgentContext {
                environment: a.id,
                space: space.into(),
                items: ids
                    .into_iter()
                    .map(|id| DeskContextItem::Search {
                        search: SearchId(id),
                    })
                    .collect(),
            },
        )
    };
    assert!(matches!(
        check(&mut hub, 3_u128, vec![1; MAX_DESK_AGENT_CONTEXT]),
        Ok(DeskReply::Saved)
    ));
    assert!(matches!(
        check(&mut hub, 3, vec![1; MAX_DESK_AGENT_CONTEXT + 1]),
        Err(WorkError::Invalid)
    ));
    for (space, id) in [(4, 1), (3, 2), (3, 3), (3, 4)] {
        assert!(matches!(
            check(&mut hub, space, vec![id]),
            Err(WorkError::NotFound)
        ));
    }
    sql(
        &mut hub,
        P1,
        "DELETE FROM desk_searches WHERE id=?1",
        &[&SearchId(1).to_string()],
    );
    assert!(matches!(
        check(&mut hub, 3, vec![1]),
        Err(WorkError::NotFound)
    ));
}

#[test]
fn agent_page_and_frame_cannot_claim_another_desks_work() {
    let (_temp, mut hub) = fixture();
    let work = objective(&mut hub, P1, 70);
    let owner = new_desk(&mut hub, P1, 3);
    let _owner = add(
        &mut hub,
        &owner,
        WorkEnvironmentReference::Objective { objective: work.id },
    )
    .unwrap();
    let other = new_desk(&mut hub, P1, 3);
    let mut kept = page(11, None, "Opened from a visit");
    kept.agent = Some((work.id, 1.into()));
    assert!(matches!(
        call(
            &mut hub,
            P1,
            DeskCall::PageSave {
                environment: other.id,
                page: kept
            }
        ),
        Err(WorkError::Conflict),
    ));
    assert!(matches!(
        put(
            &mut hub,
            &other,
            DeskPictureNode::Frame {
                attempt: 1.into(),
                step: 1.into()
            },
            png(2, 2)
        ),
        Err(WorkError::NotFound),
    ));
}

#[test]
fn agent_create_is_atomic_replayed_and_in_the_delete_confirmation() {
    let (_temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    let original = read_confirmation(&mut hub, &desk).unwrap();
    let input = DeskAgentCreate {
        source_moment: None,
        command: WorkCommandId::generate(),
        text: "Review these notes".to_owned(),
        context: vec![],
        about: None,
    };
    let create = |hub: &mut Hub, input| {
        call(
            hub,
            P1,
            DeskCall::AgentCreate {
                environment: desk.id,
                space: desk.space,
                input,
            },
        )
    };
    let mut invalid = input.clone();
    invalid.context.push(DeskContextItem::Search {
        search: SearchId(101),
    });
    assert!(matches!(
        create(&mut hub, invalid),
        Err(WorkError::NotFound)
    ));
    assert_eq!(count(&mut hub, P1, "SELECT count(*) FROM works"), 0);
    assert_eq!(read_confirmation(&mut hub, &desk).unwrap(), original);

    let DeskReply::AgentCreated {
        work,
        revision,
        replayed: false,
        started: false,
    } = create(&mut hub, input.clone()).unwrap()
    else {
        panic!("fresh agent record");
    };
    assert!(
        matches!(create(&mut hub, input.clone()), Ok(DeskReply::AgentCreated { work: replay, replayed: true, started: false, .. }) if work == replay)
    );
    assert_eq!(count(&mut hub, P1, "SELECT count(*) FROM works"), 1);
    assert_ne!(read_confirmation(&mut hub, &desk).unwrap(), original);
    let mut conflict = input.clone();
    conflict.text = "Different request".to_owned();
    assert!(matches!(
        create(&mut hub, conflict),
        Err(WorkError::Conflict)
    ));

    assert!(matches!(
        call(
            &mut hub,
            P1,
            DeskCall::AgentForget {
                environment: desk.id,
                space: desk.space,
                work,
                expected: revision,
                orphaned: vec![],
            }
        ),
        Ok(DeskReply::Saved)
    ));
    assert!(!work_exists(&mut hub, P1, work));
    assert!(matches!(create(&mut hub, input), Err(WorkError::NotFound)));
}

#[test]
fn desk_agent_read_keeps_an_interrupted_run_after_reopen() {
    let (temp, mut hub) = fixture();
    let work = running_objective(&mut hub, 70);
    let desk = new_desk(&mut hub, P1, 3);
    let desk = add(
        &mut hub,
        &desk,
        WorkEnvironmentReference::Objective { objective: work.id },
    )
    .unwrap();
    let read = |hub: &mut Hub| {
        call(
            hub,
            P1,
            DeskCall::AgentRead {
                environment: desk.id,
                space: desk.space,
                work: Some(work.id),
            },
        )
    };
    let DeskReply::Agents(before) = read(&mut hub).unwrap() else {
        panic!("agent read")
    };
    assert!(before.records[0].work.interrupted.is_empty());
    let run = &before.records[0].work.executions[0];
    assert!(!run.status.terminal());
    let forget = |hub: &mut Hub, expected| {
        call(
            hub,
            P1,
            DeskCall::AgentForget {
                environment: desk.id,
                space: desk.space,
                work: work.id,
                expected,
                orphaned: vec![],
            },
        )
    };
    assert!(matches!(
        forget(&mut hub, before.records[0].work.work.revision),
        Err(WorkError::Running)
    ));
    drop(hub);

    let mut hub = open(temp.path());
    let DeskReply::Agents(after) = read(&mut hub).unwrap() else {
        panic!("agent read")
    };
    assert_eq!(after.records[0].work.interrupted, vec![run.id]);
    assert_eq!(&after.records[0].work.executions[0], run);
    assert!(matches!(
        forget(&mut hub, after.records[0].work.work.revision),
        Ok(DeskReply::Saved)
    ));
}

#[test]
fn profile_work_ceiling_refuses_the_next_request_atomically() {
    let (_temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    sql(
        &mut hub,
        P1,
        "WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<?1)
         INSERT INTO works(id,schema_version,revision,status,objective,created_unix_ms,
                           updated_unix_ms,lifecycle,objective_revision,context_revision,objective_author)
         SELECT printf('%026d',i),2,1,'draft','Kept objective',1,1,'archived',1,1,'user' FROM n",
        &[&MAX_WORKS_PER_PROFILE],
    );
    let original = read_confirmation(&mut hub, &desk).unwrap();
    let reply = call(
        &mut hub,
        P1,
        DeskCall::AgentCreate {
            environment: desk.id,
            space: desk.space,
            input: DeskAgentCreate {
                source_moment: None,
                command: WorkCommandId::generate(),
                text: "New request".into(),
                context: vec![],
                about: None,
            },
        },
    );
    assert!(matches!(reply, Err(WorkError::Capacity)));
    assert_eq!(
        count(&mut hub, P1, "SELECT count(*) FROM works"),
        MAX_WORKS_PER_PROFILE as i64
    );
    assert_eq!(read_confirmation(&mut hub, &desk).unwrap(), original);
}

#[test]
fn desk_answers_are_single_use_and_cannot_reopen_expired_asks() {
    let (_temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    let DeskReply::AgentCreated { work, revision, .. } = call(
        &mut hub,
        P1,
        DeskCall::AgentCreate {
            environment: desk.id,
            space: desk.space,
            input: DeskAgentCreate {
                source_moment: None,
                command: WorkCommandId::generate(),
                text: "Review an example".into(),
                context: vec![],
                about: None,
            },
        },
    )
    .unwrap() else {
        panic!("work created")
    };
    let WorkReply::AgentAdmitted {
        projection,
        receipt,
        ..
    } = hub
        .work_document(
            P1.into(),
            WorkRequest::RuntimeCommand {
                id: work,
                expected: revision,
                command: WorkCommandId::generate(),
                intent: routine_agent_intent(),
            },
        )
        .unwrap()
    else {
        panic!("agent admitted")
    };
    let execution = receipt.execution;
    let attempt = WorkAttemptId::generate();
    let load_revision = |hub: &mut Hub| {
        let WorkReply::Runtime(projection) = hub
            .work_document(P1.into(), WorkRequest::RuntimeRead { id: work })
            .unwrap()
        else {
            panic!("agent projection")
        };
        projection.work.revision
    };
    let update = |hub: &mut Hub, update| {
        let expected = load_revision(hub);
        hub.work_document(
            P1.into(),
            WorkRequest::RuntimeUpdate {
                id: work,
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
            node: projection.executions[0].spec.nodes[0].node,
        },
    );
    let ask = |hub: &mut Hub| {
        let id = WorkStepId::generate();
        update(
            hub,
            WorkRuntimeUpdate::BeginStep {
                execution,
                attempt,
                step: WorkStepFact {
                    id,
                    turn: 1,
                    kind: WorkStepKindV1::Ask {
                        prompt: "Continue?".into(),
                        options: vec!["Continue".into(), "Stop".into()],
                        answer: None,
                        purpose: Some(WorkAskPurposeV1::Question),
                    },
                    status: WorkStepStatus::Running,
                    note: None,
                    usage: None,
                    artifacts: vec![],
                    evidence: None,
                    measurements: None,
                    local: None,
                    account: None,
                    part: None,
                    model_fault: None,
                },
                artifacts: vec![],
                evidence: None,
                file: None,
            },
        );
        id
    };
    let answer = |hub: &mut Hub, step| {
        let expected = load_revision(hub);
        call(
            hub,
            P1,
            DeskCall::AgentRuntime {
                environment: desk.id,
                space: desk.space,
                work,
                expected,
                command: WorkCommandId::generate(),
                intent: WorkRuntimeIntent::AnswerStep {
                    execution,
                    step,
                    answer: "Continue".into(),
                },
            },
        )
    };
    let waiting = ask(&mut hub);
    assert!(matches!(
        answer(&mut hub, waiting),
        Ok(DeskReply::AgentRuntime(_))
    ));
    assert!(matches!(
        answer(&mut hub, waiting),
        Err(WorkError::Conflict)
    ));
    let expired = ask(&mut hub);
    update(
        &mut hub,
        WorkRuntimeUpdate::SettleStep {
            execution,
            attempt,
            step: expired,
            status: WorkStepStatus::Cancelled,
            usage: None,
            artifacts: vec![],
            evidence: None,
            file: None,
            note: Some("Waiting for your answer".into()),
            measurements: None,
        },
    );
    assert!(matches!(
        answer(&mut hub, expired),
        Err(WorkError::Conflict)
    ));
}

#[test]
fn a_full_agent_thread_starts_a_new_root_without_erasing_older_requests() {
    let (_temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    let create = |hub: &mut Hub, about| {
        let DeskReply::AgentCreated { work, .. } = call(
            hub,
            P1,
            DeskCall::AgentCreate {
                environment: desk.id,
                space: desk.space,
                input: DeskAgentCreate {
                    source_moment: None,
                    command: WorkCommandId::generate(),
                    text: "Review the findings".into(),
                    context: vec![],
                    about,
                },
            },
        )
        .unwrap() else {
            panic!("request created")
        };
        work
    };
    let root = create(&mut hub, None);
    let children: Vec<_> = (1..MAX_DESK_AGENT_THREAD)
        .map(|_| create(&mut hub, Some(root)))
        .collect();
    let next_root = create(&mut hub, Some(root));
    let DeskReply::Agents(record) = call(
        &mut hub,
        P1,
        DeskCall::AgentRead {
            environment: desk.id,
            space: desk.space,
            work: None,
        },
    )
    .unwrap() else {
        panic!("request list")
    };
    assert_eq!(record.records.len(), MAX_DESK_AGENT_THREAD + 1);
    for request in record.records {
        let work = request.work.work.id;
        if children.contains(&work) {
            assert_eq!(request.root, Some(root));
        } else {
            assert!(work == root || work == next_root);
            assert_eq!(request.root, None);
        }
    }
}

#[test]
fn removing_a_canvas_element_cannot_leave_desk_agent_work_after_erasure() {
    let (_temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    let DeskReply::AgentCreated { work, .. } = call(
        &mut hub,
        P1,
        DeskCall::AgentCreate {
            environment: desk.id,
            space: desk.space,
            input: DeskAgentCreate {
                source_moment: None,
                command: WorkCommandId::generate(),
                text: "Review notes".into(),
                context: vec![],
                about: None,
            },
        },
    )
    .unwrap() else {
        panic!("created request");
    };
    let current =
        snapshot(environment(&mut hub, P1, WorkEnvironmentCall::Read { id: desk.id }).unwrap());
    let element = current
        .elements
        .iter()
        .find(|e| e.reference == WorkEnvironmentReference::Objective { objective: work })
        .unwrap()
        .id;
    match change(&mut hub, &current, WorkEnvironmentEdit::Remove { element }) {
        Ok(_) | Err(WorkError::Conflict | WorkError::Invalid | WorkError::ReviewRequired) => (),
        Err(error) => panic!("unexpected canvas result {error:?}"),
    }
    erased(delete_current(&mut hub, &desk));
    assert!(
        !work_exists(&mut hub, P1, work),
        "the sole owning desk was erased"
    );
}

#[test]
fn replay_observes_the_execution_of_the_original_command() {
    let (_temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    let command = WorkCommandId::generate();
    let create = || DeskCall::AgentCreate {
        environment: desk.id,
        space: desk.space,
        input: DeskAgentCreate {
            source_moment: None,
            command,
            text: "Review notes".into(),
            context: vec![],
            about: None,
        },
    };
    let DeskReply::AgentCreated { work, revision, .. } = call(&mut hub, P1, create()).unwrap()
    else {
        panic!("created request");
    };
    hub.work_document(
        P1.into(),
        WorkRequest::RuntimeCommand {
            id: work,
            expected: revision,
            command: WorkCommandId::generate(),
            intent: routine_agent_intent(),
        },
    )
    .unwrap();
    assert!(matches!(
        call(&mut hub, P1, create()),
        Ok(DeskReply::AgentCreated {
            replayed: true,
            started: false,
            ..
        }) | Err(WorkError::OutcomeUnknown)
    ));
}

#[test]
fn bringing_a_legacy_shared_desk_forward_cannot_transfer_agent_authority() {
    let (_temp, mut hub) = fixture();
    let work = objective(&mut hub, P1, 73);
    let first = new_desk(&mut hub, P1, 3);
    let first = add(
        &mut hub,
        &first,
        WorkEnvironmentReference::Objective { objective: work.id },
    )
    .unwrap();
    let second = new_desk(&mut hub, P1, 4);
    share_legacy(&mut hub, &second, work.id);
    let can_read = |hub: &mut Hub, desk: &WorkEnvironmentSnapshot| {
        matches!(
            call(
                hub,
                P1,
                DeskCall::AgentRead {
                    environment: desk.id,
                    space: desk.space,
                    work: Some(work.id)
                }
            ),
            Ok(DeskReply::Agents(_))
        )
    };
    let before = (can_read(&mut hub, &first), can_read(&mut hub, &second));
    let background = if before.0 { &second } else { &first };
    sql(
        &mut hub,
        P1,
        "UPDATE work_environments SET opened_ms=1 WHERE id IN (?1,?2)",
        &[&first.id.to_string(), &second.id.to_string()],
    );
    environment(
        &mut hub,
        P1,
        WorkEnvironmentCall::Open { id: background.id },
    )
    .unwrap();
    let after = (can_read(&mut hub, &first), can_read(&mut hub, &second));
    assert_eq!(before, after);
}

#[test]
fn a_pending_agent_start_is_bound_to_the_active_desk_that_created_it() {
    let (_temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    let command = WorkCommandId::generate();
    let DeskReply::AgentCreated { work, revision, .. } = call(
        &mut hub,
        P1,
        DeskCall::AgentCreate {
            environment: desk.id,
            space: desk.space,
            input: DeskAgentCreate {
                source_moment: None,
                command,
                text: "Review notes".into(),
                context: vec![],
                about: None,
            },
        },
    )
    .unwrap() else {
        panic!("created request");
    };
    let current =
        snapshot(environment(&mut hub, P1, WorkEnvironmentCall::Read { id: desk.id }).unwrap());
    let archived = change(
        &mut hub,
        &current,
        WorkEnvironmentEdit::SetLifecycle {
            lifecycle: WorkLifecycle::Archived,
        },
    );
    if matches!(archived, Err(WorkError::Running | WorkError::Conflict)) {
        return;
    }
    archived.unwrap();
    let begin = hub.work_document(
        P1.into(),
        WorkRequest::RuntimeCommand {
            id: work,
            expected: revision,
            command,
            intent: routine_agent_intent(),
        },
    );
    assert!(begin.is_err(), "a queued desk start must rejoin its owner");
    assert_eq!(executions(&mut hub, work), 0);
}

#[test]
fn an_answer_after_the_wait_deadline_is_refused_before_timeout_cleanup() {
    let (_temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    let command = WorkCommandId::generate();
    let DeskReply::AgentCreated { work, revision, .. } = call(
        &mut hub,
        P1,
        DeskCall::AgentCreate {
            environment: desk.id,
            space: desk.space,
            input: DeskAgentCreate {
                source_moment: None,
                command,
                text: "Review notes".into(),
                context: vec![],
                about: None,
            },
        },
    )
    .unwrap() else {
        panic!("created request");
    };
    let WorkReply::AgentAdmitted {
        receipt,
        projection,
        ..
    } = hub
        .work_document(
            P1.into(),
            WorkRequest::RuntimeCommand {
                id: work,
                expected: revision,
                command,
                intent: routine_agent_intent(),
            },
        )
        .unwrap()
    else {
        panic!("admitted execution");
    };
    let execution = receipt.execution;
    let attempt = WorkAttemptId::generate();
    let update = |hub: &mut Hub, update| {
        let WorkReply::Runtime(read) = hub
            .work_document(P1.into(), WorkRequest::RuntimeRead { id: work })
            .unwrap()
        else {
            panic!("read execution");
        };
        hub.work_document(
            P1.into(),
            WorkRequest::RuntimeUpdate {
                id: work,
                expected: read.work.revision,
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
            node: projection.executions[0].spec.nodes[0].node,
        },
    );
    let ask = WorkStepId::generate();
    let step = serde_json::from_value(serde_json::json!({
        "id":ask, "turn":1, "status":"running", "kind":{"kind":"ask","purpose":"question",
        "prompt":"Which draft?", "options":["First","Second"]}
    }))
    .unwrap();
    update(
        &mut hub,
        WorkRuntimeUpdate::BeginStep {
            execution,
            attempt,
            step,
            artifacts: vec![],
            evidence: None,
            file: None,
        },
    );
    hub.work_runtime_epoch -= WORK_HUMAN_WAIT + std::time::Duration::from_secs(1);
    let answer = |hub: &mut Hub| {
        let WorkReply::Runtime(read) = hub
            .work_document(P1.into(), WorkRequest::RuntimeRead { id: work })
            .unwrap()
        else {
            panic!("read waiting execution");
        };
        call(
            hub,
            P1,
            DeskCall::AgentRuntime {
                environment: desk.id,
                space: desk.space,
                work,
                command: WorkCommandId::generate(),
                expected: read.work.revision,
                intent: WorkRuntimeIntent::AnswerStep {
                    execution,
                    step: ask,
                    answer: "Second".into(),
                },
            },
        )
    };
    let refused = answer(&mut hub);
    assert!(
        refused.is_err(),
        "an expired question cannot take an answer"
    );
    assert!(matches!(refused, Err(WorkError::Expired)));
    update(
        &mut hub,
        WorkRuntimeUpdate::SettleStep {
            execution,
            attempt,
            step: ask,
            status: WorkStepStatus::Cancelled,
            usage: None,
            artifacts: vec![],
            evidence: None,
            file: None,
            note: Some("Waiting for your answer".into()),
            measurements: None,
        },
    );
    assert!(matches!(answer(&mut hub), Err(WorkError::Expired)));
}

#[test]
fn desk_start_reservation_serializes_with_stop_archive_erase_restart_and_settings() {
    #[derive(Clone, Copy, Debug)]
    enum Before {
        Nothing,
        Stop,
        Archive,
        Erase,
        Restart,
        AiOff,
        SelectOther,
    }
    let events = [
        Before::Nothing,
        Before::Stop,
        Before::Archive,
        Before::Erase,
        Before::Restart,
        Before::AiOff,
        Before::SelectOther,
    ];
    for (before, after) in events
        .into_iter()
        .map(|before| (before, Before::Nothing))
        .chain(
            events
                .into_iter()
                .skip(1)
                .map(|after| (Before::Nothing, after)),
        )
    {
        let (temp, mut hub) = fixture();
        let desk = new_desk(&mut hub, P1, 3);
        let command = WorkCommandId::generate();
        let input = DeskAgentCreate {
            source_moment: None,
            command,
            text: "Review notes".into(),
            context: vec![],
            about: None,
        };
        let create = |hub: &mut Hub| {
            call(
                hub,
                P1,
                DeskCall::AgentCreate {
                    environment: desk.id,
                    space: desk.space,
                    input: input.clone(),
                },
            )
        };
        let DeskReply::AgentCreated { work, revision, .. } = create(&mut hub).unwrap() else {
            panic!("created");
        };
        let stop_command = WorkCommandId::generate();
        let stop = |hub: &mut Hub| {
            call(
                hub,
                P1,
                DeskCall::AgentCancelStart {
                    environment: desk.id,
                    space: desk.space,
                    work,
                    command: stop_command,
                },
            )
        };
        match before {
            Before::Nothing => {}
            Before::Stop => {
                for _ in 0..2 {
                    assert!(matches!(
                        stop(&mut hub),
                        Ok(DeskReply::AgentStartCancelled(true))
                    ));
                }
            }
            Before::Archive => {
                let current = snapshot(
                    environment(&mut hub, P1, WorkEnvironmentCall::Read { id: desk.id }).unwrap(),
                );
                change(
                    &mut hub,
                    &current,
                    WorkEnvironmentEdit::SetLifecycle {
                        lifecycle: WorkLifecycle::Archived,
                    },
                )
                .unwrap();
            }
            Before::Erase => {
                erased(delete_current(&mut hub, &desk));
            }
            Before::Restart => {
                drop(hub);
                hub = open(temp.path());
            }
            Before::AiOff => {
                hub.set_app_setting("ai.enabled", "false").unwrap();
            }
            Before::SelectOther => {
                new_desk(&mut hub, P1, 3);
            }
        }
        let start = |hub: &mut Hub| {
            hub.work_document(
                P1.into(),
                WorkRequest::RuntimeCommand {
                    id: work,
                    expected: revision,
                    command,
                    intent: routine_agent_intent(),
                },
            )
        };
        let result = start(&mut hub);
        if matches!(before, Before::Nothing) {
            assert!(matches!(
                result,
                Ok(WorkReply::AgentAdmitted {
                    replayed: false,
                    ..
                })
            ));
            assert!(matches!(
                start(&mut hub),
                Ok(WorkReply::AgentAdmitted { replayed: true, .. })
            ));
            assert!(matches!(
                create(&mut hub),
                Ok(DeskReply::AgentCreated {
                    replayed: true,
                    started: true,
                    ..
                })
            ));
            assert!(matches!(
                stop(&mut hub),
                Ok(DeskReply::AgentStartCancelled(false))
            ));
            assert_eq!(executions(&mut hub, work), 1);
            match after {
                Before::Nothing | Before::Stop => {}
                Before::Archive => {
                    let current = snapshot(
                        environment(&mut hub, P1, WorkEnvironmentCall::Read { id: desk.id })
                            .unwrap(),
                    );
                    let archived = change(
                        &mut hub,
                        &current,
                        WorkEnvironmentEdit::SetLifecycle {
                            lifecycle: WorkLifecycle::Archived,
                        },
                    )
                    .unwrap();
                    assert_eq!(archived.lifecycle, WorkLifecycle::Archived);
                    assert!(start(&mut hub).is_err());
                    assert_eq!(executions(&mut hub, work), 1);
                }
                Before::Erase => assert!(matches!(
                    delete_current(&mut hub, &desk),
                    Err(WorkError::Running)
                )),
                Before::Restart => {
                    drop(hub);
                    hub = open(temp.path());
                    let DeskReply::Agents(records) = call(
                        &mut hub,
                        P1,
                        DeskCall::AgentRead {
                            environment: desk.id,
                            space: desk.space,
                            work: Some(work),
                        },
                    )
                    .unwrap() else {
                        panic!("request");
                    };
                    assert!(matches!(
                        records.records[0].state(),
                        DeskRequestState::Interrupted
                    ));
                    assert_eq!(executions(&mut hub, work), 1);
                }
                Before::AiOff => {
                    hub.set_app_setting("ai.enabled", "false").unwrap();
                    assert_eq!(executions(&mut hub, work), 1);
                }
                Before::SelectOther => {
                    new_desk(&mut hub, P1, 3);
                    assert_eq!(executions(&mut hub, work), 1);
                }
            }
        } else {
            assert!(result.is_err(), "{before:?}");
            assert_eq!(executions(&mut hub, work), 0, "{before:?}");
            if matches!(before, Before::AiOff) {
                assert!(matches!(result, Err(WorkError::AiOff)));
            }
        }
    }
}

#[path = "canvas_tests.rs"]
mod canvas_tests;

#[test]
fn thread_actions_scope_join_move_split_page_and_bound_contacts() {
    use zephium_core::work::threads::*;
    let (_temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    let other = new_desk(&mut hub, P1, 4);
    save_search_on(&mut hub, &desk, 1, "rust browser");
    save_search_on(&mut hub, &desk, 2, "rust browser memory");
    save_search_on(&mut hub, &desk, 3, "garden seeds");
    let source = SearchId(1).to_string();
    let follow = |desk: WorkEnvironmentId| DeskCall::SearchFrom {
        environment: desk,
        search: search(4, "unrelated explicit follow up"),
        source: source.clone(),
    };
    assert!(call(&mut hub, P1, follow(other.id)).is_err());
    call(&mut hub, P1, follow(desk.id)).unwrap();
    let act = |hub: &mut Hub, action| {
        call(
            hub,
            P1,
            DeskCall::Threads {
                desk: desk.id,
                action,
            },
        )
    };
    let view = |hub: &mut Hub, after, limit| match act(hub, ThreadAction::List { after, limit })
        .unwrap()
    {
        DeskReply::Threads(view) => view,
        _ => panic!("missing threads"),
    };
    // Every request on a desk continues its one thread, whatever its words.
    let one = view(&mut hub, None, 32);
    assert_eq!(one.threads.len(), 1);
    assert_eq!(one.threads[0].moments.len(), 4);
    let fourth = SearchId(4).to_string();
    act(
        &mut hub,
        ThreadAction::Split {
            moment: fourth.clone(),
        },
    )
    .unwrap();
    let first = view(&mut hub, None, 1);
    assert_eq!(first.threads.len(), 1);
    // Pages count moments: the other three stand on the second page, one thread.
    let second = view(&mut hub, first.next, 3);
    assert_eq!(second.threads.len(), 1);
    assert_eq!(second.threads[0].moments.len(), 3);
    assert!(second.next.is_none());
    assert_ne!(first.threads[0].id, second.threads[0].id);
    let target = one.threads[0].id;
    act(
        &mut hub,
        ThreadAction::Move {
            moment: fourth.clone(),
            thread: target,
        },
    )
    .unwrap();
    assert_eq!(view(&mut hub, None, 32).threads.len(), 1);
    act(
        &mut hub,
        ThreadAction::Split {
            moment: fourth.clone(),
        },
    )
    .unwrap();
    assert_eq!(view(&mut hub, None, 32).threads.len(), 2);
    // A request asked after a split continues the newest thread.
    save_search_on(&mut hub, &desk, 5, "garden seeds again");
    let after = view(&mut hub, None, 32);
    assert_eq!(after.threads.len(), 2);
    assert!(after.threads.iter().any(|thread| thread
        .moments
        .iter()
        .any(|moment| moment.id == SearchId(5).to_string())
        && thread.moments.iter().any(|moment| moment.id == fourth)));
    for n in 0..=LEDGER_LIMIT {
        let host = format!("site{n}.example");
        act(
            &mut hub,
            ThreadAction::Contact {
                moment: fourth.clone(),
                contact: MomentContact {
                    host,
                    kind: ContactKind::CookielessRead,
                },
            },
        )
        .unwrap();
    }
    let DeskReply::Ledger(contacts) = act(
        &mut hub,
        ThreadAction::Ledger {
            moment: fourth.clone(),
        },
    )
    .unwrap() else {
        panic!("missing ledger")
    };
    assert_eq!(contacts.len(), LEDGER_LIMIT);
    assert!(act(
        &mut hub,
        ThreadAction::Contact {
            moment: fourth,
            contact: MomentContact {
                host: "host.example/private".into(),
                kind: ContactKind::Engine
            }
        }
    )
    .is_err());
    assert!(act(
        &mut hub,
        ThreadAction::List {
            after: Some("invalid".into()),
            limit: 1
        }
    )
    .is_err());
}

#[test]
fn map_pins_refuse_the_seventh_and_release_a_slot() {
    use zephium_core::work::threads::ThreadAction;
    let (_temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    save_search_on(&mut hub, &desk, 1, "map");
    let pin = |hub: &mut Hub, id: u128, pinned| {
        call(
            hub,
            P1,
            DeskCall::Threads {
                desk: desk.id,
                action: ThreadAction::Pin {
                    page: id.into(),
                    pinned,
                },
            },
        )
    };
    for id in 1..=7 {
        let mut dest = page(id, Some(1), "destination");
        dest.row = Some(zephium_core::home::PageRow {
            slot: 0,
            entry: "site".into(),
        });
        call(
            &mut hub,
            P1,
            DeskCall::PageSave {
                environment: desk.id,
                page: dest,
            },
        )
        .unwrap();
        let result = pin(&mut hub, id, true);
        if id == 7 {
            assert!(matches!(result, Err(WorkError::Capacity)));
        } else {
            result.unwrap();
        }
    }
    pin(&mut hub, 1, false).unwrap();
    pin(&mut hub, 7, true).unwrap();
}

#[test]
fn an_opened_page_title_can_join_a_follow_up_to_its_thread() {
    let (_temp, mut hub) = fixture();
    let desk = new_desk(&mut hub, P1, 3);
    save_search_on(&mut hub, &desk, 11, "backyard repairs");
    let mut opened = page(42, Some(11), "compost bin");
    opened.row = Some(zephium_core::home::PageRow {
        slot: 0,
        entry: "site".into(),
    });
    call(
        &mut hub,
        P1,
        DeskCall::PageSave {
            environment: desk.id,
            page: opened,
        },
    )
    .unwrap();
    save_search_on(&mut hub, &desk, 12, "compost bin size");
    let DeskReply::Threads(view) = call(
        &mut hub,
        P1,
        DeskCall::Threads {
            desk: desk.id,
            action: zephium_core::work::threads::ThreadAction::List {
                after: None,
                limit: 8,
            },
        },
    )
    .unwrap() else {
        panic!("missing threads");
    };
    assert_eq!(view.threads.len(), 1);
    assert_eq!(view.threads[0].moments.len(), 2);
}

/// A new desk with no title of its own, as a new tab makes it.
fn bare_desk(hub: &mut Hub) -> WorkEnvironmentSnapshot {
    let desk = new_desk(hub, P1, 3);
    change(
        hub,
        &desk,
        WorkEnvironmentEdit::Rename {
            title: String::new(),
        },
    )
    .unwrap()
}

/// (empty, kept) of one desk as the list reports it.
fn held(hub: &mut Hub, desk: &WorkEnvironmentSnapshot) -> (bool, bool) {
    let Ok(WorkEnvironmentReply::Page { works, .. }) = environment(
        hub,
        P1,
        WorkEnvironmentCall::List {
            space: 3.into(),
            after: None,
            limit: 32,
        },
    ) else {
        panic!("page")
    };
    let summary = works.iter().find(|one| one.id == desk.id).expect("listed");
    (summary.empty, summary.kept)
}

#[test]
fn an_empty_desk_is_never_kept() {
    let (_temp, mut hub) = fixture();
    let desk = bare_desk(&mut hub);
    assert_eq!(held(&mut hub, &desk), (true, false));
}

#[test]
fn plain_searches_and_their_pages_do_not_keep_a_desk() {
    let (_temp, mut hub) = fixture();
    let searched = bare_desk(&mut hub);
    save_search_on(&mut hub, &searched, 7, "ramen");
    assert_eq!(held(&mut hub, &searched), (false, false));
    call(
        &mut hub,
        P1,
        DeskCall::PageSave {
            environment: searched.id,
            page: page(30, Some(7), "Ichiran"),
        },
    )
    .unwrap();
    assert_eq!(held(&mut hub, &searched), (false, false));
}

#[test]
fn a_title_keeps_a_desk() {
    let (_temp, mut hub) = fixture();
    let desk = bare_desk(&mut hub);
    change(
        &mut hub,
        &desk,
        WorkEnvironmentEdit::Rename {
            title: "Trip".into(),
        },
    )
    .unwrap();
    assert!(held(&mut hub, &desk).1);
}

#[test]
fn a_card_keeps_a_desk() {
    let (temp, mut hub) = fixture();
    let desk = bare_desk(&mut hub);
    let folder = temp.path().join("granted");
    std::fs::create_dir_all(&folder).unwrap();
    add(
        &mut hub,
        &desk,
        WorkEnvironmentReference::Folder {
            path: folder.to_string_lossy().into_owned(),
            name: "granted".into(),
        },
    )
    .unwrap();
    assert!(held(&mut hub, &desk).1);
}

#[test]
fn an_area_keeps_a_desk() {
    let (_temp, mut hub) = fixture();
    let desk = bare_desk(&mut hub);
    change(
        &mut hub,
        &desk,
        WorkEnvironmentEdit::CreateArea {
            title: "Sources".into(),
            task: None,
        },
    )
    .unwrap();
    assert!(held(&mut hub, &desk).1);
}

#[test]
fn an_agent_request_keeps_a_desk_before_its_card_arrives() {
    let (_temp, mut hub) = fixture();
    let desk = bare_desk(&mut hub);
    let command = WorkCommandId::generate().to_string();
    sql(
        &mut hub,
        P1,
        "INSERT INTO desk_agent_commands(command_id,environment_id,work_id,digest,root_id,about_id,context)
         VALUES (?1,?2,NULL,zeroblob(32),NULL,NULL,'')",
        &[&command, &desk.id.to_string()],
    );
    assert_eq!(held(&mut hub, &desk), (true, true));
}

#[test]
fn a_coding_session_keeps_its_home_desk() {
    let (_temp, mut hub) = fixture();
    let desk = bare_desk(&mut hub);
    sql(
        &mut hub,
        P1,
        "INSERT INTO agent_sessions(id,space,task,provider,program,origin,folder,title,mode,state,
                                    created_at,updated_at,home_desk)
         VALUES (?1,?2,?3,'codex','codex','new','/tmp','Fix','default','idle','0','0',?4)",
        &[
            &WorkCommandId::generate().to_string(),
            &SpaceId::from(3).to_string(),
            &ResourceId::from(9).to_string(),
            &desk.id.to_string(),
        ],
    );
    assert!(held(&mut hub, &desk).1);
}

#[test]
fn a_pinned_page_keeps_a_desk() {
    let (_temp, mut hub) = fixture();
    let desk = bare_desk(&mut hub);
    call(
        &mut hub,
        P1,
        DeskCall::PageSave {
            environment: desk.id,
            page: page(31, None, "Kept page"),
        },
    )
    .unwrap();
    assert_eq!(held(&mut hub, &desk), (false, false));
    // The column's pin is written on the page row itself.
    sql(
        &mut hub,
        P1,
        "UPDATE desk_pages SET pinned=1 WHERE environment_id=?1",
        &[&desk.id.to_string()],
    );
    assert_eq!(held(&mut hub, &desk), (false, true));
}
