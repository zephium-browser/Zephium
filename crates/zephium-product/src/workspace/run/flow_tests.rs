//! A whole question with a scripted model and a scripted web: what overlaps,
//! what is kept, and what a word from the person changes.
use super::*;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Mutex,
};
use zephium_core::{profiles::ProfileKind, session::PersistedProfile, work::model::*};

mod network;
mod replay;

/// Serves a search with six results; each page takes a moment.
struct Web {
    product: ProductService,
    reading: AtomicUsize,
    most: AtomicUsize,
    read: Mutex<Vec<String>>,
    /// How opened pages come to stand, the first one first.
    stands: Mutex<Vec<Shown>>,
}

impl Checkpoints for Web {
    async fn load(&self, key: Key) -> Result<Vec<u8>> {
        self.product.load(key).await
    }
    async fn replace(&self, key: Key, previous: u64, bytes: Vec<u8>) -> Result<()> {
        self.product.replace(key, previous, bytes).await
    }
}

impl Host for Web {
    async fn read(&self, _: Key, _: ReadMode, _: Selection) -> Result<Reading> {
        let text = (0..6)
            .map(|i| format!("Kettle test {i} https://site{i}.example.com/kettle | from ${i}9\n"))
            .collect();
        Ok(Reading {
            detail: None,
            text,
            actions: vec![],
        })
    }
    async fn perform(&self, _: Key, _: Job, _: watch::Receiver<bool>) -> Result<String> {
        Err(Error::Invalid)
    }
    fn reads_results(&self) -> bool {
        true
    }
    fn present(&self, _: Key, _: CardId) -> impl Future<Output = Shown> + Send + 'static {
        let shown = self.stands.lock().unwrap().pop();
        async move {
            tokio::time::sleep(Duration::from_millis(400)).await;
            shown.unwrap_or(Shown::Clear)
        }
    }
    async fn picture(&self, _: Key, _: String) -> Result<Vec<u8>> {
        use base64::Engine as _;
        tokio::time::sleep(Duration::from_millis(50)).await;
        Ok(base64::engine::general_purpose::STANDARD
            .decode(DOT)
            .unwrap())
    }
    async fn read_result(&self, _: Key, _: Option<CardId>, url: String) -> Result<Found> {
        self.read.lock().unwrap().push(url.clone());
        let now = self.reading.fetch_add(1, Ordering::SeqCst) + 1;
        self.most.fetch_max(now, Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(300)).await;
        self.reading.fetch_sub(1, Ordering::SeqCst);
        let n = url.as_bytes()[12] - b'0';
        if n == 1 {
            return Err(Error::Unavailable);
        }
        Ok(Found {
            title: format!("Kettle {n} tested"),
            dated: Some("2026-11-02".into()),
            picture: Some(format!("https://site{n}.example.com/kettle.gif")),
            passages: vec![Passage {
                heading: false,
                text: format!(
                    "Kettle {n} costs ${n}9.50 and boils in {n} minutes. {}",
                    "It was tested for a month in a small kitchen. ".repeat(6)
                ),
            }],
        })
    }
}

/// The smallest picture there is.
const DOT: &str = "R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7";

type Reply = (u64, Vec<(&'static str, Value)>);

/// Replies turn by turn; each call leaves after its own pause.
struct Script(Mutex<Vec<Reply>>, Mutex<Vec<WorkModelRequest>>);

impl WorkModelClient for Script {
    fn call<'a>(
        &'a self,
        request: WorkModelRequest,
        events: &'a (dyn Fn(WorkModelEvent) + Send + Sync),
    ) -> WorkModelFuture<'a> {
        Box::pin(async move {
            self.1.lock().unwrap().push(request);
            let next = {
                let mut left = self.0.lock().unwrap();
                (!left.is_empty()).then(|| left.remove(0))
            };
            let Some((pause, calls)) = next else {
                return std::future::pending().await;
            };
            let mut assistant = vec![];
            for (i, (name, arguments)) in calls.into_iter().enumerate() {
                tokio::time::sleep(Duration::from_millis(pause)).await;
                if name == "disconnect" {
                    return Err(WorkModelError::Protocol);
                }
                if name == "say" {
                    let text = arguments.as_str().unwrap().to_string();
                    events(WorkModelEvent::Text(text.clone()));
                    assistant.push(WorkModelPart::Text(text));
                    continue;
                }
                if name == "replay" {
                    assistant.push(WorkModelPart::Replay(arguments));
                    continue;
                }
                let call = WorkModelToolCall {
                    id: i.to_string(),
                    name: name.into(),
                    arguments,
                };
                events(WorkModelEvent::ToolCall(call.clone()));
                assistant.push(WorkModelPart::ToolCall(call));
            }
            Ok(WorkModelOutcome {
                stop: WorkModelStop::ToolUse,
                usage: WorkModelUsage::default(),
                assistant,
            })
        })
    }
}

fn model(script: Arc<Script>) -> LeadModel {
    LeadModel {
        page: None,
        client: script,
        entry: WorkModelEntry {
            id: "script".into(),
            display_name: "Script".into(),
            model: WorkModelRef {
                provider: WorkModelProvider::Cloud,
                wire: WorkModelWire::ChatCompletions,
                model: "script".into(),
            },
            roles: vec![WorkModelRole::Lead],
            recommended: false,
            context_window: 128_000,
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

/// An empty profile with a space and a workspace in it.
async fn opened() -> (tempfile::TempDir, ProductService, Scope) {
    let directory = tempfile::tempdir().unwrap();
    let product = ProductService::open(
        directory.path().into(),
        PersistedProfile {
            id: 1.into(),
            kind: ProfileKind::Named,
            name: "Offline".into(),
        },
        None,
    )
    .await
    .unwrap();
    let mut scope = Scope {
        profile: 1.into(),
        space: 2.into(),
        workspace: None,
    };
    let space = Intent::SaveSpace(Space {
        id: scope.space,
        name: "Studio".into(),
        order: 0,
        look: Default::default(),
        context: String::new(),
    });
    let op = product.submit(scope, 0, space).await.unwrap();
    let op = product
        .submit(scope, op.revision, Intent::Today)
        .await
        .unwrap();
    scope.workspace = op.workspace;
    (directory, product, scope)
}

async fn run(
    replies: Vec<Reply>,
) -> (
    tempfile::TempDir,
    RunService<Web>,
    Run<Web>,
    LeadModel,
    Arc<Script>,
) {
    let (directory, product, scope) = opened().await;
    let service = RunService::new(
        product.clone(),
        Arc::new(Web {
            product,
            reading: AtomicUsize::new(0),
            most: AtomicUsize::new(0),
            read: Mutex::default(),
            stands: Mutex::default(),
        }),
    );
    let request = Request {
        words: "Best kettle under $60".into(),
        selected: vec![],
        beside: false,
        workspace: false,
        workflows: vec![],
    };
    let run = service.start(scope, request).await.unwrap();
    let script = Arc::new(Script(Mutex::new(replies), Mutex::default()));
    let lead = model(script.clone());
    (directory, service, run, lead, script)
}

fn publish(id: u16, part: Value) -> (&'static str, Value) {
    let mut args = part;
    args["id"] = json!(id);
    let name = match args
        .as_object_mut()
        .unwrap()
        .remove("kind")
        .unwrap()
        .as_str()
        .unwrap()
    {
        "text" => "show_text",
        "table" => "show_table",
        "plan" => "show_plan",
        "image" => "show_image",
        "control" => "show_control",
        _ => panic!(),
    };
    (name, args)
}

fn look() -> Reply {
    (
        40,
        vec![(
            "web_search",
            json!({"query":"kettle test","step":"Checking tested kettles"}),
        )],
    )
}

fn source_of(run: &Run<Web>, words: &str) -> usize {
    run.state
        .sources
        .iter()
        .position(|s| s.page.is_some() && s.text.contains(words))
        .unwrap()
        + 1
}

#[tokio::test]
async fn pages_are_read_side_by_side_and_parts_show_as_they_are_written() {
    let (_dir, service, mut run, lead, script) = run(vec![look()]).await;
    let mut steps = vec![];
    // Reading needs no turn of its own.
    while script.1.lock().unwrap().len() < 2 {
        steps.extend(run.advance(&lead).await.unwrap());
        if run.turn.is_none() && run.pages() >= 3 && run.state.fetches.is_empty() {
            break;
        }
    }
    let at = |found: fn(&Event) -> bool| steps.iter().position(found).unwrap();
    assert!(
        at(|e| matches!(e, Event::Step(Activity::Search(_)))) < at(|e| matches!(e, Event::Plan(_)))
    );
    assert_eq!(run.queries, ["kettle test"]);
    assert!(script.1.lock().unwrap()[0]
        .tools
        .iter()
        .any(|t| t.name == "show_chart"));
    assert!(run.host.most.load(Ordering::SeqCst) >= 3);
    let read = run.host.read.lock().unwrap().clone();
    let mut once = read.clone();
    once.sort();
    once.dedup();
    assert_eq!(once.len(), read.len(), "no page is read twice");
    assert!(read.len() > 3, "a page that fails is replaced by another");
    assert!(run.state.sources.iter().all(|s| !s.text.is_empty()));

    let (a, b) = (source_of(&run, "Kettle 2"), source_of(&run, "Kettle 3"));
    let fact = |source: usize, text: &str| json!({"observed":{"text":text,"source":source}});
    let row = |label: &str, x: Value, y: Value| json!([{"label":label}, x, y]);
    let cost = |n: usize, text: &str| format!("s{n}(\"{text}\")");
    let pick = format!(
        "if({} <= c1, 2, if({} <= c1, 1, 0))",
        cost(b, "$39.50"),
        cost(a, "$29.50")
    );
    script.0.lock().unwrap().push((
        120,
        vec![
            // The table reads a control that comes after it.
            publish(
                3,
                json!({"kind":"table","title":"Two kettles","columns":["","Kettle 2","Kettle 3"],"rows":[
                    row("Price", fact(a, "$29.50"), fact(b, "$39.50")),
                    row("Boils in", fact(a, "2 Minutes"), fact(b, "3 minutes")),
                    row("Weight", json!({"label":"unknown"}), fact(b, "900 g")),
                ],"pick":pick}),
            ),
            publish(
                1,
                json!({"kind":"control","label":"Budget (USD)","input":{"range":{"min":20,"max":60,"step":5}},"value":60}),
            ),
            publish(
                2,
                json!({"kind":"text","title":"Kettle 3 is worth $39.50","text":"It costs $39.50 and boils in 3 minutes.","sources":[a, b]}),
            ),

        ],
    ));
    script.0.lock().unwrap().push((0, vec![]));
    let mut shown = vec![];
    let mut step = 0;
    while !run.state.status.closed() {
        for event in run.advance(&lead).await.unwrap() {
            if let Event::Part(block, _) = event {
                shown.push((block.id, step));
            }
        }
        step += 1;
    }
    // The first part is out before the last one is written.
    let first = shown.first().unwrap();
    let last = shown.last().unwrap();
    assert!(last.1 > first.1, "{shown:?}");
    assert_eq!(
        script.1.lock().unwrap().len(),
        3,
        "search, parts, end of reply"
    );
    {
        let turns = script.1.lock().unwrap();
        assert_eq!(turns[0].cache_key, turns[1].cache_key);
        assert!(
            matches!(turns[1].messages.last(),Some(WorkModelMessage::ToolResults(r)) if r.len()==1 && r[0].content.contains("<page-data-") && r[0].content.contains("Kettle 2"))
        );
    }
    assert_eq!(run.status_now(), TaskState::Done);
    let outputs = run.outputs().unwrap();
    let Output::Table(rows, pick) = &outputs[&3] else {
        panic!("no table")
    };
    // The row nobody could fill is gone, and words read as the page has them.
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1][1], "2 minutes");
    assert_eq!(*pick, Some(2));

    // Asking further takes the answer along, and the pages it rests on.
    let scope = run.key().scope();
    let answer = run.state.card.unwrap().0;
    let item = card(&service.product, scope, answer).await.unwrap();
    let further = service
        .start(
            scope,
            Request {
                words: "Which one is quieter?".into(),
                selected: vec![Selection {
                    card: answer,
                    changed: item.changed,
                    quote: None,
                }],
                beside: false,
                workspace: false,
                workflows: vec![],
            },
        )
        .await
        .unwrap();
    assert_eq!(further.thread(), run.thread());
    assert_ne!(further.key(), run.key());
    assert_eq!(
        service.thread_progress(further.key()).await.unwrap().0,
        run.thread()
    );
    let before = &further.state.sources;
    assert!(matches!(before[0].kind, CardKind::Answer(_)));
    assert!(before[0].text.contains("Recommended: Kettle 3"));
    assert!(before[1..].iter().any(|s| s.text.contains("$39.50")));
    assert!(further.state.queue.is_empty());
    // Only public pages were read, so the web may be searched freely.
    assert!(!further.state.earlier.private);
    // New facts are cited to the pages, never to the earlier answer.
    let mut cell: Part = serde_json::from_value(json!({"kind":"table","columns":["","A"],
        "rows":[[{"label":"Price"},{"observed":{"text":"$39.50","source":1}}]]}))
    .unwrap();
    answer::prune(&mut cell, before, "").unwrap();
    let Part::Table { rows, .. } = &cell else {
        panic!("no table")
    };
    assert!(matches!(&rows[0][1], answer::Cell::Observed(f) if f.source > 1));
    service.product.close().await.unwrap();
}

#[tokio::test]
async fn unsupported_claims_cost_one_more_turn_and_never_reach_the_answer() {
    let (_dir, service, mut run, lead, script) = run(vec![look()]).await;
    while run.pages() < 3 || run.turn.is_none() {
        run.advance(&lead).await.unwrap();
    }
    let n = source_of(&run, "Kettle 2");
    let text = |text: &str| {
        publish(
            1,
            json!({"kind":"text","title":"Kettle 2","text":text,"sources":[n]}),
        )
    };
    let plan = publish(
        2,
        json!({"kind":"plan","items":[{"text":"Buy Kettle 2 for $29.50","source":n},{"text":"Visit Atlantis and Camelot","source":n}]}),
    );
    run.turn = None;
    script.0.lock().unwrap().extend([
        (5, vec![text("It is a bargain at $12 this week."), plan]),
        (5, vec![text("It costs about $30.")]),
        (0, vec![]),
    ]);
    while !run.state.status.closed() {
        run.advance(&lead).await.unwrap();
    }
    assert_eq!(script.1.lock().unwrap().len(), 5);
    let View::RunResult(board) = run
        .product
        .read(run.key().scope(), Query::RunResult(run.key().run))
        .await
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(board.summary, "Kettle 2");
    assert_eq!(run.status_now(), TaskState::Done);
    let parts: Vec<_> = run.answer().blocks().iter().map(|b| &b.part).collect();
    assert!(parts
        .iter()
        .any(|p| matches!(p, Part::Text { text, .. } if text.contains("$30"))));
    assert!(parts
        .iter()
        .any(|p| matches!(p, Part::Plan { items, .. } if items.len() == 1)));
    let typed = Part::Figures {
        items: vec![serde_json::from_value(
            json!({"label":"A year","amount":{"value":"c1 * 0.398","unit":"EUR"}}),
        )
        .unwrap()],
    };
    assert!(answer::unsupported(&typed, &run.state.sources, "a year").is_err());
    service.product.close().await.unwrap();
}

#[tokio::test]
async fn a_new_direction_and_a_stop_take_effect_at_once_and_keep_what_was_read() {
    let (_dir, service, mut run, lead, script) = run(vec![look()]).await;
    while run.pages() < 3 || run.turn.is_none() {
        run.advance(&lead).await.unwrap();
    }
    let pages = run.pages();
    // The model is thinking and would never answer.
    let control = run.control();
    control.correct("Only electric ones".into()).unwrap();
    run.advance(&lead).await.unwrap();
    assert!(run.turn.is_none() && run.pages() == pages);
    let n = source_of(&run, "Kettle 2");
    script.0.lock().unwrap().push((
        5,
        vec![publish(
            1,
            json!({"kind":"text","title":"Electric only","text":"Kettle 2 boils in 2 minutes.","sources":[n]}),
        )],
    ));
    while run.answer().blocks().is_empty() {
        run.advance(&lead).await.unwrap();
    }
    let asked = script.1.lock().unwrap().last().cloned().unwrap();
    let WorkModelMessage::User(parts) = asked.messages.last().unwrap() else {
        panic!("no message")
    };
    assert!(matches!(&parts[0], WorkModelPart::Text(t) if t.contains("Only electric ones")));
    control.stop().unwrap();
    while !run.state.status.closed() {
        run.advance(&lead).await.unwrap();
    }
    assert_eq!(run.status_now(), TaskState::Cancelled);
    assert_eq!(run.pages(), pages);
    assert!(matches!(
        &run.answer().blocks().last().unwrap().part,
        Part::Text { text, sources, .. }
            if text.contains(&format!("{pages} pages")) && sources.len() == pages
    ));
    // It opens again as it was left.
    let restored = service.resume(run.key()).await.unwrap();
    assert_eq!(restored.status_now(), TaskState::Cancelled);
    service.product.close().await.unwrap();
}

#[test]
fn a_bad_table_leaves_the_other_one_intact() {
    let parse = |arguments| {
        model::parse(WorkModelToolCall {
            id: "1".into(),
            name: "show_table".into(),
            arguments,
        })
    };
    let Ok(Tool::Publish { mut block }) = parse(
        json!({"id":1,"columns":["Kettle 2","Kettle 3"],"rows":[
                ["Price", {"text":"$29.50","source":"3"}, {"observed":{"text":"$39.50","source":4,"note":"x"}}],
                [{"label":"Boils in"}, {"observed":"2 minutes","source":3}],
            ],"pick":1}),
    ) else {
        panic!()
    };
    assert!(parse(json!({"id":2,"columns":["","A"],"rows":"none"})).is_err());
    // A worked out cell keeps its own unit, whichever column it is in.
    let cell: Cell = serde_json::from_value(json!({"calculated":"c1 * 2","unit":"kWh"})).unwrap();
    assert!(matches!(cell, Cell::Calculated(ops) if ops.last() == Some(&Op::Unit("kWh".into()))));
    answer::fit(&mut block.part);
    let Part::Table { columns, rows, .. } = &block.part else {
        panic!("no table")
    };
    assert_eq!(columns.len(), 3);
    assert!(rows.iter().all(|r| r.len() == 3));
    assert!(matches!(&rows[0][0], Cell::Label(t) if t == "Price"));
    assert!(matches!(&rows[0][1], Cell::Observed(f) if f.source == 3 && f.text == "$29.50"));
    assert!(matches!(&rows[0][2], Cell::Observed(f) if f.source == 4));
    assert!(matches!(&rows[1][1], Cell::Observed(f) if f.text == "2 minutes"));
    assert!(matches!(&rows[1][2], Cell::Label(t) if t == "—"));
}

#[tokio::test]
async fn a_page_lends_its_picture_to_the_answer() {
    let (_dir, service, mut run, lead, script) = run(vec![look()]).await;
    while run.pages() < 3 || run.turn.is_none() {
        run.advance(&lead).await.unwrap();
    }
    let n = source_of(&run, "Kettle 2");
    run.turn = None;
    script.0.lock().unwrap().push((
        5,
        vec![
                publish(1,json!({"kind":"text","title":"Kettle 2","text":"It boils in 2 minutes.","sources":[n]})),
                publish(2,json!({"kind":"plan","items":[{"text":"Buy Kettle 2 for $29.50","source":n}]})),
                publish(3,json!({"kind":"image","source":n,"alt":"Kettle 2"})),
        ],
    ));
    script.0.lock().unwrap().push((0, vec![]));
    while !run.state.status.closed() {
        run.advance(&lead).await.unwrap();
    }
    assert_eq!(run.status_now(), TaskState::Done);
    let shown = run.answer().blocks().iter().find_map(|b| match b.part {
        Part::Image { source, .. } => Some(source),
        _ => None,
    });
    let picture = run
        .source(shown.expect("the picture is in the answer"))
        .unwrap();
    assert!(matches!(picture.kind, CardKind::Image(_)));
    // It still leads to the page it is from, and is not counted as a page.
    assert!(picture.page.as_ref().unwrap().0.contains("site2"));
    assert!(run.pages() >= 3 && run.pages() < run.state.sources.len());
    service.product.close().await.unwrap();
}

#[test]
fn a_search_under_way_is_not_cut_off_by_the_pages_already_read() {
    let seconds = |pages, searching| flow::patience(pages, searching).as_secs();
    assert_eq!((seconds(9, false), seconds(9, true)), (3, 10));
    assert_eq!((seconds(0, false), seconds(0, true)), (40, 40));
}

fn page(text: &str) -> Source {
    Source {
        card: CardId::generate(),
        kind: CardKind::Page(zephium_core::ids::ItemId::generate()),
        page: Some(("https://example.com/".into(), "Lisbon".into())),
        text: text.into(),
        changed: 1,
        detail: None,
        read_ms: None,
        dated: None,
        picture: None,
        extraction: zephium_core::work::WorkArtifactId::generate(),
    }
}

#[test]
fn what_was_not_found_is_no_fact_and_nothing_is_cut_in_half() {
    let sources = [page(
        "No specific flaw was found in the case. Hotels range from €80 to €200 per night. Alfama at sunset.",
    )];
    let mut table: Part =
        serde_json::from_value(json!({"kind":"table","columns":["","A","B","C"],"rows":[
            [{"label":"Downside"},
             {"observed":{"text":"Hotels range","source":1}},
             {"observed":{"text":"Alfama at sunset","source":1}},
             {"observed":{"text":"No specific flaw found","source":1}}],
        ]}))
        .unwrap();
    answer::prune(&mut table, &sources, "").unwrap();
    assert!(matches!(&table, Part::Table { rows, .. } if matches!(&rows[0][3], Cell::Label(_))));
    let mut figures: Part = serde_json::from_value(json!({"kind":"figures","items":[
        {"label":"Hotel","fact":{"text":"€80 to €200 per night","source":1}},
        {"label":"Hotel","fact":{"text":"€80 to €200 per night in season","source":1}}]}))
    .unwrap();
    answer::prune(&mut figures, &sources, "").unwrap();
    assert!(matches!(&figures, Part::Figures { items }
        if items[1].fact.as_ref().unwrap().text == "€80 to €200"));
    let mut plan: Part = serde_json::from_value(json!({"kind":"plan","days":true,"items":[
        {"text":"Day 1: Alfama at sunset","source":1}]}))
    .unwrap();
    answer::fit(&mut plan);
    assert!(matches!(&plan, Part::Plan { items, .. } if items[0].text == "Alfama at sunset"));
}

#[tokio::test]
async fn a_page_under_a_consent_wall_leaves_the_canvas_and_stays_a_source() {
    let (_dir, service, mut run, lead, _script) = run(vec![look()]).await;
    run.host.stands.lock().unwrap().push(Shown::Covered);
    let (mut opened, mut read, mut declined) = (vec![], vec![], false);
    let until = std::time::Instant::now() + Duration::from_secs(10);
    while std::time::Instant::now() < until && !(declined && read.len() + 1 >= opened.len()) {
        for event in run.advance(&lead).await.unwrap() {
            match event {
                Event::Step(Activity::Opened(id)) => opened.push(id),
                Event::Step(Activity::Read(id, _)) => read.push(id),
                Event::Step(Activity::Declining) => declined = true,
                _ => {}
            }
        }
    }
    assert!(declined);
    let scope = run.key().scope();
    let gone = opened[0];
    assert!(!read.contains(&gone), "it was never called read");
    assert!(card(&service.product, scope, gone).await.is_err());
    // Its words are cited from the search that found it.
    assert!(run.state.sources.iter().all(|s| s.card != gone));
    let pages = run.state.sources.iter().filter(|s| s.page.is_some());
    assert!(pages.clone().count() >= opened.len());
    for s in pages {
        assert!(card(&service.product, scope, s.card).await.is_ok());
    }
    run.save().await.unwrap();
    service.load(run.key()).await.unwrap();
    service.product.close().await.unwrap();
}

#[test]
fn the_dial_and_the_calculation_share_the_same_decimal_scale() {
    let parse = |value: f64| {
        let call = WorkModelToolCall {
            id: "1".into(),
            name: "show_control".into(),
            arguments: json!({"id":1,"label":"Rate","unit":"EUR/kWh","decimals":4,
                "value":value, "input":{"range":{"min":0,"max":1,"step":0.0001}}
            }),
        };
        model::parse(call)
    };
    assert!(parse(0.36181).is_err());
    let Ok(Tool::Publish { block }) = parse(0.3618) else {
        panic!()
    };
    let mut answer = Answer::default();
    answer.put(block).unwrap();
    answer.put(serde_json::from_value(json!({"id":2,"part":{
        "kind":"table","columns":["","Cost"],"rows":[[{"label":"Total"},{"calculated":"c1 * 50","unit":"EUR"}]]
    }})).unwrap()).unwrap();
    let mut saved: Answer = serde_json::from_slice(&encoded(&answer).unwrap()).unwrap();
    let values = saved.render(&[], "").unwrap();
    let Output::Control(ticks, format) = &values[&1] else {
        panic!()
    };
    assert_eq!(format.display(*ticks, ""), "€0.3618/kWh");
    assert!(matches!(&values[&2],Output::Table(rows,_) if rows[0][1] == "€18.09"));
    saved.design = Some(Design {
        choice: Choice::None,
        controls: vec!["Rate".into()],
        options: vec![],
        language: "fr".into(),
    });
    saved.set(1, 3200).unwrap();
    let values = saved.render(&[], "").unwrap();
    let Output::Control(ticks, format) = &values[&1] else {
        panic!()
    };
    assert_eq!(format.display(*ticks, ""), "0,3200 €/kWh");
    assert!(matches!(&values[&2],Output::Table(rows,_) if rows[0][1]=="16 €"));
}

#[test]
fn calculated_results_must_use_each_input_and_balance_units() {
    let sources = [page("Subscription $9/month. Setup $5. Parcel 8 kg.")];
    let mut answer = Answer::default();
    answer.put(serde_json::from_value(json!({"id":1,"part":{"kind":"control","label":"Term","unit":"months","input":{"number":{"min":1,"max":60}},"value":24}})).unwrap()).unwrap();
    let check = |expression: &str, unit: &str| {
        let part = serde_json::from_value(json!({"kind":"table","columns":["","Cost"],"rows":[[{"label":"Charge"},{"calculated":expression,"unit":unit}]]})).unwrap();
        take_why();
        answer.check_sums(&part, &sources, "")
    };
    check(r#"s1("$9/month") * c1 + s1("$5")"#, "USD").unwrap();
    for (formula, input) in [
        (r#"s1("$9/month") * c1 / 9"#, "$9"),
        (r#"s1("$9/month") * c1 / s1("$9/month")"#, "$9"),
        (r#"s1("$5") * c1 / c1"#, "c1"),
        (r#"s1("$5") + 0 * s1("$9/month")"#, "$9"),
    ] {
        assert_eq!(check(formula, "USD"), Err(Error::Invalid));
        assert!(take_why().unwrap().contains(input));
    }
    for (formula, unit) in [
        (r#"s1("$9/month") * c1"#, "EUR"),
        (r#"s1("$9/month") / c1"#, "USD"),
        (r#"s1("$9/month") * s1("8 kg")"#, "USD"),
        (r#"s1("$9")"#, "USD"),
        (r#"s1("$5") + s1("8 kg")"#, "USD"),
    ] {
        assert!(check(formula, unit).is_err(), "{formula}");
    }
}

#[test]
fn a_rate_is_not_transferable_between_customers_or_dates() {
    let sources = [page("July 9, 2022\nCapacity: 9 litres.\nNew customers pay $17 in March 2025.\n| Class | Effective from 8 May 2023 |\n| Adult | 3.25% |")];
    let check = |label: &str, amount: &str, request: &str| {
        let part = serde_json::from_value(json!({"kind":"table","columns":["","Rate"],"rows":[[{"label":label},{"observed":{"text":amount,"source":1}}]]})).unwrap();
        Answer::default().check_sums(&part, &sources, request)
    };
    check("Capacity", "9 litres", "").unwrap();
    assert!(check("March 2025", "$17", "").is_err());
    check("New customers, March 2025", "$17", "").unwrap();
    assert!(check("New customers, March 2025", "$17", "March 2024").is_err());
    assert!(check("Annual rate", "3.25%", "January 2024").is_err());
}

#[tokio::test]
async fn a_guide_is_opened_once_and_stays_out_of_the_initial_context() {
    let (_dir, service, mut run, lead, script) = run(vec![
        (0, vec![("skill", json!({"name":"Shop"}))]),
        (0, vec![("say", json!("Which country should I check?"))]),
    ])
    .await;
    tokio::time::timeout(Duration::from_secs(5), async {
        while !run.state.status.closed() {
            run.advance(&lead).await.unwrap();
        }
    })
    .await
    .unwrap();
    {
        let turns = script.1.lock().unwrap();
        assert!(
            matches!(&turns[0].messages[0],WorkModelMessage::User(parts) if !parts.iter().any(|p|matches!(p,WorkModelPart::Text(s) if s.contains("crossed-out price"))))
        );
        assert!(
            matches!(&turns[1].messages[..],[WorkModelMessage::User(_),WorkModelMessage::Assistant(_),WorkModelMessage::ToolResults(results)] if results.len()==1 && results[0].content.contains("crossed-out price"))
        );
        assert!(turns[1].tools.iter().any(|t| t.name == "skill"));
        assert_eq!(run.pages(), 0);
    }
    service.product.close().await.unwrap();
}

#[tokio::test]
async fn a_live_challenge_overrules_a_successful_background_read() {
    let (_dir, service, mut run, _, _) = run(vec![]).await;
    let challenge = "Just a moment… Performing security verification";
    assert!(access_challenge("", challenge));
    assert!(access_challenge(challenge, ""));
    run.host.stands.lock().unwrap().push(Shown::Blank);
    let url = "https://site0.example.com/kettle".to_owned();
    run.execute(Tool::WebFetch {
        url: url.clone(),
        parent: None,
    })
    .await
    .unwrap();
    let selection = run.state.queue[0].clone();
    let landed = run.begin(selection.clone()).await.unwrap().await;
    run.land(landed).await.unwrap();
    assert!(run.state.sources.is_empty());
    assert!(run.state.seen(&url::Url::parse(&url).unwrap()));
    assert!(card(&service.product, run.key().scope(), selection.card)
        .await
        .is_err());
    assert!(!run
        .state
        .record
        .iter()
        .any(|a| matches!(a, Activity::Read(..))));
    service.product.close().await.unwrap();
}

#[test]
fn a_chart_keeps_the_source_of_each_measurement_and_a_listing_its_own_price() {
    let sources = [
        page("ID.3 consumption 18.88 kWh/100km"),
        page("Model 3 consumption 18.52 kWh/100km"),
        page("Wireless headphones $368.00Typical:$398.00"),
    ];
    let mut chart: Part = serde_json::from_value(json!({"kind":"chart","unit":"Wh/km","points":[
        {"label":{"source":1,"text":"ID.3"},"value":"s1('18.88 kWh/100km') * 10"},
        {"label":{"source":2,"text":"Model 3"},"value":"s2('18.52 kWh/100km') * 10"}
    ]}))
    .unwrap();
    if let Part::Chart { points, .. } = &mut chart {
        points[1].label.text = "Longer name Model 3".into();
    }
    answer::chart_labels(&mut chart, &sources, "compare Model 3 and ID.3");
    answer::prune(&mut chart, &sources, "").unwrap();
    let mut answer = Answer::default();
    answer.check_sums(&chart, &sources, "compare").unwrap();
    answer
        .put(Block {
            id: 1,
            part: chart.clone(),
        })
        .unwrap();
    assert!(
        matches!(&answer.render(&sources,"compare").unwrap()[&1],Output::PreciseChart(v) if v==&[188_800_000,185_200_000])
    );
    if let Part::Chart { points, .. } = &mut chart {
        points[0].label.source = 2;
    }
    assert!(answer::prune(&mut chart, &sources, "").is_err());
    let listing = |price: &str| {
        let mut answer = Answer::default();
        answer
            .put(Block {
                id: 1,
                part: Part::Product {
                    name: "Wireless headphones".into(),
                    price: Some(price.into()),
                    source: 3,
                    detail: String::new(),
                },
            })
            .unwrap();
        answer.render(&sources, "shop")
    };
    assert!(listing("$368.00").is_ok());
    assert!(listing("$36").is_err());
}

#[tokio::test]
async fn refused_part_keeps_speech_and_replay_through_checkpoint() {
    let (_dir, service, mut run, lead, script) = run(vec![
        (
            0,
            vec![
                ("replay", json!({"item":17})),
                ("show_product", json!({"source":999,"name":"Unseen"})),
            ],
        ),
        (
            5,
            vec![("say", json!("I could not verify the price. [999]"))],
        ),
    ])
    .await;
    let mut heard = false;
    while !run.state.status.closed() {
        for event in tokio::time::timeout(Duration::from_secs(3), run.advance(&lead))
            .await
            .unwrap()
            .unwrap()
        {
            if matches!(event,Event::Text(t) if t.starts_with("I could")) {
                heard = true;
            }
        }
    }
    assert!(heard);
    let restored = service.load(run.key()).await.unwrap();
    assert!(matches!(restored.chat.messages.as_slice(),
        [WorkModelMessage::User(_),WorkModelMessage::Assistant(parts),WorkModelMessage::ToolResults(r),WorkModelMessage::Assistant(_)]
        if matches!(&parts[0],WorkModelPart::Replay(v) if v["item"]==17) && r.len()==1 && r[0].is_error));
    assert!(
        matches!(&restored.answer.blocks()[0].part,Part::Text{text,sources,..} if text=="I could not verify the price." && sources.is_empty())
    );
    assert_eq!(
        script.1.lock().unwrap()[0].tool_choice,
        WorkModelToolChoice::Auto
    );
    let mut old = serde_json::to_value(restored).unwrap();
    old.as_object_mut().unwrap().remove("chat");
    let old: State = serde_json::from_value(old).unwrap();
    old.validate(run.key()).unwrap();
    assert!(old.answer.blocks() == run.answer().blocks());
    service.product.close().await.unwrap();
}

#[tokio::test]
async fn research_stops_before_opening_another_card_at_the_spending_limit() {
    let (_directory, service, mut run, _, _) = run(vec![]).await;
    let search = |s: &str| Tool::WebSearch {
        query: s.into(),
        step: None,
        pages: None,
    };
    for term in ["price", "warranty", "capacity", "reviews"] {
        run.execute(search(&format!("kettle {term}")))
            .await
            .unwrap();
    }
    let revision = service
        .product
        .snapshot(run.key().scope())
        .await
        .unwrap()
        .revision;
    run.log(Activity::Model(WorkUsage {
        cost_micro_usd: RESEARCH_MICROS,
        ..Default::default()
    }));
    assert!(run.execute(search("kettle weight")).await.is_err());
    assert_eq!(
        service
            .product
            .snapshot(run.key().scope())
            .await
            .unwrap()
            .revision,
        revision
    );
    service.product.close().await.unwrap();
}

#[tokio::test]
async fn last_turn_keeps_the_words_and_only_supported_citations() {
    let (_dir, service, mut run, lead, script) = run(vec![(
        0,
        vec![("say", json!("A kettle costs $25 [1]. Another is $85 [1]."))],
    )])
    .await;
    run.state.sources.push(page("A kettle costs $25."));
    run.began -= RESEARCH_TIME;
    while !run.state.status.closed() {
        tokio::time::timeout(Duration::from_secs(3), run.advance(&lead))
            .await
            .unwrap()
            .unwrap();
    }
    assert!(script.1.lock().unwrap()[0].tools.is_empty());
    assert!(
        matches!(&run.answer().blocks()[0].part,Part::Text{text,sources,..} if text.contains("$25 [1]") && text.contains("$85") && text.matches("[1]").count()==1 && sources==&[1])
    );
    service.product.close().await.unwrap();
}

#[tokio::test]
async fn connection_loss_after_speech_gets_one_tool_free_continuation() {
    let (_dir, service, mut run, lead, script) = run(vec![
        (
            0,
            vec![
                ("say", json!("The first paragraph.")),
                ("disconnect", Value::Null),
            ],
        ),
        (0, vec![("say", json!("The last paragraph."))]),
    ])
    .await;
    while !run.state.status.closed() {
        tokio::time::timeout(Duration::from_secs(3), run.advance(&lead))
            .await
            .unwrap()
            .unwrap();
    }
    let saved = service.load(run.key()).await.unwrap();
    assert_eq!(saved.answer.blocks().len(), 2);
    {
        let turns = script.1.lock().unwrap();
        assert_eq!(turns.len(), 2);
        assert!(turns[1].tools.is_empty());
        assert!(
            matches!(&turns[1].messages[1],WorkModelMessage::Assistant(v) if matches!(&v[0],WorkModelPart::Text(t) if t=="The first paragraph."))
        );
    }
    service.product.close().await.unwrap();
}

#[tokio::test]
async fn listings_never_copy_a_neighbouring_price_or_a_model_picture() {
    let (_dir, service, mut run, _, _) = run(vec![]).await;
    let mut shop = page("Kettle A: $52\nKettle B | Kettle C: $28\nKettle D: $9/month");
    shop.picture = Some("https://example.com/kettle.png".into());
    run.state.sources.push(shop);
    let shown=run.listings(&json!([
        {"source":1,"words":"Kettle B","price":"$28","picture":"https://example.com/fake.png"},
        {"source":1,"words":"Kettle A","price":"$28"},
        {"source":1,"words":"Kettle D"},
        {"source":1,"words":"Kettle E"},
        {"source":0,"words":"Kettle A"}
    ]),false).await.unwrap();
    assert_eq!(shown.len(), 3);
    assert!(shown[0]["price"].is_null() && shown[2]["price"].is_null());
    assert_eq!(shown[1]["price"], "$52");
    run.speak("Kettle A [1]").await.unwrap();
    assert!(matches!(run.answer().blocks()[0].part, Part::Text { .. }));
    let doc = Document {
        answer: run.answer().clone(),
        sources: run.state.sources.clone(),
        request: run.state.words(),
        outputs: run.outputs().unwrap(),
    };
    assert!(doc.listing(doc.answer.blocks()[0].id).is_none());
    let listing = doc.listing(doc.answer.blocks()[1].id).unwrap();
    assert_eq!(listing.site, "example.com");
    assert_eq!(listing.picture, Some("https://example.com/kettle.png"));
    let id = doc.answer.blocks()[1].id;
    run.state.sources.push(page("Kettle B: $47"));
    run.listings(
        &json!([{"source":2,"words":"Kettle B","price":"$47"}]),
        false,
    )
    .await
    .unwrap();
    assert_eq!(run.answer().blocks().len(), 4);
    assert!(
        matches!(&run.answer().blocks()[1],Block{id:after,part:Part::Product{source:2,price:Some(p),..}} if *after==id && p=="$47")
    );
    service.product.close().await.unwrap();
}

#[tokio::test]
async fn distance_changes_both_bills_and_the_difference_but_not_the_rate() {
    let (_dir, service, mut run, _, _) = run(vec![]).await;
    run.state.request.words = "Cost of Alpha and Beta at 12,000 km each?".into();
    run.state.sources = vec![
        page("Alpha uses 16 kWh/100km."),
        page("Beta uses 18 kWh/100 km."),
        page("2026 price: €0.35 per kWh."),
    ];
    let mut checked = json!({"decision":"Alpha uses less [1][2].","costs":{
       "quantity":12000,"unit":"km","usage_unit":"kWh","basis":1,
       "options":[{"label":"Alpha","amount":"16 kWh/100 km","source":1},{"label":"Beta","amount":"18 kWh/100 km","source":2}],
       "tariff":{"source":3,"label":"Germany, first half 2026; household consumption 2,500–5,000 kWh/year, including taxes","amount":"€0.35 per kWh"},"currency":"€"
    }});
    run.checked(&checked).await.unwrap();
    assert_eq!(run.answer().blocks().len(), 1);
    checked["costs"]["basis"] = json!(100);
    run.checked(&checked).await.unwrap();
    let mut doc = Document {
        answer: run.answer().clone(),
        sources: run.state.sources.clone(),
        request: run.state.words(),
        outputs: run.outputs().unwrap(),
    };
    let bills = |d: &Document| {
        let Some(Output::Table(rows, _)) = d.outputs.get(&2) else {
            panic!("no totals")
        };
        rows.iter()
            .map(|r| r.last().unwrap().clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(bills(&doc), ["€672", "€756", "€84"]);
    doc.recalculate(1, 6000).unwrap();
    assert_eq!(bills(&doc), ["€336", "€378", "€42"]);
    service.product.close().await.unwrap();
}

#[test]
fn arithmetic_needs_an_input_and_conversions_keep_its_sign() {
    let answer = |name: &str, arguments: Value| {
        let Tool::Publish { block } = model::parse(WorkModelToolCall {
            id: "1".into(),
            name: name.into(),
            arguments,
        })
        .unwrap() else {
            panic!()
        };
        let mut a = Answer::default();
        a.put(block).unwrap();
        a
    };
    let mut previous = page("For a $72 bill plus 20% tip, each of three people pays $28.80.");
    previous.kind = CardKind::Answer(ResourceId::generate());
    previous.page = None;
    let split = answer(
        "show_calculation",
        json!({"formula":"72*(1+20/100)/4","unit":"USD"}),
    );
    let question = "Actually, make that four people and leave the tip the same.";
    assert!(split.render(&[], question).is_err());
    let values = split.render(&[previous], question).unwrap();
    assert!(matches!(&values[&1],Output::Table(rows,_) if rows[0][1]=="$21.60"));

    let shifted = answer(
        "show_time",
        json!({"at":"2026-03-08T01:30","from":"America/Los_Angeles","to":"UTC","shift_minutes":60}),
    );
    assert!(
        matches!(&shifted.render(&[],"An hour later").unwrap()[&1],Output::Time{origin,destination,..} if origin.local=="2026-03-08 03:30" && destination.local=="2026-03-08 10:30")
    );
    let convert = |n: i32| answer("show_conversion", json!({"value":n,"from":"C","to":"F"}));
    for words in ["minus 10 stopni Celsjusza", "−10 °C"] {
        assert!(
            matches!(&convert(-10).render(&[],words).unwrap()[&1],Output::Conversion(v) if v=="14")
        );
        assert!(convert(10).render(&[], words).is_err());
    }
    assert!(convert(-10).render(&[], "10 °C").is_err());
}

#[tokio::test]
async fn the_mobile_comparison_survives_a_lost_second_reading() {
    // Saved comparison, with the addresses replaced by test origins.
    let draft = "**Short answer:** Tauri is the practical fit if you want to reuse your existing web UI.

| | Tauri | GPUI |
|---|---|---|
| **Reuse your UI** | Built to pair a web frontend with native app capabilities, so you can likely carry over much of your existing UI. | A Rust UI framework with its own rendering and component model; expect to rebuild the interface rather than wrap your web app. |
| **Mobile readiness** | Tauri 2 targets iOS and Android. You’ll still need to test mobile-specific behavior and handle platform differences. | The GPUI project lists iOS as experimental; its creators warn to expect missing features and rough edges. |

## Sources
- [Tauri 2](https://example.com/)
- GPUI https://example.com/gpui
- [Unseen](https://example.com:444/)";
    let (_dir, service, mut run, lead, _) = run(vec![
        (0, vec![("prepare_answer", json!({"draft":draft}))]),
        (0, vec![("disconnect", Value::Null)]),
    ])
    .await;
    for i in 0..6 {
        let mut source = page("Mobile readiness");
        if i == 1 {
            source.page.as_mut().unwrap().0.push_str("gpui");
        }
        run.state.sources.push(source);
    }
    while !run.state.status.closed() {
        for event in tokio::time::timeout(Duration::from_secs(3), run.advance(&lead))
            .await
            .unwrap()
            .unwrap()
        {
            assert!(!matches!(event,Event::Text(t) if !t.is_empty()));
        }
    }
    let restored = service.load(run.key()).await.unwrap();
    let blocks = restored.answer.blocks();
    assert!(matches!(&blocks[0].part,Part::Text{text,..} if text.starts_with("Short answer:")));
    assert!(
        matches!(&blocks[1].part,Part::Table{columns,rows,..} if columns.len()==3 && rows.len()>2 && rows.iter().flatten().any(|c|matches!(c,Cell::Label(s) if s.ends_with("rough edges."))))
    );
    assert!(
        matches!(&blocks[2].part,Part::Plan{title,items,..} if title=="Sources" && items.iter().map(|i|i.source).collect::<Vec<_>>()==[1,2,0])
    );
    let saved = serde_json::to_string(&restored.answer).unwrap();
    assert!(saved.contains("example.com") && !saved.contains(":444"));
    assert!(!saved.contains("https:") && !saved.contains("**") && !saved.contains('|'));
    service.product.close().await.unwrap();
}

#[tokio::test]
async fn a_budget_adds_the_whole_group_once_and_rejects_mixed_currency() {
    let (_dir, service, mut run, _, _) = run(vec![]).await;
    run.state.request.words = "Budget for two".into();
    run.state.sources = vec![page(
        "A return ticket is €179. Room for two €280. Extra bed $18.",
    )];
    let mut v = json!({"budget":{"currency":"EUR","total":"Subtotal","missing":"Local transport is excluded.","rows":[
        {"label":"Return tickets","amount":"€179","count":2,"source":1},
        {"label":"Room for two","amount":"€280","count":1,"source":1},
        {"label":"Food","amount":"€29","count":1,"source":0}]}});
    run.observations(&v, true).await.unwrap();
    let totals = run.outputs().unwrap();
    assert!(
        matches!(totals.get(&1), Some(Output::Table(rows,_)) if rows[3][1]=="€667"),
        "{:?}",
        take_why()
    );
    assert!(run
        .state
        .written()
        .unwrap()
        .contains("Local transport is excluded."));
    v["budget"]["rows"][1]["amount"] = json!("$18");
    assert!(presentation::budget(
        &v["budget"],
        &run.state.sources,
        Answer::default(),
        "Budget for two"
    )
    .is_none());
    service.product.close().await.unwrap();
}

#[test]
fn adjacent_slots_never_hide_distinct_appointments_or_reverse_time() {
    let slot = |start: &str, end: &str, source| answer::Appointment {
        start: start.into(),
        end: end.into(),
        source,
        title: "Practice".into(),
    };
    let mut items = vec![
        slot("09:00", "10:00", 0),
        slot("10:00", "11:00", 0),
        slot("11:00", "10:30", 0),
        slot("10:30", "11:30", 1),
        slot("11:30", "12:30", 1),
    ];
    presentation::join_intervals(&mut items);
    assert_eq!(items.len(), 4);
    assert_eq!(items[0].end, "11:00");
    assert_eq!(items[1].end, "10:30");
    assert_eq!(items[2].end, "11:30");
}

#[test]
fn regional_milestones_match_the_exact_distance_and_unit() {
    let sources = [page(
        "Retained 93% at 100,000km and 91% at 160,000 kilometres.",
    )];
    let mut chart: Part = serde_json::from_value(json!({"kind":"chart","unit":"%","points":[
        {"label":{"source":1,"text":"100.000 km"},"value":"s1('93')"},
        {"label":{"source":1,"text":"160.000 km"},"value":"s1('91')"}
    ]}))
    .unwrap();
    answer::chart_labels(&mut chart, &sources, "");
    answer::prune(&mut chart, &sources, "").unwrap();
    let mut a = Answer::default();
    a.put(Block { id: 1, part: chart }).unwrap();
    assert!(matches!(&a.render(&sources,"").unwrap()[&1],Output::Chart(v) if v==&[93,91]));
    assert_eq!(
        answer::milestone("nach 100,000km", "nach 100.000 km").as_deref(),
        Some("nach 100,000km")
    );
    assert!(answer::milestone(&sources[0].text, "under 100.000 km").is_none());
    assert!(answer::milestone(&sources[0].text, "1 bis 100.000 km").is_none());
    assert!(answer::milestone(&sources[0].text, "100.000 miles").is_none());
    assert!(answer::milestone(&sources[0].text, "110.000 km").is_none());
}

#[test]
fn local_chart_accepts_values_written_with_the_axis_unit() {
    let Tool::Publish {mut block} = model::parse(WorkModelToolCall{
        id:"1".into(), name:"show_chart".into(), arguments:json!({"unit":"MB","points":[
            {"label":"Idle","value":"214 MB"},{"label":"Moving","value":306},{"label":"Resting","value":"228 MB"}
        ]})
    }).unwrap() else { panic!() };
    let request = "Idle 214 MB, Moving 306 MB, Resting 228 MB";
    answer::chart_labels(&mut block.part, &[], request);
    answer::prune(&mut block.part, &[], request).unwrap();
    let mut a = Answer::default();
    a.put(block).unwrap();
    assert!(matches!(&a.render(&[],request).unwrap()[&1],Output::Chart(v) if v==&[214,306,228]));
}

#[tokio::test]
async fn a_missing_baseline_leaves_both_measured_readings_in_the_review() {
    let (_dir, service, mut run, _, _) = run(vec![]).await;
    run.state.request.words = "Zeige den Verlauf".into();
    run.state.sources = vec![page(
        "Retained 93% at 100,000km and 91% at 160,000 kilometres.",
    )];
    let review = json!({"chart":{"title":"Kapazität","unit":"%","points":[
        {"label":"Testbeginn","amount":"100%","source":1},
        {"label":"100.000 km","amount":"93 %","source":1},
        {"label":"160.000 km","amount":"91 %","source":1}
    ]}});
    run.observations(&review, false).await.unwrap();
    assert!(
        matches!(run.outputs().unwrap().get(&1), Some(Output::Chart(v)) if v==&[93,91]),
        "{:?}",
        take_why()
    );
    service.product.close().await.unwrap();
}

#[tokio::test]
async fn account_request_cannot_be_redirected_to_search_or_a_lookalike() {
    let (_directory, service, mut run, _, _) = run(vec![]).await;
    run.state.request.words = "Check my GitHub".into();
    assert!(run.state.request.requests_account_read());
    run.state.request.words = "How do I rename my GitHub account?".into();
    assert!(!run.state.request.requests_account_read());
    let request = &run.state.request;
    assert!(request.account_page("https://github.com/dashboard"));
    for address in [
        "https://github.com.example.org",
        "https://github.com@example.org",
        "http://github.com",
        "https://github.com:8080/",
    ] {
        assert!(!request.account_page(address));
    }
    assert!(matches!(
        run.execute(Tool::WebSearch {
            query: "dashboard".into(),
            step: None,
            pages: None
        })
        .await,
        Err(Error::Invalid)
    ));
    service.product.close().await.unwrap();
}

#[tokio::test]
async fn a_second_disconnection_keeps_the_fragment_without_claiming_completion() {
    let (_dir, service, mut run, lead, _) = run(vec![
        (
            0,
            vec![
                ("say", json!("An unfinished sentence about")),
                ("disconnect", Value::Null),
            ],
        ),
        (
            0,
            vec![("say", json!("the evidence")), ("disconnect", Value::Null)],
        ),
    ])
    .await;
    while run.status_now() == TaskState::Running {
        if tokio::time::timeout(Duration::from_secs(3), run.advance(&lead))
            .await
            .unwrap()
            .is_err()
        {
            break;
        }
    }
    let saved = service.load(run.key()).await.unwrap();
    assert!(!saved.answer.blocks().is_empty());
    assert_eq!(saved.status, TaskState::Waiting);
    service.product.close().await.unwrap();
}
