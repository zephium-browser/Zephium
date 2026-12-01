use super::*;
use zephium_core::work::{
    desk::*,
    environment::*,
    port::{WorkReply, WorkRequest},
    WorkCommandId, WorkEnvironmentId, WorkError, WorkLifecycle, WorkRevision,
};
use zephium_ipc::agent_session::AgentLinkStateV1 as Phase;

async fn work(f: &Fixture, req: WorkRequest) -> std::result::Result<WorkReply, WorkError> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    f.s.store.work_document(
        f.owner.profile,
        req,
        Box::new(move |result| {
            let _ = tx.send(result);
        }),
    )?;
    rx.await.unwrap()
}
async fn env(f: &Fixture, intent: WorkEnvironmentIntent) -> WorkEnvironmentSnapshot {
    match work(
        f,
        WorkRequest::Environment {
            call: WorkEnvironmentCall::Command {
                command: WorkCommandId::generate(),
                intent,
            },
            space_available: true,
            browser_available: false,
            note_available: false,
        },
    )
    .await
    .unwrap()
    {
        WorkReply::Environment(WorkEnvironmentReply::Applied { snapshot, .. }) => *snapshot,
        _ => panic!("desk command"),
    }
}
async fn new_desk(f: &Fixture) -> WorkEnvironmentSnapshot {
    env(
        f,
        WorkEnvironmentIntent::Create {
            space: f.owner.space,
            title: "Desk".into(),
        },
    )
    .await
}
async fn canvas(f: &Fixture, call: DeskCall) -> std::result::Result<DeskReplyNative, WorkError> {
    match work(
        f,
        WorkRequest::Desk {
            call,
            space_available: true,
        },
    )
    .await?
    {
        WorkReply::Desk(r) => Ok(r),
        _ => panic!("desk reply"),
    }
}
use zephium_core::work::desk::DeskReply as DeskReplyNative;
async fn placement(
    f: &Fixture,
    desk: WorkEnvironmentId,
    rev: WorkRevision,
    session: &str,
    x: i32,
) -> std::result::Result<DeskReplyNative, WorkError> {
    canvas(
        f,
        DeskCall::CanvasView {
            id: desk,
            space: f.owner.space,
            expected: rev,
            edit: DeskViewChange::Place {
                changes: vec![DeskPlacementChange {
                    thing: DeskThingRef::Session {
                        session: session.into(),
                    },
                    x,
                    y: 42,
                }],
            },
        },
    )
    .await
}
async fn read(f: &Fixture, desk: WorkEnvironmentId) -> DeskCanvas {
    let DeskReplyNative::Canvas(c) = canvas(
        f,
        DeskCall::Canvas {
            id: desk,
            space: f.owner.space,
        },
    )
    .await
    .unwrap() else {
        panic!("canvas")
    };
    *c
}
#[tokio::test]
async fn home_admission_and_placement_survive_rehome_and_leave_without_stopping_the_agent() {
    let mut f = Fixture::new();
    f.trust();
    let old = new_desk(&f).await;
    let desk = new_desk(&f).await;
    let mut intent = new_folder_intent(&f);
    intent.desk = Some(old.id.to_string());
    let id =
        f.s.start_intent(f.owner, intent, || Some(f.dir.path().into()))
            .await
            .unwrap()
            .session;
    assert_eq!(
        f.s.sessions(f.owner).unwrap()[0].tile.home_desk,
        Some(old.id.to_string())
    );
    assert!(matches!(
        placement(&f, desk.id, desk.view.revision, &id, 10).await,
        Err(WorkError::NotFound)
    ));
    assert!(matches!(
        placement(&f, desk.id, desk.view.revision, "bogus", 10).await,
        Err(WorkError::Invalid)
    ));
    let DeskReplyNative::Desk(before_attach) =
        canvas(&f, DeskCall::Read { id: desk.id }).await.unwrap()
    else {
        panic!("desk confirmation")
    };
    f.s.set_home(f.owner, id.clone(), Some(desk.id.to_string()))
        .await
        .unwrap();
    assert!(matches!(
        canvas(
            &f,
            DeskCall::Delete {
                id: desk.id,
                space: f.owner.space,
                expected: before_attach.revision,
            }
        )
        .await,
        Err(WorkError::Conflict)
    ));
    assert!(matches!(
        placement(&f, desk.id, desk.view.revision, &id, i32::MAX).await,
        Err(WorkError::Invalid)
    ));
    assert!(matches!(
        placement(&f, desk.id, desk.view.revision, &id, 10)
            .await
            .unwrap(),
        DeskReplyNative::CanvasApplied {
            replayed: false,
            ..
        }
    ));
    assert!(matches!(
        placement(&f, desk.id, desk.view.revision, &id, 10)
            .await
            .unwrap(),
        DeskReplyNative::CanvasApplied { replayed: true, .. }
    ));
    assert_eq!(
        read(&f, desk.id).await.sessions[0].placement,
        Some(DeskPoint { x: 10, y: 42 })
    );
    f.s.set_home(f.owner, id.clone(), None).await.unwrap();
    assert!(read(&f, desk.id).await.sessions.is_empty());
    assert!(matches!(
        placement(&f, desk.id, desk.view.revision, &id, 10).await,
        Err(WorkError::NotFound)
    ));
    assert_eq!(f.s.record(f.owner, &id).unwrap().home_desk, None);
    f.until(|e| matches!(e, SessionEvent::State(State::Ready { .. })))
        .await;
    assert!(f
        .s
        .send_now(
            f.owner,
            &id,
            TurnInput {
                text: "Still running".into(),
                ..Default::default()
            }
        )
        .is_ok());
}
#[tokio::test]
async fn malformed_foreign_archived_and_deleted_desks_cannot_start_or_take_a_session() {
    let f = Fixture::new();
    let foreign = env(
        &f,
        WorkEnvironmentIntent::Create {
            space: SpaceId::generate(),
            title: "Elsewhere".into(),
        },
    )
    .await;
    let deleted = new_desk(&f).await;
    let DeskReplyNative::Desk(record) =
        canvas(&f, DeskCall::Read { id: deleted.id }).await.unwrap()
    else {
        panic!("desk record")
    };
    canvas(
        &f,
        DeskCall::Delete {
            id: deleted.id,
            space: f.owner.space,
            expected: record.revision,
        },
    )
    .await
    .unwrap();
    let archived = new_desk(&f).await;
    env(
        &f,
        WorkEnvironmentIntent::Edit {
            id: archived.id,
            expected: archived.revision,
            edit: WorkEnvironmentEdit::SetLifecycle {
                lifecycle: WorkLifecycle::Archived,
            },
        },
    )
    .await;
    for (id, why) in [
        ("malformed".into(), R::Invalid),
        (foreign.id.to_string(), R::NotFound),
        (archived.id.to_string(), R::NotFound),
        (deleted.id.to_string(), R::NotFound),
    ] {
        let mut intent = new_folder_intent(&f);
        intent.desk = Some(id.clone());
        assert_eq!(
            f.s.start_intent(f.owner, intent, || panic!("before folder creation"))
                .await,
            Err(why.clone())
        );
        assert_eq!(f.s.set_home(f.owner, new_id(), Some(id)).await, Err(why));
    }
    assert!(f.s.sessions(f.owner).unwrap().is_empty());
}
async fn linked(back: bool, limit: u8) -> (Fixture, AgentLinkV1) {
    let mut f = Fixture::new();
    let desk = new_desk(&f).await.id.to_string();
    f.trust();
    let mut ids = Vec::new();
    for _ in 0..2 {
        let id = f.s.start(f.start(None)).await.unwrap();
        f.until(|e| matches!(e, SessionEvent::State(State::Ready { awake: true })))
            .await;
        f.s.set_home(f.owner, id.clone(), Some(desk.clone()))
            .await
            .unwrap();
        ids.push(id);
    }
    let l =
        f.s.link(f.owner, desk, ids[0].clone(), ids[1].clone())
            .unwrap();
    let l =
        f.s.edit_link(f.owner, l.id, Some((back, Some(limit))))
            .unwrap();
    (f, l)
}
fn result(f: &Fixture, id: &str, turn: &TurnId, body: ItemBody, seq: u64) {
    f.s.apply(
        id,
        SessionEvent::Item(Item {
            id: ItemId(seq.to_string()),
            turn: turn.clone(),
            seq,
            rev: 1,
            status: ItemStatus::Done,
            body,
        }),
    )
    .unwrap();
}
fn finish(f: &Fixture, id: &str, msg: &str, outcome: TurnOutcome) {
    let turn = TurnId(new_id());
    f.s.apply(id, SessionEvent::TurnStarted { turn: turn.clone() })
        .unwrap();
    result(
        f,
        id,
        &turn,
        ItemBody::Agent {
            markdown: msg.into(),
        },
        100,
    );
    f.s.apply(id, SessionEvent::TurnEnded { turn, outcome })
        .unwrap();
}
fn phase(f: &Fixture, l: &AgentLinkV1) -> Phase {
    f.s.links(f.owner, &l.desk).unwrap()[0].state
}

#[tokio::test]
async fn quoted_handoff_waits_for_approval_and_pass_closes_only_its_review_turn() {
    let (mut f, l) = linked(false, 3).await;
    let req = RequestId("approve".into());
    f.s.apply(
        &l.to,
        SessionEvent::RequestOpened(Request {
            id: req.clone(),
            item: None,
            kind: RequestKind::Permission {
                summary: "Approve".into(),
            },
            options: vec![],
        }),
    )
    .unwrap();
    let turn = TurnId(new_id());
    f.s.apply(&l.from, SessionEvent::TurnStarted { turn: turn.clone() })
        .unwrap();
    let files = (0..60)
        .map(|i| FileDiff {
            path: format!("file-{i}"),
            kind: FileChangeKind::Update,
            diff: String::new(),
            added: 0,
            removed: 0,
        })
        .collect();
    result(&f, &l.from, &turn, ItemBody::FileChange { files }, 100);
    result(
        &f,
        &l.from,
        &turn,
        ItemBody::Agent {
            markdown: format!("line\n{}", "🦀".repeat(3000)),
        },
        101,
    );
    f.s.apply(
        &l.from,
        SessionEvent::TurnEnded {
            turn: turn.clone(),
            outcome: TurnOutcome::Completed,
        },
    )
    .unwrap();
    assert_eq!(phase(&f, &l), Phase::Passing);
    f.s.edit_link(f.owner, l.id.clone(), Some((true, None)))
        .unwrap();
    assert!(f
        .s
        .host
        .items(&session_id(&l.to).unwrap(), None, 10)
        .is_empty());
    f.s.apply(
        &l.to,
        SessionEvent::RequestSettled {
            id: req,
            outcome: RequestOutcome::Answered,
        },
    )
    .unwrap();
    assert_eq!(phase(&f, &l), Phase::Reviewing);
    let items = f.s.host.items(&session_id(&l.to).unwrap(), None, 10);
    let ItemBody::User { text, .. } = &items[0].body else {
        panic!("handoff input")
    };
    assert!(
        text.contains("Codex")
            && text.contains("End with PASS")
            && text.contains("line\\n")
            && text.contains("file-49")
            && !text.contains("file-50")
    );
    assert!(text.len() <= 8192);
    println!("quoted handoff bytes={} paths=50", text.len());
    f.s.apply(
        &l.from,
        SessionEvent::TurnEnded {
            turn,
            outcome: TurnOutcome::Completed,
        },
    )
    .unwrap();
    assert_eq!(
        f.s.host.items(&session_id(&l.to).unwrap(), None, 10).len(),
        items.len()
    );
    finish(&f, &l.to, "PASS", TurnOutcome::Completed);
    assert_eq!(phase(&f, &l), Phase::Reviewing);
    f.until(|e| matches!(e, SessionEvent::LinkedInput { .. }))
        .await;
    finish(&f, &l.to, "Looks good.\r\nPASS\r\n", TurnOutcome::Completed);
    assert_eq!(phase(&f, &l), Phase::Passed);
}
#[tokio::test]
async fn a_failed_review_returns_once_then_requires_attention_at_the_limit() {
    let (mut f, l) = linked(true, 2).await;
    finish(&f, &l.from, "initial", TurnOutcome::Completed);
    f.until(|e| matches!(e, SessionEvent::TurnEnded { .. }))
        .await;
    assert_eq!(phase(&f, &l), Phase::Returning);
    assert_eq!(f.s.links(f.owner, &l.desk).unwrap()[0].round, 2);
    f.until(|e| matches!(e, SessionEvent::TurnEnded { .. }))
        .await;
    assert_eq!(phase(&f, &l), Phase::Reviewing);
    f.until(|e| matches!(e, SessionEvent::LinkedInput { .. }))
        .await;
    finish(&f, &l.to, "passes\n PASS\nPASS!", TurnOutcome::Completed);
    assert_eq!(phase(&f, &l), Phase::NeedsYou);
    assert!(
        f.s.sessions(f.owner)
            .unwrap()
            .iter()
            .find(|r| r.tile.session == l.to)
            .unwrap()
            .tile
            .attention
    );
}
#[tokio::test]
async fn one_way_completion_failure_stopping_and_unlinking_settle_without_a_return() {
    let (mut f, l) = linked(false, 1).await;
    finish(&f, &l.from, "result", TurnOutcome::Completed);
    f.until(|e| matches!(e, SessionEvent::TurnEnded { .. }))
        .await;
    assert_eq!(phase(&f, &l), Phase::Passed);
    f.s.edit_link(f.owner, l.id.clone(), None).unwrap();
    let new = || {
        f.s.link(f.owner, l.desk.clone(), l.from.clone(), l.to.clone())
            .unwrap()
    };
    let link = new();
    finish(
        &f,
        &l.from,
        "failed",
        TurnOutcome::Failed(Failure::Protocol),
    );
    assert_eq!(phase(&f, &l), Phase::Stopped);
    f.s.edit_link(f.owner, link.id, None).unwrap();
    new();
    f.s.stop(f.owner, &l.to).await.unwrap();
    assert_eq!(phase(&f, &l), Phase::Stopped);
    f.s.set_home(f.owner, l.to, None).await.unwrap();
    assert!(f.s.links(f.owner, &l.desk).unwrap().is_empty());
}

#[tokio::test]
async fn session_lineage_and_links_stay_within_the_owning_profile() {
    let (mut f, l) = linked(false, 1).await;
    let first = f.owner;
    let parent = f.s.record(first, &l.from).unwrap().native.unwrap();
    f.s.apply(
        &l.to,
        SessionEvent::Started {
            native: NativeId(l.to.clone()),
            parent: Some(NativeId(parent)),
            model: None,
            capabilities: Default::default(),
        },
    )
    .unwrap();
    let rows = f.s.sessions(first).unwrap();
    assert_eq!(
        rows.iter()
            .find(|r| r.tile.session == l.to)
            .unwrap()
            .tile
            .parent
            .as_deref(),
        Some(l.from.as_str())
    );
    let other = Scope {
        profile: ProfileId::generate(),
        space: SpaceId::generate(),
    };
    let owners = [first, other];
    f.s.store.save_session(SessionState {
        profiles: owners
            .iter()
            .map(|o| PersistedProfile {
                id: o.profile,
                name: "Profile".into(),
                kind: if *o == first {
                    ProfileKind::Default
                } else {
                    ProfileKind::Named
                },
            })
            .collect(),
        spaces: owners
            .iter()
            .map(|o| PersistedSpace {
                id: o.space,
                profile: o.profile,
                name: "Space".into(),
                look: Default::default(),
            })
            .collect(),
        active_space: Some(other.space),
        ..Default::default()
    });
    assert!(f.s.store.flush());
    f.owner = other;
    let desk = new_desk(&f).await.id.to_string();
    assert_eq!(
        f.s.set_home(other, l.from.clone(), Some(desk.clone()))
            .await,
        Err(R::NotFound)
    );
    assert_eq!(
        f.s.link(other, desk.clone(), l.from.clone(), l.to.clone()),
        Err(R::NotFound)
    );
    assert_eq!(
        f.s.link(other, l.desk.clone(), l.from.clone(), l.to.clone()),
        Err(R::NotFound)
    );
    assert_eq!(f.s.edit_link(other, l.id, None), Err(R::NotFound));
    assert!(f.s.sessions(other).unwrap().is_empty());
    assert_eq!(f.s.require_desk(first, &desk), Err(R::NotFound));
    assert_eq!(f.s.links(first, "bogus"), Err(R::Invalid));
    assert_eq!(
        f.s.link(first, l.desk.clone(), "invalid".into(), l.to),
        Err(R::Invalid)
    );
}
async fn desk_now(f: &Fixture, id: WorkEnvironmentId) -> WorkEnvironmentSnapshot {
    match work(
        f,
        WorkRequest::Environment {
            call: WorkEnvironmentCall::Read { id },
            space_available: true,
            browser_available: false,
            note_available: false,
        },
    )
    .await
    .unwrap()
    {
        WorkReply::Environment(WorkEnvironmentReply::Snapshot { snapshot }) => *snapshot,
        _ => panic!("desk read"),
    }
}
fn desk_intent(f: &Fixture, desk: WorkEnvironmentId, text: &str) -> AgentStartV1 {
    let mut intent = new_folder_intent(f);
    intent.desk = Some(desk.to_string());
    intent.task = None;
    intent.text = text.into();
    intent
}
fn areas_made(f: &Fixture) -> usize {
    f.desk.2.load(std::sync::atomic::Ordering::Relaxed)
}
fn overlaps(a: DeskPoint, b: DeskPoint) -> bool {
    (a.x - b.x).abs() < 296 && (a.y - b.y).abs() < 196
}

#[tokio::test]
async fn a_desk_start_is_one_placed_card_with_its_task_and_no_area_or_focus() {
    let mut f = Fixture::new();
    f.trust();
    let desk = new_desk(&f).await;
    let mut intent = desk_intent(&f, desk.id, "Build the parser");
    intent.at = Some(DeskPoint { x: 400, y: 120 });
    let id =
        f.s.start_intent(f.owner, intent, || Some(f.dir.path().into()))
            .await
            .unwrap()
            .session;
    let after = desk_now(&f, desk.id).await;
    assert_eq!(areas_made(&f), 0);
    assert!(after.areas.is_empty());
    assert_eq!(after.view.focus, desk.view.focus);
    assert_eq!(after.view.revision, desk.view.revision.next().unwrap());
    assert!(after.view.areas == desk.view.areas);
    let canvas = read(&f, desk.id).await;
    assert_eq!(canvas.sessions.len(), 1);
    assert_eq!(canvas.sessions[0].session, id);
    assert_eq!(
        canvas.sessions[0].placement,
        Some(DeskPoint { x: 400, y: 120 })
    );
    let row = f.s.record(f.owner, &id).unwrap();
    assert_eq!(row.desk_area, None);
    assert_eq!(row.home_desk, Some(desk.id.to_string()));
    assert_eq!(row.home_task, Some(f.desk.1.to_string()));
    assert_eq!(row.title, "Build the parser");

    f.s.host.stop(&session_id(&id).unwrap()).await;
    while let Some(HostEvent::Session { event, .. }) = f.rx.recv().await {
        if matches!(event, SessionEvent::State(State::Stopped(_))) {
            break;
        }
    }
    f.s.apply(
        &id,
        SessionEvent::State(State::Failed(Failure::HandshakeTimeout)),
    )
    .unwrap();
    let before = desk_now(&f, desk.id).await;
    f.s.restart(f.owner, &id, false).await.unwrap();
    let restarted = desk_now(&f, desk.id).await;
    assert_eq!(restarted.view.revision, before.view.revision);
    assert!(restarted.areas.is_empty());
    let canvas = read(&f, desk.id).await;
    assert_eq!(canvas.sessions.len(), 1);
    assert_eq!(
        canvas.sessions[0].placement,
        Some(DeskPoint { x: 400, y: 120 })
    );
    assert_eq!(f.s.record(f.owner, &id).unwrap().desk_area, None);
}

#[tokio::test]
async fn desk_starts_land_clear_of_cards_already_drawn() {
    let f = Fixture::new();
    f.trust();
    let desk = new_desk(&f).await;
    let spot = DeskPoint { x: 0, y: 0 };
    let mut placed = Vec::new();
    for _ in 0..3 {
        let mut intent = desk_intent(&f, desk.id, "Look");
        intent.at = Some(spot);
        f.s.start_intent(f.owner, intent, || Some(f.dir.path().into()))
            .await
            .unwrap();
    }
    // Without the frame's word the card lands by the middle of the saved view.
    f.s.start_intent(f.owner, desk_intent(&f, desk.id, "Look"), || {
        Some(f.dir.path().into())
    })
    .await
    .unwrap();
    for one in read(&f, desk.id).await.sessions {
        placed.push(one.placement.expect("every start is placed"));
    }
    assert_eq!(placed.len(), 4);
    assert!(placed.contains(&spot));
    for (i, a) in placed.iter().enumerate() {
        for b in &placed[i + 1..] {
            assert!(!overlaps(*a, *b), "{a:?} over {b:?}");
        }
    }
    assert_eq!(areas_made(&f), 0);
    assert_eq!(
        desk_now(&f, desk.id).await.view.revision.get(),
        desk.view.revision.get() + 4
    );
}

#[tokio::test]
async fn a_refused_desk_start_keeps_no_task_or_card() {
    let f = Fixture::new();
    f.trust();
    let desk = new_desk(&f).await;
    let store: crate::SharedStore = f.s.store.clone();
    let sys = crate::system::ProfileSystem {
        store: &store,
        profile: f.owner.profile,
    };
    let record = sys.record(&f.desk.1.to_string()).unwrap();
    sys.admit(
        zephium_core::resources::ResourceCommand {
            version: 1,
            request_id: new_id(),
            intent: zephium_core::resources::ResourceIntent::Trash {
                id: record.id,
                expected_revision: record.revision,
            },
        },
        crate::system::tasks::Authority::person(),
        &[],
    )
    .unwrap();
    assert!(f
        .s
        .start_intent(f.owner, desk_intent(&f, desk.id, "Look"), || {
            Some(f.dir.path().into())
        })
        .await
        .is_err());
    assert_eq!(*f.desk.3.lock().unwrap(), vec![f.desk.1]);
    assert!(f.s.sessions(f.owner).unwrap().is_empty());
    assert!(read(&f, desk.id).await.sessions.is_empty());
    assert_eq!(
        desk_now(&f, desk.id).await.view.revision,
        desk.view.revision
    );

    *f.desk.0.lock().unwrap() = None;
    assert!(f
        .s
        .start_intent(f.owner, desk_intent(&f, desk.id, "Look"), || {
            Some(f.dir.path().into())
        })
        .await
        .is_err());
    assert_eq!(f.desk.3.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn an_empty_start_takes_its_name_from_the_first_message() {
    let mut f = Fixture::new();
    f.trust();
    let desk = new_desk(&f).await;
    let id =
        f.s.start_intent(f.owner, desk_intent(&f, desk.id, ""), || {
            Some(f.dir.path().into())
        })
        .await
        .unwrap()
        .session;
    assert_eq!(f.s.record(f.owner, &id).unwrap().title, "Codex");
    f.until(|e| matches!(e, SessionEvent::State(State::Ready { .. })))
        .await;
    f.s.send(
        f.owner,
        &id,
        TurnInput {
            text: "Create hello.\nThen test it".into(),
            ..Default::default()
        },
        false,
    )
    .await
    .unwrap();
    let row = f.s.record(f.owner, &id).unwrap();
    assert_eq!(row.title, "Create hello.");
    assert_eq!(row.request, "Create hello.\nThen test it");
    f.s.send(
        f.owner,
        &id,
        TurnInput {
            text: "Something else".into(),
            ..Default::default()
        },
        false,
    )
    .await
    .unwrap();
    assert_eq!(f.s.record(f.owner, &id).unwrap().title, "Create hello.");
}
