use super::*;

pub(super) async fn setup() -> (tempfile::TempDir, ProductService, Scope) {
    let directory = tempfile::tempdir().unwrap();
    let mut scope = Scope {
        profile: 1.into(),
        space: 2.into(),
        workspace: None,
    };
    let product = ProductService::open(
        directory.path().into(),
        PersistedProfile {
            id: scope.profile,
            name: "Example".into(),
            kind: ProfileKind::Named,
        },
        None,
    )
    .await
    .unwrap();
    product
        .submit(
            scope,
            0,
            Intent::SaveSpace(Space {
                id: scope.space,
                name: "Studio".into(),
                look: Default::default(),
                order: 0,
                context: String::new(),
            }),
        )
        .await
        .unwrap();
    scope.workspace = product
        .submit(scope, 1, Intent::CreateWorkspace("Video".into()))
        .await
        .unwrap()
        .workspace;
    (directory, product, scope)
}

pub(super) async fn reopen(
    directory: &tempfile::TempDir,
    p: ProductService,
    scope: Scope,
) -> ProductService {
    p.close().await.unwrap();
    ProductService::open(
        directory.path().into(),
        PersistedProfile {
            id: scope.profile,
            name: "Example".into(),
            kind: ProfileKind::Named,
        },
        None,
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn only_approved_current_readings_request_review_and_leave_evidence() {
    let (_dir, p, s) = setup().await;
    let at = PagePlace {
        url: "https://example.org/item".into(),
        selector: "#price".into(),
        quote: "Price".into(),
    };
    let op = p
        .submit(
            s,
            2,
            Intent::Open {
                origin: Origin::Field,
                content: Open::Page {
                    title: "Item".into(),
                    url: at.url.clone(),
                },
            },
        )
        .await
        .unwrap();
    let changed = op.revision;
    let card = outside::opened(op).unwrap();
    let id = ResourceId::generate();
    let t = Task {
        id,
        title: "Watch price".into(),
        notes: String::new(),
        due: None,
        due_time: None,
        deadline: None,
        repeat: None,
        project: None,
        plan: Default::default(),
        context: TaskContext {
            owner: Owner::Person,
            workspace: s.workspace,
            cards: vec![card],
            source: Some(at.clone()),
            watch: None,
        },
        state: TaskState::Ready,
        run: false,
        review: false,
    };
    p.save_task(s, changed, t.clone(), 4).await.unwrap();
    let check = Check {
        task: id,
        watch: Watch {
            at: at.clone(),
            condition: Condition::Below(900),
        },
        source: ReadingSource::Page { card, changed },
    };
    let proposal = p.propose(s, Proposal::Check(check.clone())).await.unwrap();
    let observe = |price| Intent::Observe {
        task: id,
        at: at.clone(),
        value: Observation::Number(price),
    };
    assert!(p.submit(s, 4, observe(899)).await.is_err());
    let base = p.decide(s, proposal, true).await.unwrap().unwrap().revision;
    assert!(p.decide(s, proposal, true).await.is_err());
    assert!(p
        .observe(s, check.clone(), Some((Observation::Number(899), 1)))
        .await
        .is_err());
    assert!(p.submit(s, base, observe(900)).await.is_err());
    tokio::time::sleep(std::time::Duration::from_millis(3)).await;
    let op = p.submit(s, base, observe(899)).await.unwrap();
    assert!(p.submit(s, base, observe(899)).await.is_err());
    assert!(
        matches!(p.read(s,Query::Task(id)).await.unwrap(),View::Task(t) if t.state==TaskState::NeedsYou)
    );
    p.submit(s, op.revision, Intent::Complete(id))
        .await
        .unwrap();
    assert!(
        matches!(p.read(s,Query::Task(id)).await.unwrap(),View::Task(t) if t.state==TaskState::Done)
    );
    let p = reopen(&_dir, p, s).await;
    let rows = p.evidence(s, id).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].check, check);
    assert_eq!(rows[0].value, Observation::Number(899));

    use base64::{engine::general_purpose::STANDARD, Engine};
    let task = ResourceId::generate();
    let workflow = ResourceId::generate();
    let collection = ResourceId::generate();
    let at = PagePlace {
        quote: "$999.99".into(),
        ..at
    };
    let op = p
        .save_task(
            s,
            p.snapshot(s).await.unwrap().revision,
            Task { id: task, ..t },
            5,
        )
        .await
        .unwrap();
    p.submit(
        s,
        op.revision,
        Intent::SaveWorkflow(Workflow {
            id: workflow,
            name: "Price".into(),
            command: "/price".into(),
            schedule: None,
            steps: vec![Step::Read(at.clone())],
            collects: vec![Collection {
                id: collection,
                name: "Price".into(),
                at: at.clone(),
            }],
        }),
    )
    .await
    .unwrap();
    let check = Check {
        task,
        watch: Watch {
            at,
            condition: Condition::Below(900),
        },
        source: ReadingSource::Piece {
            workflow,
            collection,
        },
    };
    let proposal = p.propose(s, Proposal::Check(check.clone())).await.unwrap();
    let p = reopen(&_dir, p, s).await;
    let op = p.decide(s, proposal, true).await.unwrap().unwrap();
    let bytes = STANDARD
        .decode("iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAEUlEQVR4nGPocFH6D8IMMAYAQuAHtdUA6WUAAAAASUVORK5CYII=")
        .unwrap();
    let op = p
        .submit(
            s,
            op.revision,
            Intent::ImportMedia {
                name: "price.png".into(),
                bytes,
            },
        )
        .await
        .unwrap();
    let Change::Resource(picture) = op.changes[0] else {
        panic!()
    };
    for price in ["€899.99", "$899.99"] {
        let op = p
            .submit(
                s,
                p.snapshot(s).await.unwrap().revision,
                Intent::StartRun {
                    owner: Owner::Workflow(workflow),
                    title: "Price".into(),
                    cards: vec![],
                },
            )
            .await
            .unwrap();
        let run = op
            .changes
            .iter()
            .find_map(|c| match c {
                Change::Task(id) => Some(*id),
                _ => None,
            })
            .unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(3)).await;
        let piece = Piece {
            previous: None,
            id: collection,
            picture,
            value: price.into(),
            captured_ms: jiff::Timestamp::now().as_millisecond(),
            stale: false,
        };
        p.submit(
            s,
            op.revision,
            Intent::SetRun {
                run,
                state: TaskState::Done,
                result: Some(ResultBoard {
                    shows: vec![],
                    came: None,
                    picture: None,
                    summary: "Price".into(),
                    pieces: vec![piece],
                }),
            },
        )
        .await
        .unwrap();
        let evidence = p.evidence(s, task).await.unwrap();
        if price.starts_with('€') {
            assert!(evidence.is_empty())
        } else {
            assert_eq!(evidence.len(), 1);
            assert_eq!(evidence[0].picture, Some(picture));
            assert_eq!(evidence[0].display.as_deref(), Some(price));
        }
    }
    p.close().await.unwrap();
}

#[tokio::test]
async fn proposals_are_private_until_accepted_and_corrections_keep_the_source() {
    let (_dir, p, s) = setup().await;
    let proposal = p
        .propose(
            s,
            Proposal::Learn(Learning {
                text: "Use short titles".into(),
                source: "Script".into(),
                by: Owner::Agent,
                applies: AppliesTo::Workspace(s.workspace.unwrap()),
                links: vec![],
            }),
        )
        .await
        .unwrap();
    assert!(p
        .library(s, String::new())
        .await
        .unwrap()
        .knowledge
        .is_empty());
    let p = reopen(&_dir, p, s).await;
    let op = p.decide(s, proposal, true).await.unwrap().unwrap();
    let Change::Learned(id) = op.changes[0] else {
        panic!()
    };
    p.submit(
        s,
        op.revision,
        Intent::Correct(id, "Use sentence case".into()),
    )
    .await
    .unwrap();
    let p = reopen(&_dir, p, s).await;
    let pages = p.library(s, "titles".into()).await.unwrap().knowledge;
    assert_eq!(pages[0].page.source, "Script");
    assert_eq!(pages[0].page.text, "Use sentence case");
    assert!(pages[0].details.corrected_ms.is_some());
    assert!(p
        .library(
            Scope {
                workspace: None,
                ..s
            },
            "titles".into()
        )
        .await
        .unwrap()
        .knowledge
        .is_empty());
    p.close().await.unwrap();
}

#[tokio::test]
async fn concurrent_turns_do_not_mix_logs_or_resurrect_stopped_tasks() {
    use outside::{Selected, Sessions};
    use zephium_agents::{HostConfig, Launch, ModeId, Provider, SessionEvent, StartSpec};
    let (dir, p, s) = setup().await;
    let mut agents = Sessions::new(p.clone(), HostConfig::Fake);
    let spec = || StartSpec {
        id: crate::admission::session_id(&ResourceId::generate().to_string()).unwrap(),
        provider: Provider::Codex,
        folder: dir.path().to_owned(),
        launch: Launch::New { prompt: None },
        model: None,
        effort: None,
        mode: ModeId("ask".into()),
        mcp: None,
        own_setup: false,
        place: Default::default(),
        copy_of: None,
        attachments_dir: dir.path().join("attachments"),
        #[cfg(target_os = "macos")]
        group_record: None,
    };
    let mut invalid = spec();
    invalid.mode = ModeId("full_access".into());
    assert_eq!(
        agents
            .start(s, invalid, "Refuse".into(), vec![], false)
            .await,
        Err(Error::Invalid)
    );
    let a = agents
        .start(s, spec(), "First draft".into(), vec![], false)
        .await
        .unwrap();
    let b = agents
        .start(s, spec(), "Private draft".into(), vec![], false)
        .await
        .unwrap();
    assert!(agents
        .correct(
            a,
            "Fix this".into(),
            vec![Selected {
                card: b.card,
                changed: 0,
                words: None,
                quote: None
            }]
        )
        .await
        .is_err());
    agents
        .correct(a, "Use a shorter title".into(), vec![])
        .await
        .unwrap();
    agents.stop(b).await.unwrap();
    assert!(!agents.can_approve(b).await);
    let mut turns = 0;
    while turns < 2 {
        let (key, event) = tokio::time::timeout(std::time::Duration::from_secs(3), agents.next())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(key, a);
        if matches!(event, SessionEvent::TurnEnded { .. }) {
            turns += 1;
        }
    }
    agents.shutdown().await.unwrap();
    let p = reopen(&dir, p, s).await;
    let rows = p.ordered_tasks(s).await.unwrap();
    assert_eq!(rows.len(), 2);
    for (_, t) in rows {
        assert_eq!(t.context.owner, Owner::OutsideAgent(t.id));
        assert_eq!(
            t.state,
            if t.id == a.run {
                TaskState::Done
            } else {
                TaskState::Cancelled
            }
        );
    }
    let log = serde_json::to_string(&p.session_log(a, None).await.unwrap()).unwrap();
    assert!(log.contains("shorter title") && !log.contains("Private draft"));
    assert!(p
        .session_results(outside::Session { card: b.card, ..a })
        .await
        .is_err());
    p.close().await.unwrap();
}

#[tokio::test]
async fn adding_a_skill_preserves_other_spaces_and_rejects_a_shadowed_builtin() {
    let (dir, p, s) = setup().await;
    let other = SpaceId::generate();
    let second = Scope {
        space: other,
        workspace: None,
        ..s
    };
    p.submit(
        second,
        p.snapshot(s).await.unwrap().revision,
        Intent::SaveSpace(Space {
            id: other,
            name: "Elsewhere".into(),
            look: Default::default(),
            order: 1,
            context: String::new(),
        }),
    )
    .await
    .unwrap();
    let add = |scope, name: &str| {
        let edit = SkillEdit::Keep {
            was: None,
            name: name.into(),
            hint: "Use with notes.".into(),
            body: "Write clear titles.".into(),
        };
        p.edit_skill(scope, edit)
    };
    add(s, "Edit titles").await.unwrap();
    add(second, "Check drafts").await.unwrap();
    assert!(add(s, &workspace::describe(&[])[0].name).await.is_err());
    let p = reopen(&dir, p, s).await;
    for (scope, name) in [(s, "Edit titles"), (second, "Check drafts")] {
        let library = p.library(scope, String::new()).await.unwrap();
        assert_eq!(library.skills.len(), 1);
        assert_eq!(library.skills[0].name, name);
    }
    // One of ours is changed in one space, and is then as it was again.
    let first = workspace::describe(&[])[0].clone();
    let change = |was: &str, name: &str, body: &str| {
        let edit = SkillEdit::Keep {
            was: Some(was.into()),
            name: name.into(),
            hint: "For this.".into(),
            body: body.into(),
        };
        p.edit_skill(s, edit)
    };
    let read = async |scope, name: &str| {
        let library = p.library(scope, String::new()).await.unwrap();
        let mut all = workspace::describe(&library.skills).into_iter();
        all.find(|skill| skill.name == name)
    };
    change(&first.name, &first.name, "Mine.").await.unwrap();
    let mine = read(s, &first.name).await.unwrap();
    assert!(mine.own && mine.ours && mine.body == "Mine.");
    assert_eq!(read(second, &first.name).await.unwrap().body, first.body);
    p.edit_skill(s, SkillEdit::Remove(first.name.clone()))
        .await
        .unwrap();
    assert_eq!(read(s, &first.name).await.unwrap().body, first.body);
    // Theirs takes a new name, but not one that is taken.
    assert!(change("Edit titles", &first.name, "New.").await.is_err());
    change("Edit titles", "Titles", "New.").await.unwrap();
    assert!(read(s, "Edit titles").await.is_none());
    assert_eq!(read(s, "Titles").await.unwrap().body, "New.");
    assert!(p
        .edit_skill(s, SkillEdit::Remove("Check drafts".into()))
        .await
        .is_err());
    p.close().await.unwrap()
}

#[tokio::test]
async fn a_refused_job_reverts_details_and_emits_no_change() {
    let (dir, p, s) = setup().await;
    let base = p.snapshot(s).await.unwrap().revision;
    let mut changes = p.subscribe();
    let result = p
        .on_worker(move |w| {
            w.apply(s, base, Intent::CreateWorkspace("Should disappear".into()))?;
            w.records.skills.push(Skill {
                name: "Draft".into(),
                instructions: "Keep private".into(),
                applies: AppliesTo::Profile,
            });
            Err::<(), _>(Error::Conflict)
        })
        .await;
    assert_eq!(result, Err(Error::Conflict));
    assert!(matches!(
        changes.try_recv(),
        Err(broadcast::error::TryRecvError::Empty)
    ));
    assert!(p.library(s, String::new()).await.unwrap().skills.is_empty());
    let p = reopen(&dir, p, s).await;
    assert_eq!(p.snapshot(s).await.unwrap().revision, base);
    assert!(p.library(s, String::new()).await.unwrap().skills.is_empty());
    p.close().await.unwrap();
}

/// A person answers when they come to it, after other things have changed.
#[tokio::test]
async fn a_suggestion_can_be_kept_after_its_workspace_changed() {
    let (_dir, p, s) = setup().await;
    let proposal = p
        .propose(
            s,
            Proposal::Learn(Learning {
                text: "Flies from Berlin".into(),
                source: "Script".into(),
                by: Owner::Agent,
                applies: AppliesTo::Workspace(s.workspace.unwrap()),
                links: vec![],
            }),
        )
        .await
        .unwrap();
    let base = p.snapshot(s).await.unwrap().revision;
    p.submit(s, base, Intent::RenameWorkspace("Trip".into()))
        .await
        .unwrap();
    let elsewhere = Scope {
        workspace: None,
        ..s
    };
    assert_eq!(p.proposals_in_space(elsewhere).await.unwrap().len(), 1);
    p.decide(s, proposal, true).await.unwrap().unwrap();
    assert_eq!(
        p.library(s, String::new()).await.unwrap().knowledge.len(),
        1
    );
    assert!(p.proposals_in_space(elsewhere).await.unwrap().is_empty());
}

#[tokio::test]
async fn outside_edits_reach_both_notebooks_and_reject_a_stale_save() {
    use zephium_core::{
        ids::ResourceId,
        notes::{NoteCall, NoteResponse},
    };
    let (_dir, p, s) = setup().await;
    let call = |call| p.book(s, Book::Call(call));
    let NoteResponse::Applied { summary, .. } = call(NoteCall::Create {
        request_id: ResourceId::generate().to_string(),
        markdown: "# First".into(),
    })
    .await
    .unwrap() else {
        panic!()
    };
    let (send, path) = oneshot::channel();
    p.book(s, Book::Locate(summary.id.clone(), send))
        .await
        .unwrap();
    let mut readers = vec![];
    for _ in 0..2 {
        let (send, watch) = oneshot::channel();
        p.book(s, Book::Watch(send)).await.unwrap();
        readers.push(watch.await.unwrap());
    }
    std::fs::write(path.await.unwrap(), "# On disk").unwrap();
    for mut watch in readers {
        tokio::time::timeout(std::time::Duration::from_secs(8), async {
            while let Some(settle) = watch.wait().await {
                tokio::time::sleep(settle).await;
                let (refresh, version) = watch.refresh();
                p.book(s, refresh).await.unwrap();
                if watch.changed(version.await.unwrap()) {
                    return;
                }
            }
            panic!("watch closed early");
        })
        .await
        .unwrap();
    }
    let NoteResponse::Conflict { current } = call(NoteCall::Write {
        request_id: ResourceId::generate().to_string(),
        id: summary.id,
        markdown: "# In the window".into(),
        base_revision: summary.revision,
        settle: true,
    })
    .await
    .unwrap() else {
        panic!()
    };
    assert_eq!(current.markdown, "# On disk");
    p.close().await.unwrap();
}

#[tokio::test]
async fn conversation_keeps_queued_turns_and_local_identity_after_reopen() {
    let (dir, p, s) = setup().await;
    let mut driver = outside::Sessions::new(p.clone(), zephium_agents::HostConfig::Fake);
    let key = conversation(&mut driver, s, dir.path()).await;
    let mut feed = driver.feed(key).unwrap();
    let message = outside::Message {
        words: "Second draft".into(),
        queue: true,
        ..Default::default()
    };
    assert_eq!(
        driver.message(key, message).await.unwrap(),
        zephium_agents::SendDisposition::Queued
    );
    assert_eq!(driver.finish(key).await, Err(Error::Conflict));
    drain_turns(&mut driver, 2).await;
    assert_eq!(
        std::iter::from_fn(|| feed.events.try_recv().ok())
            .filter(|e| matches!(**e, zephium_agents::SessionEvent::TurnEnded { .. }))
            .count(),
        2
    );
    // Two were taken back, and the agent was told of one of them.
    for (turn, file) in [("first", "a.rs"), ("second", "b.rs")] {
        let turn = zephium_agents::TurnId(turn.into());
        driver
            .took_back(key, turn, vec![file.into()])
            .await
            .unwrap();
    }
    let told = outside::Message {
        words: "Go on".into(),
        undone: vec!["a.rs".into()],
        ..Default::default()
    };
    driver.message(key, told).await.unwrap();
    drain_turns(&mut driver, 1).await;
    driver.finish(key).await.unwrap();
    driver.shutdown().await.unwrap();
    p.name_session(key, "Drafts".into()).await.unwrap();
    p.archive_session(key, true).await.unwrap();
    let p = reopen(&dir, p, s).await;
    let (_, _, saved) = p.conversations(s).await.unwrap().pop().unwrap();
    assert!(saved.archived && saved.native.is_some());
    assert_eq!(saved.title, "Drafts");
    assert!(saved.unsent.is_empty());
    let back: Vec<_> = saved
        .back
        .iter()
        .map(|b| (&*b.turn.0, &b.untold[..]))
        .collect();
    assert_eq!(
        back,
        [("first", &[][..]), ("second", &["b.rs".to_owned()][..])]
    );
    assert_eq!(
        p.entry(key, 4).await.unwrap().settled.unwrap().outcome,
        zephium_agents::TurnOutcome::Completed
    );
    assert_eq!(p.session_log(key, None).await.unwrap().len(), 6);
    p.close().await.unwrap();
}

#[tokio::test]
async fn conversation_recovers_unsent_text_without_replaying_or_saving_addresses() {
    let (dir, p, s) = setup().await;
    let mut driver = outside::Sessions::new(p.clone(), zephium_agents::HostConfig::Fake);
    let key = conversation(&mut driver, s, dir.path()).await;
    for words in ["Review the changes", "See https://example.invalid/private"] {
        driver
            .message(
                key,
                outside::Message {
                    words: words.into(),
                    queue: true,
                    ..Default::default()
                },
            )
            .await
            .unwrap();
    }
    driver.shutdown().await.unwrap();
    let p = reopen(&dir, p, s).await;
    assert_eq!(
        p.conversations(s).await.unwrap()[0].2.unsent,
        ["Review the changes"]
    );
    assert!(p.session_log(key, None).await.unwrap().is_empty());
    p.close().await.unwrap();
}

async fn conversation(
    driver: &mut outside::Sessions,
    s: Scope,
    folder: &std::path::Path,
) -> outside::Session {
    use zephium_agents as a;
    let spec = a::StartSpec {
        id: crate::admission::session_id(&ResourceId::generate().to_string()).unwrap(),
        provider: a::Provider::Codex,
        folder: folder.into(),
        launch: a::Launch::New { prompt: None },
        model: None,
        effort: None,
        mode: a::ModeId("ask".into()),
        mcp: None,
        own_setup: false,
        place: Default::default(),
        copy_of: None,
        attachments_dir: folder.join("attachments"),
        #[cfg(target_os = "macos")]
        group_record: None,
    };
    driver
        .converse(
            s,
            spec,
            outside::Message {
                words: "First draft".into(),
                ..Default::default()
            },
            false,
            None,
        )
        .await
        .unwrap()
}
#[tokio::test]
async fn a_session_that_gets_no_tools_says_so_in_itself() {
    use zephium_agents::{self as a, ItemBody};
    use zephium_control::grants::*;
    struct Missing;
    impl GrantIssuer for Missing {
        fn issue(&self, _: SessionGrantRequest) -> Result<ScopedMcpEndpoint, GrantRefusal> {
            Err(GrantRefusal::CliMissing)
        }
        fn revoke(&self, _: &GrantId) {}
    }
    let (dir, p, s) = setup().await;
    let mut driver = outside::Sessions::new(p.clone(), a::HostConfig::Fake);
    let (control, _workflows) =
        connected::WorkspaceControl::new(s.profile, p.clone(), authority::admit);
    let spec = a::StartSpec {
        id: crate::admission::session_id(&ResourceId::generate().to_string()).unwrap(),
        provider: a::Provider::Codex,
        folder: dir.path().into(),
        launch: a::Launch::New { prompt: None },
        model: None,
        effort: None,
        mode: a::ModeId("ask".into()),
        mcp: None,
        own_setup: false,
        place: Default::default(),
        copy_of: None,
        attachments_dir: dir.path().join("attachments"),
        #[cfg(target_os = "macos")]
        group_record: None,
    };
    let message = outside::Message {
        words: "Plan the trip".into(),
        ..Default::default()
    };
    let access = outside::Connection {
        control,
        issuer: std::sync::Arc::new(Missing),
        change: true,
        pages: false,
        workflows: vec![],
        needed: false,
    };
    let key = driver
        .converse(s, spec, message, false, Some(access))
        .await
        .unwrap();
    // The line follows the turn's first news.
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            if let a::SessionEvent::Item(item) = driver.next().await.unwrap().1
                && matches!(item.body, ItemBody::Notice { .. })
            {
                break;
            }
        }
    })
    .await
    .expect("a line about the tools");
    let said = p.session_log(key, None).await.unwrap();
    let at = said
        .iter()
        .position(
            |item| matches!(&item.body, ItemBody::Notice { text, .. } if text.contains("tools")),
        )
        .expect("a line about the tools");
    // It stands in the turn of what was asked, and on the screen too.
    assert!(said[..at]
        .iter()
        .any(|item| matches!(item.body, ItemBody::User { .. }) && item.turn == said[at].turn));
    assert!(driver.feed(key).unwrap().items.contains(&said[at]));
    // One that was never to have them says nothing.
    let quiet = conversation(&mut driver, s, dir.path()).await;
    drain_turns(&mut driver, 1).await;
    let said = p.session_log(quiet, None).await.unwrap();
    assert!(!said
        .iter()
        .any(|i| matches!(i.body, ItemBody::Notice { .. })));
    driver.shutdown().await.unwrap();
    p.close().await.unwrap();
}

pub(super) async fn drain_turns(driver: &mut outside::Sessions, goal: usize) {
    use zephium_agents::{SessionEvent, State};
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        let mut ended = 0;
        loop {
            match driver.next().await.unwrap().1 {
                SessionEvent::TurnEnded { .. } => ended += 1,
                SessionEvent::State(State::Ready { .. }) if ended == goal => break,
                _ => {}
            }
        }
    })
    .await
    .unwrap()
}

#[tokio::test]
#[ignore = "measure five concurrent streams and lazy transcript paging"]
async fn five_conversations() {
    use std::time::Instant;
    let (dir, p, s) = setup().await;
    let mut driver = outside::Sessions::new(p.clone(), zephium_agents::HostConfig::Fake);
    let mut keys = vec![];
    let mut feeds = vec![];
    for _ in 0..5 {
        let key = conversation(&mut driver, s, dir.path()).await;
        feeds.push(driver.feed(key).unwrap());
        keys.push(key);
    }
    drain_turns(&mut driver, 5).await;
    let start = Instant::now();
    for _ in 0..1000 {
        for key in &keys {
            driver
                .message(
                    *key,
                    outside::Message {
                        words: "Continue".into(),
                        ..Default::default()
                    },
                )
                .await
                .unwrap();
        }
        drain_turns(&mut driver, 5).await;
        for feed in &mut feeds {
            while feed.events.try_recv().is_ok() {}
        }
    }
    eprintln!("five streams, 5000 turns {:?}", start.elapsed());
    driver.shutdown().await.unwrap();
    let start = Instant::now();
    let p = reopen(&dir, p, s).await;
    eprintln!("reopen {:?}", start.elapsed());
    let start = Instant::now();
    for key in &keys {
        assert_eq!(p.session_log(*key, None).await.unwrap().len(), 50);
    }
    eprintln!("five latest pages {:?}", start.elapsed());
    assert_eq!(p.session_log(keys[0], Some(3)).await.unwrap().len(), 2);
    p.close().await.unwrap();
}

#[tokio::test]
async fn conversation_stages_only_the_selected_picture_and_pages_large_entries() {
    use base64::{engine::general_purpose::STANDARD, Engine};
    use zephium_agents as a;
    let (dir, p, s) = setup().await;
    let mut driver = outside::Sessions::new(p.clone(), a::HostConfig::Fake);
    let key = conversation(&mut driver, s, dir.path()).await;
    drain_turns(&mut driver, 1).await;
    let bytes=STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAEUlEQVR4nGPocFH6D8IMMAYAQuAHtdUA6WUAAAAASUVORK5CYII=").unwrap();
    let outside::ResultItem::Preview { card, .. } = driver
        .publish(key, "sample.png".into(), bytes.clone(), true)
        .await
        .unwrap()
    else {
        panic!()
    };
    let selected = |changed| outside::Message {
        words: "Describe this".into(),
        queue: true,
        selected: vec![outside::Selected {
            card,
            changed,
            words: None,
            quote: None,
        }],
        ..Default::default()
    };
    let changed = p
        .on_worker(move |w| Ok(w.card(s, card)?.changed))
        .await
        .unwrap();
    let mut entry = p.entry(key, 1).await.unwrap().item;
    driver
        .message(
            key,
            outside::Message {
                words: "First".into(),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let queued = driver.message(key, selected(changed)).await.unwrap();
    assert_eq!(queued, a::SendDisposition::Queued);
    let id = crate::admission::session_id(&key.run.to_string()).unwrap();
    let folder = dir.path().join("attachments").join(id.0.to_string());
    let file = std::fs::read_dir(&folder)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(std::fs::read(&file).unwrap(), bytes);
    driver.shutdown().await.unwrap();
    assert!(!file.exists());
    entry.seq = 5;
    entry.body = a::ItemBody::Agent {
        markdown: "x".repeat(90_000),
    };
    p.on_worker(move |w| {
        w.store
            .save_agent_item(key.run, 5, &outside::encode_item(entry)?)?;
        Ok(())
    })
    .await
    .unwrap();
    let p = reopen(&dir, p, s).await;
    assert!(matches!(
        p.session_log(key, None).await.unwrap().last().unwrap().body,
        a::ItemBody::Notice { .. }
    ));
    assert!(
        matches!(p.entry(key,5).await.unwrap().detail,Some(a::ItemBody::Agent{markdown}) if markdown.len()==90_000)
    );
    p.close().await.unwrap();
}

#[tokio::test]
async fn conversation_survives_killing_the_writer_with_a_queued_request() {
    use std::{fs, time::Duration};
    const CHILD: &str = "ZEPHIUM_WRITER_TEST_CHILD";
    if std::env::var_os(CHILD).is_some() {
        let (dir, p, s) = setup().await;
        let mut driver = outside::Sessions::new(p, zephium_agents::HostConfig::Fake);
        let key = conversation(&mut driver, s, dir.path()).await;
        drain_turns(&mut driver, 1).await;
        for words in ["Second draft", "Check facts"] {
            driver
                .message(
                    key,
                    outside::Message {
                        words: words.into(),
                        queue: true,
                        ..Default::default()
                    },
                )
                .await
                .unwrap();
        }
        fs::write(
            dir.path().join("ready.json"),
            serde_json::to_vec(&key).unwrap(),
        )
        .unwrap();
        tokio::time::sleep(Duration::from_secs(30)).await;
        panic!("writer was not killed")
    }
    let scratch = tempfile::tempdir().unwrap();
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "tests::conversation_survives_killing_the_writer_with_a_queued_request",
        ])
        .env(CHILD, "1")
        .env("TMPDIR", scratch.path())
        .env("TEMP", scratch.path())
        .env("TMP", scratch.path())
        .spawn()
        .unwrap();
    let saved = tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            for entry in fs::read_dir(scratch.path()).unwrap().flatten() {
                let folder = entry.path();
                if let Ok(data) = fs::read(folder.join("ready.json"))
                    && let Ok(key) = serde_json::from_slice::<outside::Session>(&data)
                {
                    return (folder, key);
                }
            }
            assert!(child.try_wait().unwrap().is_none());
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await;
    child.kill().unwrap();
    child.wait().unwrap();
    let (path, key) = saved.unwrap();
    let p = ProductService::open(
        path,
        PersistedProfile {
            id: key.scope.profile,
            name: "Example".into(),
            kind: ProfileKind::Named,
        },
        None,
    )
    .await
    .unwrap();
    assert!(!p.session_log(key, None).await.unwrap().is_empty());
    assert!(p.conversations(key.scope).await.unwrap()[0]
        .2
        .unsent
        .iter()
        .any(|q| q == "Check facts"));
    p.close().await.unwrap();
}

#[test]
fn a_session_has_a_short_name() {
    for (words, name) in [
        (
            "Please fix the login form. It fails twice.",
            "Fix the login form",
        ),
        (
            "Add a function to src/list.ts that sorts the entries by the day they were saved",
            "Add a function to src/list.ts that sorts the entries by the day…",
        ),
        (
            "In the reading list, give every entry a day and say which of them have none",
            "In the reading list",
        ),
        ("\n\nсделай список короче", "Сделай список короче"),
        ("Look at https://shop1.example/lamp", "Coding session"),
        ("ok", "Ok"),
        ("", "Coding session"),
        ("Sort\tthe list\rby day", "Sort the list by day"),
    ] {
        assert_eq!(outside::named(words), name);
    }
}

#[tokio::test]
async fn beside_keys_a_session_never_edits_freely() {
    use zephium_agents::{ConfigChange, HostConfig, Launch, ModeId, Provider, StartSpec};
    let (dir, p, s) = setup().await;
    // The usual temporary folder is under AppData on Windows, which no session may edit freely.
    let projects = tempfile::tempdir_in(std::env::current_dir().unwrap()).unwrap();
    let mut agents = outside::Sessions::new(p.clone(), HostConfig::Fake);
    let mut start = async |name: &str, key: bool| {
        let folder = projects.path().join(name);
        std::fs::create_dir(&folder).unwrap();
        if key {
            std::fs::write(folder.join("server.pem"), "").unwrap();
        }
        let spec = StartSpec {
            id: crate::admission::session_id(&ResourceId::generate().to_string()).unwrap(),
            provider: Provider::Codex,
            folder,
            launch: Launch::New { prompt: None },
            model: None,
            effort: None,
            mode: ModeId("ask".into()),
            mcp: None,
            own_setup: false,
            place: Default::default(),
            copy_of: None,
            attachments_dir: dir.path().join("attachments"),
            #[cfg(target_os = "macos")]
            group_record: None,
        };
        let key = agents.start(s, spec, "Tidy".into(), vec![], false).await;
        let mode = |m: &str| ConfigChange::Mode(ModeId(m.into()));
        let key = key.unwrap();
        ["edits", "full_access", "plan"].map(|m| agents.allows(key, &mode(m)))
    };
    assert_eq!(start("plain", false).await, [true, true, true]);
    assert_eq!(start("keys", true).await, [false, false, true]);
    drop(start);
    agents.shutdown().await.unwrap();
    p.close().await.unwrap();
}

#[tokio::test]
async fn copies_and_a_waiting_start_survive_reopening_the_profile() {
    use outside::{CopyError, Place, Sessions};
    use zephium_agents::{HostConfig, Provider};
    let (dir, product, scope) = setup().await;
    let project = tempfile::tempdir().unwrap();
    let file = project.path().join("notes");
    std::fs::write(&file, "before").unwrap();
    let mut driver = Sessions::new(product.clone(), HostConfig::Fake);
    let first = conversation(&mut driver, scope, project.path()).await;
    assert_eq!(
        driver.busy(project.path().into()).await.unwrap()[0].session,
        first
    );
    let cancelled = driver
        .start_after(
            first,
            scope,
            Provider::Codex,
            Place::OwnCopy,
            "Cancelled".into(),
        )
        .await
        .unwrap();
    driver.cancel_waiting(cancelled).await.unwrap();
    let waiting = driver
        .start_after(
            first,
            scope,
            Provider::Codex,
            Place::OwnCopy,
            "Second".into(),
        )
        .await
        .unwrap();
    driver.shutdown().await.unwrap();
    let product = reopen(&dir, product, scope).await;
    let mut driver = Sessions::new(product.clone(), HostConfig::Fake);
    drain_turns(&mut driver, 1).await;
    let rows = product.conversations(scope).await.unwrap();
    let cancelled = &rows.iter().find(|r| r.0 == cancelled).unwrap().2;
    assert!(cancelled.copy.is_none() && cancelled.waiting.is_none());
    let (_, _, saved) = rows.into_iter().find(|r| r.0 == waiting).unwrap();
    assert!(saved.waiting.is_none());
    assert_eq!(saved.place, Place::OwnCopy);
    let copy = saved.copy.unwrap();
    assert_eq!(copy.confined, cfg!(target_os = "macos"));
    assert!(copy.folder.starts_with(dir.path().canonicalize().unwrap()));
    std::fs::write(copy.folder.join("notes"), "after").unwrap();
    let preview = driver.preview_discard(waiting).await.unwrap();
    assert_eq!(
        driver.throw_away(waiting, preview.seen).await,
        Err(CopyError::Busy)
    );
    driver.finish(waiting).await.unwrap();
    driver.shutdown().await.unwrap();
    let product = reopen(&dir, product, scope).await;
    let driver = Sessions::new(product.clone(), HostConfig::Fake);
    assert_eq!(driver.copies().await.unwrap()[0].owner, Some(waiting));
    assert_eq!(std::fs::read(&file).unwrap(), b"before");
    let preview = driver.preview_joining(waiting).await.unwrap();
    driver.join(waiting, preview.seen).await.unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), b"after");
    driver.take_back_join(waiting).await.unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), b"before");
    let preview = driver.preview_discard(waiting).await.unwrap();
    driver.throw_away(waiting, preview.seen).await.unwrap();
    assert!(!copy.folder.exists());
    driver.shutdown().await.unwrap();
    product.close().await.unwrap();
}
