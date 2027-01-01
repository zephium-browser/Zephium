use super::*;
use crate::{launch, ProfileDirectory};

async fn open() -> (tempfile::TempDir, Profile, Window, Writer) {
    let (dir, temp) = ProfileDirectory::throwaway().unwrap();
    let profile = Profile::prepare(dir).await.unwrap();
    let (link, writer) = Window::connect(&profile).await.unwrap();
    (temp, profile, link, writer)
}
async fn reopen(temp: &tempfile::TempDir) -> (Profile, Window, Writer) {
    let profile = Profile::prepare(ProfileDirectory::temporary(temp).unwrap())
        .await
        .unwrap();
    let (link, writer) = Window::connect(&profile).await.unwrap();
    (profile, link, writer)
}
async fn done(link: &mut Window, ask: Ask) -> Done {
    let Outcome::Done(d) = link.ask(ask).settled.await.unwrap() else {
        panic!("write failed")
    };
    link.advance();
    assert!(link.current().revision >= d.revision);
    d
}
async fn note(link: &mut Window, text: &str) -> (CardId, ResourceId) {
    let id = done(
        link,
        Ask::Note {
            note: None,
            text: text.into(),
        },
    )
    .await
    .card
    .unwrap();
    let CardKind::Note(note) = link.current().canvas.card(id).unwrap().kind else {
        panic!()
    };
    (id, note)
}
fn change(id: ResourceId, text: &str) -> Ask {
    Ask::Note {
        note: Some(id),
        text: text.into(),
    }
}
fn page() -> Ask {
    Ask::Edit(Intent::Open {
        content: Open::Page {
            url: "https://example.org/".into(),
            title: "Page".into(),
        },
        origin: Origin::Field,
    })
}
async fn text(link: &Window, id: CardId) -> Arc<str> {
    let Content::Note(text) = link.content(id).await.unwrap() else {
        panic!()
    };
    text
}

#[cfg(feature = "measure")]
#[tokio::test]
async fn queued_notes_return_their_own_commits_and_reads_return_none() {
    use std::time::Instant;

    let (_temp, profile, mut link, writer) = open().await;
    let mut previous = Instant::now();
    let requests = ["First note", "Second note"].map(|text| {
        link.ask(Ask::Note {
            note: None,
            text: text.into(),
        })
    });
    for request in requests {
        let Outcome::Done(reply) = request.settled.await.unwrap() else {
            panic!("note was refused")
        };
        let t = reply.timing.expect("missing disk transaction");
        assert!(previous <= t.begin && t.begin <= t.committing);
        assert!(t.committing <= t.committed && t.committed <= Instant::now());
        previous = t.committed;
    }
    link.advance();
    assert!(done(&mut link, Ask::Visible(vec![])).await.timing.is_none());
    assert!(writer.finish().await);
    drop(link);
    assert!(profile.close().await);
}

#[tokio::test]
async fn external_pages_and_files_leave_the_active_project_and_survive_quit() {
    let (temp, profile, mut link, writer) = open().await;
    let today = link.current().canvas.workspace.id;
    done(
        &mut link,
        Ask::Edit(Intent::CreateWorkspace("Project".into())),
    )
    .await;
    assert_ne!(today, link.current().canvas.workspace.id);
    let file = temp.path().join("sample.txt");
    std::fs::write(&file, b"plain text").unwrap();
    for target in [
        launch::Target::Page("https://cold.invalid/".parse().unwrap()),
        launch::Target::File(file),
    ] {
        link.ask(Ask::External(target));
    }
    assert!(writer.finish().await);
    drop(link);
    assert!(profile.close().await);
    let (profile, link, writer) = reopen(&temp).await;
    let canvas = &link.current().canvas;
    assert_eq!(today, canvas.workspace.id);
    assert_eq!(canvas.cards.len(), 2);
    assert!(canvas.cards.iter().all(|c| c.origin == Origin::External));
    assert!(canvas
        .addresses
        .values()
        .any(|url| url == "https://cold.invalid/"));
    assert!(writer.finish().await);
    assert!(profile.close().await);
}

#[tokio::test]
async fn newest_text_survives_backpressure_and_a_rejected_store_transaction() {
    let (temp, profile, mut link, writer) = open().await;
    let (card, id) = note(&mut link, "first").await;
    let invalid = link.ask(change(id, &"x".repeat(65537)));
    assert!(matches!(
        invalid.settled.await.unwrap(),
        Outcome::Refused(Refusal::Invalid)
    ));
    let pending = link.feeds().pending.borrow().clone();
    assert!(pending.warning.is_some());
    assert!(pending
        .entries
        .iter()
        .any(|e| e.ticket == invalid.ticket && e.state == PendingState::Failed(Error::Invalid)));
    done(&mut link, change(id, "valid")).await;
    let ws = link.current().canvas.workspace.id;
    let mut previews = Vec::new();
    for _ in 0..256 {
        previews.push(link.ask(Ask::Peek(ws)));
    }
    let mut full = link.ask(Ask::Peek(ws));
    assert!(matches!(
        full.settled.try_recv(),
        Ok(Outcome::Refused(Refusal::Busy))
    ));
    let mut tickets = Vec::new();
    for n in 0..1000 {
        tickets.push(link.ask(change(id, &format!("edited {n}"))));
    }
    assert!(link
        .feeds()
        .pending
        .borrow()
        .entries
        .iter()
        .any(|e| e.target == Target::Note(id)));
    assert!(writer.finish().await);
    assert!(link.feeds().pending.borrow().entries.is_empty());
    assert!(matches!(
        tickets.pop().unwrap().settled.await,
        Ok(Outcome::Done(_))
    ));
    for ticket in tickets {
        assert!(matches!(
            ticket.settled.await,
            Ok(Outcome::Refused(Refusal::Superseded))
        ))
    }
    for ticket in previews {
        assert!(matches!(ticket.settled.await, Ok(Outcome::Done(_))))
    }
    assert!(matches!(
        link.ask(change(id, "too late")).settled.await,
        Ok(Outcome::Failed(Error::Unavailable))
    ));
    assert!(link.feeds().pending.borrow().warning.is_some());
    drop(link);
    assert!(profile.close().await);
    let (profile, link, writer) = reopen(&temp).await;
    assert_eq!(&*text(&link, card).await, "edited 999");
    assert!(writer.finish().await);
    assert!(profile.close().await);
}

#[tokio::test]
async fn a_person_typing_wins_over_an_agent_and_one_failure_is_not_forever() {
    let (_temp, profile, mut link, writer) = open().await;
    let (card, id) = note(&mut link, "first").await;
    let scope = link.current().canvas.scope;
    let service = profile.product();
    for n in 0..16 {
        let now = service.snapshot(scope).await.unwrap();
        service
            .edit(
                scope,
                now.revision,
                CanvasEdit::Note {
                    note: Some(id),
                    text: format!("agent {n}"),
                },
            )
            .await
            .unwrap();
        done(&mut link, change(id, &format!("person {n}"))).await;
        assert_eq!(&*text(&link, card).await, format!("person {n}"));
    }
    // Plain bytes, even with an image name, are an ordinary file. A
    // truncated PNG exercises the decoder refusal that this test needs.
    done(
        &mut link,
        Ask::Media("image/png".into(), b"no".to_vec(), (0, 0), None),
    )
    .await;
    assert!(matches!(
        link.ask(Ask::Media(
            "image/png".into(),
            b"\x89PNG\r\n\x1a\n".to_vec(),
            (0, 0),
            None,
        ))
        .settled
        .await,
        Ok(Outcome::Refused(Refusal::Invalid))
    ));
    let late = Intent::PageChanged {
        card: 999_999.into(),
        url: "https://example.org/".into(),
        title: "Late".into(),
    };
    assert!(matches!(
        link.ask(Ask::Edit(late)).settled.await,
        Ok(Outcome::Refused(Refusal::Scope))
    ));
    assert_eq!(link.feeds().pending.borrow().warning, None);
    assert!(writer.finish().await);
    assert!(profile.close().await);
}
#[tokio::test]
async fn busy_store_retries_the_last_keystroke_on_quit() {
    let (temp, profile, mut link, writer) = open().await;
    let (card, id) = note(&mut link, "first").await;
    let path = temp
        .path()
        .join("product")
        .join(format!("product-{}.sqlite", profile.id()));
    let mut connection = rusqlite::Connection::open(path).unwrap();
    let lock = connection
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    let mut pending = link.feeds().pending.clone();
    let before = link.ask(change(id, "before"));
    // The writer is held across a frame. A deferred read-to-write upgrade
    // would already be in backoff and could miss the whole shutdown.
    pending
        .wait_for(|v| {
            v.entries
                .iter()
                .any(|e| e.ticket == before.ticket && matches!(e.state, PendingState::Writing))
        })
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(75)).await;
    assert!(link
        .latest()
        .pending
        .entries
        .iter()
        .any(|e| e.ticket == before.ticket && matches!(e.state, PendingState::Writing)));
    pending
        .wait_for(|v| {
            v.warning.is_some()
                && v.entries.iter().any(|e| {
                    e.ticket == before.ticket && matches!(e.state, PendingState::Failed(_))
                })
        })
        .await
        .unwrap();
    let after = link.ask(change(id, "after"));
    drop(lock);
    drop(connection);
    assert!(writer.finish().await);
    assert!(matches!(after.settled.await, Ok(Outcome::Done(_))));
    drop(link);
    assert!(profile.close().await);
    let (profile, link, writer) = reopen(&temp).await;
    assert_eq!(&*text(&link, card).await, "after");
    assert!(writer.finish().await);
    assert!(profile.close().await);
}

#[tokio::test]
async fn handed_over_pages_and_last_edit_survive_quit_without_another_frame() {
    let (temp, profile, mut link, writer) = open().await;
    let place = FieldPlace {
        workspace: link.current().canvas.workspace.id,
        page: None,
    };
    let cold = done(&mut link, page()).await.card.unwrap();
    done(&mut link, Ask::Edit(Intent::SetOpen(cold, true))).await;
    let handed = ["https://first.invalid/", "https://last.invalid/"]
        .map(|url| link.ask(Ask::External(launch::Target::Page(url.parse().unwrap()))));
    let draft = link.ask(Ask::Draft(place, "last keystroke".into()));
    let final_page = link.finish_open(
        handed.into_iter().chain([draft]).collect(),
        FinalTasks::default(),
    );
    let (saved, selected) = tokio::join!(writer.save_before_close(), final_page);
    let (scope, front) = selected.unwrap().unwrap();
    assert!(saved.clean && writer.finish().await);
    drop(link);
    assert!(profile.close().await);

    let (profile, link, writer) = reopen(&temp).await;
    let canvas = &link.current().canvas;
    assert_eq!(canvas.scope, scope);
    assert_eq!(canvas.front(), Some(front));
    assert_eq!(canvas.addresses.len(), 3);
    assert!(!canvas.bindings.anonymous.contains(&front));
    assert_eq!(canvas.addresses[&front], "https://last.invalid/");
    assert_eq!(canvas.addresses[&cold], "https://example.org/");
    assert!(canvas
        .addresses
        .values()
        .any(|url| url == "https://first.invalid/"));
    assert_eq!(link.drafts, vec![(place, "last keystroke".into())]);
    assert!(writer.finish().await && profile.close().await);
}

#[tokio::test]
async fn a_second_windows_launch_restores_from_its_own_selection() {
    let (temp, profile, first, first_writer) = open().await;
    let (mut second, writer) = Window::connect(&profile).await.unwrap();
    let launch = second.ask(Ask::External(launch::Target::Page(
        "https://second.invalid/".parse().unwrap(),
    )));
    let (scope, front) = second
        .finish_open(vec![launch], FinalTasks::default())
        .await
        .unwrap()
        .unwrap();
    let row = crate::cards::SavedWindow {
        slot: second.slot(),
        scope,
        front: Some(front),
        camera: Camera::default(),
        frame: [18., 42., 900., 540.],
        screen: String::new(),
        maximized: false,
    };
    assert_ne!(row.slot, 0);
    assert!(profile.save_windows(vec![row]).await.unwrap());
    assert!(writer.finish().await && first_writer.finish().await);
    drop(second);
    drop(first);
    assert!(profile.close().await);

    let (profile, first, first_writer) = reopen(&temp).await;
    let rows = Profile::saved_windows(
        &profile.fixture_store(),
        &profile.profiles.latest().value.profiles,
    );
    let [row] = rows.as_slice() else {
        panic!("missing window")
    };
    assert_ne!(row.slot, first.slot());
    let (second, writer) =
        Window::restore(&profile, Some(row.slot), Some(row.scope), Some(row.camera))
            .await
            .unwrap();
    assert_eq!(row.front, Some(front));
    assert_eq!(
        second.current().canvas.addresses[&front],
        "https://second.invalid/"
    );
    assert!(writer.finish().await && first_writer.finish().await && profile.close().await);
}

#[tokio::test]
async fn a_background_page_is_saved_without_replacing_the_foreground_launch() {
    let (temp, profile, mut link, writer) = open().await;
    let launch = link.ask(Ask::External(launch::Target::Page(
        "https://front.invalid/".parse().unwrap(),
    )));
    let behind = link.ask(page()).open_in_front(false);
    let (_, front) = link
        .finish_open(vec![launch, behind], FinalTasks::default())
        .await
        .unwrap()
        .unwrap();
    assert!(writer.finish().await);
    drop(link);
    assert!(profile.close().await);
    let (profile, link, writer) = reopen(&temp).await;
    let canvas = &link.current().canvas;
    assert_eq!(canvas.front(), Some(front));
    assert_eq!(canvas.addresses.len(), 2);
    assert_eq!(canvas.addresses[&front], "https://front.invalid/");
    assert!(writer.finish().await && profile.close().await);
}

#[tokio::test]
async fn a_submission_after_handoff_is_refused_and_makes_the_close_unclean() {
    let (temp, profile, mut link, writer) = open().await;
    assert!(link
        .finish_open(Vec::new(), FinalTasks::default())
        .await
        .unwrap()
        .is_none());
    assert!(writer.save_before_close().await.clean);
    assert!(matches!(
        link.ask(page()).settled.await,
        Ok(Outcome::Failed(Error::Unavailable))
    ));
    assert!(!writer.finish().await);
    drop(link);
    assert!(profile.close().await);
    let (profile, link, writer) = reopen(&temp).await;
    assert!(link.current().canvas.cards.is_empty());
    assert!(writer.finish().await && profile.close().await);
}

#[tokio::test]
async fn an_answer_seen_while_it_closes_leaves_the_close_clean() {
    let (_temp, profile, mut link, writer) = open().await;
    let task = written(Owner::Agent);
    done(
        &mut link,
        Ask::Edit(Intent::SaveTask(Box::new(task.clone()))),
    )
    .await;
    // Another window saw it first, and this one doesn't know yet. The writer
    // has its turn only once the queue closes.
    let scope = link.current().canvas.scope;
    let ask = Ask::Edit(Intent::Reviewed(task.id));
    let seen = writer.queue.push(scope, None, ask, None, true);
    assert!(writer.finish().await);
    assert!(matches!(
        seen.settled.await,
        Ok(Outcome::Refused(Refusal::Invalid))
    ));
    drop(link);
    assert!(profile.close().await);
}

#[tokio::test]
async fn a_refused_position_or_edit_after_the_save_barrier_fails_close() {
    let (_temp, profile, mut link, writer) = open().await;
    let card = done(&mut link, page()).await.card.unwrap();
    let (page, at) = link.current().canvas.positions[&card];
    let url = link.current().canvas.addresses[&card].clone();
    assert!(writer.save_before_close().await.clean);
    // Reproduce a callback arriving between queue closure and the worker's
    // final clean check. No yield until both requests have been submitted.
    writer.queue.close();
    let late = link.positions().save(page, url, at);
    assert!(!writer.queue.clean());
    let edit = link.ask(Ask::Draft(
        FieldPlace {
            workspace: link.current().canvas.workspace.id,
            page: Some(card),
        },
        "unsaved".into(),
    ));
    assert!(!writer.queue.clean());
    for request in [late, edit] {
        assert!(matches!(
            request.settled.await,
            Ok(Outcome::Failed(Error::Unavailable))
        ));
    }
    assert!(!writer.finish().await);
    assert!(profile.close().await);
}

#[tokio::test]
async fn page_position_and_place_drafts_survive_metadata_and_relaunch() {
    let (temp, profile, mut link, writer) = open().await;
    let card = done(&mut link, page()).await.card.unwrap();
    let page = link.current().canvas.positions[&card].0;
    let position = PagePosition {
        scroll: 831,
        zoom_percent: 125,
    };
    let url = "https://example.org/".to_owned();
    link.positions().save(page, url.clone(), position);
    link.ask(Ask::Edit(Intent::PageChanged {
        card,
        url,
        title: "Later".into(),
    }));
    let canvas = FieldPlace {
        workspace: link.current().canvas.workspace.id,
        page: None,
    };
    let on_page = FieldPlace {
        page: Some(card),
        ..canvas
    };
    link.positions().save(
        page,
        "https://example.org/older".into(),
        PagePosition {
            scroll: 0,
            zoom_percent: 100,
        },
    );
    for (place, text) in [(canvas, "sent"), (on_page, "keep me")] {
        link.ask(Ask::Draft(place, text.into()));
    }
    link.from_field(
        canvas,
        Ask::Note {
            note: None,
            text: "sent".into(),
        },
    );
    assert!(writer.finish().await);
    drop(link);
    assert!(profile.close().await);
    let (profile, link, writer) = reopen(&temp).await;
    assert_eq!(link.drafts, vec![(on_page, "keep me".into())]);
    assert_eq!(link.current().canvas.positions[&card], (page, position));
    assert!(writer.finish().await);
    assert!(profile.close().await);
}
#[tokio::test]
async fn queued_edits_are_durable_before_the_window_receiver_drains() {
    let (temp, profile, mut link, writer) = open().await;
    done(&mut link, Ask::Edit(Intent::CreateWorkspace("One".into()))).await;
    let (card, id) = note(&mut link, "").await;
    let page = done(&mut link, page()).await.card.unwrap();
    let (removed, _) = note(&mut link, "remove this").await;
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgba8(2, 2)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let bytes = png.into_inner();
    let op = profile
        .product()
        .edit(
            link.current().canvas.scope,
            link.current().revision,
            CanvasEdit::Media {
                name: "sample.png".into(),
                bytes: bytes.clone(),
                center: (10, 20),
                from: None,
            },
        )
        .await
        .unwrap();
    let mut canvas = link.feeds().canvas.clone();
    canvas
        .wait_for(|v| v.revision >= op.revision)
        .await
        .unwrap();
    link.advance();
    let camera = Camera {
        x: 45,
        y: -12,
        zoom_milli: 850,
        at: None,
    };
    let bounds = Bounds {
        x: 398,
        y: -783,
        width: 720,
        height: 480,
    };
    for ask in [
        Ask::Place(vec![(page, Bounds { x: 100, ..bounds })]),
        Ask::Place(vec![(page, bounds)]),
        Ask::Remove(vec![removed]),
        Ask::Edit(Intent::RenameWorkspace("Renamed".into())),
        Ask::Edit(Intent::SetOpen(page, true)),
        Ask::Edit(Intent::Camera(camera)),
    ]
    .into_iter()
    .chain((0..23).map(|i| change(id, &format!("edit {i}"))))
    {
        link.ask(ask);
    }
    assert!(writer.finish().await);
    drop(link);
    assert!(profile.close().await);
    let (profile, link, writer) = reopen(&temp).await;
    let canvas = &link.current().canvas;
    assert_eq!(canvas.workspace.name, "Renamed");
    assert_eq!(canvas.cards.len(), 3);
    let image = canvas
        .cards
        .iter()
        .find(|c| matches!(c.kind, CardKind::Image(_)))
        .unwrap();
    assert!(matches!(link.content(image.id).await,Ok(Content::Media(stored)) if *stored==bytes));
    assert_eq!(canvas.workspace.camera, camera);
    assert!(canvas
        .cards
        .iter()
        .any(|c| c.open && c.bounds == bounds && matches!(c.kind, CardKind::Page(_))));
    assert_eq!(&*text(&link, card).await, "edit 22");
    assert!(writer.finish().await);
    assert!(profile.close().await);
}

#[tokio::test]
async fn a_move_publishes_one_card_before_the_reply() {
    let (_temp, profile, mut link, writer) = open().await;
    let (a, _) = note(&mut link, "a").await;
    note(&mut link, "b").await;
    let first = link.current().clone();
    let bounds = Bounds {
        x: 901,
        ..first.canvas.card(a).unwrap().bounds
    };
    let ask = link.ask(Ask::Place(vec![(a, bounds)]));
    let Outcome::Done(receipt) = ask.settled.await.unwrap() else {
        panic!()
    };
    let feeds = link.feeds();
    assert!(Arc::ptr_eq(&first.places, &feeds.places.borrow()));
    assert!(Arc::ptr_eq(&first.attention, &feeds.attention.borrow()));
    let next = feeds.canvas.borrow().clone();
    assert_eq!(next.revision, receipt.revision);
    assert!(Arc::ptr_eq(&first.canvas.groups, &next.groups));
    assert!(Arc::ptr_eq(&first.canvas.connections, &next.connections));
    assert_eq!(next.card(a).unwrap().bounds, bounds);
    for (old, new) in first.canvas.cards.iter().zip(next.cards.iter()) {
        assert_eq!(Arc::ptr_eq(old, new), old.id != a);
    }
    assert!(writer.finish().await);
    assert!(profile.close().await);
}

#[tokio::test]
async fn previous_workspace_is_not_a_read_or_write_grant() {
    let (_temp, profile, mut link, writer) = open().await;
    let (card, id) = note(&mut link, "private").await;
    let previous = link.current().canvas.workspace.id;
    done(
        &mut link,
        Ask::Edit(Intent::CreateWorkspace("Other".into())),
    )
    .await;
    for q in [
        Query::Card(card),
        Query::Resource(id),
        Query::Workspace(previous),
    ] {
        assert_eq!(link.read(q).await, Err(Error::Missing));
    }
    for a in [
        change(id, "lost"),
        Ask::Remove(vec![card]),
        Ask::Draft(
            FieldPlace {
                workspace: previous,
                page: None,
            },
            "lost".into(),
        ),
        Ask::Edit(Intent::Open {
            content: Open::Reference {
                kind: CardKind::Note(id),
                title: String::new(),
            },
            origin: Origin::Field,
        }),
    ] {
        assert!(matches!(
            link.ask(a).settled.await,
            Ok(Outcome::Refused(Refusal::Scope))
        ));
    }
    done(&mut link, Ask::Enter(previous)).await;
    assert_eq!(&*text(&link, card).await, "private");
    assert!(writer.finish().await);
    assert!(profile.close().await);
}

#[tokio::test]
async fn renames_stay_ordered_and_a_late_commit_cannot_erase_the_next_draft() {
    let (temp, profile, mut link, writer) = open().await;
    done(&mut link, Ask::Edit(Intent::CreateWorkspace("One".into()))).await;
    let place = FieldPlace {
        workspace: link.current().canvas.workspace.id,
        page: None,
    };
    let rename = |s: &str| Ask::Edit(Intent::RenameWorkspace(s.into()));
    let first = link.ask(rename("Two"));
    let second = link.ask(rename("Three"));
    link.ask(Ask::Draft(place, "sent".into()));
    link.from_field(
        place,
        Ask::Note {
            note: None,
            text: "sent".into(),
        },
    );
    link.ask(Ask::Draft(place, "still typing".into()));
    for ticket in [first, second] {
        assert!(matches!(ticket.settled.await, Ok(Outcome::Done(_))));
    }
    assert!(writer.finish().await);
    drop(link);
    assert!(profile.close().await);
    let (profile, link, writer) = reopen(&temp).await;
    assert_eq!(link.current().canvas.workspace.name, "Three");
    assert_eq!(link.drafts, vec![(place, "still typing".into())]);
    assert!(writer.finish().await);
    assert!(profile.close().await);
}

#[tokio::test]
async fn a_background_rename_after_the_issued_frame_is_a_conflict() {
    let (_temp, profile, mut link, writer) = open().await;
    done(&mut link, Ask::Edit(Intent::CreateWorkspace("One".into()))).await;
    let frame = link.current();
    let op = profile
        .product()
        .submit(
            frame.canvas.scope,
            frame.revision,
            Intent::RenameWorkspace("Two".into()),
        )
        .await
        .unwrap();
    let mut feed = link.feeds().canvas.clone();
    feed.wait_for(|v| v.revision >= op.revision).await.unwrap();
    let stale = link.ask(Ask::Edit(Intent::RenameWorkspace("Three".into())));
    assert!(matches!(
        stale.settled.await,
        Ok(Outcome::Refused(Refusal::Stale))
    ));
    assert_eq!(link.advance().canvas.workspace.name, "Two");
    done(&mut link, Ask::Edit(Intent::RenameWorkspace("Four".into()))).await;
    assert!(writer.finish().await);
    assert!(profile.close().await);
}

fn written(owner: Owner) -> Task {
    Task {
        id: ResourceId::generate(),
        title: "Water the plants".into(),
        notes: String::new(),
        due: Some("2026-12-21".parse().unwrap()),
        due_time: None,
        deadline: None,
        repeat: None,
        project: None,
        plan: Default::default(),
        state: TaskState::Ready,
        run: false,
        review: false,
        context: TaskContext {
            owner,
            workspace: None,
            cards: vec![],
            source: None,
            watch: None,
        },
    }
}
async fn refused(link: &Window, ask: Ask) {
    assert!(matches!(
        link.ask(ask).settled.await,
        Ok(Outcome::Refused(Refusal::Scope))
    ));
}

/// Only an answer goes to another workspace, and only while it is waited for.
#[tokio::test]
async fn a_run_elsewhere_hears_an_answer_only_while_it_asks() {
    use crate::cards::runs::{Asks, Key, Reply, RunAsk};
    let (_temp, profile, link, writer) = open().await;
    let mut frame = (**link.current()).clone();
    let key = Key {
        profile: frame.canvas.scope.profile,
        space: frame.canvas.scope.space,
        workspace: WorkspaceId::generate(),
        run: ResourceId::generate(),
    };
    let through =
        |frame: &Frame, ask| crate::door::window(link.queue.id, frame, &Ask::Run(ask), None);
    let asks = Asks {
        question: "Which evening?".into(),
        answers: vec!["Friday".into(), "Saturday".into()],
        said: None,
    };
    let to = |key, asks: Option<&Asks>| {
        let words = "Friday".into();
        let to = asks.cloned();
        RunAsk::Reply(key, Reply { words, to })
    };
    let answer = |key| to(key, Some(&asks));
    assert!(!through(&frame, answer(key)));
    Arc::make_mut(&mut frame.attention)
        .asked
        .insert(key.run, (key, asks.clone()));
    assert!(through(&frame, answer(key)));
    // It may have asked something else since they looked.
    let other = Asks {
        question: "Which day do you leave?".into(),
        ..asks.clone()
    };
    assert!(!through(&frame, to(key, Some(&other))));
    assert!(!through(&frame, to(key, None)));
    assert!(!through(&frame, RunAsk::Stop(key)));
    let elsewhere = Key {
        workspace: WorkspaceId::generate(),
        ..key
    };
    assert!(!through(&frame, answer(elsewhere)));
    assert!(writer.finish().await);
    assert!(profile.close().await);
}

#[tokio::test]
async fn a_window_writes_the_tasks_it_lists_and_no_run() {
    let (_temp, profile, mut link, writer) = open().await;
    let save = |task: &Task| Ask::Edit(Intent::SaveTask(Box::new(task.clone())));
    let task = written(Owner::Agent);
    done(&mut link, save(&task)).await;
    let mut candidate = written(Owner::Person);
    candidate.plan.labels = vec!["Garden".into()];
    let rev = link.current().revision;
    done(
        &mut link,
        Ask::Planner(rev, PlannerEdit::Add(vec![candidate.clone()], None)),
    )
    .await;
    assert!(
        matches!(link.read(Query::TaskDetail(candidate.id)).await.unwrap(),View::Task(t) if *t==candidate)
    );
    let stale = Ask::Planner(
        rev,
        PlannerEdit::Change(vec![candidate.id], TaskChange::Remove),
    );
    assert!(matches!(
        link.ask(stale).settled.await,
        Ok(Outcome::Refused(Refusal::Stale))
    ));
    assert!(link.read(Query::TaskDetail(candidate.id)).await.is_ok());
    // From another workspace, after others have changed things.
    done(
        &mut link,
        Ask::Edit(Intent::CreateWorkspace("Other".into())),
    )
    .await;
    let later = Task {
        title: "Water them all".into(),
        ..task.clone()
    };
    done(&mut link, save(&later)).await;
    assert_eq!(
        link.current().attention.tasks[&task.id].0.title,
        later.title
    );

    let mut other = later.clone();
    other.context.owner = Owner::Person;
    refused(&link, save(&other)).await;
    refused(
        &link,
        save(&Task {
            run: true,
            ..written(Owner::Agent)
        }),
    )
    .await;
    refused(&link, save(&written(Owner::OutsideAgent(task.id)))).await;
    refused(&link, Ask::Edit(Intent::Reviewed(task.id))).await;
    refused(&link, Ask::Edit(Intent::Complete(ResourceId::generate()))).await;
    done(&mut link, Ask::Edit(Intent::Complete(task.id))).await;
    assert_eq!(
        link.current().attention.tasks[&task.id].0.state,
        TaskState::Done
    );
    assert!(writer.finish().await);
    assert!(profile.close().await);
}

#[tokio::test]
async fn a_suggestion_is_kept_only_when_the_person_says_so() {
    use zephium_product::{Learning, Proposal};
    let (_temp, profile, mut link, writer) = open().await;
    let scope = link.current().canvas.scope;
    let mut changes = link.changes();
    for text in ["Flies from Berlin", "Likes window seats"] {
        let learning = Learning {
            text: text.into(),
            source: "Script".into(),
            by: Owner::Agent,
            applies: AppliesTo::Profile,
            links: vec![],
        };
        profile
            .product()
            .propose(scope, Proposal::Learn(learning))
            .await
            .unwrap();
    }
    while link.advance().attention.suggestions.len() < 2 {
        changes.changed().await.unwrap();
    }
    let ids: Vec<_> = link
        .current()
        .attention
        .suggestions
        .keys()
        .copied()
        .collect();
    assert!(link.current().attention.facts.is_empty());
    for (suggestion, keep) in [(ids[0], false), (ids[1], true)] {
        done(&mut link, Ask::Decide { suggestion, keep }).await;
    }
    let now = link.current().attention.clone();
    assert!(now.suggestions.is_empty());
    assert_eq!(now.facts.len(), 1);
    let again = Ask::Decide {
        suggestion: ids[0],
        keep: true,
    };
    refused(&link, again).await;
    done(&mut link, Ask::Remember("My sister is Marta".into())).await;
    assert_eq!(link.current().attention.facts.len(), 2);
    assert!(matches!(
        link.ask(Ask::Remember(" ".into())).settled.await,
        Ok(Outcome::Refused(Refusal::Invalid))
    ));
    assert!(writer.finish().await);
    assert!(profile.close().await);
}

#[tokio::test]
async fn kept_results_survive_navigation_and_identical_addresses() {
    let (temp, profile, mut window, writer) = open().await;
    let scope = window.current().canvas.scope;
    let op = profile
        .product()
        .submit(
            scope,
            window.current().revision,
            Intent::Open {
                origin: Origin::Field,
                content: Open::Search("examples".into()),
            },
        )
        .await
        .unwrap();
    let search = op
        .changes
        .iter()
        .find_map(|x| {
            if let Change::Card(_, id) = x {
                Some(*id)
            } else {
                None
            }
        })
        .unwrap();
    let mut changes = window.changes();
    while window.current().revision < op.revision {
        window.advance();
        if window.current().revision < op.revision {
            changes.changed().await.unwrap();
        }
    }
    let keep = |key| {
        Ask::Edit(Intent::Open {
            origin: Origin::Result(search, key),
            content: Open::Batch(vec![(
                Open::Page {
                    title: "Example".into(),
                    url: "https://example.org/".into(),
                },
                None,
            )]),
        })
    };
    let a = done(&mut window, keep(11)).await.card.unwrap();
    let b = done(&mut window, keep(22)).await.card.unwrap();
    done(
        &mut window,
        Ask::Edit(Intent::PageChanged {
            card: a,
            url: "https://example.org/other".into(),
            title: "Elsewhere".into(),
        }),
    )
    .await;
    assert!(writer.finish().await);
    drop(window);
    assert!(profile.close().await);
    let (profile, window, writer) = reopen(&temp).await;
    assert_eq!(
        window
            .current()
            .canvas
            .kept(search)
            .collect::<BTreeMap<_, _>>(),
        [(11, a), (22, b)].into()
    );
    assert!(writer.finish().await);
    drop(window);
    assert!(profile.close().await);
}

#[tokio::test]
async fn resetting_a_site_keeps_a_newer_zoom_already_in_the_queue() {
    use crate::page_tools::ZoomChange;
    let (temp, profile, mut link, writer) = open().await;
    let save = |site: &str, percent| {
        profile
            .zoom
            .ask(ZoomChange::Save(site.into(), Some(percent)))
            .unwrap()
    };
    save("example.test", 125).await.unwrap().unwrap();
    let shown = link.advance().levels.value[0].clone();
    assert_eq!(shown.percent, 125);

    let newer = save("example.test", 150);
    let queued = profile.zoom.ask(ZoomChange::Reset(shown.clone())).unwrap();
    newer.await.unwrap().unwrap();
    assert_eq!(queued.await.unwrap(), Err(owner::STALE));
    assert!(matches!(
        link.ask(Ask::ResetSiteZoom(shown)).settled.await.unwrap(),
        Outcome::Refused(Refusal::Stale)
    ));
    let current = link.advance().levels.value[0].clone();
    assert_eq!(current.percent, 150);
    save("other.test", 175).await.unwrap().unwrap();
    done(&mut link, Ask::ResetSiteZoom(current.clone())).await;
    let kept = link.current().levels.value.clone();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].site, "other.test");
    assert_eq!(kept[0].percent, 175);
    assert!(matches!(
        link.ask(Ask::ResetSiteZoom(current)).settled.await.unwrap(),
        Outcome::Refused(Refusal::Stale)
    ));
    assert!(writer.finish().await);
    drop(link);
    assert!(profile.close().await);
    let (profile, link, writer) = reopen(&temp).await;
    assert_eq!(link.current().levels.value, kept);
    assert!(writer.finish().await && profile.close().await);
}

#[tokio::test]
async fn settings_are_shared_between_windows_and_only_confirmed_changes_survive() {
    use zephium_core::preferences::{Preference, PreferenceValue};
    let (temp, profile, mut a, writer) = open().await;
    let (mut b, other) = Window::connect(&profile).await.unwrap();
    let zoom = |n| {
        Ask::Set(SettingChange::Set(
            Preference::Zoom,
            PreferenceValue::Number(n),
        ))
    };
    let first = done(&mut a, page()).await.card.unwrap();
    let setting = |enabled| {
        Ask::Set(SettingChange::Set(
            Preference::SwitchOpen,
            PreferenceValue::Switch(enabled),
        ))
    };
    done(&mut a, setting(true)).await;
    assert_eq!(done(&mut a, page()).await.card, Some(first));
    done(&mut a, setting(false)).await;
    assert_ne!(done(&mut a, page()).await.card, Some(first));
    let keys = a.current().settings.value.keymap.clone();
    let mut settings = b.feeds().settings.clone();
    done(&mut a, zoom(125)).await;
    settings.wait_for(|s| s.value.zoom() == 125).await.unwrap();
    assert_eq!(b.advance().settings.value.zoom(), 125);
    done(&mut b, zoom(150)).await;
    a.feeds()
        .settings
        .clone()
        .wait_for(|s| s.value.zoom() == 150)
        .await
        .unwrap();
    let frame = a.advance();
    assert_eq!(frame.settings.value.zoom(), 150);
    assert!(Arc::ptr_eq(&frame.settings, &b.current().settings));
    assert!(Arc::ptr_eq(&keys, &frame.settings.value.keymap));
    let mut invalid = vec![
        zoom(0),
        Ask::Set(SettingChange::Bind {
            command: "tab.new".into(),
            accelerator: Some("CmdOrCtrl+W".into()),
            replace: None,
        }),
    ];
    if !Preference::Protection.spec().available {
        invalid.push(Ask::Set(SettingChange::Set(
            Preference::Protection,
            PreferenceValue::Switch(false),
        )));
    }
    for ask in invalid {
        assert!(matches!(
            a.ask(ask).settled.await.unwrap(),
            Outcome::Refused(Refusal::Said(_))
        ));
        assert!(Arc::ptr_eq(
            &frame.settings.value,
            &b.advance().settings.value
        ));
    }
    assert!(writer.finish().await && other.finish().await);
    assert!(profile.close().await);
    let (profile, link, writer) = reopen(&temp).await;
    assert_eq!(link.current().settings.value.zoom(), 150);
    assert!(writer.finish().await && profile.close().await);
}

#[tokio::test]
async fn today_follows_a_result_into_another_space_and_remembers_leaving_and_quit() {
    let (temp, profile, mut link, writer) = open().await;
    let home = link.current().canvas.scope;
    done(&mut link, Ask::NewSpace("Studio".into())).await;
    assert_ne!(link.current().canvas.scope.workspace, home.workspace);
    assert!(link
        .current()
        .places
        .visits
        .contains_key(&home.workspace.unwrap()));
    done(
        &mut link,
        Ask::Edit(Intent::CreateWorkspace("Report".into())),
    )
    .await;
    let work = link.current().canvas.scope;
    let workspace = work.workspace.unwrap();
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgba8(2, 2)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let bytes = png.into_inner();
    let card = done(
        &mut link,
        Ask::Media("map.png".into(), bytes.clone(), (0, 0), None),
    )
    .await
    .card
    .unwrap();
    let CardKind::Image(picture) = link.current().canvas.card(card).unwrap().kind else {
        panic!()
    };
    let service = profile.product();
    let op = service
        .submit(
            work,
            link.current().revision,
            Intent::StartRun {
                owner: Owner::Agent,
                title: "Find a route".into(),
                cards: vec![],
            },
        )
        .await
        .unwrap();
    let Change::Task(run) = op.changes[0] else {
        panic!()
    };
    assert!(!link.current().places.visits.contains_key(&workspace));
    done(&mut link, Ask::Today(home.space)).await;
    let visit = link.current().places.visits[&workspace];
    service
        .submit(
            work,
            link.current().revision,
            Intent::SetRun {
                run,
                state: TaskState::Done,
                result: Some(ResultBoard {
                    shows: vec![],
                    came: None,
                    summary: "Take the ferry".into(),
                    picture: Some(picture),
                    pieces: vec![],
                }),
            },
        )
        .await
        .unwrap();
    link.feeds()
        .attention
        .clone()
        .wait_for(|a| a.outcomes.contains_key(&run))
        .await
        .unwrap();
    let frame = link.advance();
    assert_eq!(frame.places.visits[&workspace], visit);
    assert_eq!(frame.attention.spaces[&run], (work.space, "Studio".into()));
    assert_eq!(
        frame.attention.tasks[&run].1,
        Some((workspace, "Report".into()))
    );
    assert_eq!(frame.attention.outcomes[&run].line, "Take the ferry");
    assert!(frame.attention.outcomes[&run].finished_ms.is_some());
    assert_eq!(frame.attention.outcomes[&run].picture, Some(picture));
    assert_eq!(link.outcome_picture(run).await.unwrap(), bytes);
    assert!(link.outcome_picture(picture).await.is_err());
    assert!(link.read(Query::WindowTasks).await.is_err());
    done(&mut link, Ask::Enter(workspace)).await;
    assert_eq!(link.current().places.space, work.space);
    done(&mut link, Ask::Edit(Intent::Reviewed(run))).await;
    // No news any more, and what came of it can still be looked at. Only by
    // the run it belongs to.
    assert!(!link.current().attention.outcomes.contains_key(&run));
    assert_eq!(link.current().attention.past[&run].picture, Some(picture));
    assert_eq!(link.outcome_picture(run).await.unwrap(), bytes);
    assert!(link.outcome_picture(picture).await.is_err());
    assert!(link.outcome_picture(7.into()).await.is_err());
    done(&mut link, Ask::Edit(Intent::CreateWorkspace("Last".into()))).await;
    let last = link.current().canvas.workspace.id;
    assert!(!link.current().places.visits.contains_key(&last));
    assert!(writer.finish().await);
    drop(service);
    drop(link);
    assert!(profile.close().await);
    let (profile, link, writer) = reopen(&temp).await;
    assert!(link.current().places.visits.contains_key(&last));
    assert!(!link.current().attention.outcomes.contains_key(&run));
    assert!(writer.finish().await && profile.close().await);
}

#[tokio::test]
async fn windows_share_cards_and_keep_separate_drafts_even_when_the_queue_is_full() {
    let (temp, profile, mut a, wa) = open().await;
    let (mut b, wb) = Window::connect(&profile).await.unwrap();
    let scope = a.current().canvas.scope;
    // It starts where nothing is yet, and then goes where the first one is.
    assert_ne!(
        b.current().canvas.workspace.id,
        a.current().canvas.workspace.id
    );
    assert!(b.current().canvas.cards.is_empty());
    done(&mut b, Ask::Enter(scope.workspace.unwrap())).await;
    assert!(!a.queue.receives(scope) && b.queue.receives(scope));
    a.queue.locate(scope, true);
    assert!(a.queue.receives(scope) && !b.queue.receives(scope));
    let (card, _) = note(&mut a, "shared").await;
    let mut canvas = b.feeds().canvas.clone();
    tokio::time::timeout(
        Duration::from_secs(5),
        canvas.wait_for(|v| v.card(card).is_some()),
    )
    .await
    .unwrap()
    .unwrap();
    b.advance();
    assert_eq!(&*text(&b, card).await, "shared");
    let place = FieldPlace {
        workspace: a.current().canvas.workspace.id,
        page: None,
    };
    let camera = Camera {
        x: -123,
        y: 36,
        zoom_milli: 850,
        at: Some(zephium_core::product::Landmark { card, x: -40, y: 8 }),
    };
    done(&mut b, Ask::Edit(Intent::Camera(camera))).await;
    assert_ne!(a.advance().canvas.workspace.camera, camera);
    assert_eq!(b.current().canvas.workspace.camera, camera);
    let invalid = Camera {
        zoom_milli: 0,
        ..camera
    };
    assert!(matches!(
        b.ask(Ask::Edit(Intent::Camera(invalid)))
            .settled
            .await
            .unwrap(),
        Outcome::Refused(_)
    ));
    assert_eq!(b.advance().canvas.workspace.camera, camera);
    done(&mut b, Ask::Edit(Intent::Camera(camera))).await;
    let saved = crate::cards::SavedWindow {
        slot: b.slot(),
        scope,
        camera,
        front: Some(card),
        frame: [18., 42., 900., 540.],
        screen: "removed".into(),
        maximized: false,
    };
    assert!(profile.save_windows(vec![saved]).await.unwrap());
    // Saturate the ordered lane without giving the worker a turn.
    for _ in 0..256 {
        a.ask(Ask::Peek(place.workspace));
    }
    let mut busy = a.ask(Ask::Peek(place.workspace));
    assert!(matches!(
        busy.settled.try_recv(),
        Ok(Outcome::Refused(Refusal::Busy))
    ));
    a.ask(Ask::Draft(place, "first".into()));
    b.ask(Ask::Draft(place, "second".into()));
    let (left, right) = tokio::time::timeout(Duration::from_secs(8), async {
        tokio::join!(wa.finish(), wb.finish())
    })
    .await
    .unwrap();
    assert!(left && right && profile.close().await);
    let (profile, a, wa) = reopen(&temp).await;
    let saved = crate::cards::Profile::saved_windows(
        &profile.fixture_store(),
        &profile.profiles.latest().value.profiles,
    );
    assert_eq!(saved.len(), 1);
    let row = &saved[0];
    assert_eq!(row.front, Some(card));
    let (b, wb) = Window::restore(&profile, Some(row.slot), Some(row.scope), Some(row.camera))
        .await
        .unwrap();
    assert_eq!(b.current().canvas.workspace.camera, camera);
    assert_eq!(a.drafts, [(place, "first".into())]);
    assert_eq!(b.drafts, [(place, "second".into())]);
    assert!(wa.finish().await && wb.finish().await && profile.close().await);
}

#[tokio::test]
async fn private_pages_and_typing_never_reach_disk_or_the_regular_window() {
    let (temp, regular, mut ordinary, w) = open().await;
    let (dir, private) = ProfileDirectory::throwaway().unwrap();
    let profile = regular.private(dir).await.unwrap();
    let (mut link, writer) = Window::connect(&profile).await.unwrap();
    let card = done(&mut link, page()).await.card.unwrap();
    assert!(link.attend(true, Some(card)).is_err());
    assert!(link
        .clock(zephium_product::Clock::Options(Default::default()))
        .await
        .is_err());
    let place = FieldPlace {
        workspace: link.current().canvas.workspace.id,
        page: Some(card),
    };
    done(&mut link, Ask::Draft(place, "not for history".into())).await;
    // A page that came by itself has no account until the person goes to it.
    let came = done(
        &mut link,
        Ask::Edit(Intent::Open {
            origin: Origin::External,
            content: Open::Page {
                url: "https://public.check.test/state".into(),
                title: "Trail".into(),
            },
        }),
    )
    .await
    .card
    .unwrap();
    let view = link.current().canvas.clone();
    assert!(view.bindings.anonymous.contains(&came));
    assert!(!view.bindings.anonymous.contains(&card));
    assert!(matches!(
        link.ask(Ask::Remember("private".into()))
            .settled
            .await
            .unwrap(),
        Outcome::Refused(Refusal::Scope)
    ));
    assert!(matches!(link.skills().await, Err(Error::Missing)));
    assert!(link
        .account(crate::settings::account::Request::Read)
        .await
        .is_err());
    assert!(link
        .provider(crate::settings::provider::Edit::Read)
        .await
        .is_err());
    let rev = done(&mut link, Ask::Remove(vec![card])).await.revision;
    assert!(link.current().canvas.closed.is_empty());
    assert!(matches!(
        link.ask(Ask::Reopen(card, rev)).settled.await.unwrap(),
        Outcome::Refused(_)
    ));
    let _ = link.ask(Ask::Undo).settled.await.unwrap();
    assert!(link.advance().canvas.card(card).is_none());
    assert_eq!(std::fs::read_dir(private.path()).unwrap().count(), 0);
    assert!(writer.finish().await && profile.close().await);
    assert_eq!(std::fs::read_dir(private.path()).unwrap().count(), 0);
    assert!(ordinary.advance().canvas.cards.is_empty());
    assert!(w.finish().await && regular.close().await);
    let (regular, ordinary, w) = reopen(&temp).await;
    assert!(ordinary.drafts.is_empty() && ordinary.current().canvas.cards.is_empty());
    assert!(
        ordinary.current().attention.tasks.is_empty()
            && ordinary.current().attention.facts.is_empty()
    );
    assert!(w.finish().await && regular.close().await);
}

#[tokio::test]
async fn words_are_never_taken_from_private_or_signed_out_pages() {
    let (_temp, regular, mut ordinary, w) = open().await;
    let (dir, private) = ProfileDirectory::throwaway().unwrap();
    let profile = regular.private(dir).await.unwrap();
    let (mut link, writer) = Window::connect(&profile).await.unwrap();
    let hidden = done(&mut link, page()).await.card.unwrap();
    assert!(!link.may_quote(hidden));
    let own = done(&mut ordinary, page()).await.card.unwrap();
    let came = Ask::Edit(Intent::Open {
        origin: Origin::External,
        content: Open::Page {
            url: "https://public.check.test/state".into(),
            title: "Trail".into(),
        },
    });
    let came = done(&mut ordinary, came).await.card.unwrap();
    assert!(ordinary.may_quote(own));
    assert!(!ordinary.may_quote(came));
    assert!(writer.finish().await && profile.close().await);
    drop(private);
    assert!(w.finish().await && regular.close().await);
}

#[tokio::test]
async fn simultaneous_profiles_isolate_settings_workspaces_and_runs() {
    use zephium_core::preferences::{Preference, PreferenceValue};
    let (_temp, primary, mut a, wa) = open().await;
    primary
        .profiles
        .ask(crate::profiles::ProfileAsk::Create("Work".into()))
        .unwrap()
        .await
        .unwrap()
        .unwrap();
    let id = primary.profiles.latest().value.profiles[1].id;
    let other = primary.named(id).await.unwrap();
    assert!(primary.named(id).await.is_err());
    assert!(primary
        .profiles
        .ask(crate::profiles::ProfileAsk::Remove(id))
        .unwrap()
        .await
        .unwrap()
        .is_err());
    let (mut b, wb) = Window::connect(&other).await.unwrap();
    assert!(!Arc::ptr_eq(&a.runs, &b.runs));
    let (private, _) = note(&mut a, "personal").await;
    done(
        &mut b,
        Ask::Set(SettingChange::Set(
            Preference::Zoom,
            PreferenceValue::Number(150),
        )),
    )
    .await;
    assert_ne!(a.advance().settings.value.zoom(), 150);
    assert!(b.content(private).await.is_err());
    assert!(matches!(
        a.ask(Ask::Enter(b.current().canvas.workspace.id))
            .settled
            .await
            .unwrap(),
        Outcome::Refused(Refusal::Scope)
    ));
    assert!(wb.finish().await && other.close().await);
    assert!(wa.finish().await && primary.close().await);
}

#[tokio::test]
async fn private_settings_follow_the_named_owner_and_refuse_writes() {
    use zephium_core::preferences::{Preference::*, PreferenceValue::*};
    let (_temp, primary, _a, wa) = open().await;
    primary
        .profiles
        .ask(crate::profiles::ProfileAsk::Create("Second".into()))
        .unwrap()
        .await
        .unwrap()
        .unwrap();
    let owner = primary
        .named(primary.profiles.latest().value.profiles[1].id)
        .await
        .unwrap();
    let (mut b, wb) = Window::connect(&owner).await.unwrap();
    let set = |key, value| Ask::Set(SettingChange::Set(key, value));
    done(&mut b, set(Proxy, Text("http".into()))).await;
    let (dir, _empty) = ProfileDirectory::throwaway().unwrap();
    assert!(owner.private(dir).await.is_err());
    done(&mut b, set(ProxyAddress, Text("127.0.0.1:8080".into()))).await;
    done(&mut b, set(Zoom, Number(125))).await;
    let (dir, _private) = ProfileDirectory::throwaway().unwrap();
    let private = owner.private(dir).await.unwrap();
    let (mut link, writer) = Window::connect(&private).await.unwrap();
    let first = &link.current().settings.value;
    assert_eq!(first.proxy().unwrap().port, 8080);
    assert_eq!(first.zoom(), 125);
    assert!(!first.enabled(Suggestions) && !first.enabled(History));
    assert!(matches!(
        link.ask(set(Proxy, Text("system".into())))
            .settled
            .await
            .unwrap(),
        Outcome::Refused(Refusal::Scope)
    ));
    // Nor can it change what the owner allows sites.
    let blocking = Ask::Site(crate::sites::SiteAsk::Blocking(false));
    assert!(matches!(
        link.ask(blocking).settled.await.unwrap(),
        Outcome::Refused(Refusal::Scope)
    ));
    assert!(private
        .controls
        .ask(crate::sites::SiteAsk::Blocking(false))
        .unwrap()
        .await
        .unwrap()
        .is_err());
    let mut changes = link.changes();
    done(&mut b, set(ProxyAddress, Text("127.0.0.1:8282".into()))).await;
    tokio::time::timeout(Duration::from_secs(3), async {
        while link.advance().settings.value.proxy().unwrap().port != 8282 {
            changes.changed().await.unwrap();
        }
    })
    .await
    .unwrap();
    assert!(primary.settings.latest().value.proxy().is_none());
    assert!(writer.finish().await && private.close().await);
    assert!(wb.finish().await && owner.close().await);
    assert!(wa.finish().await && primary.close().await);
}

#[tokio::test]
async fn refused_second_window_leaves_the_first_writer_and_marker_intact() {
    let (temp, profile, mut first, writer) = open().await;
    let (marker, interrupted) = profile.begin_session().await.unwrap();
    assert!(!interrupted);
    let (card, resource) = note(&mut first, "first edit").await;
    assert!(Window::restore(&profile, Some(first.slot()), None, None)
        .await
        .is_err());
    done(&mut first, change(resource, "still editing")).await;
    assert_eq!(&*text(&first, card).await, "still editing");
    let (second, w2) = Window::connect(&profile).await.unwrap();
    assert_ne!(first.slot(), second.slot());
    let scope = first.current().canvas.scope;
    assert!(
        w2.finish().await
            && writer.finish().await
            && profile.close().await
            && marker.finish().await
    );
    let (profile, mut first, writer) = reopen(&temp).await;
    done(&mut first, Ask::Enter(scope.workspace.unwrap())).await;
    let (marker, interrupted) = profile.begin_session().await.unwrap();
    assert!(!interrupted);
    assert_eq!(&*text(&first, card).await, "still editing");
    assert!(writer.finish().await && profile.close().await && marker.finish().await);
}

#[tokio::test]
async fn watching_is_personal_and_sign_in_is_bound_to_one_watch() {
    use crate::watching::{Start, Target, WatchAsk};
    use zephium_product::authority::{Ask as Access, Caller, Decision, Grant};
    for private in [true, false] {
        let (temporary, dir) = ProfileDirectory::throwaway().unwrap();
        let directory = if private {
            temporary
        } else {
            ProfileDirectory::open(dir.path().into()).unwrap()
        };
        let profile = Profile::prepare(directory).await.unwrap();
        let (mut link, writer) = Window::connect(&profile).await.unwrap();
        let card = done(&mut link, page()).await.card.unwrap();
        let frame = link.current().clone();
        let scope = frame.canvas.scope;
        let watch = Watch {
            at: PagePlace {
                url: frame.canvas.addresses[&card].clone(),
                selector: "#price".into(),
                quote: "Price".into(),
            },
            condition: Condition::Below(50),
        };
        let start = Start {
            card,
            changed: frame.canvas.card(card).unwrap().changed,
            target: Target::Place(watch),
            minutes: None,
        };
        let ask = Ask::Watch(WatchAsk::Start(start.clone()));
        assert!(!crate::door::window(frame.window + 1, &frame, &ask, None));
        if private {
            assert!(matches!(
                link.ask(ask).settled.await.unwrap(),
                Outcome::Refused(_)
            ));
            assert!(link.watches().await.is_err());
            assert!(profile
                .product()
                .propose(scope, zephium_product::Proposal::Watch(start))
                .await
                .is_err());
        } else {
            let client = "external";
            let grant = Some(Grant {
                client,
                space: scope.space,
                change: true,
                pages: true,
                workflows: &[],
            });
            for caller in [
                Caller::Outside { client, grant },
                Caller::Agent(runs::Key {
                    profile: scope.profile,
                    space: scope.space,
                    workspace: scope.workspace.unwrap(),
                    run: ResourceId::generate(),
                }),
                Caller::Workflow(ResourceId::generate()),
            ] {
                assert!(matches!(
                    Profile::admit(
                        caller,
                        &Access::Window {
                            issued: frame.window,
                            in_scope: true
                        }
                    ),
                    Decision::Refused(_)
                ));
            }
            done(&mut link, ask.clone()).await;
            done(&mut link, ask).await;
            let rows = link.watches().await.unwrap();
            assert!(rows.iter().all(|(w, _)| !w.signed_in));
            let key = rows[0].0.key;
            done(&mut link, Ask::Watch(WatchAsk::UseSignIn(key, true))).await;
            let rows = link.watches().await.unwrap();
            assert_eq!(rows.len(), 2);
            for (row, _) in rows {
                assert_eq!(row.signed_in, row.key.task == key.task);
            }
        }
        drop(link);
        assert!(writer.finish().await);
        assert!(profile.close().await);
    }
}

#[tokio::test]
async fn a_new_space_leaves_the_open_page_and_each_space_remembers_its_own_front() {
    let (temp, profile, mut link, writer) = open().await;
    let original = link.current().canvas.scope;
    let card = done(&mut link, page()).await.card.unwrap();
    assert_eq!(link.current().canvas.front(), Some(card));
    done(&mut link, Ask::SidebarScroll(73)).await;
    done(&mut link, Ask::NewSpace("Studio".into())).await;
    let studio = link.current().canvas.scope;
    let mut created = link
        .current()
        .places
        .spaces
        .iter()
        .find(|s| s.id == studio.space)
        .unwrap()
        .clone();
    created.name = "Studio work".into();
    let scroll = link.ask(Ask::SidebarScroll(0));
    let rename = link.ask(Ask::Edit(Intent::SaveSpace(created.clone())));
    for ask in [scroll, rename] {
        assert!(matches!(ask.settled.await, Ok(Outcome::Done(_))));
    }
    assert!(link.advance().places.spaces.contains(&created));
    assert_ne!(studio.space, original.space);
    assert_ne!(studio.workspace, original.workspace);
    assert_eq!(link.current().canvas.front(), None);
    assert!(!link.current().canvas.bindings.pages.contains(&card));
    assert_eq!(link.current().places.sidebar_scroll, 0);
    assert!(link.current().canvas.workspace.day.is_some());
    done(&mut link, Ask::Edit(Intent::CreateWorkspace(String::new()))).await;
    let project = link.current().canvas.scope;
    let app = link.current().places.apps[0].clone();
    let view = done(
        &mut link,
        Ask::Edit(Intent::Open {
            content: Open::Page {
                url: app.url,
                title: String::new(),
            },
            origin: Origin::App(app.id),
        }),
    )
    .await
    .card
    .unwrap();
    let url = "https://example.org/article".to_string();
    done(
        &mut link,
        Ask::Edit(Intent::PageChanged {
            card: view,
            url: url.clone(),
            title: "Article".into(),
        }),
    )
    .await;
    let page = link.current().canvas.positions[&view].0;
    let at = PagePosition {
        scroll: 721,
        zoom_percent: 125,
    };
    done(&mut link, Ask::Position(page, url.clone(), at)).await;
    done(&mut link, Ask::App(AppAction::Mute(app.id, true))).await;
    assert!(link.current().canvas.cards.is_empty());
    assert!(link.current().canvas.groups.is_empty());
    assert_eq!(link.current().canvas.front(), Some(view));
    assert!(!link.current().canvas.bindings.cards.contains_key(&view));
    assert!(matches!(
        link.ask(Ask::Place(vec![(
            view,
            Bounds {
                x: 0,
                y: 0,
                width: 1,
                height: 1
            }
        )]))
        .settled
        .await
        .unwrap(),
        Outcome::Refused(Refusal::Scope)
    ));
    done(&mut link, Ask::Today(original.space)).await;
    assert_eq!(link.current().canvas.scope, original);
    assert_eq!(link.current().canvas.front(), Some(card));
    assert_eq!(link.current().places.sidebar_scroll, 73);
    assert!(writer.finish().await);
    drop(link);
    assert!(profile.close().await);
    let (profile, mut link, writer) = reopen(&temp).await;
    done(&mut link, Ask::Today(studio.space)).await;
    let v = &link.current().canvas;
    assert_eq!(v.scope, project);
    assert_eq!(v.front(), Some(view));
    assert!(v.workspace.name.is_empty());
    assert!(v.app(view).unwrap().muted);
    assert_eq!(v.positions[&view], (page, at));
    assert_eq!(v.addresses[&view], url);
    let child = done(
        &mut link,
        Ask::Edit(Intent::Open {
            origin: Origin::Card(view),
            content: Open::Page {
                url: "https://other.example/".into(),
                title: "Child".into(),
            },
        }),
    )
    .await
    .card
    .unwrap();
    assert_eq!(link.current().canvas.outline.as_ref(), [child]);
    done(&mut link, Ask::Remove(vec![view])).await;
    assert!(!link.current().canvas.bindings.pages.contains(&view));
    assert!(link.current().places.apps.iter().any(|a| a.id == app.id));
    assert!(writer.finish().await);
    assert!(profile.close().await);
}

#[tokio::test]
async fn app_and_workspace_edits_are_separate_and_each_conversion_undoes_in_one_step() {
    let (_temp, profile, mut link, writer) = open().await;
    let card = done(&mut link, page()).await.card.unwrap();
    let old = link.current().canvas.card(card).unwrap().clone();
    let workspace = link.current().canvas.workspace.id;
    let made = done(&mut link, Ask::App(AppAction::Make(card))).await;
    assert_eq!(made.card, link.current().canvas.front());
    assert!(link.current().canvas.groups.is_empty());
    let app = link.current().canvas.front_app.unwrap();
    assert!(link.current().canvas.outline.is_empty());
    assert!(link.current().canvas.cards.is_empty());
    let original = link.current().places.apps.clone();
    assert_ne!(original[0].id, app);
    done(&mut link, Ask::App(AppAction::Reorder(app, 0))).await;
    assert_eq!(link.current().places.apps[0].id, app);
    let kept = done(&mut link, Ask::App(AppAction::Keep(app, workspace, None)))
        .await
        .card
        .unwrap();
    assert_ne!(kept, card);
    assert_eq!(link.current().canvas.outline.as_ref(), [kept]);
    done(&mut link, Ask::Undo).await;
    assert!(link.current().canvas.cards.is_empty());
    done(&mut link, Ask::Undo).await;
    assert_eq!(link.current().places.apps, original);
    done(&mut link, Ask::Undo).await;
    assert!(!link.current().places.apps.iter().any(|a| a.id == app));
    let restored = link.current().canvas.card(card).unwrap();
    assert_eq!(
        (restored.group, restored.bounds, &restored.kind),
        (old.group, old.bounds, &old.kind)
    );
    assert!(writer.finish().await);
    assert!(profile.close().await);
}

#[tokio::test]
async fn non_adjacent_rows_drop_in_order_and_undo_as_one() {
    let (_temp, profile, mut link, writer) = open().await;
    let (a, _) = note(&mut link, "Map").await;
    let (b, _) = note(&mut link, "Trail").await;
    let (c, _) = note(&mut link, "Route").await;
    let (d, _) = note(&mut link, "Stops").await;
    done(&mut link, Ask::ReorderRows(vec![a, c], Some(d))).await;
    assert_eq!(link.current().canvas.outline.as_ref(), [b, d, a, c]);
    done(&mut link, Ask::Undo).await;
    assert_eq!(link.current().canvas.outline.as_ref(), [a, b, c, d]);
    assert!(writer.finish().await);
    assert!(profile.close().await);
}

#[tokio::test]
async fn pages_taken_in_live_on_and_one_undo_takes_them_back() {
    let (_temp, profile, mut link, writer) = open().await;
    let today = link.current().canvas.workspace.id;
    let page = Ask::Edit(Intent::Open {
        content: Open::Page {
            url: "https://example.org/map".into(),
            title: "Map".into(),
        },
        origin: Origin::Field,
    });
    let id = done(&mut link, page).await.card.unwrap();
    done(&mut link, Ask::Edit(Intent::CreateWorkspace(String::new()))).await;
    let here = link.current().canvas.scope;
    let take = || Ask::TakeIn(vec![(today, id)], "Trip".into());
    done(&mut link, take()).await;
    assert!(link.current().canvas.bindings.pages.contains(&id));
    assert_eq!(link.current().canvas.workspace.name, "Trip");
    done(&mut link, Ask::Undo).await;
    let now = link.current();
    assert!(now.canvas.cards.is_empty() && now.canvas.workspace.name.is_empty());
    let back = Scope {
        workspace: Some(today),
        ..here
    };
    assert_eq!(now.canvas.moved.get(&id), Some(&back));
    done(&mut link, Ask::NewSpace("Other".into())).await;
    let refused = link.ask(take()).settled.await.unwrap();
    assert!(matches!(refused, Outcome::Refused(Refusal::Scope)));
    assert!(writer.finish().await);
    assert!(profile.close().await);
}

#[tokio::test]
async fn moving_a_row_to_another_space_and_undoing_preserves_the_original_order() {
    let (_temp, profile, mut link, writer) = open().await;
    let other = link.current().places.space;
    let destination = link.current().canvas.scope.workspace.unwrap();
    done(&mut link, Ask::NewSpace("Sketches".into())).await;
    let (a, _) = note(&mut link, "Map").await;
    let (b, _) = note(&mut link, "Trail").await;
    let (c, _) = note(&mut link, "Route").await;
    done(
        &mut link,
        Ask::ReorderRow {
            card: c,
            after: Some(a),
        },
    )
    .await;
    assert_eq!(link.current().canvas.outline.as_ref(), [a, c, b]);
    let scope = link.current().canvas.scope;
    let shown = link.sidebar_rows(other).await.unwrap();
    assert!(shown.drop_into(vec![c], scope.workspace.unwrap()).is_none());
    done(&mut link, shown.drop_into(vec![c], destination).unwrap()).await;
    assert_eq!(link.current().canvas.scope, scope);
    assert_eq!(link.current().canvas.outline.as_ref(), [a, b]);
    done(&mut link, Ask::Undo).await;
    assert_eq!(link.current().canvas.outline.as_ref(), [a, c, b]);
    done(
        &mut link,
        Ask::Edit(Intent::Move {
            cards: vec![c],
            to: Destination::New {
                space: other,
                name: String::new(),
            },
        }),
    )
    .await;
    assert_eq!(link.current().canvas.scope, scope);
    assert_eq!(link.current().canvas.outline.as_ref(), [a, b]);
    done(&mut link, Ask::Undo).await;
    assert_eq!(link.current().canvas.outline.as_ref(), [a, c, b]);
    done(&mut link, Ask::Undo).await;
    assert_eq!(link.current().canvas.outline.as_ref(), [a, b, c]);
    assert!(writer.finish().await);
    assert!(profile.close().await);
}

#[tokio::test]
async fn app_home_reuses_the_view_and_undoing_workspace_order_preserves_the_front() {
    let (_temp, profile, mut link, writer) = open().await;
    let app = link.current().places.apps[0].clone();
    let view = done(&mut link, Ask::App(AppAction::Show(app.id)))
        .await
        .card
        .unwrap();
    done(
        &mut link,
        Ask::Edit(Intent::PageChanged {
            card: view,
            url: "https://example.org/article".into(),
            title: "Article".into(),
        }),
    )
    .await;
    assert_ne!(link.current().canvas.app(view).unwrap().saved.url, app.url);
    done(&mut link, Ask::App(AppAction::Close(app.id))).await;
    assert_eq!(
        done(&mut link, Ask::App(AppAction::Home(app.id)))
            .await
            .card,
        Some(view)
    );
    assert_eq!(link.current().canvas.app(view).unwrap().saved.url, app.url);
    assert!(link.current().canvas.cards.is_empty());
    for name in ["Walk", "Climb"] {
        done(&mut link, Ask::Edit(Intent::CreateWorkspace(name.into()))).await;
    }
    let before = link
        .current()
        .places
        .active
        .iter()
        .map(|w| w.id)
        .collect::<Vec<_>>();
    let scope = link.current().canvas.scope;
    let workspace = *before.last().unwrap();
    done(&mut link, Ask::Reorder { workspace, to: 1 }).await;
    assert_eq!(link.current().places.active[1].id, workspace);
    done(&mut link, Ask::Undo).await;
    assert_eq!(link.current().canvas.scope, scope);
    assert_eq!(
        link.current()
            .places
            .active
            .iter()
            .map(|w| w.id)
            .collect::<Vec<_>>(),
        before
    );
    assert!(writer.finish().await);
    assert!(profile.close().await);
}

#[tokio::test]
async fn leaving_a_blank_hides_it_and_a_first_title_is_only_a_hint() {
    let (_temp, profile, mut link, writer) = open().await;
    let day = link.current().canvas.workspace.id;
    let new = || Ask::Edit(Intent::CreateWorkspace(String::new()));
    let first = done(&mut link, new()).await.workspace.unwrap();
    assert_eq!(done(&mut link, new()).await.workspace, Some(first));
    done(&mut link, Ask::Enter(day)).await;
    assert!(!link.current().places.active.iter().any(|w| w.id == first));
    assert_eq!(done(&mut link, new()).await.workspace, Some(first));
    let id = done(
        &mut link,
        Ask::Edit(Intent::Open {
            content: Open::Page {
                url: "https://example.org/".into(),
                title: String::new(),
            },
            origin: Origin::Field,
        }),
    )
    .await
    .card
    .unwrap();
    assert_eq!(
        link.current().canvas.workspace.hint.as_deref(),
        Some("Page")
    );
    done(
        &mut link,
        Ask::Edit(Intent::PageChanged {
            card: id,
            url: "https://example.org/".into(),
            title: "Trail guide".into(),
        }),
    )
    .await;
    let verify = |link: &Window| {
        let w = link
            .current()
            .places
            .active
            .iter()
            .find(|w| w.id == first)
            .unwrap();
        assert!(w.name.is_empty());
        assert_eq!(w.hint.as_deref(), Some("Trail guide"));
    };
    verify(&link);
    assert_ne!(done(&mut link, new()).await.workspace, Some(first));
    verify(&link);
    assert!(writer.finish().await);
    drop(link);
    assert!(profile.close().await);
}

#[tokio::test]
async fn returning_a_live_task_card_leaves_the_task_and_its_state() {
    let (_temp, profile, mut link, writer) = open().await;
    let task = written(Owner::Person);
    let id = task.id;
    let rev = link.current().revision;
    let added = done(
        &mut link,
        Ask::Planner(rev, PlannerEdit::Add(vec![task], None)),
    )
    .await;
    let pinned = done(
        &mut link,
        Ask::Planner(
            added.revision,
            PlannerEdit::Pin(
                id,
                Bounds {
                    x: 20,
                    y: 10,
                    width: 296,
                    height: 76,
                },
            ),
        ),
    )
    .await;
    let card = link
        .current()
        .canvas
        .cards
        .iter()
        .find(|c| c.kind == CardKind::Task(id))
        .unwrap()
        .id;
    done(&mut link, Ask::Visible(vec![card])).await;
    assert_eq!(link.current().canvas.pins[&card].state, TaskState::Ready);
    done(
        &mut link,
        Ask::Planner(
            pinned.revision,
            PlannerEdit::Change(vec![id], TaskChange::Complete),
        ),
    )
    .await;
    assert_eq!(link.current().canvas.pins[&card].state, TaskState::Done);
    done(&mut link, Ask::Remove(vec![card])).await;
    assert!(!link.current().canvas.pins.contains_key(&card));
    let rev = link.current().revision;
    done(
        &mut link,
        Ask::Planner(
            rev,
            PlannerEdit::Calendar(Bounds {
                x: 0,
                y: 0,
                width: 300,
                height: 220,
            }),
        ),
    )
    .await;
    assert!(link
        .current()
        .canvas
        .cards
        .iter()
        .any(|c| c.kind == CardKind::Calendar));
    assert!(
        matches!(link.read(Query::TaskDetail(id)).await.unwrap(),View::Task(t) if t.state==TaskState::Done)
    );
    assert!(writer.finish().await);
    assert!(profile.close().await);
}

#[tokio::test]
async fn stale_library_edit_cannot_erase_a_canvas_change() {
    use zephium_core::notes::{NoteCall as Call, NoteResponse as Reply};
    use zephium_product::Book;
    let (temp, profile, mut link, writer) = open().await;
    let (card, n) = note(&mut link, "# Café\n\n- [ ] Print").await;
    let id = n.to_string();
    let Reply::Record { record } = link
        .book(Book::Call(Call::Get { id: id.clone() }))
        .await
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(record.markdown, "# Café\n\n- [ ] Print");
    done(&mut link, change(n, "a canvas edit")).await;
    let write = |base_revision| {
        Book::Call(Call::Write {
            request_id: ResourceId::generate().to_string(),
            id: id.clone(),
            base_revision,
            markdown: "the merged note".into(),
            settle: true,
        })
    };
    let Reply::Conflict { current } = link.book(write(record.summary.revision)).await.unwrap()
    else {
        panic!()
    };
    assert_eq!(current.markdown, "a canvas edit");
    assert!(matches!(
        link.book(write(current.summary.revision)).await.unwrap(),
        Reply::Applied { .. }
    ));
    assert_eq!(text(&link, card).await.as_ref(), "the merged note");
    assert!(writer.finish().await);
    drop(link);
    assert!(profile.close().await);
    let (profile, link, writer) = reopen(&temp).await;
    assert_eq!(text(&link, card).await.as_ref(), "the merged note");
    assert!(writer.finish().await);
    assert!(profile.close().await);
}

#[tokio::test]
async fn closing_the_library_after_typing_keeps_the_queued_draft_and_its_placement() {
    use zephium_core::notes::{NoteCall as Call, NoteResponse as Reply};
    use zephium_product::Book;
    let (temp, profile, link, writer) = open().await;
    let Reply::Applied { summary, .. } = link
        .book(Book::Call(Call::Create {
            request_id: ResourceId::generate().to_string(),
            markdown: String::new(),
        }))
        .await
        .unwrap()
    else {
        panic!()
    };
    let id = ResourceId::parse(&summary.id).unwrap();
    let document = format!("# 紙\n\n{}", "Blanc de Chine\n".repeat(9997));
    let draft = document.clone();
    // Closing a panel drops its UI continuation, not a save already given to the writer.
    drop(link.book(Book::Draft(Box::new(move || Call::Write {
        request_id: ResourceId::generate().to_string(),
        id: summary.id,
        base_revision: summary.revision,
        markdown: draft,
        settle: true,
    }))));
    let Reply::Applied { summary, .. } = link
        .book(Book::File(id.to_string(), "Atelier".into()))
        .await
        .unwrap()
    else {
        panic!()
    };
    assert!(summary.path.starts_with("Atelier/"));
    let path = temp
        .path()
        .join("notes")
        .join(profile.id().to_string())
        .join("Notes")
        .join(&summary.path);
    assert_eq!(std::fs::read_to_string(path).unwrap(), document);
    let Reply::Record { record } = link.book(Book::Place(id)).await.unwrap() else {
        panic!()
    };
    assert_eq!(record.markdown, document);
    assert!(writer.finish().await);
    drop(link);
    assert!(profile.close().await);
    let (profile, mut link, writer) = reopen(&temp).await;
    let card = link
        .current()
        .canvas
        .cards
        .iter()
        .find(|c| c.kind == CardKind::Note(id))
        .unwrap();
    let card = card.id;
    assert_eq!(text(&link, card).await.as_ref(), document);
    let revised = format!("{document}Final");
    done(&mut link, change(id, &revised)).await;
    assert_eq!(text(&link, card).await.as_ref(), revised);
    assert!(writer.finish().await);
    assert!(profile.close().await);
}

#[tokio::test]
async fn individual_reopen_preserves_the_rest_of_a_bulk_close_and_rejects_replay() {
    let (_temp, _profile, mut link, writer) = open().await;
    let a = done(&mut link, page()).await.card.unwrap();
    let b = done(&mut link, Ask::Background("https://example.org/b".into()))
        .await
        .card
        .unwrap();
    let before = link.current().canvas.card(a).unwrap().bounds;
    let rev = done(&mut link, Ask::Remove(vec![a, b])).await.revision;
    assert_eq!(link.current().canvas.closed.len(), 2);
    done(&mut link, Ask::Reopen(a, rev)).await;
    assert_eq!(link.current().canvas.card(a).unwrap().bounds, before);
    assert!(matches!(
        link.ask(Ask::Reopen(a, rev)).settled.await.unwrap(),
        Outcome::Refused(_)
    ));
    done(&mut link, Ask::Undo).await;
    assert!(link.current().canvas.card(b).is_some());
    assert!(link.current().canvas.closed.is_empty());
    assert!(writer.finish().await);
}

#[tokio::test]
async fn clearing_history_also_forgets_the_pages_closed_in_that_time() {
    use crate::history::HistoryAsk;
    let (dir, temp) = ProfileDirectory::throwaway().unwrap();
    drop(dir);
    let dir = ProfileDirectory::open(temp.path().to_owned()).unwrap();
    let profile = Profile::prepare(dir).await.unwrap();
    let (mut link, writer) = Window::connect(&profile).await.unwrap();
    let page = done(&mut link, page()).await.card.unwrap();
    done(&mut link, Ask::Remove(vec![page])).await;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let visit = zephium_core::ports::store::ImportedVisit {
        url: "https://example.org/".into(),
        title: String::new(),
        visited_at: now,
    };
    let store = profile.fixture_store();
    zephium_core::ports::store::Store::import_history(&*store, profile.id(), vec![visit]);
    let settles = async |link: &mut Window, count: usize| {
        for _ in 0..200 {
            link.advance();
            if link.current().canvas.closed.len() == count {
                return true;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        false
    };
    let ask = async |ask| profile.history.ask(ask).unwrap().await.unwrap().unwrap();
    // It was closed later than that.
    let (start, end) = (now - 7200, now - 3600);
    ask(HistoryAsk::Range { start, end }).await;
    link.advance();
    assert_eq!(link.current().canvas.closed.len(), 1);
    // Its picture goes with the visit.
    let picture = || Some(image::RgbaImage::from_pixel(960, 700, [9; 4].into()));
    let url = || "https://example.org/".to_owned();
    assert!(link.keep_page_picture(url(), picture).await);
    let (start, end) = (now - 60, now + 60);
    ask(HistoryAsk::Range { start, end }).await;
    assert!(link.page_picture(url(), PAGE_WIDE).await.is_none());
    assert!(settles(&mut link, 0).await);
    ask(HistoryAsk::Restore).await;
    assert!(settles(&mut link, 1).await);
    assert!(link.keep_page_picture(url(), picture).await);
    ask(HistoryAsk::Clear).await;
    assert!(link.page_picture(url(), PAGE_WIDE).await.is_none());
    assert!(settles(&mut link, 0).await);
    assert!(writer.finish().await);
}

#[tokio::test]
async fn a_session_thrown_away_keeps_its_visits_and_a_private_window_none() {
    use crate::history::{Find, Found, HistoryAsk, HistoryPage};
    let (_temp, regular, mut ordinary, w) = open().await;
    let (dir, _private) = ProfileDirectory::throwaway().unwrap();
    let private = regular.private(dir).await.unwrap();
    let (mut link, writer) = Window::connect(&private).await.unwrap();
    let find = async |profile: &Profile, words: &str| -> std::sync::Arc<HistoryPage> {
        let find = Find {
            words: words.into(),
            ..Default::default()
        };
        let asked = profile.history.ask(HistoryAsk::Find(find)).unwrap();
        asked.await.unwrap().unwrap();
        profile.history.feed().borrow().value.clone()
    };
    let words = "Harbour ferry timetable";
    for (profile, link) in [(&regular, &mut ordinary), (&private, &mut link)] {
        let card = done(link, page()).await.card.unwrap();
        let scope = link.current().canvas.scope;
        let url = "https://example.org/ferry";
        let history = &profile.history;
        let visit = history.record(scope, card, url.into(), Found::Otherwise);
        let visit = visit.unwrap();
        let named = history.title(visit.clone(), "Ferries".into()).unwrap();
        let read = history.words(visit, url.into(), words.into()).unwrap();
        let kept = !profile.private;
        assert_eq!(named.await.unwrap().is_ok(), kept);
        assert_eq!(read.await.unwrap().is_ok(), kept);
        assert_eq!(find(profile, "").await.visits.len(), usize::from(kept));
        assert_eq!(
            find(profile, "timetable").await.visits.len(),
            usize::from(kept)
        );
    }
    let store = private.fixture_store();
    let row = |id| {
        let span = zephium_store::VisitSpan {
            query: String::new(),
            start: i64::MIN,
            end: i64::MAX,
            before: None,
            limit: 10,
        };
        store.visits_by_time(id, span).map(|v| v.len())
    };
    assert_eq!(row(private.id()).unwrap(), 0);
    // It doesn’t even know the other one.
    assert!(row(regular.id()).is_err());
    assert_eq!(find(&regular, "").await.visits.len(), 1);
    for ask in [
        HistoryAsk::Days(vec![1, 2]),
        HistoryAsk::More,
        HistoryAsk::Close,
    ] {
        assert!(private.history.ask(ask).unwrap().await.unwrap().is_ok());
    }
    assert!(writer.finish().await && private.close().await);
    assert!(w.finish().await && regular.close().await);
}

#[tokio::test]
async fn a_picture_is_kept_of_a_page_somebody_has_and_goes_with_it() {
    use crate::bookmarks::BookmarkAsk;
    let (_temp, profile, mut link, writer) = open().await;
    let url = || "https://example.org/".to_owned();
    let picture = || Some(image::RgbaImage::from_pixel(960, 700, [9; 4].into()));
    assert!(!link.keep_page_picture(url(), picture).await);
    let ask = async |ask| profile.bookmarks.ask(ask).unwrap().await.unwrap().unwrap();
    let add = |parent| BookmarkAsk::Add {
        parent,
        title: String::new(),
        url: url(),
    };
    ask(add(None)).await;
    let row = profile.bookmarks.latest().value.rows[0].id;
    assert!(link.keep_page_picture(url(), picture).await);
    // Not taken again on every visit.
    assert!(!link.keep_page_picture(url(), || panic!()).await);
    link.forget_pictures(vec![url()]).await;
    let kept = link.page_picture(url(), PAGE_WIDE).await.unwrap();
    // As large as it was seen, and no larger than somebody asks for.
    assert_eq!(kept.dimensions(), (960, 700));
    let small = link.page_picture(url(), 480).await.unwrap();
    assert_eq!(small.dimensions(), (480, 350));
    ask(BookmarkAsk::Remove(row)).await;
    assert_eq!(*profile.bookmarks.latest().value.gone, [url()]);
    link.forget_pictures(vec![url()]).await;
    assert!(link.page_picture(url(), PAGE_WIDE).await.is_none());

    let card = done(&mut link, page()).await.card.unwrap();
    let item = link.current().canvas.positions[&card].0;
    assert!(link.keep_page_picture(url(), picture).await);
    // Closed, it can still be brought back, and has its picture then.
    done(&mut link, Ask::Remove(vec![card])).await;
    link.forget_pictures(vec![url()]).await;
    assert!(link.page_picture(url(), PAGE_WIDE).await.is_some());
    done(&mut link, Ask::Undo).await;
    // It goes with the data of its site and with the history.
    link.forget_site_pictures("example.org".into()).await;
    assert!(link.page_picture(url(), PAGE_WIDE).await.is_none());
    let at = PagePosition {
        scroll: 721,
        zoom_percent: 100,
    };
    done(&mut link, Ask::Position(item, url(), at)).await;
    assert_eq!(link.position_of(url()).await, Some(at));
    assert!(writer.finish().await);
}

/// Waits on a thread that knows no runtime, as the ones behind a window do.
async fn outside<T: Send + 'static>(asked: impl Future<Output = T> + Send + 'static) -> T {
    struct Wakes(std::thread::Thread);
    impl std::task::Wake for Wakes {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let (done, waits) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || {
        assert!(tokio::runtime::Handle::try_current().is_err());
        let wakes = Arc::new(Wakes(std::thread::current())).into();
        let mut asked = std::pin::pin!(asked);
        let mut cx = std::task::Context::from_waker(&wakes);
        let told = loop {
            match asked.as_mut().poll(&mut cx) {
                std::task::Poll::Ready(told) => break told,
                std::task::Poll::Pending => std::thread::park(),
            }
        };
        let _ = done.send(told);
    });
    waits.await.expect("it ended on that thread")
}

#[tokio::test]
async fn what_a_window_is_asked_may_be_waited_for_from_anywhere() {
    use crate::bookmarks::BookmarkAsk;
    let (_temp, profile, mut link, writer) = open().await;
    let url = || "https://example.org/".to_owned();
    let picture = || image::RgbaImage::from_pixel(960, 700, [9; 4].into());
    let card = done(&mut link, page()).await.card.unwrap();
    let found = move || vec![("One".to_owned(), Some(url()), picture())];
    assert!(outside(link.keep_found(card, found)).await);
    assert_eq!(outside(link.found_pictures(card)).await.len(), 1);

    // A bookmark that is removed, of a page that stands nowhere else.
    let other = || "https://example.net/".to_owned();
    let add = BookmarkAsk::Add {
        parent: None,
        title: String::new(),
        url: other(),
    };
    let ask = async |ask| profile.bookmarks.ask(ask).unwrap().await.unwrap().unwrap();
    ask(add).await;
    let row = profile.bookmarks.latest().value.rows[0].id;
    assert!(outside(link.keep_page_picture(other(), move || Some(picture()))).await);
    assert!(outside(link.page_picture(other(), PAGE_WIDE))
        .await
        .is_some());
    ask(BookmarkAsk::Remove(row)).await;
    outside(link.forget_pictures(vec![other()])).await;
    assert!(outside(link.page_picture(other(), PAGE_WIDE))
        .await
        .is_none());
    assert!(outside(link.unchecked_pages(i64::MAX, 5)).await.is_empty());
    assert!(writer.finish().await);
}

#[tokio::test]
async fn a_removed_space_restores_its_order_and_workspaces_once() {
    let (_temp, _profile, mut link, writer) = open().await;
    let original = link.current().places.space;
    done(&mut link, Ask::NewSpace("Travel".into())).await;
    let id = link.current().places.space;
    done(&mut link, Ask::OrderSpace(id, 0)).await;
    assert_eq!(link.current().places.spaces[0].id, id);
    let card = done(&mut link, page()).await.card.unwrap();
    done(&mut link, Ask::Today(original)).await;
    let rev = done(&mut link, Ask::RemoveSpace(id)).await.revision;
    assert!(link.current().places.spaces.iter().all(|s| s.id != id));
    done(&mut link, Ask::RestoreSpace(id, rev)).await;
    assert!(matches!(
        link.ask(Ask::RestoreSpace(id, rev)).settled.await.unwrap(),
        Outcome::Refused(_)
    ));
    done(&mut link, Ask::Today(id)).await;
    assert_eq!(link.current().places.spaces[0].id, id);
    assert!(link.current().canvas.card(card).is_some());
    assert!(writer.finish().await);
}

#[tokio::test]
async fn failed_rescue_returns_the_exact_edit_before_teardown() {
    let (temp, profile, mut first, writer) = open().await;
    let (_, id) = note(&mut first, "original").await;
    let scope = first.current().canvas.scope;
    let (mut second, other) = Window::restore(&profile, None, Some(scope), None)
        .await
        .unwrap();
    let saved = done(&mut second, change(id, "second")).await;
    first
        .feeds()
        .canvas
        .clone()
        .wait_for(|v| v.revision >= saved.revision)
        .await
        .unwrap();
    let stale = first.ask(change(id, "first"));
    assert!(matches!(
        stale.settled.await,
        Ok(Outcome::Refused(Refusal::Stale))
    ));
    let notes = temp
        .path()
        .join("notes")
        .join(profile.id().to_string())
        .join("Notes");
    // Make the already indexed notebook unwritable without changing permissions.
    let moved = notes.with_file_name("original");
    std::fs::rename(&notes, &moved).unwrap();
    std::fs::write(&notes, b"blocked").unwrap();
    let result = writer.save_before_close().await;
    assert!(!result.clean);
    assert_eq!(result.unsaved.len(), 1);
    assert_eq!(result.unsaved[0].to_string(), "first");
    std::fs::remove_file(&notes).unwrap();
    std::fs::rename(moved, notes).unwrap();
    assert!(!writer.finish().await);
    assert!(other.finish().await && profile.close().await);
}

#[tokio::test]
async fn a_stale_canvas_cannot_replace_a_second_windows_note() {
    let (temp, profile, mut first, writer) = open().await;
    let (card, id) = note(&mut first, "original").await;
    let scope = first.current().canvas.scope;
    let (mut second, other) = Window::restore(&profile, None, Some(scope), None)
        .await
        .unwrap();
    let saved = done(&mut second, change(id, "second")).await;
    first
        .feeds()
        .canvas
        .clone()
        .wait_for(|v| v.revision >= saved.revision)
        .await
        .unwrap();
    let stale = first.ask(change(id, "first"));
    assert!(matches!(
        stale.settled.await,
        Ok(Outcome::Refused(Refusal::Stale))
    ));
    let saved = writer.save_before_close().await;
    assert!(!saved.clean && saved.unsaved.is_empty());
    let notes = temp
        .path()
        .join("notes")
        .join(profile.id().to_string())
        .join("Notes");
    assert!(std::fs::read_dir(notes)
        .unwrap()
        .flatten()
        .any(|entry| { std::fs::read_to_string(entry.path()).is_ok_and(|s| s == "first") }));
    assert!(!writer.finish().await);
    assert!(other.finish().await && profile.close().await);
    let (profile, link, writer) = reopen(&temp).await;
    assert_eq!(text(&link, card).await.as_ref(), "second");
    assert!(writer.finish().await && profile.close().await);
}

#[tokio::test]
async fn acknowledged_edits_survive_process_exit_without_a_drain() {
    use zephium_core::preferences::{Preference, PreferenceValue};
    const CHILD: &str = "ZEPHIUM_TEST_ABRUPT_EXIT";
    if std::env::var_os(CHILD).is_some() {
        let (dir, _keep) =
            ProfileDirectory::throwaway_in(&std::env::current_dir().unwrap()).unwrap();
        let profile = Profile::prepare(dir).await.unwrap();
        let (_marker, _) = profile.begin_session().await.unwrap();
        let (mut link, _writer) = Window::connect(&profile).await.unwrap();
        let (card, id) = note(&mut link, "before").await;
        let task = written(Owner::Person);
        let task_id = task.id;
        done(&mut link, Ask::Edit(Intent::SaveTask(Box::new(task)))).await;
        let tab = done(&mut link, page()).await.card.unwrap();
        done(
            &mut link,
            Ask::Set(SettingChange::Set(
                Preference::Zoom,
                PreferenceValue::Number(150),
            )),
        )
        .await;
        std::fs::write(
            _keep.path().join("ids"),
            serde_json::to_vec(&(card, task_id, tab)).unwrap(),
        )
        .unwrap();
        done(&mut link, change(id, "after")).await;
        // No destructors, checkpoints, session cleanup or writer shutdown.
        std::process::exit(73);
    }
    let base = tempfile::tempdir().unwrap();
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "contract::tests::acknowledged_edits_survive_process_exit_without_a_drain",
        ])
        .env(CHILD, "1")
        .current_dir(base.path())
        .spawn()
        .unwrap();
    let start = std::time::Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert_eq!(status.code(), Some(73));
            break;
        }
        if start.elapsed() > Duration::from_secs(30) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("fixture did not exit");
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let root = std::fs::read_dir(base.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let (card, task, tab): (CardId, ResourceId, CardId) =
        serde_json::from_slice(&std::fs::read(root.join("ids")).unwrap()).unwrap();
    let mut dir = ProfileDirectory::open(root).unwrap();
    dir.temporary = true;
    let profile = Profile::prepare(dir).await.unwrap();
    let (marker, interrupted) = profile.begin_session().await.unwrap();
    assert!(interrupted);
    let (link, writer) = Window::connect(&profile).await.unwrap();
    assert_eq!(&*text(&link, card).await, "after");
    assert_eq!(link.current().settings.value.zoom(), 150);
    assert_eq!(
        link.current().canvas.addresses[&tab],
        "https://example.org/"
    );
    assert!(
        matches!(link.read(Query::TaskDetail(task)).await.unwrap(),View::Task(row) if row.title == "Water the plants")
    );
    assert!(writer.finish().await && profile.close().await && marker.finish().await);
}

#[tokio::test]
async fn documents_reopen_large_pages_in_one_profile_and_failed_relink_preserves_source() {
    use std::io::Write;
    let (temp, profile, mut link, writer) = open().await;
    let path = temp.path().join("Manual.pdf");
    let mut file = std::fs::File::create(&path).unwrap();
    file.write_all(b"%PDF-1.7\n").unwrap();
    file.set_len(300 * 1024 * 1024).unwrap();
    use std::io::Seek;
    file.seek(std::io::SeekFrom::End(-5)).unwrap();
    file.write_all(b"%%EOF").unwrap();
    drop(file);
    let id = done(&mut link, Ask::External(launch::Target::File(path.clone())))
        .await
        .card
        .unwrap();
    let canvas = &link.current().canvas;
    assert!(canvas.bindings.anonymous.contains(&id));
    assert_eq!(canvas.card(id).unwrap().title, "Manual.pdf");
    let page = canvas.positions[&id].0;
    link.positions().save(
        page,
        "about:blank".into(),
        zephium_core::product::PagePosition {
            scroll: 0,
            zoom_percent: 150,
        },
    );
    assert!(!matches!(
        link.ask(Ask::Edit(Intent::PageChanged {
            card: id,
            url: "https://example.org/".into(),
            title: "Site".into()
        }))
        .settled
        .await
        .unwrap(),
        Outcome::Done(_)
    ));
    // A web link clicked in the document opens beside it.
    let opened = link
        .ask(Ask::Edit(Intent::Open {
            content: Open::Page {
                url: "https://example.org/terms".into(),
                title: String::new(),
            },
            origin: Origin::Card(id),
        }))
        .open_in_front(true)
        .settled
        .await
        .unwrap();
    assert!(
        matches!(&opened, Outcome::Done(done) if done.card.is_some()),
        "{opened:?}"
    );
    link.advance();
    let local = link
        .ask(Ask::Edit(Intent::Open {
            content: Open::Page {
                url: "file:///etc/hosts".into(),
                title: String::new(),
            },
            origin: Origin::Card(id),
        }))
        .settled
        .await
        .unwrap();
    assert!(!matches!(local, Outcome::Done(_)));
    link.advance();
    let bad = temp.path().join("bad.pdf");
    std::fs::write(&bad, b"").unwrap();
    assert!(!matches!(
        link.ask(Ask::Document(bad, (0, 0), Some(id)))
            .settled
            .await
            .unwrap(),
        Outcome::Done(_)
    ));
    assert!(writer.finish().await);
    drop(link);
    assert!(profile.close().await);
    let (profile, link, writer) = reopen(&temp).await;
    let canvas = &link.current().canvas;
    assert_eq!(canvas.addresses[&id], "about:blank");
    assert_eq!(canvas.positions[&id].1.zoom_percent, 150);
    let source = canvas.documents[&id].clone();
    // The long form of it, also where the temporary folder has a short name.
    let real = path.canonicalize().unwrap();
    let real = real.to_str().unwrap().trim_start_matches(r"\\?\");
    assert_eq!(source.path.to_str(), Some(real));
    assert!(!format!("{source:?}").contains("Manual"));
    assert_eq!(
        crate::documents::resolve(source).unwrap().len,
        300 * 1024 * 1024
    );
    assert!(writer.finish().await);
    drop(link);
    assert!(profile.close().await);
    let (_temp, other, link, writer) = open().await;
    assert!(link.current().canvas.documents.is_empty());
    assert!(writer.finish().await);
    drop(link);
    assert!(other.close().await);
}
