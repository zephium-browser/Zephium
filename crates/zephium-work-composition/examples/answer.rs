//! Offline replay. All prices and page observations are scripted.
use serde_json::json;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
};
use tokio::sync::watch;
use zephium_app::{
    product::{CardKind, Intent, ProductService, Query, ResourceId, Scope, Space, TaskState, View},
    work_lead::{workspace::*, LeadModel},
};
use zephium_core::{profiles::ProfileKind, session::PersistedProfile, work::model::*};

struct Script(AtomicUsize);
impl WorkModelClient for Script {
    fn call<'a>(
        &'a self,
        request: WorkModelRequest,
        events: &'a (dyn Fn(WorkModelEvent) + Send + Sync),
    ) -> WorkModelFuture<'a> {
        Box::pin(async move {
            let i = self.0.fetch_add(1, Ordering::SeqCst);
            let publish = |id: u16, part| ("publish", json!({"block":{"id":id,"part":part}}));
            let option = |source: u16, text: &str| {
                json!({
                    "name":{"text":text,"source":source},
                    "eligible":[{"field":"price"},{"control":2},"le"],
                    "score":[{"field":"resolution"}]
                })
            };
            let point = |source: u16, text: &str, number: i64| {
                json!({
                    "label":{"text":text,"source":source},
                    "value":[{"control":2},{"value":{"source":source,"number":number}},"sub"]
                })
            };
            let (name, arguments) = match i {
                0 => (
                    "web_fetch",
                    json!({"url":"https://cameras.example.org/a7c-ii"}),
                ),
                1 => publish(
                    1,
                    json!({"kind":"text","sources":[1],"text":"A7C II gives 33 MP for cropping. Checking a lower-cost body."}),
                ),
                2 => (
                    "web_fetch",
                    json!({"url":"https://cameras.example.org/a7-iii"}),
                ),
                3 => publish(
                    2,
                    json!({"kind":"control","label":"Body budget (USD)","input":{"range":{"min":1000,"max":3000,"step":100}},"value":2400}),
                ),
                4 => publish(
                    3,
                    json!({"kind":"comparison","fields":["price","resolution"],"options":[option(1,"A7C II"),option(2,"A7 III")]}),
                ),
                5 => publish(
                    4,
                    json!({"kind":"chart","unit":"USD left","points":[point(1,"A7C II",2199),point(2,"A7 III",1499)]}),
                ),
                6 => publish(
                    1,
                    json!({"kind":"text","sources":[1,2],"text":"For cropping, the A7C II adds 9 MP for $700. The A7 III saves that money for a lens. Prices cover bodies only."}),
                ),
                7 => ("finish", json!({})),
                _ => return Err(WorkModelError::Protocol),
            };
            if !request.tools.iter().any(|t| t.name == name) {
                return Err(WorkModelError::BadRequest);
            }
            let tool = WorkModelToolCall {
                id: i.to_string(),
                name: name.into(),
                arguments,
            };
            events(WorkModelEvent::ToolCall(tool.clone()));
            Ok(WorkModelOutcome {
                stop: WorkModelStop::ToolUse,
                usage: WorkModelUsage::default(),
                assistant: vec![WorkModelPart::ToolCall(tool)],
            })
        })
    }
}

fn model(client: Arc<Script>) -> LeadModel {
    LeadModel {
        client,
        entry: WorkModelEntry {
            id: "replay".into(),
            display_name: "Replay".into(),
            model: WorkModelRef {
                provider: WorkModelProvider::Cloud,
                wire: WorkModelWire::ChatCompletions,
                model: "script".into(),
            },
            roles: vec![WorkModelRole::Lead],
            recommended: false,
            context_window: 128000,
            max_output: 4096,
            price: None,
            supports: WorkModelSupports {
                tools: true,
                vision: false,
                prompt_cache: false,
                reasoning: false,
                native_search: false,
            },
        },
    }
}

struct Fixture {
    product: ProductService,
    directory: PathBuf,
}
impl Host for Fixture {
    async fn read(&self, key: Key, mode: ReadMode, selection: Selection) -> Result<Reading> {
        if mode != ReadMode::Public {
            return Err(Error::Invalid);
        }
        let View::Card(Some(card)) = self
            .product
            .read(key.scope(), Query::Card(selection.card))
            .await?
        else {
            return Err(Error::Missing);
        };
        let CardKind::Page(page) = card.kind else {
            return Err(Error::Invalid);
        };
        let View::Page { url, .. } = self.product.read(key.scope(), Query::Page(page)).await?
        else {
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
        let name = if url.ends_with("/a7c-ii") {
            "A7C II"
        } else {
            "A7 III"
        };
        Ok(Reading {
            detail: Some(Detail::Product(name.into())),
            text: text.into(),
            actions: vec![],
        })
    }
    async fn perform(&self, _: Key, _: Job, _: watch::Receiver<bool>) -> Result<String> {
        Err(Error::Invalid)
    }
}

// Immutable generations in a fresh directory, for this single-run replay.
impl Checkpoints for Fixture {
    async fn load(&self, key: Key) -> Result<Vec<u8>> {
        let directory = self.directory.clone();
        tokio::task::spawn_blocking(move || {
            let mut last = None;
            for n in 1..=256 {
                let path = directory.join(format!("{}-{n}", key.run));
                if !path.is_file() {
                    break;
                }
                last = Some(path);
            }
            std::fs::read(last.ok_or(Error::Missing)?).map_err(|_| Error::Unavailable)
        })
        .await
        .map_err(|_| Error::Unavailable)?
    }
    async fn replace(&self, key: Key, previous: u64, bytes: Vec<u8>) -> Result<()> {
        let path = self.directory.join(format!("{}-{}", key.run, previous + 1));
        tokio::task::spawn_blocking(move || {
            use std::io::Write;
            let mut file = std::fs::File::create_new(path).map_err(|_| Error::Stale)?;
            file.write_all(&bytes).map_err(|_| Error::Unavailable)
        })
        .await
        .map_err(|_| Error::Unavailable)?
    }
}

fn show(events: Vec<Event>, run: &Run<Fixture>) -> Result<()> {
    for event in events {
        match event {
            Event::Card(_, CardKind::AgentSession(_)) => println!("Card · Camera research"),
            Event::Card(_, CardKind::Page(_)) => println!("Card · Product page"),
            Event::Card(_, CardKind::Answer(_)) => println!("Card · Answer"),
            Event::Step(Activity::Read(_, s)) => println!("{} [{s}]", run.source(s)?.summary()),
            Event::Part(b, output) => {
                print!("Part {} · ", b.id);
                match (b.part, output) {
                    (Part::Text { text, sources, .. }, _) => println!("{text} {sources:?}"),
                    (Part::Control { label, value, .. }, _) => println!("{label} {value}"),
                    (Part::Chart { points, unit, .. }, Output::Chart(values)) => {
                        println!("{unit}");
                        for (p, n) in points.iter().zip(values) {
                            println!("  {} {n:+} [{}]", p.label.text, p.label.source);
                        }
                    }
                    (_, Output::Comparison { rows, recommended }) => {
                        println!("Ranked by resolution within budget");
                        for row in rows {
                            let tag = if recommended == Some(row.name.source) {
                                " · recommended"
                            } else if !row.eligible {
                                " · over budget"
                            } else {
                                ""
                            };
                            println!(
                                "  {} · {} · {} [{}]{tag}",
                                row.name.text,
                                row.values[0].text,
                                row.values[1].text,
                                row.name.source
                            );
                        }
                    }
                    _ => return Err(Error::Invalid),
                }
            }
            Event::Step(Activity::Refused) => return Err(Error::Invalid),
            _ => {}
        }
    }
    Ok(())
}

async fn replay(directory: PathBuf) -> Result<()> {
    let profile = PersistedProfile {
        id: 1.into(),
        kind: ProfileKind::Named,
        name: "Replay".into(),
    };
    let product = ProductService::open(directory.clone(), profile.clone(), None).await?;
    let mut scope = Scope {
        profile: 1.into(),
        space: 2.into(),
        workspace: None,
    };
    let op = product
        .submit(
            scope,
            0,
            Intent::SaveSpace(Space {
                id: scope.space,
                name: "Studio".into(),
                order: 0,
                look: Default::default(),
                context: String::new(),
            }),
        )
        .await?;
    scope.workspace = product
        .submit(
            scope,
            op.revision,
            Intent::CreateWorkspace("Camera test".into()),
        )
        .await?
        .workspace;
    let service = RunService::new(
        product.clone(),
        Arc::new(Fixture {
            product: product.clone(),
            directory: directory.clone(),
        }),
    );
    let script = Arc::new(Script(AtomicUsize::new(0)));
    let lead = model(script.clone());
    println!("Scripted camera evidence · illustrative prices");
    let mut run = service
        .start(
            scope,
            Request {
                words: "Compare the A7C II and A7 III for cropping at a body budget of 2400 USD."
                    .into(),
                selected: vec![],
                workspace: false,
                workflows: vec![],
            },
        )
        .await?;
    while run.answer().blocks().len() < 3 {
        show(run.advance(&lead).await?, &run)?;
    }
    let key = run.key();
    let (answer, _) = run.answer_card().ok_or(Error::Missing)?;
    drop(run);
    drop(service);
    product.close().await?;

    let product = ProductService::open(directory.clone(), profile, None).await?;
    let service = RunService::new(
        product.clone(),
        Arc::new(Fixture {
            product: product.clone(),
            directory,
        }),
    );
    let mut saved = service.resume(key).await?;
    while saved.status_now() != TaskState::Done {
        show(saved.advance(&lead).await?, &saved)?;
    }
    let before = service.document(scope, answer).await?;
    if !matches!(
        before.outputs.get(&3),
        Some(Output::Comparison {
            recommended: Some(1),
            ..
        })
    ) {
        return Err(Error::Invalid);
    }
    let calls = script.0.load(Ordering::SeqCst);
    println!("\nBudget moved to 1600 USD · changed parts");
    show(saved.adjust(2, 1600).await?, &saved)?;
    let after = service.document(scope, answer).await?;
    if !matches!(
        after.outputs.get(&3),
        Some(Output::Comparison {
            recommended: Some(2),
            ..
        })
    ) || !matches!(after.outputs.get(&4),Some(Output::Chart(values)) if values==&[-599,101])
        || script.0.load(Ordering::SeqCst) != calls
    {
        return Err(Error::Invalid);
    }
    println!(
        "Additional model calls · {}",
        script.0.load(Ordering::SeqCst) - calls
    );
    product.close().await?;
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let path = std::env::temp_dir().join(format!("camera-{}", ResourceId::generate()));
    std::fs::create_dir(&path).map_err(|_| Error::Unavailable)?;
    let result = replay(path.clone()).await;
    std::fs::remove_dir_all(path).map_err(|_| Error::Unavailable)?;
    result
}
