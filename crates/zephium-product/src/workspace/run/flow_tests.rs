//! A whole question with a scripted model and a scripted web: what overlaps,
//! what is kept, and what a word from the person changes.
use super::*;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Mutex,
};
use zephium_core::{profiles::ProfileKind, session::PersistedProfile, work::model::*};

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
        workspace: false,
        workflows: vec![],
    };
    let run = service.start(scope, request).await.unwrap();
    let script = Arc::new(Script(Mutex::new(replies), Mutex::default()));
    let lead = model(script.clone());
    (directory, service, run, lead, script)
}

fn publish(id: u16, part: Value) -> (&'static str, Value) {
    ("publish", json!({"blocks":[{"id":id,"part":part}]}))
}

fn look() -> Reply {
    (
        40,
        vec![
            (
                "plan",
                json!({"steps":["Find tested kettles","Compare prices"]}),
            ),
            ("web_search", json!({"query":"kettle test"})),
        ],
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
    // The person's own words are searched for before the model has spoken.
    let at = |found: fn(&Event) -> bool| steps.iter().position(found).unwrap();
    assert!(
        at(|e| matches!(e, Event::Step(Activity::Search(_)))) < at(|e| matches!(e, Event::Plan(_)))
    );
    // Looking can search and open an address; that is all it needs.
    let offered: Vec<_> = script.1.lock().unwrap()[0]
        .tools
        .iter()
        .map(|t| t.name.clone())
        .collect();
    assert_eq!(offered, ["look", "web_fetch"]);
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
            ("finish", json!({})),
        ],
    ));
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
    assert_eq!(script.1.lock().unwrap().len(), 2, "two turns in all");
    // Pages the run opened by itself are no second look of the model's, and
    // a tool with nothing behind it is not offered.
    let writing: Vec<_> = script.1.lock().unwrap()[1]
        .tools
        .iter()
        .map(|t| t.name.clone())
        .collect();
    for (name, offered) in [("web_search", true), ("read_results", true), ("use", false)] {
        assert_eq!(writing.contains(&name.to_owned()), offered, "{name}");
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
                workspace: false,
                workflows: vec![],
            },
        )
        .await
        .unwrap();
    let before = &further.state.sources;
    assert!(matches!(before[0].kind, CardKind::Answer(_)));
    assert!(before[0].text.contains("Recommended: Kettle 3"));
    assert!(before[1..].iter().any(|s| s.text.contains("$39.50")));
    assert!(further.state.queue.is_empty() && further.looks_first());
    // Only public pages were read, so the web may be searched freely.
    assert!(!further.state.earlier.private);
    // New facts are cited to the pages, never to the earlier answer.
    let mut cell: Part = serde_json::from_value(json!({"kind":"table","columns":["","A"],
        "rows":[[{"label":"Price"},{"observed":{"text":"$39.50","source":1}}]]}))
    .unwrap();
    answer::prune(&mut cell, before).unwrap();
    let Part::Table { rows, .. } = &cell else {
        panic!("no table")
    };
    assert!(matches!(&rows[0][1], answer::Cell::Observed(f) if f.source > 1));
    service.product.close().await.unwrap();
}

#[test]
fn a_pick_needs_a_choice_and_follows_the_controls() {
    let sources = [page(
        "Car A uses 10 kWh. Car B uses 20 kWh and costs 30 €. Car A costs 40 €.",
    )];
    let block = |id: u16, part: Value| -> Block {
        serde_json::from_value(json!({"id":id,"part":part})).unwrap()
    };
    let mut answer = Answer::default();
    let control = |label: &str| json!({"kind":"control","label":label,"input":{"number":{"min":0,"max":50}},"value":10});
    answer.put(block(1, control("Trips"))).unwrap();
    let year = |fixed: &str, each: &str| json!({"calculated":format!("s1(\"{fixed}\") + c1 * s1(\"{each}\")"),"unit":"EUR"});
    let table = |rows: Value, columns: Value, pick: u8| -> Part {
        serde_json::from_value(json!({"kind":"table","columns":columns,"rows":rows,"pick":pick}))
            .unwrap()
    };
    let costs = json!([[{"label":"A year"}, year("40 €", "10 kWh"), year("30 €", "20 kWh")]]);
    answer.design = Some(Design {
        language: "de".into(),
        controls: vec!["Trips".into()],
        choice: Choice::Least,
        options: vec!["Car A".into(), "Car B".into()],
    });
    let mut two = table(costs.clone(), json!(["", "Car A", "Car B"]), 1);
    assert_eq!(answer.choice(&mut two).unwrap(), None);
    answer.put(Block { id: 2, part: two }).unwrap();
    let picked = |answer: &mut Answer| {
        let outputs = answer.refresh(&sources, "").unwrap();
        let Output::Table(_, pick) = outputs[&2] else {
            panic!("no table")
        };
        pick
    };
    assert_eq!(picked(&mut answer), Some(1));
    // Without any trips the other one costs less, and with one they tie.
    answer.set(1, 0).unwrap();
    assert_eq!(picked(&mut answer), Some(2));
    answer.set(1, 1).unwrap();
    assert_eq!(picked(&mut answer), None);

    // A contrary pick is overwritten, including one supplied as a formula.
    answer.set(1, 10).unwrap();
    let mut wrong = table(costs, json!(["", "Car A", "Car B"]), 2);
    answer.choice(&mut wrong).unwrap();
    answer.put(Block { id: 2, part: wrong }).unwrap();
    assert_eq!(picked(&mut answer), Some(1));
    let Part::Text { title, text, .. } = &answer.blocks().last().unwrap().part else {
        panic!()
    };
    assert_eq!(title, "Car A · 140 €");
    assert_eq!(text, "Das sind 90 € weniger als bei Car B (230 €).");
    let mut doc = Document {
        answer,
        sources: sources.to_vec(),
        outputs: BTreeMap::new(),
        request: String::new(),
    };
    doc.outputs = doc.answer.render(&doc.sources, "").unwrap();
    let changes = doc.recalculate(1, 0).unwrap();
    assert!(changes.iter().any(|e| matches!(e, Event::Part(Block { part: Part::Text {title, ..}, .. }, _) if title == "Car B · 30 €")));
    let mut answer = doc.answer;
    answer.design = None;
    let split = json!([[{"label":"Fuel"}, year("40 €", "10 kWh"), {"observed":{"text":"10 kWh","source":1}}]]);
    let mut split = table(split, json!(["", "Cost", "Basis"]), 1);
    assert_eq!(answer.choice(&mut split).unwrap(), None);
    assert!(matches!(split, Part::Table { pick: None, .. }));
}

#[tokio::test]
async fn unsupported_claims_cost_one_more_turn_and_never_reach_the_answer() {
    let (_dir, service, mut run, lead, script) = run(vec![look()]).await;
    while run.pages() < 3 || run.turn.is_none() {
        run.advance(&lead).await.unwrap();
    }
    let n = source_of(&run, "Kettle 2");
    let text = |text: &str| json!({"id":1,"part":{"kind":"text","title":"Kettle 2","text":text,"sources":[n]}});
    let plan = json!({"id":2,"part":{"kind":"plan","items":[{"text":"Buy Kettle 2 for $29.50","source":n},{"text":"Visit Atlantis and Camelot","source":n}]}});
    // The turn under way has nothing more to say; a correction ends it.
    run.turn = None;
    script.0.lock().unwrap().extend([
        (
            5,
            vec![(
                "publish",
                json!({"blocks":[text("It is a bargain at $12 this week."), plan],"done":true}),
            )],
        ),
        (
            5,
            vec![(
                "publish",
                json!({"blocks":[text("It costs about $30.")],"done":true}),
            )],
        ),
    ]);
    while !run.state.status.closed() {
        run.advance(&lead).await.unwrap();
    }
    assert_eq!(script.1.lock().unwrap().len(), 4);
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
    let WorkModelMessage::User(parts) = &asked.messages[0] else {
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
fn one_call_carries_several_parts_and_each_stands_on_its_own() {
    let call = WorkModelToolCall {
        id: "1".into(),
        name: "publish".into(),
        arguments: json!({"done":true,"blocks":[
            // Not wrapped, a source as words, a fact without its wrapper, a
            // short row and no heading for the row headings.
            {"id":1,"kind":"table","columns":["Kettle 2","Kettle 3"],"rows":[
                ["Price", {"text":"$29.50","source":"3"}, {"observed":{"text":"$39.50","source":4,"note":"x"}}],
                [{"label":"Boils in"}, {"observed":"2 minutes","source":3}],
            ],"pick":1},
            {"id":2,"part":{"kind":"table","columns":["","A"],"rows":"none"}},
        ]}),
    };
    let mut asked = model::parse(call).ok().unwrap().into_iter();
    let Some((Ok(Tool::Publish { mut block }), true)) = asked.next() else {
        panic!("the first part was not read")
    };
    assert!(matches!(asked.next(), Some((Err(why), true)) if why.contains("publish")));
    assert!(matches!(asked.next(), Some((Ok(Tool::Finish {}), false))));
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
        vec![(
            "publish",
            json!({"done":true,"blocks":[
                {"id":1,"part":{"kind":"text","title":"Kettle 2","text":"It boils in 2 minutes.","sources":[n]}},
                {"id":2,"part":{"kind":"plan","items":[{"text":"Buy Kettle 2 for $29.50","source":n}]}},
                {"id":3,"part":{"kind":"image","source":n,"alt":"Kettle 2"}},
            ]}),
        )],
    ));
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

#[test]
fn a_cost_table_is_worked_out_to_its_total_or_sent_back() {
    let sources = [
        page("The median fare is €179. Expect from 60 to 140 € per night."),
        page("A day ticket costs 7.25 euros."),
    ];
    let sum = |words: &str| json!({"calculated":words,"unit":"EUR"});
    let table = |room: &str| {
        let part: Part = serde_json::from_value(json!({"kind":"table","title":"Two nights",
            "columns":["","Cost","Basis"],"rows":[
            [{"label":"Flights"}, sum("2 * s1(\"€179\")"), {"label":"Median fare"}],
            [{"label":"Transit"}, sum("4 * s2(\"7.25 euros\")"), {"label":"Day tickets"}],
            [{"label":"Room"}, sum(&format!("2 * s1(\"{room}\")")), {"label":"Low end, a night"}],
            [{"label":"Room"}, sum("2 * s1(\"140 €\")"), {"label":"High end, a night"}],
            [{"label":"Total"}, sum(&format!("2 * s1(\"€179\") + 4 * s2(\"7.25 euros\") + 2 * s1(\"{room}\")")), {"label":"Low end"}],
        ]}))
        .unwrap();
        part
    };
    let mut part = table("60 €");
    answer::fit(&mut part);
    assert!(answer::unworked(&part, &sources).is_none());
    assert!(answer::prune(&mut part, &sources).unwrap().is_empty());
    let mut answer = Answer::default();
    answer.put(Block { id: 1, part }).unwrap();
    let out = answer.render(&sources, "Lisbon for two").unwrap();
    let Output::Table(rows, _) = &out[&1] else {
        panic!("no table")
    };
    assert_eq!(rows[2][..2], ["Room, low end", "€120"]);
    assert_eq!(rows[3][..2], ["Room, high end", "€280"]);
    assert_eq!(rows[4][1], "€507");

    // An amount the page does not give: the total goes with it.
    let mut part = table("45 €");
    let (lack, total) = answer::unworked(&part, &sources).unwrap();
    assert!(
        total && lack.contains("\"Total\"") && lack.contains("45 €"),
        "{lack}"
    );
    // And what is left has no dash in it.
    answer::prune(&mut part, &sources).unwrap();
    let Part::Table { rows, .. } = &mut part else {
        panic!("no table")
    };
    assert_eq!(rows.len(), 3);
    // Three costs nobody added up are sent back too.
    assert!(answer::unworked(&part, &sources).is_some());

    let mut text: Part = serde_json::from_value(json!({"kind":"figures","items":[
        {"label":"Night","fact":{"text":"60 to 140 €","source":1}},
        {"label":"Ticket","fact":{"text":"7.25 euros","source":2}},
    ]}))
    .unwrap();
    answer::one_way(&mut text, "en");
    let mut answer = Answer::default();
    answer
        .put(Block {
            id: 1,
            part: text.clone(),
        })
        .unwrap();
    answer.render(&sources, "Lisbon").unwrap();
    assert!(matches!(&text, Part::Figures { items }
        if items[0].fact.as_ref().unwrap().text == "€60–140"
            && items[1].fact.as_ref().unwrap().text == "€7.25"));
}

#[test]
fn a_lead_is_two_sentences_a_cell_a_few_words_and_a_downside_a_fault() {
    let mut lead: Part = serde_json::from_value(json!({"kind":"text","title":"Take it",
        "text":"It costs $249.99 vs. $300. It folds flat. Batteries last 30 hours.","sources":[]}))
    .unwrap();
    assert_eq!(
        answer::brief(&mut lead).as_deref(),
        Some("Batteries last 30 hours.")
    );
    assert!(matches!(&lead, Part::Text { text, .. } if text.ends_with("It folds flat.")));
    assert!(answer::brief(&mut lead).is_none());

    let sources = [page(
        "The case is bulky. 3.8 out of 5 Customer Rating. Costs $79.",
    )];
    let cell = |t: &str| json!({"observed":{"text":t,"source":1}});
    let mut table: Part = serde_json::from_value(json!({"kind":"table","columns":["","A","B","C"],"rows":[
        [{"label":"Price"}, cell("$79"), cell("$79"), cell("$79")],
        [{"label":"Downside"}, cell("3.8 out of 5 Customer Rating"), cell("Case is bulky"), cell("The case is bulky")],
        [{"label":"Main downside"}, cell("3.8 out of 5"), cell("3.8 out of 5"), cell("Case is bulky")],
    ]}))
    .unwrap();
    assert!(answer::wordy(&table).is_none());
    answer::prune(&mut table, &sources).unwrap();
    let Part::Table { rows, .. } = &table else {
        panic!("no table")
    };
    assert_eq!(rows.len(), 2);
    assert!(matches!(&rows[1][1], Cell::Label(t) if t == "—"));
    assert!(matches!(&rows[1][2], Cell::Observed(_)));
}

fn page(text: &str) -> Source {
    Source {
        card: CardId::generate(),
        kind: CardKind::Page(zephium_core::ids::ItemId::generate()),
        page: Some(("https://example.com/".into(), "Lisbon".into())),
        text: text.into(),
        changed: 1,
        detail: None,
        dated: None,
        picture: None,
        extraction: zephium_core::work::WorkArtifactId::generate(),
    }
}

#[test]
fn a_promised_fact_is_searched_and_a_slip_costs_no_turn() {
    let queries = |searches: Value| -> Vec<(String, Option<u8>)> {
        let call = WorkModelToolCall {
            id: "1".into(),
            name: "look".into(),
            arguments: json!({"name":"Cars","steps":["Compare energy use",
                "Check German electricity and fuel rates"],"searches":searches}),
        };
        model::parse(call)
            .ok()
            .unwrap()
            .into_iter()
            .filter_map(|(t, _)| match t {
                Ok(Tool::WebSearch { query, step }) => Some((query, step)),
                _ => None,
            })
            .collect()
    };
    // Each says the step it serves; a step without one gets its own words,
    // ahead of a second search for another step.
    let many = json!([{"step":1,"query":"Model 3 test"},{"step":1,"query":"ID.3 test"},
        {"step":1,"query":"EV test"},{"step":1,"query":"EV table"}]);
    let many = queries(many);
    assert_eq!(many.len(), 4);
    assert_eq!(
        many[1],
        ("German electricity and fuel rates".into(), Some(2))
    );
    let named = queries(json!(["electricity rates German households"]));
    assert_eq!(
        named,
        [("electricity rates German households".into(), Some(2))]
    );

    let block = |id: u16, part: Value| -> Block {
        serde_json::from_value(json!({"id":id,"part":part})).unwrap()
    };
    let text = |words: &str| json!({"kind":"text","title":"Verdict","text":words,"sources":[]});
    let lead = "The available figures come from different tests without a German electricity price";
    let mut answer = Answer::default();
    let control =
        json!({"kind":"control","label":"Distance","input":{"number":{"min":1,"max":9}},"value":3});
    answer.put(block(1, control)).unwrap();
    // The control's number taken for a text: the text gets its own.
    assert_eq!(answer.place(&block(1, text(lead))), Some(101));
    answer.put(block(2, text(lead))).unwrap();
    let again =
        "Available figures come from different tests, and a German electricity price is missing";
    assert_eq!(answer.place(&block(3, text(again))), None);
    assert_eq!(answer.place(&block(2, text(again))), Some(2));
    assert_eq!(
        answer.place(&block(3, text("Book the early flight and stay in Graça"))),
        Some(3)
    );

    let mut table: Part = serde_json::from_value(json!({"kind":"table","columns":["","A","B"],"rows":[
        [{"label":"Drawing"},
         {"observed":{"text":"draws it directly on the GPU, without Virtual DOM diffing","source":1}},
         {"observed":{"text":"Comfortable for an hour or so, but heavy after that","source":1}}],
    ]}))
    .unwrap();
    answer::fit(&mut table);
    let Part::Table { rows, .. } = &table else {
        panic!("no table")
    };
    assert!(matches!(&rows[0][1], Cell::Observed(f) if f.text == "draws it directly on the GPU"));
    assert!(matches!(&rows[0][2], Cell::Observed(f) if f.text.ends_with("heavy after that")));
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
    answer::prune(&mut table, &sources).unwrap();
    assert!(matches!(&table, Part::Table { rows, .. } if matches!(&rows[0][3], Cell::Label(_))));
    let mut figures: Part = serde_json::from_value(json!({"kind":"figures","items":[
        {"label":"Hotel","fact":{"text":"€80 to €200 per night","source":1}},
        {"label":"Hotel","fact":{"text":"€80 to €200 per night in season","source":1}}]}))
    .unwrap();
    answer::prune(&mut figures, &sources).unwrap();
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
fn a_workspace_name_is_whole() {
    for (words, name) in [
        ("Headphones for flights.", "Headphones for flights"),
        (
            "How does GPUI compare with Tauri for a canvas application?",
            "How does GPUI compare with Tauri",
        ),
        (
            "Compare the A7C II and A7 III for cropping at a body budget of 2400 USD?",
            "Compare the A7C II and A7 III",
        ),
        (
            "A weekend in Lisbon in March for two, flying from Berlin",
            "A weekend in Lisbon in March for two",
        ),
        (
            "Tesla Model 3 or VW ID.3: which?",
            "Tesla Model 3 or VW ID.3",
        ),
    ] {
        assert_eq!(names::workspace(None, words).as_deref(), Some(name));
    }
    assert_eq!(names::workspace(None, " "), None);
}

#[test]
fn words_do_not_stand_against_the_sums() {
    let sources = [page(
        "Model 3 uses 18.52 kWh. ID.3 uses 18.88 kWh. A kWh costs 0.36 €.",
    )];
    let block = |id: u16, part: Value| -> Block {
        serde_json::from_value(json!({"id":id,"part":part})).unwrap()
    };
    let mut answer = Answer::default();
    answer.design = Some(Design {
        language: "en".into(),
        choice: Choice::Most,
        options: vec!["A".into(), "B".into(), "C".into()],
        controls: vec![],
    });
    for (title, text) in [
        ("VW ID.3 is slightly cheaper to charge", "It is."),
        ("Verdict", "Der ID.3 ist günstiger. Mehr dazu unten."),
        ("{runner} wins", "{winner} {amount} {other} {difference}"),
    ] {
        let lead = block(
            1,
            json!({"kind":"text","title":title,"text":text,"sources":[1]}),
        );
        assert!(answer.accepts(&lead).is_err());
    }
    let table = |unit: &str| {
        block(
            2,
            json!({"kind":"table","columns":["","A","B","C"],
        "pick":"if(s1(\"18.52 kWh\") <= 20, 1, 3)",
        "rows":[[{"label":"Energy"},
        {"calculated":"s1(\"18.52 kWh\")","unit":"kWh"},
        {"calculated":"s1(\"18.88 kWh\")","unit":unit},
        {"calculated":"s1(\"18.88 kWh\") - 0.001","unit":"kWh"}]]}),
        )
    };
    for unit in ["km", "kWh"] {
        let mut b = table(unit);
        answer.choice(&mut b.part).unwrap();
        answer.put(b).unwrap();
        let result = answer.refresh(&sources, "");
        if unit == "km" {
            assert!(result.is_err());
            continue;
        }
        let outputs = result.unwrap();
        assert!(matches!(outputs[&2], Output::Table(_, Some(2))));
        let lead = &answer.blocks().last().unwrap().part;
        assert!(
            matches!(lead,Part::Text {title,text,..} if title=="B · 18.88 kWh" && text=="That’s 0.001 kWh more than C (18.879 kWh).")
        );
        for text in ["B wins.", "It costs €5.", "The difference is {1}."] {
            assert!(!answer.qualitative(text));
        }
    }
}

#[test]
fn the_dial_and_the_calculation_share_the_same_decimal_scale() {
    let parse = |value: f64| {
        let call = WorkModelToolCall {
            id: "1".into(),
            name: "publish".into(),
            arguments: json!({"blocks":[{"id":1,"part":{
                "kind":"control","label":"Rate","unit":"EUR/kWh","decimals":4,
                "value":value, "input":{"range":{"min":0,"max":1,"step":0.0001}}
            }}]}),
        };
        model::parse(call).unwrap().remove(0).0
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

#[tokio::test]
async fn a_refused_look_is_retried_once_before_writing() {
    let bad = || {
        (
            0,
            vec![(
                "look",
                json!({"steps":["One"], "choice":"least","options":["A","B"],"language":"en"}),
            )],
        )
    };
    let (_dir, service, mut run, lead, script) = run(vec![bad(), bad()]).await;
    // No speculative search for a private question. A rejected plan with
    // pages already available proceeds to writing from those pages.
    run.state.request.words = "Find the message from a@example.org".into();
    let result = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Err(e) = run.advance(&lead).await {
                break e;
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(result, Error::Unavailable);
    {
        let requests = script.1.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert!(requests[1].messages.iter().any(|m| matches!(m,WorkModelMessage::User(parts) if parts.iter().any(|p| matches!(p,WorkModelPart::Text(t) if t.contains("two to four nonempty steps"))))));
    }
    assert!(run.answer_card().is_none());
    service.product.close().await.unwrap();
}

#[test]
fn the_recommendation_is_cited_and_follows_the_budget_without_prose() {
    let sources = [page("Large $50"), page("Small $20")];
    let mut answer = Answer::default();
    answer.design = Some(Design {
        choice: Choice::Recommend,
        controls: vec!["Budget".into()],
        options: vec![],
        language: "en".into(),
    });
    for block in [
        json!({"id":1,"part":{"kind":"control","label":"Budget","unit":"USD","input":{"number":{"min":0,"max":60}},"value":60}}),
        json!({"id":2,"part":{"kind":"table","title":"Sizes","columns":["","Large","Small"],"rows":[[{"label":"Price"},{"observed":{"text":"$50","source":1}},{"observed":{"text":"$20","source":2}}]],"pick":"if(s1(\"$50\") <= c1, 1, if(s2(\"$20\") <= c1, 2, 0))"}}),
    ] {
        answer.put(serde_json::from_value(block).unwrap()).unwrap();
    }
    for (n, expected, refs) in [
        (60, "Large", vec![1]),
        (35, "Small", vec![2]),
        (0, "Sizes", vec![1, 2]),
    ] {
        answer.set(1, n).unwrap();
        answer.refresh(&sources, "").unwrap();
        assert!(
            matches!(&answer.blocks().last().unwrap().part,Part::Text {title,sources,..} if title==expected && *sources==refs)
        );
    }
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

#[test]
fn an_unpriced_item_survives_and_the_partial_budget_recalculates() {
    let sources = [page("A workshop. Clay is $18 per person. Bring a smock.")];
    let schedule = json!({ "lead":"Reserve the workshop.", "sources":[1],
        "title":"Workshop",
        "heading":"Steps","days":false,"steps":[{"text":"Bring a smock.","source":1},{"text":"Collect the clay.","source":1}],
        "currency":"USD","limit":2,"controls":[
            {"label":"People","unit":"people","min":1,"max":10,"value":3},
            {"label":"Limit","unit":"USD","min":0,"max":500,"value":80}],
        "costs":[{"label":"Clay","formula":"s1(\"$18\") * c1"},{"label":"Smock","formula":""}],
        "labels":{"item":"Item","cost":"Cost","total":"Total","partial":"Partial total","remaining":"Left","unknown":"Price missing"}
    });
    let (mut answer, issues) = answer::check(&schedule, &sources, "", &[1]);
    assert!(issues.is_empty(), "{issues:?}");
    for (people, total, left) in [(3, "$54", "$26"), (5, "$90", "−$10")] {
        answer.set(1, people).unwrap();
        let values = answer.render(&sources, "").unwrap();
        let Output::Table(rows, None) = &values[&5] else {
            panic!()
        };
        assert_eq!(rows[1], ["Smock", "Price missing"]);
        assert_eq!(rows[2], ["Partial total", total]);
        assert_eq!(rows[3], ["Left", left]);
    }
}

#[tokio::test]
async fn a_paused_plan_explains_the_gap_without_becoming_a_finished_answer() {
    let (_directory, service, mut run, lead, _) = run(vec![]).await;
    run.state.sources.push(page("No opening times."));
    run.state.answer.design = Some(Design {
        choice: Choice::Plan,
        controls: vec![],
        options: vec![],
        language: "en".into(),
    });
    run.stalls = 3;
    while run.status_now() == TaskState::Running {
        if let Err(e) = run.advance(&lead).await {
            assert_eq!(e, Error::Capacity);
            break;
        }
    }
    assert_eq!(run.status_now(), TaskState::Waiting);
    assert!(matches!(&run.answer().blocks()[0].part,Part::Text{sources,..} if sources==&[1]));
    let resumed = service.resume(run.key()).await.unwrap();
    assert!(resumed.answer().blocks().is_empty());
    assert!(resumed.answer().missing_parts().is_some());
    service.product.close().await.unwrap();
}

#[tokio::test]
async fn disagreement_gets_one_correction_then_the_table_without_a_winner() {
    let bad = || {
        (
            0,
            vec![(
                "answer",
                json!({
                    "lead":"North wins.","sources":[1,2],"ranking":{
                        "metric":"Dry mass","unit":"g","direction":"less","winner":"North",
                        "options":[{"name":"North","formula":"s1('120 g')"},{"name":"South","formula":"s2('90 g')"}]
                    }
                }),
            )],
        )
    };
    let (_directory, service, mut run, lead, script) = run(vec![bad(), bad()]).await;
    run.state.sources = vec![page("North weighs 120 g."), page("South weighs 90 g.")];
    run.dug = true;
    tokio::time::timeout(Duration::from_secs(10), async {
        while run.status_now() == TaskState::Running {
            run.advance(&lead).await.unwrap();
        }
    })
    .await
    .unwrap();
    assert_eq!(run.status_now(), TaskState::Done);
    {
        let calls = script.1.lock().unwrap();
        assert_eq!(calls.len(), 2);
        assert!(calls[1].messages.iter().any(|m| matches!(m,WorkModelMessage::User(parts) if parts.iter().any(|p|matches!(p,WorkModelPart::Text(t) if t.contains("winner was North") && t.contains("calculation gives South"))))));
    }
    assert!(run
        .outputs()
        .unwrap()
        .values()
        .any(|v| matches!(v,Output::Table(rows,None) if rows[0][1..]==["120 g","90 g"])));
    assert!(run.answer().insufficient());
    service.product.close().await.unwrap();
}

#[test]
fn a_price_belongs_to_its_page_and_bad_rows_do_not_erase_a_plan() {
    let sources = [
        page("Student $12. Adult $12. Family $32."),
        page("Train $47."),
    ];
    let (answer, issues) = answer::check(
        &json!({
            "sources":[1,99],"lead":"Reserve the hall first.",
            "steps":[{"source":1,"text":"Confirm the booking."},{"source":99,"text":"Another place."}],
            "currency":"USD","costs":[{"label":"Admission","formula":"s1('Adult $12')"},{"label":"Travel","formula":"s1('$47')"}]
        }),
        &sources,
        "",
        &[1, 2],
    );
    assert!(!issues.is_empty());
    assert!(answer
        .blocks()
        .iter()
        .any(|b| matches!(&b.part,Part::Text{sources,..} if sources==&[1])));
    assert!(answer
        .blocks()
        .iter()
        .any(|b| matches!(&b.part,Part::Plan{items,..} if items.len()==1)));
    assert!(answer.render(&sources,"").unwrap().values().any(|out|matches!(out,Output::Table(rows,None) if rows[1][1]=="—" && rows[2]==["Partial total","$12"])));
}

#[test]
fn a_reopened_answer_keeps_the_basis_when_controls_reverse_the_result() {
    let sources = [page("One copy $4. Bundle $22.")];
    let (answer, issues) = answer::check(
        &json!({
            "lead":"Local collection only.","sources":[1],"controls":[
                {"label":"Copies","value":2,"min":1,"max":10},
                {"label":"Unused","value":3,"min":1,"max":8}],
            "currency":"USD","limit":0,"labels":{"total":"Total"},
            "steps":[{"source":1,"text":"Collect in person."}],
            "costs":[{"label":"Singles","formula":"s1('$4') * c1 + c2 - c2"},{"label":"Bundle","formula":"s1('$22')"}],
            "ranking":{"metric":"Price","unit":"USD","direction":"less","winner":"Singles",
              "options":[{"name":"Singles","formula":"s1('$4') * c1 + c2 - c2"},{"name":"Bundle","formula":"s1('$22')"}]}
        }),
        &sources,
        "",
        &[1],
    );
    assert!(issues.is_empty(), "{issues:?}");
    let mut reopened: Answer =
        serde_json::from_slice(&serde_json::to_vec(&answer).unwrap()).unwrap();
    assert_eq!(
        reopened
            .blocks()
            .iter()
            .filter(|b| matches!(b.part, Part::Table { .. }))
            .count(),
        1
    );
    assert!(reopened.set(2, 4).is_err());
    reopened.set(1, 7).unwrap();
    let out = reopened.refresh(&sources, "").unwrap();
    assert!(out.values().any(|v| matches!(v, Output::Table(_, Some(2)))));
    assert!(
        matches!(&reopened.blocks()[0].part,Part::Text{title,text,..} if title.contains("Bundle") && text.contains("Local collection only."))
    );
}

#[test]
fn an_unchecked_claim_cannot_break_a_tie_in_a_plain_table() {
    let sources = [page("North weighs 50 g. South weighs 50 g.")];
    let (answer, issues) = answer::check(
        &json!({
            "lead":"North is heavier.", "sources":[1],
            "table":{"columns":["Sample","Weight"],"rows":[["North","50 g"],["South","50 g"]]}
        }),
        &sources,
        "",
        &[1],
    );
    assert!(!issues.is_empty());
    assert!(answer.insufficient());
    assert!(answer
        .render(&sources, "")
        .unwrap()
        .values()
        .any(|v| matches!(v,Output::Table(rows,None) if rows.len()==2)));
}

#[test]
fn a_locked_price_stays_cited_without_a_dial() {
    let sources = [page("Admission $11.")];
    let (answer, issues) = answer::check(
        &json!({
            "lead":"Reserve tickets.", "sources":[1],
            "controls":[{"label":"Admission","value":11,"min":11,"max":11,"evidence":"s1('$11')"}],
            "currency":"USD","costs":[{"label":"Tickets","formula":"2 * c1"}]
        }),
        &sources,
        "",
        &[1],
    );
    assert!(issues.is_empty(), "{issues:?}");
    assert!(answer
        .render(&sources, "")
        .unwrap()
        .values()
        .any(|v| matches!(v,Output::Table(rows,None) if rows[0][1]=="$22")));
    assert!(!answer
        .blocks()
        .iter()
        .any(|b| matches!(b.part, Part::Control { .. })));
}

#[test]
fn the_same_annual_rate_is_a_tie_even_when_the_writer_picks_a_winner() {
    let sources = [page("| **Direct Saver** | 3.40% gross/AER | 3.65% gross/AER |\n| **Income Bonds** | 3.40% gross/3.45% AER | 3.59% gross/3.65% AER |")];
    let request = "Which paid higher annual interest on 1 January 2024, the UK NS&I Direct Saver or the Income Bonds? Compare AER.";
    let mut draft = json!({
        "lead":"Income Bonds paid the higher AER on 1 January 2024: 3.65%, compared with Direct Saver at 3.65%?",
        "sources":[1],"table":{"columns":["Account","AER"],"rows":[["Direct Saver","3.65%"],["Income Bonds","3.65%"]]}
    });
    for ranked in [false, true] {
        if ranked {
            draft["ranking"] = json!({"metric":"AER","direction":"more","winner":"Income Bonds","unit":"%",
                "options":[{"name":"Direct Saver","formula":"s1('3.65% gross/AER')"},
                           {"name":"Income Bonds","formula":"s1('3.65% AER')"}]});
        }
        let (answer, issues) = answer::check(&draft, &sources, request, &[1]);
        assert!(issues.is_empty(), "{issues:?}");
        assert!(
            matches!(&answer.blocks()[0].part, Part::Text {title,text,..}
            if title=="Direct Saver = Income Bonds" && text=="The result is the same (3.65%).")
        );
        assert!(answer
            .render(&sources, request)
            .unwrap()
            .values()
            .any(|v| matches!(v, Output::Table(_, None))));
    }
}

#[test]
fn billing_options_never_share_a_total() {
    let sources = [page("Monthly $9 | Yearly $99 | Two-year plan $189")];
    let mut draft = json!({
        "lead":"Each computer needs its own subscription.", "sources":[1],
        "controls":[{"label":"Computers","unit":"computers","value":1,"min":1,"max":500}],
        "currency":"USD","labels":{"total":"Total"},
        "costs":[{"label":"Monthly × 24 months","formula":"s1('$9') * 24 * c1"},
                 {"label":"Yearly × 2 years","formula":"s1('$99') * 2 * c1"},
                 {"label":"Two-year plan","formula":"s1('$189') * c1"}],
        "ranking":{"metric":"Total cost, 24 months","direction":"less","winner":"Two-year plan","unit":"USD",
            "options":[{"name":"Monthly","formula":"s1('$9') * 24 * c1"},
                       {"name":"Yearly","formula":"s1('$99') * 2 * c1"},
                       {"name":"Two-year plan","formula":"s1('$189') * c1"}]}
    });
    for request in [
        "Which Backblaze Computer Backup billing option has the lowest total cost for 24 months for one computer, monthly, yearly or two-year? Let me vary the number of computers.",
        "Choose a plan under $250.",
    ] {
        let (mut answer, issues) = answer::check(&draft, &sources, request, &[1]);
        assert!(issues.is_empty(), "{issues:?}");
        for (n, prices) in [(1, ["$216", "$198", "$189"]), (2, ["$432", "$396", "$378"])] {
            answer.set(1, n).unwrap();
            let outputs = answer.refresh(&sources, request).unwrap();
            assert!(!outputs.contains_key(&5));
            assert!(matches!(&outputs[&7], Output::Table(rows,Some(3)) if rows[0][1..]==prices));
        }
        // A budget and differently written line items still describe alternatives.
        draft["costs"] = json!([
            {"label":"Pay by month","formula":"c1 * 24 * s1('$9')"},
            {"label":"Pay by year","formula":"c1 * 2 * s1('$99')"},
            {"label":"Pay up front","formula":"c1 * s1('$189')"}
        ]);
    }
    draft["ranking"] = Value::Null;
    let (answer, issues) = answer::check(&draft, &sources, "Compare billing options.", &[1]);
    assert!(!issues.is_empty());
    assert!(
        matches!(&answer.render(&sources,"").unwrap()[&5], Output::Table(rows, None) if rows.len()==3)
    );
}

#[test]
fn one_of_two_equal_offers_can_still_go_on_a_bill() {
    let sources = [page("Morning pass $12. Evening pass $12. Locker $3.")];
    let request = "Compare the passes and include a locker under $20.";
    let (answer, issues) = answer::check(
        &json!({
            "lead":"The locker is optional.", "sources":[1], "currency":"USD",
            "ranking":{"metric":"Price","unit":"USD","direction":"less","winner":"tie",
                "options":[{"name":"Morning","formula":"s1('Morning pass $12')"},
                           {"name":"Evening","formula":"s1('Evening pass $12')"}]},
            "costs":[{"label":"Morning pass","formula":"s1('Morning pass $12')"},
                     {"label":"Locker","formula":"s1('Locker $3')"}]
        }),
        &sources,
        request,
        &[1],
    );
    assert!(issues.is_empty(), "{issues:?}");
    let out = answer.render(&sources, request).unwrap();
    assert!(matches!(&out[&5], Output::Table(rows, None)
        if rows[2] == ["Total", "$15"] && rows[3] == ["Remaining", "$5"]));
}

#[test]
fn shopping_keeps_only_cited_models_and_their_own_prices() {
    let sources = [
        page("Soundcore Life Q20 – $45. Light and comfortable. Save $10."),
        page("QuietComfort 15 costs $300. Comfortable on a plane."),
        page("Travel 4 folds flat."),
    ];
    let request = "Find me noise-cancelling headphones under $300";
    let (_, issues) = answer::check(
        &json!({"sources":[1],"lead":"Consider Soundcore."}),
        &sources,
        request,
        &[1, 2, 3],
    );
    assert!(!issues.is_empty());
    let reply = json!({
        "sources":[1,2,3], "lead":"Choose Soundcore Life Q20 for comfort.",
        "picks":[
            {"name":"QuietComfort 15","price":"$300","reason":"Comfortable on a plane","source":2},
            {"name":"Travel 4","price":"$45","reason":"Folds flat","source":3},
            {"name":"Soundcore Life Q20","price":"$45","reason":"Light and comfortable","source":1},
            {"name":"Travel 44","price":"$45","reason":"Folds flat","source":3}
        ]
    });
    let (a, issues) = answer::check(&reply, &sources, request, &[1, 2, 3]);
    assert!(!issues.is_empty());
    let out = a.render(&sources, request).unwrap();
    let Output::Table(rows, None) = &out[&8] else {
        panic!()
    };
    assert_eq!(rows.len(), 3);
    assert_eq!(
        rows[0],
        ["Soundcore Life Q20", "$45", "Light and comfortable"]
    );
    assert_eq!(rows[1][1], "Price unavailable");
    assert_eq!(rows[2][1], "$300 · Over budget");
    let mut reply = reply;
    reply["picks"][2]["price"] = json!("$10");
    let (a, _) = answer::check(&reply, &sources, request, &[1, 2, 3]);
    assert!(
        matches!(&a.render(&sources,request).unwrap()[&8], Output::Table(rows,_) if rows.iter().all(|r| r[1] != "$10"))
    );
}

#[test]
fn quoted_ceilings_and_sale_prices_survive_without_borrowing_another_models_price() {
    let sources = [page(
        "Space One for $100 or less. Travel 4 folds flat. Beats Studio Pro $149.00List:$299.99",
    )];
    let request = "Recommend headphones under $300";
    let reply = json!({
        "sources":[1],"lead":"I would choose Space One for comfort.",
        "picks":[
            {"name":"Space One","price":"$100","reason":"Comfort","source":1},
            {"name":"Travel 4","price":"$149.00","reason":"Folds flat","source":1},
            {"name":"Beats Studio Pro","price":"$149","reason":"Battery life","source":1}
        ]
    });
    let (a, issues) = answer::check(&reply, &sources, request, &[1]);
    assert!(!issues.is_empty());
    let saved: Answer = serde_json::from_slice(&serde_json::to_vec(&a).unwrap()).unwrap();
    let out = saved.render(&sources, request).unwrap();
    let Output::Table(rows, None) = &out[&8] else {
        panic!()
    };
    assert_eq!(rows[0][1], "$100 or less");
    assert_eq!(rows[1][1], "$149.00");
    assert_eq!(rows[2][1], "Price unavailable");
}

#[tokio::test]
async fn a_plan_only_names_an_empty_workspace() {
    let (_directory, service, original, _, _) = run(vec![]).await;
    let mut scope = original.key().scope();
    let product = &service.product;
    for existing in ["", "Best kettle", "New workspace 3", "my_own-name"] {
        let revision = product.snapshot(scope).await.unwrap().revision;
        scope.workspace = product
            .submit(scope, revision, Intent::CreateWorkspace(String::new()))
            .await
            .unwrap()
            .workspace;
        let mut run = service
            .start(scope, original.state.request.clone())
            .await
            .unwrap();
        if !existing.is_empty() {
            let revision = product.snapshot(scope).await.unwrap().revision;
            product
                .submit(scope, revision, Intent::RenameWorkspace(existing.into()))
                .await
                .unwrap();
        }
        run.execute(Tool::Plan {
            design: None,
            steps: vec!["Check prices".into(), "Compare features".into()],
            name: Some("kettle-prices".into()),
        })
        .await
        .unwrap();
        let name = product
            .snapshot(scope)
            .await
            .unwrap()
            .canvas
            .unwrap()
            .workspace
            .name;
        assert_eq!(
            name,
            if existing.is_empty() {
                "Kettle prices"
            } else {
                existing
            }
        );
    }
    service.product.close().await.unwrap();
}

#[test]
fn shopping_checks_the_price_column_and_keeps_model_variants_separate() {
    let sources = [
        page("The Studio A4 is light. Studio A4C has better sound. Travel 2 folds flat. Travel 3 is small."),
        page("Model | Use | Price\nStudio A4 | Flights | $278\nStudio A4C | Home | $140\nTravel 2 | Commute | $10/month\nTravel 3 | Travel | $40 off"),
        page("Studio A4 is light. Studio A4C is comfortable."),
    ];
    let request = "Find me headphones under $300";
    let reply = json!({
        "lead":"I'd pick Studio A4 for comfort. Another pair costs $999.",
        "sources":[1],"picks":[
            {"name":"Studio A4","reason":"Light","source":1},
            {"name":"Travel 2","reason":"Folds flat","source":1},
            {"name":"Travel 3","reason":"Small","source":1},
            {"name":"Studio A4C","reason":"Better sound","source":1}
        ]
    });
    let (a, _) = answer::check(&reply, &sources, request, &[1, 2, 3]);
    let out = a.render(&sources, request).unwrap();
    assert!(
        matches!(&a.blocks()[0].part,Part::Text{text,..} if text=="I'd pick Studio A4 for comfort.")
    );
    assert!(
        matches!(&a.blocks()[1].part,Part::Table{rows,..} if matches!(&rows[0][1],Cell::Observed(f) if f.source==2))
    );
    let Output::Table(rows, _) = &out[&8] else {
        panic!()
    };
    assert_eq!(rows[0][1], "$278");
    assert_eq!(rows[1][1], "$140");
    assert!(rows[2..].iter().all(|r| r[1] == "Price unavailable"));
}

#[test]
fn a_cut_answer_keeps_complete_fields_and_never_takes_a_budget_as_a_price() {
    let sources = [page(
        "Quiet 4\n$178.99at Shop\nQuiet 4C is among the best headphones under $300.",
    )];
    let request = "Find me headphones under $300";
    let reply = model::answer_parts(json!(r#"{"sources":[1],"lead":"I would choose Quiet 4 for the fit.","picks":[{"name":"Quiet 4","source":1,"reason":"Good fit"},{"name":"Quiet 4C","source":1,"reason":"Light","price":"$300"}],"details":"cu"#)).unwrap();
    let (a, _) = answer::check(&reply, &sources, request, &[1]);
    assert!(
        matches!(&a.blocks()[1].part, Part::Table {rows,..} if matches!(&rows[0][1], Cell::Observed(f) if f.source == 1))
    );
    assert!(
        matches!(&a.render(&sources,request).unwrap()[&8],Output::Table(rows,_) if rows[0][1]=="$178.99" && rows[1][1]=="Price unavailable")
    );
}

#[tokio::test]
async fn a_refused_correction_keeps_a_checked_table_without_a_lead() {
    let first = json!({"sources":[1],"picks":[
        {"name":"Kettle 0","source":1,"reason":"Quick boiling"}
    ]});
    let (_directory, service, mut run, lead, script) = run(vec![
        (0, vec![("answer", first)]),
        (
            0,
            vec![("answer", json!({"sources":[1],"lead":"It costs $999."}))],
        ),
    ])
    .await;
    run.state.sources = vec![page("Kettle 0 costs $39.")];
    run.dug = true;
    tokio::time::timeout(Duration::from_secs(8), async {
        while run.status_now() == TaskState::Running {
            run.advance(&lead).await.unwrap();
        }
    })
    .await
    .unwrap();
    assert_eq!(script.1.lock().unwrap().len(), 2);
    let outputs = run.outputs().unwrap();
    assert_eq!(outputs.len(), 1);
    assert!(matches!(&outputs[&8], Output::Table(rows, _) if rows[0][1] == "$39"));
    service.product.close().await.unwrap();
}

#[tokio::test]
async fn missing_prices_get_one_search_and_three_attempts_including_failures() {
    let reply = || {
        (
            0,
            vec![(
                "answer",
                json!({
                    "lead":"I would pick Kettle 0 for quick boiling.",
                    "sources":[1],"picks":[
                        {"name":"Kettle 0","source":1,"reason":"Quick boiling"},
                        {"name":"Kettle 1","source":1,"reason":"Small"}
                    ]
                }),
            )],
        )
    };
    let (_directory, service, mut run, lead, script) = run(vec![reply(), reply()]).await;
    run.state
        .sources
        .push(page("Kettle 0 boils quickly. Kettle 1 is small."));
    run.state
        .record
        .push(Activity::Search(run.state.sources[0].card));
    tokio::time::timeout(Duration::from_secs(8), async {
        while run.status_now() == TaskState::Running {
            run.advance(&lead).await.unwrap();
        }
    })
    .await
    .unwrap();
    assert_eq!(script.1.lock().unwrap().len(), 2);
    assert_eq!(run.state.searches(), 2);
    assert_eq!(service.host.read.lock().unwrap().len(), 3);
    assert!(
        matches!(&run.outputs().unwrap()[&8],Output::Table(rows,_) if rows[0][1]=="$09.50" && rows[1][1]=="Price unavailable")
    );
    service.product.close().await.unwrap();
}

#[test]
fn no_prices_keeps_the_writers_recommendation_and_one_explanation() {
    let sources = [page("Studio 4 is light. Studio 5 folds flat.")];
    let (a, _) = answer::check(
        &json!({
            "lead":"I would pick Studio 4 for comfort. Price unavailable.",
            "sources":[1],"picks":[
                {"name":"Studio 4","source":1,"reason":"Light"},
                {"name":"Studio 5","source":1,"reason":"Folds flat"}
            ]
        }),
        &sources,
        "Recommend headphones under $300",
        &[1],
    );
    let Part::Text { text, .. } = &a.blocks()[0].part else {
        panic!()
    };
    assert!(text.starts_with("I would pick Studio 4 for comfort."));
    assert_eq!(text.matches("prices").count(), 1);
    assert!(!text.contains("Price unavailable"));
}
