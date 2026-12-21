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
            words: "Compare the A7C II and A7 III for cropping at a body budget of 2400 USD?"
                .into(),
            selected: vec![],
            beside: false,
            workspace: false,
            workflows: vec![],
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
            assert_eq!(canvas.workspace.name, "A7C II and A7 III");
            continue;
        }
        assert_eq!(canvas.workspace.name, "Compare the A7C II and A7 III");
        let history = service.history(run.key()).await.unwrap();
        for step in [Activity::Declined, Activity::Paused, Activity::Continued] {
            assert_eq!(history.contains(&step), check);
        }
        assert_eq!(host.1.load(Ordering::SeqCst), 1);
        assert!(matches!(
            run.outputs().unwrap()[&3],
            Output::Comparison {
                recommended: Some(1),
                ..
            }
        ));
        assert!(
            matches!(&run.outputs().unwrap()[&1], Output::Lead { values, .. } if values == &[9, 700])
        );
        run.adjust(2, 1600).await.unwrap();
        assert!(matches!(
            run.outputs().unwrap()[&3],
            Output::Comparison {
                recommended: Some(2),
                ..
            }
        ));
        assert!(matches!(&run.outputs().unwrap()[&4], Output::Chart(v) if v == &[-599, 101]));
        assert_eq!(run.answer().written_for()[&2], 2400);
        run.rewrite().await.unwrap();
        assert_eq!(run.answer().written_for()[&2], 1600);
        assert_eq!(script.calls(), if check { 11 } else { 9 });
        if check {
            let answer = run.answer_card().unwrap().0;
            let canvas = product.snapshot(scope).await.unwrap().canvas.unwrap();
            let changed = canvas
                .cards
                .iter()
                .find(|c| c.id == answer)
                .unwrap()
                .changed;
            let mut next = service
                .start(
                    scope,
                    Request {
                        words: "How much is the A7 III body?".into(),
                        selected: vec![Selection {
                            card: answer,
                            changed,
                            quote: None,
                        }],
                        beside: false,
                        workspace: false,
                        workflows: vec![],
                    },
                )
                .await
                .unwrap();
            tokio::time::timeout(Duration::from_secs(5), async {
                while next.status_now() != p::TaskState::Done {
                    next.advance(&lead)
                        .await
                        .unwrap_or_else(|e| panic!("follow-up call {}: {e:?}", script.calls()));
                }
            })
            .await
            .unwrap();
            assert_eq!(next.thread(), run.thread());
            let doc = service
                .document(scope, next.answer_card().unwrap().0)
                .await
                .unwrap();
            assert_eq!(doc.sources[0].card, answer);
            assert!(doc.sources[2].text.contains("1499 USD"));
        }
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
        let request = Request {
            words: question.into(),
            beside: page.is_some(),
            selected: page.clone().into_iter().chain(previous.take()).collect(),
            workspace: false,
            workflows: vec![],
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
        if question == "What resolution does it have?" {
            assert!(streamed);
        }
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
                words: "What is included?".into(),
                beside: true,
                selected: page.into_iter().chain(previous).collect(),
                workspace: false,
                workflows: vec![],
            },
        )
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(10), async {
        while pending.status_now() == p::TaskState::Running {
            for event in pending.advance(&lead).await.unwrap() {
                if matches!(event, Event::Text(text) if !text.is_empty()) {
                    pending.control().pause().unwrap();
                }
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(pending.status_now(), p::TaskState::Waiting);
    let stopped = pending.key();
    drop(pending);
    assert_eq!(script.calls(), 8);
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
