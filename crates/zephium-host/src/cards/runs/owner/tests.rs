use super::*;
use crate::{
    cards::Profile,
    contract::{Ask, Outcome, Window},
    ProfileDirectory,
};
use p::{Intent, TaskState};
use w::Checkpoints;

// Exercise the real run journal and writer without a native engine or account.
struct Offline(Product);
impl Checkpoints for Offline {
    async fn load(&self, k: Key) -> Result<Vec<u8>> {
        self.0.load(k).await
    }
    async fn replace(&self, k: Key, n: u64, b: Vec<u8>) -> Result<()> {
        self.0.replace(k, n, b).await
    }
}
impl w::Host for Offline {
    async fn read(&self, _: Key, _: w::ReadMode, _: Selection) -> Result<w::Reading> {
        panic!()
    }
    async fn perform(&self, _: Key, _: w::Job, _: watch::Receiver<bool>) -> Result<String> {
        panic!()
    }
}
fn service(profile: &Profile) -> w::RunService<Offline> {
    profile.product().runs(Arc::new(Offline(profile.product())))
}
async fn edit(link: &mut Window, ask: Ask) {
    let result = link.ask(ask).settled.await.unwrap();
    assert!(matches!(result, Outcome::Done(_)), "{result:?}");
    link.advance();
}

#[tokio::test]
async fn what_belongs_to_other_work_reaches_only_that() {
    let key = |workspace: u128| Key {
        profile: 1.into(),
        space: 2.into(),
        workspace: workspace.into(),
        run: ResourceId::generate(),
    };
    let (trip, bikes, talk, elsewhere) = (key(3), key(3), key(3), key(4));
    let works = AtWork::default();
    let ear = |at: Key, asked: &str| {
        let (control, heard) = w::Control::channel();
        works.begins(at, asked, control.clone());
        (control, heard)
    };
    let (_one, mut trip_hears) = ear(trip, "a trip in May");
    let (two, _bikes_hear) = ear(bikes, "a folding bike");
    let (_three, _talk_hears) = ear(talk, "rather in June");
    let (_four, _other_hears) = ear(elsewhere, "private");
    let asked = |all: Vec<(ResourceId, String)>| all.into_iter().map(|(_, a)| a);
    let beside: Vec<_> = asked(works.beside(talk)).collect();
    assert_eq!(beside, ["a trip in May", "a folding bike"]);

    works.tell(talk, trip.run, "rather in June".into()).unwrap();
    assert!(matches!(
        trip_hears.recv().await,
        Some(w::Command::Correct(words)) if words == "rather in June"
    ));
    let to = |run| works.tell(talk, run, "x".into());
    assert_eq!(to(elsewhere.run), Err(Error::Stale));
    assert_eq!(to(talk.run), Err(Error::Stale));

    // One of them stops, and only that one.
    two.stop().unwrap();
    assert_eq!(works.beside(talk).len(), 1);
    works.ended(trip);
    assert_eq!(to(trip.run), Err(Error::Stale));
    assert!(works.beside(talk).is_empty());
}

/// What they say to a talk reaches it, though no list of work has it.
#[tokio::test]
async fn a_talk_hears_stop_and_no_other_workspace_reaches_it() {
    let (dir, _temp) = ProfileDirectory::throwaway().unwrap();
    let profile = Profile::prepare(dir).await.unwrap();
    let _session = profile.begin_session().await.unwrap();
    let (mut link, _writer) = Window::connect(&profile).await.unwrap();
    let request = Request {
        spoken: false,
        does: false,
        picked: None,
        words: "How sharp is it?".into(),
        typed: true,
        selected: vec![],
        beside: false,
        workspace: false,
        workflows: vec![],
        before: vec![],
        aside: true,
        after: None,
    };
    let scope = link.current().canvas.scope;
    let run = service(&profile).start(scope, request).await.unwrap();
    let key = run.key();
    let mut changes = link.changes();
    let there = |frame: &crate::contract::Frame| {
        let canvas = &frame.canvas;
        canvas.talks.contains(&key.run) && !canvas.run_cards.is_empty()
    };
    while !there(&link.advance()) {
        changes.changed().await.unwrap();
    }
    assert!(!link.current().attention.tasks.contains_key(&key.run));
    for ask in [RunAsk::Pause(key), RunAsk::Steer(key, "in June".into())] {
        // It got through the door. No agent is set up to drive this one.
        let outcome = link.ask(Ask::Run(ask)).settled.await;
        assert!(matches!(outcome, Ok(Outcome::Refused(Refusal::Busy))));
    }
    let create = Ask::Edit(Intent::CreateWorkspace("Research".into()));
    edit(&mut link, create).await;
    assert!(matches!(
        link.ask(Ask::Run(RunAsk::Pause(key))).settled.await,
        Ok(Outcome::Refused(Refusal::Scope))
    ));
}

#[tokio::test]
async fn streaming_across_workspaces_and_recovery() {
    let (dir, temp) = ProfileDirectory::throwaway().unwrap();
    let profile = Profile::prepare(dir).await.unwrap();
    let (_marker, interrupted) = profile.begin_session().await.unwrap();
    assert!(!interrupted);
    let (mut link, writer) = Window::connect(&profile).await.unwrap();
    let other = link.current().canvas.workspace.id;
    edit(
        &mut link,
        Ask::Edit(Intent::CreateWorkspace("Research".into())),
    )
    .await;
    let scope = link.current().canvas.scope;
    for _ in 0..500 {
        edit(
            &mut link,
            Ask::Note {
                note: None,
                text: "Research note".into(),
            },
        )
        .await;
    }
    let run = service(&profile)
        .start(
            scope,
            Request {
                spoken: false,
                does: false,
                picked: None,
                words: "Compare my notes".into(),
                typed: false,
                selected: vec![],
                beside: false,
                workspace: false,
                workflows: vec![],
                before: vec![],
                aside: false,
                after: None,
            },
        )
        .await
        .unwrap();
    let key = run.key();
    let mut row = RunView::new(key, "Compare my notes".into());
    row.live = true;
    profile.runs.publish(row.clone());
    let mut changes = link.changes();
    while !link.advance().attention.tasks.contains_key(&key.run) {
        changes.changed().await.unwrap();
    }
    let mut times = Vec::new();
    let mut elapsed = Duration::ZERO;
    for i in 0..=100 {
        if i == 50 {
            let start = Instant::now();
            edit(&mut link, Ask::Enter(other)).await;
            let away = start.elapsed();
            assert!(link.current().runs.entries.is_empty());
            assert!(matches!(
                link.ask(Ask::Run(RunAsk::Stop(key))).settled.await,
                Ok(Outcome::Refused(Refusal::Scope))
            ));
            row.fold(Update::Agent(Event::Plan(vec!["Read notes".into()])));
            profile.runs.publish(row.clone());
            let start = Instant::now();
            edit(&mut link, Ask::Enter(key.workspace)).await;
            eprintln!("Switch away {away:?}, return {:?}", start.elapsed());
        }
        let start = Instant::now();
        let op = profile
            .product()
            .submit(
                scope,
                link.current().revision,
                Intent::SetRun {
                    run: key.run,
                    state: TaskState::Running,
                    result: None,
                },
            )
            .await
            .unwrap();
        row.fold(Update::Agent(Event::Step(Activity::Corrected)));
        profile.runs.publish(row.clone());
        loop {
            changes.changed().await.unwrap();
            let before = Instant::now();
            let frame = link.advance();
            let took = before.elapsed();
            if frame.revision >= op.revision
                && frame
                    .runs
                    .entries
                    .get(&key.run)
                    .is_some_and(|r| r.activity.len() == i + 1)
            {
                assert_eq!(frame.canvas.cards.len(), 500);
                if i >= 50 {
                    assert_eq!(frame.runs.entries[&key.run].plan, ["Read notes"])
                }
                if i != 0 {
                    times.push(took);
                    elapsed += start.elapsed();
                }
                break;
            }
        }
    }
    times.sort();
    eprintln!(
        "500 cards, {:.1} commits/s, advance median {:?}, p95 {:?}",
        100. / elapsed.as_secs_f64(),
        times[49],
        times[94]
    );
    drop(run);
    drop(link);
    assert!(writer.finish().await);
    assert!(profile.close().await);
    let profile = Profile::prepare(ProfileDirectory::temporary(&temp).unwrap())
        .await
        .unwrap();
    let (marker, interrupted) = profile.begin_session().await.unwrap();
    assert!(interrupted);
    let View::Task(task) = profile
        .product()
        .read(scope, Query::Task(key.run))
        .await
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(task.state, TaskState::Waiting);
    assert_eq!(
        service(&profile).resume(key).await.unwrap().status_now(),
        TaskState::Running
    );
    assert!(profile.close().await);
    assert!(marker.finish().await);
}

#[test]
fn waiting_pages_cross_spaces_without_sharing_run_contents_or_profiles() {
    let key = Key {
        profile: 1.into(),
        space: 2.into(),
        workspace: 3.into(),
        run: 4.into(),
    };
    let mut row = RunView::new(key, "Review".into());
    row.live = true;
    row.needs_page = Some(5.into());
    let mut all = RunsView::default();
    all.entries.insert(key.run, Arc::new(row));
    let other = p::Scope {
        space: 6.into(),
        workspace: Some(7.into()),
        ..key.scope()
    };
    let view = all.scoped(other);
    assert!(view.entries.is_empty());
    assert_eq!(view.waiting, vec![(key, 5.into())]);
    assert_eq!(view.active, vec![key]);
    let second = Key {
        run: 9.into(),
        ..key
    };
    let mut next = RunView::new(second, "Second".into());
    next.live = true;
    all.entries.insert(second.run, Arc::new(next));
    assert_eq!(all.scoped(key.scope()).entries.len(), 2);
    assert_eq!(all.scoped(other).active, vec![key, second]);
    Arc::make_mut(all.entries.get_mut(&key.run).unwrap()).live = false;
    assert_eq!(all.scoped(other).active, vec![second]);
    assert!(all.scoped(other).waiting.is_empty());
    Arc::make_mut(all.entries.get_mut(&key.run).unwrap()).live = true;
    assert!(all
        .scoped(p::Scope {
            profile: 8.into(),
            ..other
        })
        .active
        .is_empty());
    assert!(all
        .scoped(p::Scope {
            profile: 8.into(),
            ..other
        })
        .waiting
        .is_empty());
}

#[test]
fn the_page_a_question_is_about_stays_live_until_it_is_answered() {
    let key = Key {
        profile: 1.into(),
        space: 2.into(),
        workspace: 3.into(),
        run: p::ResourceId::generate(),
    };
    let mut row = RunView::new(key, "Compare".into());
    let (first, asked) = (CardId::generate(), CardId::generate());
    row.fold(Update::Show(first));
    row.fold(Update::Agent(Event::Permission(Permission {
        id: p::ResourceId::generate(),
        card: asked,
        effect: Effect::Irreversible,
        target: "https://example.org".into(),
        preview: "Compare body".into(),
        cost: None,
        why: "To see the body alone".into(),
    })));
    row.fold(Update::Show(first));
    assert_eq!(row.show, Some(asked), "no other page takes its place");
    row.fold(Update::Agent(Event::Step(Activity::Approved)));
    row.fold(Update::Show(first));
    assert_eq!(row.show, Some(asked), "the click is still to come");
    assert!(row.acts);
    let used = Activity::Used(asked, Effect::Irreversible);
    row.fold(Update::Agent(Event::Step(used)));
    row.fold(Update::Show(first));
    assert_eq!((row.show, row.acts), (Some(first), false));
    row.fold(Update::NeedsPage(asked, true));
    row.fold(Update::End(Ok(TaskState::Cancelled)));
    assert!(row.waiting.is_empty() && !row.holds() && row.show.is_none());
}

#[test]
fn every_change_but_streamed_words_is_told() {
    let key = |run| Key {
        profile: 1.into(),
        space: 2.into(),
        workspace: 3.into(),
        run,
    };
    let row = RunView::new(key(ResourceId::generate()), String::new());
    let differs = |change: &dyn Fn(&mut RunView)| {
        let mut next = row.clone();
        change(&mut next);
        next.differs_besides_words(&row)
    };
    assert!(!differs(&|_| {}));
    assert!(!differs(&|r| r.streaming = "The body".into()));
    let (id, card) = (ResourceId::generate(), CardId::generate());
    let text = || String::from("x");
    let changes: [&dyn Fn(&mut RunView); 27] = [
        &|r| r.key = key(id),
        &|r| r.words = text(),
        &|r| r.said.push(text()),
        &|r| r.beside = true,
        &|r| r.by = Some(text()),
        &|r| r.client = Some(id),
        &|r| r.state = TaskState::Done,
        &|r| r.live = true,
        &|r| r.rests = true,
        &|r| r.error = Some(Error::Stale),
        &|r| r.plan.push(text()),
        &|r| r.activity.push(Activity::Finished),
        &|r| r.pages.push(text()),
        &|r| {
            r.findings.insert(text(), (card, text(), text()));
        },
        &|r| r.aside = true,
        &|r| {
            r.asks = Some(Asks {
                question: text(),
                answers: vec![text()],
                said: None,
            });
        },
        &|r| {
            r.read.insert(text());
        },
        &|r| {
            r.results.insert(card, vec![(text(), Fate::Read)]);
        },
        &|r| {
            r.serves.insert(card, 1);
        },
        &|r| r.reading = Some(card),
        &|r| r.needs_page = Some(card),
        &|r| r.waiting.push(card),
        &|r| r.show = Some(card),
        &|r| {
            r.permission = Some(Arc::new(DecisionView {
                id,
                card: None,
                effect: Effect::Send,
                target: text(),
                preview: text(),
                cost: None,
                why: text(),
            }))
        },
        &|r| r.acts = true,
        &|r| r.answer = Some(card),
        &|r| r.status = text(),
    ];
    for (i, change) in changes.iter().enumerate() {
        assert!(differs(change), "change {i}");
    }

    let view = |rows: &[&RunView]| RunsView {
        entries: rows
            .iter()
            .map(|r| (r.key.run, Arc::new((*r).clone())))
            .collect(),
        ..Default::default()
    };
    let other = RunView::new(key(id), String::new());
    let mut streamed = row.clone();
    streamed.streaming = "The body".into();
    let before = view(&[&row, &other]);
    assert!(!view(&[&other, &streamed]).differs_besides_words(&before));
    assert!(view(&[&row]).differs_besides_words(&before));
    assert!(before.differs_besides_words(&view(&[&row])));
    let mut waits = before.clone();
    waits.waiting.push((row.key, card));
    assert!(waits.differs_besides_words(&before));
    let mut goes = before.clone();
    goes.active.push(row.key);
    assert!(goes.differs_besides_words(&before));
}
