use super::*;
use crate::{cards::Profile, contract::Window, ProfileDirectory};
use w::Checkpoints;

struct Cameras(Product, AtomicUsize);

impl Checkpoints for Cameras {
    async fn load(&self, key: Key) -> Result<Vec<u8>> {
        self.0.load(key).await
    }
    async fn replace(&self, key: Key, previous: u64, bytes: Vec<u8>) -> Result<()> {
        self.0.replace(key, previous, bytes).await
    }
}

impl w::Host for Cameras {
    fn visible_pages(&self, _: Key) -> Option<Vec<CardId>> {
        Some(Vec::new())
    }
    fn reads_results(&self) -> bool {
        true
    }
    async fn read(&self, key: Key, _: w::ReadMode, s: Selection) -> Result<w::Reading> {
        let View::Card(Some(card)) = self.0.read(key.scope(), Query::Card(s.card)).await? else {
            return Err(Error::Missing);
        };
        let p::CardKind::Page(id) = card.kind else {
            return Err(Error::Unavailable);
        };
        let View::Page { url, .. } = self.0.read(key.scope(), Query::Page(id)).await? else {
            return Err(Error::Missing);
        };
        let text = match url.as_str() {
            "https://cameras.example.org/a7c-ii" => {
                "product: A7C II | price: 2199 USD | resolution: 33 MP | body only"
            }
            "https://cameras.example.org/a7-iii" => {
                "product: A7 III | price: 1499 USD | resolution: 24 MP | body only"
            }
            _ => return Err(Error::Missing),
        };
        Ok(w::Reading {
            text: text.into(),
            detail: None,
            actions: if self.1.load(Ordering::SeqCst) == 0 {
                vec![w::Action {
                    token: ResourceId::generate(),
                    effect: Effect::Irreversible,
                    target: url,
                    preview: "Compare body".into(),
                    cost: None,
                }]
            } else {
                vec![]
            },
        })
    }
    async fn perform(&self, _: Key, job: w::Job, _: watch::Receiver<bool>) -> Result<String> {
        assert!(matches!(job, w::Job::Use { approved: true, .. }));
        assert_eq!(self.1.fetch_add(1, Ordering::SeqCst), 0);
        Ok("Compared".into())
    }
}

#[tokio::test]
async fn camera_replays_keep_publishing_after_a_page_action() {
    let (dir, _temp) = ProfileDirectory::throwaway().unwrap();
    let profile = Profile::prepare(dir).await.unwrap();
    let (link, writer) = Window::connect(&profile).await.unwrap();
    let mut scope = link.current().canvas.scope;
    for replay in [Replay::Pause, Replay::Complete, Replay::LeaveAtPermission] {
        let check = replay == Replay::Pause;
        let product = profile.product();
        let revision = product.snapshot(scope).await.unwrap().revision;
        scope.workspace = product
            .submit(scope, revision, p::Intent::CreateWorkspace(String::new()))
            .await
            .unwrap()
            .workspace;
        let host = Arc::new(Cameras(profile.product(), AtomicUsize::new(0)));
        let service = profile.product().runs(host.clone());
        let script = Scripted(Arc::new(Script(AtomicUsize::new(0), replay)));
        let lead = model(script.0.clone());
        let request = Request {
            spoken: false,
            does: false,
            picked: None,
            words: "Compare the A7C II and A7 III for cropping at a body budget of 2400 USD?"
                .into(),
            typed: false,
            selected: vec![],
            beside: false,
            workspace: false,
            workflows: vec![],
            before: vec![],
            aside: false,
            after: None,
        };
        let mut run = service.start(scope, request).await.unwrap();
        let control = run.control();
        let wait = async {
            if check {
                while script.calls() < 6 {
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
                control.pause().unwrap();
            }
        };
        let drive = async {
            loop {
                for event in run
                    .advance(&lead)
                    .await
                    .unwrap_or_else(|e| panic!("call {}: {e:?}", script.calls()))
                {
                    if let Event::Permission(q) = event {
                        assert!(matches!(script.calls(), 2 | 5));
                        if replay == Replay::LeaveAtPermission {
                            return;
                        }
                        run.control()
                            .decide(q.id, !check || script.calls() == 5)
                            .unwrap();
                    }
                }
                match run.status_now() {
                    p::TaskState::Waiting => run = service.resume(run.key()).await.unwrap(),
                    p::TaskState::Done => break,
                    _ => {}
                }
            }
        };
        tokio::time::timeout(Duration::from_secs(5), async { tokio::join!(drive, wait) })
            .await
            .unwrap();
        let canvas = product.snapshot(scope).await.unwrap().canvas.unwrap();
        if replay == Replay::LeaveAtPermission {
            assert_eq!(script.calls(), 2);
            // It gets its name from what comes of the work.
            assert_eq!(canvas.workspace.name, "");
            continue;
        }
        assert_eq!(canvas.workspace.name, "A7C II, A7 III");
        let history = service.history(run.key()).await.unwrap();
        for step in [Activity::Declined, Activity::Paused, Activity::Continued] {
            assert_eq!(history.contains(&step), check);
        }
        assert_eq!(host.1.load(Ordering::SeqCst), 1);
        assert_eq!(left(&run.outputs().unwrap()), Some(LEFT));
        let written = |run: &w::Run<_>| {
            let blocks = run.answer().blocks().iter();
            blocks
                .filter(|b| matches!(b.part, w::Part::Written { .. }))
                .count()
        };
        // The verdict, why, and the two bodies.
        assert_eq!(written(&run), 3);
        run.adjust(2, 1600).await.unwrap();
        assert_eq!(left(&run.outputs().unwrap()), Some(LEFT_LESS));
        // The words stay those written for the first budget, and say so.
        assert_eq!(run.answer().written_for()[&2], 2400);
        // Nothing reads it again: the run was asked to act.
        assert_eq!(script.calls(), if check { 8 } else { 6 });
        if !check {
            continue;
        }
        // Asked anew for what is set now, with the first answer beside it.
        let canvas = product.snapshot(scope).await.unwrap().canvas.unwrap();
        let first = canvas
            .cards
            .iter()
            .find(|c| matches!(c.kind, p::CardKind::Answer(_)))
            .unwrap();
        let request = Request {
            spoken: false,
            does: false,
            picked: None,
            words: "The same for body budget $1,600".into(),
            typed: false,
            selected: vec![Selection {
                card: first.id,
                changed: first.changed,
                quote: None,
            }],
            beside: false,
            workspace: false,
            workflows: vec![],
            before: vec![],
            aside: false,
            after: None,
        };
        let mut next = service.start(scope, request).await.unwrap();
        tokio::time::timeout(Duration::from_secs(5), async {
            while next.status_now() == p::TaskState::Running {
                next.advance(&lead).await.unwrap();
            }
        })
        .await
        .unwrap();
        assert_eq!(next.status_now(), p::TaskState::Done);
        assert!(next.answer().blocks().iter().any(|b| matches!(&b.part,
            w::Part::Written { section: w::Section::Title { text } } if text == ANEW)));
        assert_eq!(script.calls(), 9);
    }
    drop(link);
    assert!(writer.finish().await);
    assert!(profile.close().await);
}

#[tokio::test]
async fn page_questions_reopen_on_the_same_card_without_repeating_the_fetch() {
    let (dir, temp) = ProfileDirectory::throwaway().unwrap();
    let profile = Profile::prepare(dir).await.unwrap();
    let (link, writer) = Window::connect(&profile).await.unwrap();
    let mut scope = link.current().canvas.scope;
    let product = profile.product();
    let revision = product.snapshot(scope).await.unwrap().revision;
    scope.workspace = product
        .submit(scope, revision, p::Intent::CreateWorkspace(String::new()))
        .await
        .unwrap()
        .workspace;
    let host = Arc::new(Cameras(profile.product(), AtomicUsize::new(0)));
    let service = profile.product().runs(host.clone());
    let script = Scripted(Arc::new(Script(AtomicUsize::new(0), Replay::Talk)));
    let lead = model(script.0.clone());
    let mut page = None;
    let mut previous = None;
    let mut saved = Vec::new();
    for question in [
        "Open the A7C II body",
        "What resolution does it have?",
        "And how much does it cost?",
    ] {
        let beside = page.is_some();
        let request = Request {
            spoken: false,
            does: false,
            picked: None,
            words: question.into(),
            typed: beside,
            beside,
            selected: page.clone().into_iter().chain(previous.take()).collect(),
            workspace: false,
            workflows: vec![],
            before: vec![],
            aside: beside,
            after: None,
        };
        let mut run = service.start(scope, request).await.unwrap();
        let mut streamed = false;
        tokio::time::timeout(Duration::from_secs(10), async {
            while run.status_now() != p::TaskState::Done {
                for event in run.advance(&lead).await.unwrap() {
                    if let Event::Text(text) = event {
                        streamed |= !text.is_empty() && run.status_now() == p::TaskState::Running;
                    }
                }
            }
        })
        .await
        .unwrap();
        // On the canvas half a sentence may still be words on the way to a
        // look. Where one talks it is seen while it is said.
        assert_eq!(streamed, beside);
        let answer = run.answer_card().unwrap().0;
        let doc = service.document(scope, answer).await.unwrap();
        let canvas = product.snapshot(scope).await.unwrap().canvas.unwrap();
        saved.push((answer, question));
        let source = doc
            .sources
            .iter()
            .find(|source| source.page.is_some())
            .unwrap();
        assert!(source.text.contains("33 MP"));
        if let Some(Selection { card, .. }) = page {
            assert_eq!(source.card, card);
            assert_eq!(doc.answer.blocks().len(), 1);
            assert!(!canvas.cards.iter().any(|c| canvas.outline.contains(&c.id)
                && (c.kind == p::CardKind::AgentSession(run.key().run) || c.id == answer)));
            let earlier = canvas.cards.iter().find(|c| c.id == answer).unwrap();
            previous = Some(Selection {
                card: answer,
                changed: earlier.changed,
                quote: None,
            });
            assert!(canvas
                .cards
                .iter()
                .any(|c| c.kind == p::CardKind::AgentSession(run.key().run)
                    && c.origin == p::Origin::Card(card)));
        }
        let current = canvas.cards.iter().find(|c| c.id == source.card).unwrap();
        page = Some(Selection {
            card: current.id,
            changed: current.changed,
            quote: None,
        });
    }
    let mut pending = service
        .start(
            scope,
            Request {
                spoken: false,
                does: false,
                picked: None,
                words: "What is included?".into(),
                typed: true,
                beside: true,
                selected: page.into_iter().chain(previous).collect(),
                workspace: false,
                workflows: vec![],
                before: vec![],
                aside: true,
                after: None,
            },
        )
        .await
        .unwrap();
    // It is stopped in the middle of a sentence.
    let control = pending.control();
    let stops = async {
        while script.calls() < 5 {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        // It has begun to write, and is stopped in the middle of that.
        tokio::time::sleep(Duration::from_millis(200)).await;
        control.pause().unwrap();
    };
    let writes = async {
        while pending.status_now() == p::TaskState::Running {
            pending.advance(&lead).await.unwrap();
        }
    };
    tokio::time::timeout(Duration::from_secs(10), async {
        tokio::join!(writes, stops)
    })
    .await
    .unwrap();
    assert_eq!(pending.status_now(), p::TaskState::Waiting);
    let stopped = pending.key();
    drop(pending);
    assert_eq!(script.calls(), 5);
    assert_eq!(host.1.load(Ordering::SeqCst), 0);
    drop(service);
    drop(product);
    drop(host);
    drop(link);
    assert!(writer.finish().await);
    assert!(profile.close().await);
    let reopened = Profile::prepare(ProfileDirectory::temporary(&temp).unwrap())
        .await
        .unwrap();
    let service = reopened
        .product()
        .runs(Arc::new(Cameras(reopened.product(), AtomicUsize::new(0))));
    assert!(service
        .history(stopped)
        .await
        .unwrap()
        .contains(&Activity::Paused));
    use crate::contract::{Ask, Content, Outcome};
    let answer = saved[1].0;
    let (mut link, writer) = Window::connect(&reopened).await.unwrap();
    let words = "33 MP\n\nCamera\nhttps://cameras.example.org/a7c-ii";
    for ask in [
        Ask::Enter(scope.workspace.unwrap()),
        Ask::KeepNote(answer, words.into()),
        Ask::KeepNote(answer, words.into()),
    ] {
        let reply = link.ask(ask).settled.await.unwrap();
        assert!(matches!(reply, Outcome::Done(_)), "{reply:?}");
        link.advance();
    }
    let notes: Vec<_> = link
        .current()
        .canvas
        .cards
        .iter()
        .filter(|c| c.origin == p::Origin::Card(answer) && matches!(c.kind, p::CardKind::Note(_)))
        .map(|c| c.id)
        .collect();
    assert_eq!(notes.len(), 1);
    let note = notes[0];
    assert!(link.current().canvas.outline.contains(&note));
    assert!(matches!(link.content(note).await.unwrap(),Content::Note(body) if &*body == words));
    assert!(matches!(
        link.ask(Ask::Undo).settled.await.unwrap(),
        Outcome::Done(_)
    ));
    assert!(link.advance().canvas.card(note).is_none());
    drop(link);
    assert!(writer.finish().await);
    for (answer, question) in saved {
        assert_eq!(
            service.document(scope, answer).await.unwrap().request(),
            question
        );
    }
    drop(service);
    assert!(reopened.close().await);
}
