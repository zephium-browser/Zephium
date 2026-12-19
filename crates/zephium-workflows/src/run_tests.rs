use super::*;
use image::{DynamicImage, ImageFormat};
use zephium_core::{profiles::ProfileKind, session::PersistedProfile};

fn grab(scope: Scope, name: &str, price: &str) -> Grab {
    let mut png = std::io::Cursor::new(vec![]);
    DynamicImage::new_rgba8(20, 10)
        .write_to(&mut png, ImageFormat::Png)
        .unwrap();
    let region = serde_json::from_value(serde_json::json!({
        "anchor":{"frames":[],"tag":"div","id":name,"label":name,"heading":"Harvest","path":"div.1"},
        "token":1,"text":price,"rows":[],"masks":[],
        "tile":{"row":0,"col":0,"rows":1,"cols":1},
        "rect":{"x":0,"y":0,"width":20,"height":10,"viewport":800,"scroll_x":0,"scroll_y":0}
    })).unwrap();
    Grab::new(
        scope.profile,
        "https://farm.example/fruit",
        region,
        png.into_inner(),
        None,
    )
    .unwrap()
}

#[tokio::test]
async fn partial_refresh_keeps_the_other_picture_and_date_and_stops_before_a_write() {
    let root = tempfile::tempdir().unwrap();
    let mut scope = Scope {
        profile: ProfileId::generate(),
        space: SpaceId::generate(),
        workspace: None,
    };
    let store = ProductService::open(
        root.path().to_owned(),
        PersistedProfile {
            id: scope.profile,
            name: "Local".into(),
            kind: ProfileKind::Named,
        },
        None,
    )
    .await
    .unwrap();
    let op = store
        .submit(
            scope,
            0,
            Intent::SaveSpace(Space {
                id: scope.space,
                name: "Studio".into(),
                order: 0,
                look: Default::default(),
                context: "".into(),
            }),
        )
        .await
        .unwrap();
    let today = store
        .submit(scope, op.revision, Intent::Today)
        .await
        .unwrap();
    scope.workspace = today.workspace;
    let pears = grab(scope, "Pears", "$50");
    let apples = grab(scope, "Apples", "$70");
    let workflow = Workflow {
        id: ResourceId::generate(),
        name: "Fruit".into(),
        command: "/fruit".into(),
        steps: vec![
            Step::Read(pears.at.clone()),
            Step::Read(apples.at.clone()),
            Step::Action {
                at: PagePlace {
                    url: pears.at.url.clone(),
                    selector: "#send".into(),
                    quote: "Send".into(),
                },
                description: "Send list".into(),
            },
        ],
        collects: vec![
            Collection {
                id: ResourceId::generate(),
                name: "Pears".into(),
                at: pears.at.clone(),
            },
            Collection {
                id: ResourceId::generate(),
                name: "Apples".into(),
                at: apples.at.clone(),
            },
        ],
        schedule: None,
    };
    let id = workflow.id;
    let p = workflow.collects[0].id;
    let a = workflow.collects[1].id;
    let receipt = store
        .submit(
            scope,
            today.revision,
            Intent::SaveWorkflow(workflow.clone()),
        )
        .await
        .unwrap();
    let mut first = Journal::begin(&store, scope, id, receipt.revision, None, None)
        .await
        .unwrap();
    first.put(p, pears).await.unwrap();
    first.put(a, apples).await.unwrap();
    let mut old = first.finish(false).await.unwrap().board.pieces.remove(1);
    old.stale = true;
    let base = store.snapshot(scope).await.unwrap().revision;
    let mut run = Journal::begin(&store, scope, id, base, None, None)
        .await
        .unwrap();
    assert!(matches!(
        Journal::begin(&store, scope, id, run.revision, None, None).await,
        Err(Error::Conflict)
    ));
    run.put(p, grab(scope, "Pears", "$48")).await.unwrap();
    let View::RunResult(board) = store.read(scope, Query::RunResult(run.run)).await.unwrap() else {
        panic!()
    };
    assert_eq!(board.pieces[0].value, "$48");
    assert_eq!(board.pieces[1], old);
    assert_eq!(
        store.read(scope, Query::Piece(p)).await.unwrap(),
        View::Piece(board.pieces[0].clone())
    );
    let mut forged = board;
    forged.pieces[1].value = "$9".into();
    assert_eq!(
        store
            .submit(
                scope,
                run.revision,
                Intent::SetRun {
                    run: run.run,
                    state: TaskState::Running,
                    result: Some(forged)
                }
            )
            .await,
        Err(zephium_core::product::Error::Invalid)
    );

    let mut changed = workflow.clone();
    changed.steps[2] = Step::Ask {
        url: "https://farm.example/fruit".into(),
        name: "Enter code".into(),
    };
    assert!(Approval::exact(scope, &changed, 2).is_err());
    let approval = Approval::exact(scope, &workflow, 2).unwrap();
    assert!(!approval.covers(scope, &changed, 2));
    assert!(!approval.covers(scope, &workflow, 1));
    let other = Scope {
        profile: ProfileId::generate(),
        ..scope
    };
    let grants = [Approval::exact(other, &workflow, 2).unwrap()];
    let (send, mut receive) = mpsc::channel(1);
    let (_stop, mut cancel) = watch::channel(false);
    let (decision, ()) = tokio::join!(run.decision(2, &grants, &send, &mut cancel), async {
        let pause = receive.recv().await.unwrap();
        let View::Task(task) = store.read(scope, Query::Task(pause.run)).await.unwrap() else {
            panic!()
        };
        assert_eq!(task.state, TaskState::NeedsYou);
        assert!(pause.reply.send(Decision::Cancel).is_ok());
    });
    assert!(matches!(decision, Ok(Decision::Cancel)));
    let outcome = run.finish(true).await.unwrap();
    assert_eq!(outcome.repoint, vec![a]);
    let View::WindowTasks(rows) = store.read(scope, Query::WindowTasks).await.unwrap() else {
        panic!()
    };
    let finished = rows
        .iter()
        .filter_map(|row| row.outcome.as_ref())
        .collect::<Vec<_>>();
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0].line, "Updated Pears and 1 more");
    assert!(finished[0].picture.is_some());
    assert!(rows
        .iter()
        .any(|row| row.task.id == outcome.run && row.outcome.is_none()));
    assert_eq!(
        store.read(scope, Query::Piece(a)).await.unwrap(),
        View::Piece(old)
    );
    assert_eq!(
        store.read(scope, Query::Piece(p)).await.unwrap(),
        View::Piece(outcome.board.pieces[0].clone())
    );
    store.close().await.unwrap();
}
