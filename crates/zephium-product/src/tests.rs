use super::*;
use connected::{Grant, WorkspaceControl};
use serde_json::json;
use std::sync::Arc;
use zephium_control::{
    auth::Token,
    catalog::{types::Profile, Name},
    files::ControlFiles,
    ports::{Caller, ClientKind, ClientRegistry},
    server::Server,
    testing::{self, FakePairing, MemoryRegistry},
    wire::{ClientInfo, Error as Refusal, Hello, PROTOCOL},
    ScopeSet,
};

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
async fn connections_cannot_cross_spaces_or_keep_a_withdrawn_grant() {
    let (dir, product, s) = setup().await;
    let (control, mut runs) = WorkspaceControl::new(s.profile, product.clone(), authority::admit);
    let registry = Arc::new(MemoryRegistry::default());
    let token = Token::generate().unwrap();
    let id = ResourceId::generate().to_string();
    let profile = Profile {
        id: s.profile.to_string(),
        name: "Example".into(),
    };
    registry.add_profile(profile.clone());
    registry
        .register(
            Caller {
                client: id.clone(),
                kind: ClientKind::Cli,
                label: "Test".into(),
                profile,
                scopes: ScopeSet::command_line(true),
                task: None,
                space: None,
                session: None,
                permission_tool: false,
            },
            token.digest(),
        )
        .unwrap();
    let files = ControlFiles::open(dir.path().join("control"), true).unwrap();
    let server = Arc::new(Server::new(
        registry,
        Arc::new(control.clone()),
        Arc::new(FakePairing(mpsc::channel(1).0)),
        files,
    ));
    let client = testing::connect(
        server,
        Hello {
            protocol: PROTOCOL,
            profile: None,
            client: ClientInfo {
                kind: ClientKind::Cli,
                name: "zephium".into(),
                version: "1".into(),
            },
            token: Some(token),
            pair: None,
        },
    )
    .await
    .unwrap();
    assert!(client.access().borrow().as_ref().unwrap().workspace);
    let list = || client.call(Name::WorkspaceInspect, json!({"request":{"op":"spaces"}}));
    assert_eq!(list().await.unwrap()["rows"], json!([]));
    let workflow = ResourceId::generate();
    product
        .submit(
            s,
            2,
            Intent::SaveWorkflow(Workflow {
                id: workflow,
                command: "/daily".into(),
                name: "Daily".into(),
                steps: vec![Step::Visit("https://example.org".into())],
                collects: vec![],
                schedule: None,
            }),
        )
        .await
        .unwrap();
    let grant = Grant {
        client: id.clone(),
        space: s.space,
        change: true,
        pages: false,
        workflows: vec![workflow],
    };
    control.grant(grant.clone()).await.unwrap();
    assert_eq!(list().await.unwrap()["rows"][0]["id"], json!(s.space));
    assert_eq!(
        client.call(Name::TasksList, json!({})).await,
        Err(Refusal::Scope)
    );
    let cards = |space: SpaceId| {
        client.call(
            Name::WorkspaceInspect,
            json!({"request":{"op":"cards","space":space,"workspace":s.workspace}}),
        )
    };
    assert_eq!(cards(3.into()).await, Err(Refusal::Scope));
    let rev = cards(s.space).await.unwrap()["revision"].clone();
    let write = || {
        client.call(Name::WorkspaceChange,json!({"space":s.space,"workspace":s.workspace,"revision":rev,"request":{"op":"note","text":"First line"}}))
    };
    let result = write().await.unwrap();
    assert_eq!(write().await, Err(Refusal::Conflict));
    let read=client.call(Name::WorkspaceInspect,json!({"request":{"op":"note","space":s.space,"workspace":s.workspace,"card":result["rows"][0]["id"]}})).await.unwrap();
    assert_eq!(read["rows"][0]["text"], "First line");
    let proposal = product
        .propose(
            s,
            Proposal::Learn(Learning {
                text: "New title".into(),
                source: "Script".into(),
                by: Owner::Agent,
                applies: AppliesTo::Space(s.space),
                links: vec![],
            }),
        )
        .await
        .unwrap();
    let op = product.decide(s, proposal, true).await.unwrap().unwrap();
    let changed = client
        .call(
            Name::WorkspaceWatch,
            json!({"space":s.space,"workspace":s.workspace,"after":read["revision"]}),
        )
        .await
        .unwrap();
    assert_eq!(changed["revision"], op.revision);
    let queued=client.call(Name::WorkspaceChange,json!({"space":s.space,"workspace":s.workspace,"revision":op.revision,"request":{"op":"run","workflow":workflow}})).await.unwrap();
    assert_eq!(queued["rows"][0]["state"], "queued");
    let run = runs.try_recv().unwrap();
    let watch = client.call(
        Name::WorkspaceWatch,
        json!({"space":s.space,"workspace":s.workspace,"after":op.revision}),
    );
    let revoke = async {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        control.revoke(id, s.space).unwrap();
    };
    let (response, _) = tokio::join!(watch, revoke);
    assert_eq!(response, Err(Refusal::Scope));
    assert_eq!(
        run.drive(|_, _, _| async { panic!("ran after revocation") })
            .await,
        Err::<(), _>(Refusal::Scope)
    );
    assert_eq!(cards(s.space).await, Err(Refusal::Scope));
    assert!(control.grants().unwrap().is_empty());
    drop(client);
    product.close().await.unwrap();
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
        p.add_skill(
            scope,
            name.into(),
            "Use with notes.".into(),
            "Write clear titles.".into(),
        )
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
