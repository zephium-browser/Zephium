//! Offline walkthrough. All pages, readings, voice input and provider output
//! are scripted. The profile, canvas, cards, runs and task queries are real.
use zephium_agents::{HostConfig, Launch, ModeId, Provider, SessionEvent, StartSpec};
use zephium_core::{
    profiles::ProfileKind,
    resources::{ResourceContent, ResourceDraft, WorkObjectV1},
    session::PersistedProfile,
    work::artifact::{WorkArtifactDataV1 as Data, WorkComparisonAlternative},
};
use zephium_product::{
    outside::{ResultItem, Selected, Sessions},
    *,
};

struct Day {
    store: ProductService,
    scope: Scope,
}
impl Day {
    async fn apply(&self, intent: Intent) -> Result<Operation, Error> {
        let revision = self.store.snapshot(self.scope).await?.revision;
        self.store.submit(self.scope, revision, intent).await
    }
    async fn open(&self, origin: Origin, content: Open) -> Result<CardId, Error> {
        card(self.apply(Intent::Open { origin, content }).await?)
    }
    async fn answer(&self, origin: CardId, title: &str, data: Data) -> Result<CardId, Error> {
        let draft = ResourceDraft {
            title: title.into(),
            pinned: false,
            related: vec![],
            content: ResourceContent::Object {
                object: WorkObjectV1 {
                    version: 1,
                    data,
                    evidence: vec![],
                    provenance: None,
                },
            },
        };
        let op = self.apply(Intent::CreateObject(Box::new(draft))).await?;
        let Some(Change::Resource(id)) = op.changes.first() else {
            return Err(Error::Missing);
        };
        self.open(
            Origin::Card(origin),
            Open::Reference {
                title: title.into(),
                kind: CardKind::Answer(*id),
            },
        )
        .await
    }
    async fn prefer(&self, id: CardId, priority: &str) -> Result<String, Error> {
        let View::Card(Some(card)) = self.store.read(self.scope, Query::Card(id)).await? else {
            return Err(Error::Missing);
        };
        let CardKind::Answer(key) = card.kind else {
            return Err(Error::Invalid);
        };
        let View::Resource(resource) = self.store.read(self.scope, Query::Resource(key)).await?
        else {
            return Err(Error::Missing);
        };
        let ResourceContent::Object { object } = resource.draft.content else {
            return Err(Error::Invalid);
        };
        let Data::Comparison { alternatives, .. } = object.data else {
            return Err(Error::Invalid);
        };
        alternatives
            .into_iter()
            .find(|row| row.values.iter().any(|value| value == priority))
            .map(|row| row.name)
            .ok_or(Error::Missing)
    }

    async fn space(&mut self, name: &str, workspace: Intent) -> Result<(), Error> {
        self.scope.workspace = None;
        self.scope.space = SpaceId::generate();
        self.apply(Intent::SaveSpace(Space {
            id: self.scope.space,
            name: name.into(),
            order: 0,
            look: Default::default(),
            context: String::new(),
        }))
        .await?;
        self.scope.workspace = self.apply(workspace).await?.workspace;
        Ok(())
    }
}

fn card(op: Operation) -> Result<CardId, Error> {
    op.changes
        .into_iter()
        .find_map(|v| match v {
            Change::Card(_, id) => Some(id),
            _ => None,
        })
        .ok_or(Error::Missing)
}
fn page(title: &str, path: &str) -> Open {
    Open::Page {
        title: title.into(),
        url: format!("https://example.org/{path}"),
    }
}
// A small, self-contained animated canvas fixture. A clear code before
// each pixel keeps every GIF code three bits wide.
fn image(version: u8) -> Vec<u8> {
    let mut gif = b"GIF89a".to_vec();
    gif.extend([
        96, 0, 54, 0, 0x81, 0, 0, 18, 24, 44, 68, 85, 111, 67, 211, 194, 249, 185, 85,
    ]);
    for frame in 0..12 {
        gif.extend([
            0x21, 0xf9, 4, 0, 8, 0, 0, 0, 0x2c, 0, 0, 0, 0, 96, 0, 54, 0, 0, 2,
        ]);
        let mut data = Vec::new();
        let mut bits = 0_u16;
        let mut n = 0;
        let mut code = |v: u8| {
            bits |= u16::from(v) << n;
            n += 3;
            if n >= 8 {
                data.push(bits as u8);
                bits >>= 8;
                n -= 8;
            }
        };
        for y in 0..54_i32 {
            for x in 0..96_i32 {
                let left = 6 + frame * 4;
                let pixel = if (left..left + 32).contains(&x) && (15..39).contains(&y) {
                    if y < 20 {
                        version % 2 + 2
                    } else {
                        1
                    }
                } else if version > 1 && x % 8 == 0 && y % 8 == 0 {
                    1
                } else {
                    0
                };
                code(4);
                code(pixel);
            }
        }
        code(5);
        if n > 0 {
            data.push(bits as u8)
        }
        for chunk in data.chunks(255) {
            gif.push(chunk.len() as u8);
            gif.extend(chunk);
        }
        gif.push(0);
    }
    gif.push(0x3b);
    gif
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Error> {
    let dir = tempfile::tempdir().map_err(|_| Error::Unavailable)?;
    let profile = || PersistedProfile {
        id: 1.into(),
        kind: ProfileKind::Named,
        name: "Offline example".into(),
    };
    let mut day = Day {
        store: ProductService::open(dir.path().into(), profile(), None).await?,
        scope: Scope {
            profile: profile().id,
            space: 0.into(),
            workspace: None,
        },
    };
    day.space("Personal", Intent::Today).await?;
    let workflow = ResourceId::generate();
    day.apply(Intent::SaveWorkflow(Workflow {
        id: workflow,
        name: "Morning".into(),
        command: "/morning".into(),
        steps: vec![Step::Visit("https://example.org/updates".into())],
        collects: vec![],
        schedule: None,
    }))
    .await?;
    let op = day
        .apply(Intent::StartRun {
            owner: Owner::Workflow(workflow),
            title: "Morning".into(),
            cards: vec![],
        })
        .await?;
    let run = op
        .changes
        .iter()
        .find_map(|c| {
            if let Change::Task(id) = c {
                Some(*id)
            } else {
                None
            }
        })
        .ok_or(Error::Missing)?;
    let summary = "MRR $4,200 · 3 new issues · 4 comments worth answering";
    day.apply(Intent::SetRun {
        run,
        state: TaskState::NeedsYou,
        result: Some(ResultBoard {
            shows: vec![],
            came: None,
            picture: None,
            summary: summary.into(),
            pieces: vec![],
        }),
    })
    .await?;
    day.open(
        Origin::Field,
        Open::Reference {
            kind: CardKind::WorkflowBoard(workflow),
            title: "Morning".into(),
        },
    )
    .await?;
    let View::NeedsMe(needs) = day.store.read(day.scope, Query::NeedsMe).await? else {
        return Err(Error::Missing);
    };
    assert!(needs.contains(&Attention::Decision(run)));
    println!("Today   /morning   {summary}\nReview reply · Can you show the drawing code?\nYou · Yes, I’ll include it in Friday’s video. (simulated)");
    day.apply(Intent::SetRun {
        run,
        state: TaskState::Done,
        result: Some(ResultBoard {
            shows: vec![],
            came: None,
            picture: None,
            summary: summary.into(),
            pieces: vec![],
        }),
    })
    .await?;
    day.apply(Intent::Reviewed(run)).await?;

    day.space(
        "Making videos",
        Intent::CreateWorkspace("GPUI video".into()),
    )
    .await?;
    let scope = day.scope;
    let idea = "What changes when the canvas is drawn in Rust?";
    let note = card(
        day.store
            .edit(
                scope,
                day.store.snapshot(scope).await?.revision,
                CanvasEdit::Note {
                    note: None,
                    text: idea.into(),
                },
            )
            .await?,
    )?;
    println!("\nMaking videos  /  GPUI video\nFirst idea   {idea}");
    let search = day.open(Origin::Field, Open::Search("gpui".into())).await?;
    day.apply(Intent::SearchFinished{card:search,results:serde_json::json!({"v":1,"topics":["project","documentation","users","videos","images"]}).to_string()}).await?;
    let pics = (1..=3)
        .map(|i| {
            (
                Open::Picture {
                    title: format!("Reference {i}.gif"),
                    url: format!("https://example.org/{i}.gif"),
                    bytes: image(i).into(),
                },
                None,
            )
        })
        .collect();
    day.open(Origin::Search(search), Open::Batch(pics)).await?;
    let first = day
        .open(Origin::Search(search), page("GPUI project", "project"))
        .await?;
    let second = day
        .open(Origin::Search(search), page("Tauri documentation", "docs"))
        .await?;
    println!(
        "Search   gpui · project, docs, users, videos, images\nKept 3 images and 2 source pages."
    );
    let answer = day
        .answer(
            search,
            "Which fits a canvas?",
            Data::Comparison {
                criteria: vec!["Drawing".into(), "Reuse".into()],
                alternatives: vec![
                    WorkComparisonAlternative {
                        name: "GPUI".into(),
                        values: vec!["Native rendering".into(), "Rust views".into()],
                    },
                    WorkComparisonAlternative {
                        name: "Tauri".into(),
                        values: vec!["WebView".into(), "Web components".into()],
                    },
                ],
            },
        )
        .await?;
    for from in [first, second] {
        day.apply(Intent::Connect {
            from,
            to: answer,
            connected: true,
        })
        .await?;
    }
    println!("Comparison · GPUI project and Tauri documentation");
    for priority in ["Native rendering", "Web components"] {
        println!(
            "Prioritize {priority} → {}",
            day.prefer(answer, priority).await?
        );
    }

    let mut agents = Sessions::new(day.store.clone(), HostConfig::Fake);
    let spec = StartSpec {
        id: zephium_agents::SessionId(u128::from_be_bytes(ResourceId::generate().bytes()).into()),
        provider: Provider::Codex,
        folder: dir.path().into(),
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
    let View::Card(Some(script)) = day.store.read(scope, Query::Card(note)).await? else {
        return Err(Error::Missing);
    };
    let intro = agents
        .start(
            scope,
            spec,
            "Animate a short intro".into(),
            vec![Selected {
                words: None,
                card: note,
                changed: script.changed,
                quote: None,
            }],
            false,
        )
        .await?;
    while !matches!(agents.next().await?.1, SessionEvent::TurnStarted { .. }) {}
    for pass in 1..=2 {
        if let ResultItem::Preview { version, .. } = agents
            .publish(intro, "Intro.gif".into(), image(pass), true)
            .await?
        {
            println!("Codex · Intro preview, version {version}");
        }
    }
    let app = ResourceId::generate();
    day.apply(Intent::SaveApp(App {
        id: app,
        title: "Videos".into(),
        url: "https://example.org/videos".into(),
        order: 0,
    }))
    .await?;
    let video = day
        .open(Origin::App(app), page("Reference video", "video"))
        .await?;
    agents
        .page_used(intro, video, day.store.snapshot(scope).await?.revision)
        .await?;
    println!("Videos · added a reference to the workspace.");
    let arguments = vec![
        "Draw and hit-test in the same coordinate system.".to_owned(),
        "Reuse the existing editor when web content matters most.".to_owned(),
    ];
    day.answer(
        note,
        "Two strongest arguments",
        Data::Document {
            paragraphs: arguments.clone(),
            formatted: None,
        },
    )
    .await?;
    println!(
        "Voice · two points beside your script\n  {}",
        arguments.join("\n  ")
    );
    let id = ResourceId::generate();
    let friday = "2026-12-18".parse().map_err(|_| Error::Invalid)?;
    let task = Task {
        id,
        title: "Record the GPUI video".into(),
        notes: "Start with the animation.".into(),
        due: Some(friday),
        due_time: None,
        deadline: None,
        repeat: None,
        project: None,
        plan: Default::default(),
        context: TaskContext {
            owner: Owner::Person,
            workspace: scope.workspace,
            cards: vec![note, answer, intro.card],
            source: None,
            watch: None,
        },
        state: TaskState::Ready,
        run: false,
        review: false,
    };
    day.store
        .save_task(scope, day.store.snapshot(scope).await?.revision, task, 1)
        .await?;
    println!("Friday · Record the GPUI video");
    while !matches!(agents.next().await?.1, SessionEvent::TurnEnded { .. }) {}
    agents.shutdown().await?;
    let before = day.store.snapshot(scope).await?.canvas;
    day.store.close().await?;
    let store = ProductService::open(dir.path().into(), profile(), None).await?;
    let View::Task(task) = store
        .read(
            Scope {
                workspace: None,
                ..scope
            },
            Query::Task(id),
        )
        .await?
    else {
        return Err(Error::Missing);
    };
    let restored = store
        .snapshot(Scope {
            workspace: task.context.workspace,
            ..scope
        })
        .await?
        .canvas;
    assert_eq!(before, restored);
    let canvas = restored.ok_or(Error::Missing)?;
    let View::NeedsMe(needs) = store.read(scope, Query::NeedsMe).await? else {
        return Err(Error::Missing);
    };
    assert!(needs.contains(&Attention::Review(intro.run)));
    let (results, steps) = store.session_results(intro).await?;
    let previews = results
        .iter()
        .filter(|r| matches!(r, ResultItem::Preview { .. }))
        .count();
    assert_eq!(previews, 2);
    assert!(!store.session_log(intro, None).await?.is_empty());
    println!(
        "\nTwo days later · {}\n{} reopened with {} cards.",
        task.title,
        canvas.workspace.name,
        canvas.cards.len()
    );
    println!(
        "Ready to review · Intro, {previews} previews · {}",
        steps.last().ok_or(Error::Missing)?
    );
    store.close().await
}
