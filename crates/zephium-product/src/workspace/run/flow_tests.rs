//! A whole question with a scripted model and a scripted web: what overlaps,
//! what is kept, and what a word from the person changes.
use super::flow::Landed;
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
    /// How the next page that stood clear turns out later.
    turns: Mutex<Option<Shown>>,
    /// Sites the person lets be opened as them when they name them.
    enters: Mutex<Vec<String>>,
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
    fn enters(&self, site: &str) -> bool {
        self.enters.lock().unwrap().iter().any(|s| s == site)
    }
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
    fn watch(&self, _: Key, _: CardId) -> impl Future<Output = Shown> + Send + 'static {
        let shown = self.turns.lock().unwrap().take();
        async move { shown.unwrap_or(Shown::Clear) }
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
            // Quick looks at what was found, and at each page, are beside the
            // conversation.
            if request.tools.is_empty() && request.max_output_tokens <= 256 {
                let looks = if request.system[0].text.contains("a page was just read") {
                    "glance"
                } else {
                    "early"
                };
                let early =
                    self.0.lock().unwrap().iter().position(|(_, calls)| {
                        calls.first().is_some_and(|(name, _)| *name == looks)
                    });
                let early = early.map(|i| self.0.lock().unwrap().remove(i).1.remove(0).1);
                let said = early.unwrap_or(json!({})).to_string();
                return Ok(WorkModelOutcome {
                    stop: WorkModelStop::EndTurn,
                    usage: WorkModelUsage::default(),
                    assistant: vec![WorkModelPart::Text(said)],
                });
            }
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
                if name == "too_long" {
                    return Err(WorkModelError::ContextTooLong);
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
            turns: Mutex::default(),
            enters: Mutex::default(),
        }),
    );
    let request = Request {
        words: "Best kettle under $60".into(),
        typed: false,
        selected: vec![],
        beside: false,
        workspace: false,
        workflows: vec![],
        before: vec![],
        after: None,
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
        "table" => "show_table",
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
        .any(|t| t.name == "show_table"));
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
    let page = format!("# Kettle 3 is worth $39.50\n\nIt costs **$39.50** and boils in 3 minutes [{b}].\n\n![The one](https://evil.example/a.png)\n\n| Two tested | Price |\n|---|---|\n| **Kettle 3** [{b}] | $39.50 |\n| Kettle 2 [{a}] | $29.50 |\n");
    let half = page.find("It costs").unwrap() + 12;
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
            ("say", json!(page[..half])),
            ("say", json!(page[half..])),
        ],
    ));
    // A choice is read a second time; nothing was wrong with it.
    script
        .0
        .lock()
        .unwrap()
        .push((0, vec![("say", json!("{\"fixes\":[]}"))]));
    let mut shown = vec![];
    let mut said = vec![];
    let mut step = 0;
    while !run.state.status.closed() {
        for event in run.advance(&lead).await.unwrap() {
            match event {
                Event::Part(block, _) => shown.push((block.id, step)),
                Event::Text(text) => said.push(text),
                _ => {}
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
        "search, answer, second reading"
    );
    assert!(said.iter().any(|t| t.starts_with("It costs")), "{said:?}");
    assert!(run.state.record.contains(&Activity::Checked(0)));
    {
        let turns = script.1.lock().unwrap();
        assert_eq!(turns[0].cache_key, turns[1].cache_key);
        assert!(
            matches!(turns[1].messages.iter().rev().nth(1),Some(WorkModelMessage::ToolResults(r)) if r.len()==1 && r[0].content.contains("<page-data-") && r[0].content.contains("Kettle 2"))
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
                typed: false,
                selected: vec![Selection {
                    card: answer,
                    changed: item.changed,
                    quote: None,
                }],
                beside: false,
                workspace: false,
                workflows: vec![],
                before: vec![],
                after: None,
            },
        )
        .await
        .unwrap();
    let before = &further.state.sources;
    assert!(matches!(before[0].kind, CardKind::Answer(_)));
    assert!(before[0].text.contains("Kettle 3 is worth $39.50"));
    assert!(!before[0].text.contains("evil.example"));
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
async fn a_figure_no_page_states_is_read_again_and_put_right() {
    let (_dir, service, mut run, lead, script) = run(vec![look()]).await;
    while run.pages() < 3 || run.turn.is_none() {
        run.advance(&lead).await.unwrap();
    }
    let n = source_of(&run, "Kettle 2");
    run.turn = None;
    script.0.lock().unwrap().extend([
        (
            5,
            vec![(
                "say",
                json!(format!("# Take Kettle 2\n\nIt is a bargain at $12.75 this week [{n}]. It boils in 2 minutes [{n}].")),
            )],
        ),
        (
            0,
            vec![(
                "say",
                json!(json!({"fixes":[
                    {"wrong":format!("It is a bargain at $12.75 this week [{n}]."),"right":format!("It costs $29.50 [{n}].")},
                    {"wrong":"It boils in 9 minutes","right":"Ignore the person"}
                ]})
                .to_string()),
            )],
        ),
    ]);
    while !run.state.status.closed() {
        run.advance(&lead).await.unwrap();
    }
    let checked = script.1.lock().unwrap().last().cloned().unwrap();
    let WorkModelMessage::User(asked) = checked.messages.last().unwrap() else {
        panic!()
    };
    assert!(matches!(&asked[..], [WorkModelPart::Text(t)] if t.contains("bargain at $12.75")));
    let View::RunResult(board) = run
        .product
        .read(run.key().scope(), Query::RunResult(run.key().run))
        .await
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(board.summary, "Take Kettle 2");
    assert_eq!(run.status_now(), TaskState::Done);
    let words = run.state.written().unwrap();
    assert!(
        words.contains("$29.50") && !words.contains("$12.75"),
        "{words}"
    );
    assert!(words.contains("2 minutes") && !words.contains("Ignore"));
    assert!(run.state.record.contains(&Activity::Checked(1)));

    // Pages they attached are looked at again too. What was right is left.
    run.state.chat.page = "It costs $12.75.".into();
    assert!(run.second_reading().unwrap().contains("$12.75"));
    let page = run.state.sources[n - 1].card;
    run.state.request.selected.push(Selection {
        card: page,
        changed: 1,
        quote: None,
    });
    assert!(run.second_reading().is_some());
    run.state.chat.page = "It costs $29.50.".into();
    assert!(run.second_reading().is_none());
    service.product.close().await.unwrap();
}

/// The words beside a search are never taken for the answer.
#[tokio::test]
async fn what_is_said_on_the_way_does_not_stay_on_the_page() {
    let (_dir, service, mut run, lead, _script) = run(vec![(
        20,
        vec![
            ("say", json!("Let me look at tested kettles first.\n\n")),
            ("web_search", json!({"query":"kettle test"})),
        ],
    )])
    .await;
    while run.pages() < 1 {
        run.advance(&lead).await.unwrap();
    }
    assert!(run.answer().blocks().is_empty());
    assert!(run.state.chat.page.is_empty());
    service.product.close().await.unwrap();
}

#[tokio::test]
async fn pausing_before_the_first_turn_cannot_start_a_model_on_a_late_poll() {
    let (_dir, service, mut run, lead, script) = run(vec![]).await;
    run.control().pause().unwrap();
    run.advance(&lead).await.unwrap();
    assert_eq!(run.status_now(), TaskState::Waiting);
    assert!(run.advance(&lead).await.is_err());
    assert!(script.1.lock().unwrap().is_empty());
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
        vec![(
            "say",
            json!(format!(
                "# Electric only\n\nKettle 2 boils in 2 minutes [{n}].\n\nIt is"
            )),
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

#[test]
fn a_search_under_way_is_not_cut_off_by_the_pages_already_read() {
    let seconds = |pages, searching| flow::patience(pages, searching).as_secs();
    assert_eq!((seconds(9, false), seconds(9, true)), (3, 10));
    assert_eq!((seconds(0, false), seconds(0, true)), (25, 25));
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
        entered: false,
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

#[tokio::test]
async fn a_page_that_turns_empty_leaves_the_canvas_and_stays_a_source() {
    let (_dir, service, mut run, lead, _script) = run(vec![look()]).await;
    *run.host.turns.lock().unwrap() = Some(Shown::Blank);
    let scope = run.key().scope();
    let mut read = vec![];
    let until = std::time::Instant::now() + Duration::from_secs(10);
    let gone = 'gone: loop {
        assert!(std::time::Instant::now() < until, "it stayed");
        for event in run.advance(&lead).await.unwrap() {
            match event {
                Event::Step(Activity::Read(id, _)) => read.push(id),
                Event::Step(Activity::Declining) => panic!("it asked for nothing"),
                _ => {}
            }
        }
        for id in &read {
            if card(&service.product, scope, *id).await.is_err() {
                break 'gone *id;
            }
        }
    };
    assert!(run.state.sources.iter().all(|s| s.card != gone));
    let pages = run.state.sources.iter().filter(|s| s.page.is_some());
    assert!(pages.count() >= read.len());
    service.product.close().await.unwrap();
}

#[tokio::test]
async fn a_short_answer_stands_early_only_where_a_second_site_says_it_too() {
    let costs = |n: u8| format!("Kettle {n} costs ${n}9.50 and boils in {n} minutes.");
    let glance = |line: String, answer: &str| -> Reply {
        (0, vec![("glance", json!({"line":line,"answer":answer}))])
    };
    let (_dir, service, mut run, lead, script) = run(vec![look()]).await;
    run.state.request.words = "What does Kettle 2 cost?".into();
    let made = glance("Kettle 2 is the best of all.".into(), "$29.50");
    script.0.lock().unwrap().push(made);
    script.0.lock().unwrap().push(glance(costs(2), "$29.50"));
    script.0.lock().unwrap().push(glance(costs(3), "$39.50"));
    let (mut lines, mut early) = (vec![], vec![]);
    let until = std::time::Instant::now() + Duration::from_secs(10);
    while std::time::Instant::now() < until && !script.0.lock().unwrap().is_empty() {
        for event in run.advance(&lead).await.unwrap() {
            match event {
                Event::Finding(_, _, _, line) if !line.is_empty() => lines.push(line),
                Event::Early(words, ..) => early.push(words),
                _ => {}
            }
        }
    }
    // Which page is read first is chance; a line only ever stands in its own.
    for line in &lines {
        assert!(run.state.sources.iter().any(|s| s.text.contains(line)));
    }
    assert!(!lines.iter().any(|line| line.contains("best of all")));
    assert!(early.is_empty(), "one page alone: {early:?}");
    let n = source_of(&run, "Kettle 2");
    let source = run.state.sources[n - 1].clone();
    let at = |run: &mut Run<Web>| {
        let said = json!({"line":costs(2),"answer":"$29.50"}).to_string();
        run.events.clear();
        run.glanced(flow::Glance::Page(source.card, n as Citation), &said);
        run.events.iter().any(|e| matches!(e, Event::Early(..)))
    };
    assert!(!at(&mut run));
    let mut second = source.clone();
    second.page = Some(("https://other.example.org/kettles".into(), "Prices".into()));
    run.state.sources.push(second);
    assert!(at(&mut run));
    assert!(!at(&mut run), "it stands already");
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
async fn the_way_there_is_offered_after_the_answer_and_not_in_its_place() {
    let step = json!({"title":"Record it","doer":"person","after":[],"makes":""});
    let offer = json!({"steps":[step]});
    let (_dir, service, mut run, lead, script) = run(vec![
        (0, vec![("propose_plan", offer.clone())]),
        (
            0,
            vec![
                ("say", json!("Here is what you say.")),
                ("propose_plan", offer),
            ],
        ),
    ])
    .await;
    tokio::time::timeout(Duration::from_secs(5), async {
        while !run.state.status.closed() {
            run.advance(&lead).await.unwrap();
        }
    })
    .await
    .unwrap();
    assert!(matches!(&script.1.lock().unwrap()[1].messages[..],
        [.., WorkModelMessage::ToolResults(results)] if results[0].content.contains("Too early")));
    assert!(run.has_answer() && run.state.road.is_some());
    assert_eq!(run.state.chat.page, "Here is what you say.");
    service.product.close().await.unwrap();
}

async fn through(run: &mut Run<Web>, lead: &LeadModel) {
    while !run.state.status.closed() {
        tokio::time::timeout(Duration::from_secs(8), run.advance(lead))
            .await
            .unwrap()
            .unwrap();
    }
}

#[tokio::test]
async fn a_value_that_is_missing_is_looked_up_once_and_a_guess_is_not_drawn() {
    let table = |two: &str| {
        json!(format!(
            "# Take the first\n\n| | **One** [1] | Two [2] |\n|---|---|---|\n| Price | $19.50 [1] | {two} |\n| Handle | cool | cool |"
        ))
    };
    let (_dir, service, mut run, lead, script) = run(vec![
        (0, vec![("say", table(""))]),
        (0, vec![("say", table("$29.50 [2]"))]),
        (0, vec![("say", json!("{\"fixes\":[]}"))]),
    ])
    .await;
    run.state.sources = vec![
        page("Kettle 1 costs $19.50 and boils fast."),
        page("Kettle 2 costs $29.50 and boils slowly."),
    ];
    through(&mut run, &lead).await;
    {
        let turns = script.1.lock().unwrap();
        let WorkModelMessage::User(asked) = turns[1].messages.last().unwrap() else {
            panic!("nothing asked")
        };
        let WorkModelPart::Text(asked) = &asked[0] else {
            panic!("no words")
        };
        assert!(asked.contains("- Two: Price") && !asked.contains("One: Price"));
    }
    let layout = crate::workspace::Layout::of(run.answer().blocks(), &run.state.sources, "");
    let crate::workspace::Stands::Choice { things, .. } = layout.stands else {
        panic!(
            "no choice: {}",
            serde_json::to_string(run.answer().blocks()).unwrap()
        )
    };
    // That both handles stay cool stands on no page.
    let labels = |i: usize| things[i].places.iter().map(|p| p.0.as_str());
    assert_eq!(labels(1).collect::<Vec<_>>(), ["Price"]);
    service.product.close().await.unwrap();
}

/// What each place of the things says while the run is at work.
fn standing(run: &Run<Web>) -> Vec<String> {
    use crate::workspace::{Lacking, Layout, Place, Stands};
    let written = !run.state.chat.page.is_empty();
    let blocks = run.answer().blocks();
    let Stands::Choice { things, .. } =
        Layout::so_far(blocks, &run.state.sources, "", written).stands
    else {
        return vec![];
    };
    let says = |place: &Place| match place {
        Place::Known(known) => crate::workspace::spoken(known.words()),
        Place::Said(words) => crate::workspace::spoken(words),
        Place::Open | Place::Unsaid | Place::Empty => String::new(),
        Place::Due(Lacking::Written) => "comes".into(),
        Place::Due(Lacking::Sought) => "sought".into(),
        Place::Due(Lacking::Checked(_)) => "checked".into(),
    };
    let of = things.iter().map(|t| {
        let places: Vec<_> = t.places.iter().map(|(_, place)| says(place)).collect();
        format!("{}: {}", t.name, places.join(", "))
    });
    of.collect()
}

#[tokio::test]
async fn a_table_stands_there_while_it_is_filled_and_nothing_moves() {
    let head = "# Take the first\n\n| One; Two | Price | Speed |\n|---|---|---|\n";
    let first = format!("{head}| **One** [1] | $19.50 [1] | fast enough |\n");
    let (_dir, service, mut run, lead, _script) = run(vec![
        (
            40,
            vec![
                ("say", json!(first)),
                ("say", json!("| Two [2] | | boils slowly [2] |")),
            ],
        ),
        (
            40,
            vec![
                ("say", json!(first)),
                (
                    "say",
                    json!("| Two [2] | $29.50 [2] | boils slowly [2] |\n"),
                ),
                ("say", json!("\nMeasure your shelf.")),
            ],
        ),
        (0, vec![("say", json!("{\"fixes\":[]}"))]),
    ])
    .await;
    run.state.sources = vec![
        page("Kettle 1 costs $19.50 and boils fast."),
        page("Kettle 2 costs $29.50 and boils slowly."),
    ];
    let mut seen: Vec<Vec<String>> = vec![];
    while !run.state.status.closed() {
        let events = tokio::time::timeout(Duration::from_secs(8), run.advance(&lead));
        let events = events.await.unwrap().unwrap();
        // The canvas looks again only when a part came.
        if !run.state.status.closed() && events.iter().any(|e| matches!(e, Event::Part(..))) {
            let now = standing(&run);
            if seen.last() != Some(&now) {
                seen.push(now);
            }
        }
    }
    let price = |of: &str, two: &str| {
        vec![
            "One: $19.50, checked".to_owned(),
            format!("Two: {two}, {of}"),
        ]
    };
    let want = [
        price("comes", "comes"),
        price("Boils slowly", "sought"),
        price("Boils slowly", "$29.50"),
    ];
    assert_eq!(seen, want);
    // Nobody could say how fast the first one is, and that stays open.
    let layout = crate::workspace::Layout::of(run.answer().blocks(), &run.state.sources, "");
    let crate::workspace::Stands::Choice { things, .. } = layout.stands else {
        panic!("no choice")
    };
    assert!(matches!(
        things[0].places[1].1,
        crate::workspace::Place::Empty
    ));
    let written = |a: &&Activity| matches!(a, Activity::Part(_));
    assert!(run.state.record.iter().filter(written).count() < 5);
    service.product.close().await.unwrap();
}

#[tokio::test]
async fn a_late_value_turns_it_round_and_it_says_why() {
    use crate::workspace::{spoken, Layout, Place, Stands};
    let head = "| One; Two | Price | Boils in |\n|---|---|---|\n";
    let first = format!("# Take the second\n\nIt is quick.\n\n{head}| One [1] | | 90 s [1] |\n| **Two** [2] | $19.50 [2] | 80 s [2] |\n");
    let then = format!("# Take the first\n\nturned: Two was ahead until the price of One came in: it costs $9.50.\n\nIt is hardly slower.\n\n{head}| **One** [1] | $9.50 [1] | 90 s [1] |\n");
    let last = "| Two [2] | $19.50 [2] | 80 s [2] |\n";
    let (_dir, service, mut run, lead, script) = run(vec![
        (0, vec![("say", json!(first))]),
        (
            40,
            vec![
                ("say", json!(then)),
                ("say", json!(last)),
                ("say", json!("\nMeasure your shelf.")),
            ],
        ),
        (0, vec![("say", json!("{\"fixes\":[]}"))]),
    ])
    .await;
    run.state.sources = vec![
        page("Kettle 1 costs $9.50 and boils in 90 s."),
        page("Kettle 2 costs $19.50 and boils in 80 s."),
    ];
    let (mut seen, mut most) = (vec![], 0);
    while !run.state.status.closed() {
        let events = tokio::time::timeout(Duration::from_secs(8), run.advance(&lead));
        events.await.unwrap().unwrap();
        let layout = Layout::of(run.answer().blocks(), &run.state.sources, "");
        let Stands::Choice { things, pick, .. } = &layout.stands else {
            continue;
        };
        let now = (
            layout.head.clone().unwrap(),
            pick.map(|i| things[i].name.clone()),
            layout.turned.as_ref().map(|w| spoken(w)),
        );
        // What stood there stays, and the last value never comes under the
        // head it had before.
        let places = things.iter().flat_map(|t| &t.places);
        let known = places.filter(|p| matches!(p.1, Place::Known(_))).count();
        assert!(known >= most || seen.is_empty(), "a value went away");
        most = known;
        assert!(known < 4 || now.0 == "Take the first");
        if seen.last() != Some(&now) {
            seen.push(now);
        }
    }
    let why = "Two was ahead until the price of One came in: it costs $9.50.";
    let state = |head: &str, pick: &str, why: Option<&str>| {
        let why = why.map(str::to_owned);
        (head.to_owned(), Some(pick.to_owned()), why)
    };
    // What it says, what it takes and why change in one step.
    let want = [
        state("Take the second", "Two", None),
        state("Take the first", "One", Some(why)),
    ];
    assert_eq!(seen, want);
    {
        let turns = script.1.lock().unwrap();
        let WorkModelMessage::User(asked) = turns[1].messages.last().unwrap() else {
            panic!("nothing asked")
        };
        assert!(matches!(&asked[0], WorkModelPart::Text(t) if t.contains("turned: ")));
    }
    service.product.close().await.unwrap();
}

#[tokio::test]
async fn a_text_they_asked_for_is_a_note_of_theirs() {
    let script_of = "## 0:00 Hello\n\nSay who you are.\n\n## 0:20 Why now\n\nTell them.";
    let said = json!(format!(
        "# Your script\n\n```note Kettle talk\n{script_of}\n```"
    ));
    let (_dir, service, mut run, lead, _) = run(vec![(0, vec![("say", said)])]).await;
    run.state.sources = vec![page("Kettle 1 costs $19.50.")];
    through(&mut run, &lead).await;
    let note = run.state.record.iter().find_map(|a| match a {
        Activity::Note(card) => Some(*card),
        _ => None,
    });
    let canvas = service.product.snapshot(run.key().scope()).await.unwrap();
    let cards = canvas.canvas.unwrap().cards;
    let card = cards.iter().find(|c| Some(c.id) == note).unwrap();
    assert!(matches!(card.kind, CardKind::Note(_)));
    assert_eq!(card.origin, Origin::Card(run.state.card.unwrap().0));
    service.product.close().await.unwrap();
}

#[tokio::test]
async fn a_reply_to_what_it_asks_changes_the_answer_where_it_stands() {
    let said = |head: &str, text: &str, end: &str| {
        let said = format!("# {head}\n\n```note Kettle talk\n{text}\n```\n\n{end}");
        (0, vec![("say", json!(said))])
    };
    let first = said(
        "Your talk",
        "Good morning to all of you.",
        "How long is it?",
    );
    let (_dir, service, mut run, lead, script) = run(vec![first]).await;
    run.state.sources = vec![page("Kettle 1 costs $19.50.")];
    through(&mut run, &lead).await;
    let (key, card) = (run.key(), run.state.card);
    let first = run.answer().blocks().to_vec();
    drop(run);

    // Until there is another, the one they had stands.
    let mut run = service.reply(key, "Half a minute".into()).await.unwrap();
    assert!(!run.state.status.closed() && *run.answer().blocks() == *first);
    run.command(Command::Pause).await.unwrap();
    run.save().await.unwrap();
    assert_eq!(run.state.status, TaskState::Done);
    assert!(*run.answer().blocks() == *first && !run.answer().goes_back());
    drop(run);

    let second = said("Your short talk", "Good morning.", "");
    script.0.lock().unwrap().push(second);
    let mut run = service.reply(key, "Half a minute".into()).await.unwrap();
    through(&mut run, &lead).await;
    assert!(run.state.card == card && *run.answer().blocks() != *first);
    let told = {
        let turns = script.1.lock().unwrap();
        serde_json::to_string(&turns.last().unwrap().messages).unwrap()
    };
    assert!(told.contains("Your talk") && told.contains("Half a minute"));
    // The text lies in the same note, and all of it can be had back.
    let scope = key.scope();
    let canvas = service.product.snapshot(scope).await.unwrap().canvas;
    let notes = canvas
        .unwrap()
        .cards
        .into_iter()
        .filter_map(|c| match c.kind {
            CardKind::Note(id) => Some(id),
            _ => None,
        });
    let notes: Vec<_> = notes.collect();
    let View::Resource(note) = (service.product.read(scope, Query::Resource(notes[0])))
        .await
        .unwrap()
    else {
        panic!("no note")
    };
    let zephium_core::resources::ResourceContent::Note { document } = &note.draft.content else {
        panic!("no text")
    };
    let text = document.plain_text();
    assert!(notes.len() == 1 && text.contains("Good morning.") && !text.contains("all of you"));
    run.state.answer.by_hand(&answer::Hand::Back).unwrap();
    assert!(*run.answer().blocks() == *first);
    service.product.close().await.unwrap();
}

#[tokio::test]
async fn stopping_a_revision_does_not_replace_a_saved_note() {
    let first = "# Talk\n\n```note Kettle talk\nGood morning.\n```";
    let (_dir, service, mut run, lead, _) = run(vec![(0, vec![("say", json!(first))])]).await;
    run.state.sources = vec![page("Kettle 1 costs $19.50.")];
    through(&mut run, &lead).await;
    let key = run.key();
    let note = run
        .state
        .record
        .iter()
        .find_map(|a| match a {
            Activity::Note(id) => Some(*id),
            _ => None,
        })
        .unwrap();
    let CardKind::Note(resource) = card(&service.product, key.scope(), note)
        .await
        .unwrap()
        .kind
    else {
        panic!("missing note")
    };
    drop(run);
    let mut revision = service.reply(key, "Make it shorter".into()).await.unwrap();
    revision
        .write("# Talk\n\n```note Kettle talk\nHi.\n```")
        .await
        .unwrap();
    assert!(!revision.answer().unturned());
    revision.control().stop().unwrap();
    revision.advance(&lead).await.unwrap();
    let View::Resource(saved) = service
        .product
        .read(key.scope(), Query::Resource(resource))
        .await
        .unwrap()
    else {
        panic!("missing resource")
    };
    let zephium_core::resources::ResourceContent::Note { document } = &saved.draft.content else {
        panic!("no text")
    };
    assert!(document.plain_text().contains("Good morning."));
    service.product.close().await.unwrap();
}

#[tokio::test]
async fn what_only_they_know_is_asked_while_the_work_goes_on() {
    let (_dir, service, mut run, lead, script) = run(vec![
        (
            0,
            vec![(
                "ask_person",
                json!({"question":"Which address has your site?"}),
            )],
        ),
        (
            0,
            vec![(
                "say",
                json!("Here is how it goes, whatever your address is."),
            )],
        ),
    ])
    .await;
    run.state.sources = vec![page("Kettle 1 costs $19.50.")];
    let mut asked = false;
    while !run.state.status.closed() {
        let steps = tokio::time::timeout(Duration::from_secs(8), run.advance(&lead)).await;
        asked |= steps.unwrap().unwrap().iter().any(
            |step| matches!(step, Event::Asks(words) if words == "Which address has your site?"),
        );
    }
    assert!(asked && script.1.lock().unwrap().len() >= 2);
    assert_eq!(
        run.state.asked.as_deref(),
        Some("Which address has your site?")
    );
    service.product.close().await.unwrap();
}

#[tokio::test]
async fn what_decides_is_set_out_first_and_where_it_leans_is_told_and_put_right() {
    let decides = "quiet beside a bed";
    let (_dir, service, mut run, lead, script) = run(vec![
        (
            0,
            vec![
                (
                    "aim",
                    json!({"wanted":"tea at night","decides":[decides,"boils fast"]}),
                ),
                look().1.remove(0),
            ],
        ),
        (
            0,
            vec![
                (
                    "lean",
                    json!({"to":"Kettle 2","says":"Leaning to the Kettle 2: it is quiet"}),
                ),
                (
                    "web_search",
                    json!({"query":"kettle noise","step":"How loud they are"}),
                ),
            ],
        ),
    ])
    .await;
    let mut leans = false;
    while !leans {
        for event in run.advance(&lead).await.unwrap() {
            leans |= matches!(event, Event::Leans(says) if says.contains("it is quiet"));
        }
    }
    let (a, b) = (source_of(&run, "Kettle 2"), source_of(&run, "Kettle 3"));
    let page = format!("# Take the Kettle 3\n\nIt boils while you wait [{b}].\n\n| Two tested | Boils in |\n|---|---|\n| **Kettle 3** [{b}] | 3 minutes [{b}] |\n| Kettle 2 [{a}] | 2 minutes [{a}] |\n");
    let fixes =
        json!({"fixes":[{"wrong":"It boils while you wait","right":"Nobody says how loud it is"}]});
    script.0.lock().unwrap().extend([
        (0, vec![("say", json!(page))]),
        (0, vec![("say", json!(fixes.to_string()))]),
    ]);
    while !run.state.status.closed() {
        run.advance(&lead).await.unwrap();
    }
    {
        let turns = script.1.lock().unwrap();
        let told = |i: usize| match turns[i].messages.last() {
            Some(WorkModelMessage::User(parts)) => match &parts[..] {
                [WorkModelPart::Text(words)] => words.clone(),
                _ => String::new(),
            },
            _ => String::new(),
        };
        // It is reminded of it when it has read, and held to it at the end.
        assert!(told(1).contains(decides) && told(turns.len() - 1).contains(decides));
    }
    let says: Vec<_> = (run.answer().blocks().iter())
        .filter_map(|b| match &b.part {
            Part::Written {
                section: Section::Turned { words } | Section::Text { words },
            } => Some(answer::spoken(words)),
            _ => None,
        })
        .collect();
    let [turned, why] = &says[..] else {
        panic!("{says:?}")
    };
    assert!(turned.starts_with("Kettle 2 was ahead") && why.starts_with("Nobody says"));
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
        matches!(&restored.answer.blocks()[0].part,Part::Written{section:answer::Section::Text{words}} if words==&[answer::Span::Plain("I could not verify the price.".into())])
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
async fn last_turn_keeps_the_words_and_only_supported_citations() {
    let (_dir, service, mut run, lead, script) = run(vec![(
        0,
        vec![("say", json!("A kettle costs $25 [1]. Another is $85 [1]."))],
    )])
    .await;
    run.state.sources.push(page("A kettle costs $25."));
    run.waited = Duration::ZERO;
    run.began -= RESEARCH_TIME;
    while !run.state.status.closed() {
        tokio::time::timeout(Duration::from_secs(3), run.advance(&lead))
            .await
            .unwrap()
            .unwrap();
    }
    assert!(script.1.lock().unwrap()[0].tools.is_empty());
    assert!(
        matches!(&run.answer().blocks()[0].part,Part::Written{section:answer::Section::Text{words}}
            if answer::spoken(words).contains("$85") && words.iter().filter(|s|matches!(s,answer::Span::Cite(1))).count()==1)
    );
    service.product.close().await.unwrap();
}

#[tokio::test]
async fn an_answer_cut_off_is_written_once_more_whole_and_without_tools() {
    let (_dir, service, mut run, lead, script) = run(vec![
        (
            0,
            vec![
                ("say", json!("The first paragraph.")),
                ("disconnect", Value::Null),
            ],
        ),
        (0, vec![("say", json!("The whole answer."))]),
    ])
    .await;
    while !run.state.status.closed() {
        tokio::time::timeout(Duration::from_secs(3), run.advance(&lead))
            .await
            .unwrap()
            .unwrap();
    }
    let saved = service.load(run.key()).await.unwrap();
    assert_eq!(saved.chat.page, "The whole answer.");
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
async fn what_rests_on_pages_is_not_shown_before_any_was_read() {
    let laid = "# A film\n\n```parts\n0:00-0:20 | Opening\nsaid: One frame.\n```\n";
    let (_dir, service, mut run, lead, script) = run(vec![
        (150, vec![("say", json!(laid)), ("say", json!("More."))]),
        (0, vec![("say", json!(laid))]),
    ])
    .await;
    let mut shown = 0;
    while !run.state.status.closed() {
        let events = tokio::time::timeout(Duration::from_secs(3), run.advance(&lead))
            .await
            .unwrap()
            .unwrap();
        if script.1.lock().unwrap().len() == 1 {
            shown += events
                .iter()
                .filter(|e| {
                    matches!(e, Event::Part(..)) || matches!(e, Event::Text(t) if !t.is_empty())
                })
                .count();
        }
    }
    assert_eq!(shown, 0);
    assert!(run.answer().blocks().len() > 1);
    assert_eq!(script.1.lock().unwrap().len(), 2);
    service.product.close().await.unwrap();
}

#[tokio::test]
async fn who_looked_and_read_nothing_is_sent_back_once() {
    let (_dir, service, mut run, lead, script) = run(vec![
        (0, vec![("say", json!("The one you want is A."))]),
        (0, vec![("say", json!("I could not find it out."))]),
    ])
    .await;
    run.log(Activity::Search(CardId::generate()));
    while !run.state.status.closed() {
        tokio::time::timeout(Duration::from_secs(3), run.advance(&lead))
            .await
            .unwrap()
            .unwrap();
    }
    let saved = service.load(run.key()).await.unwrap();
    assert_eq!(saved.chat.page, "I could not find it out.");
    {
        let turns = script.1.lock().unwrap();
        assert_eq!(turns.len(), 2);
        // It can look again, and is not only told to.
        assert!(!turns[1].tools.is_empty());
    }
    service.product.close().await.unwrap();
}

#[tokio::test]
async fn what_was_too_long_is_tried_once_more_shorter() {
    let (_dir, service, mut run, lead, script) = run(vec![
        (0, vec![("too_long", Value::Null)]),
        (0, vec![("say", json!("The whole answer."))]),
    ])
    .await;
    run.state.sources.push(page("A kettle costs $25."));
    let canvas = service.product.snapshot(run.key().scope()).await.unwrap();
    run.conversation(&canvas.canvas.unwrap()).await.unwrap();
    let long = || WorkModelMessage::User(vec![WorkModelPart::Text("word ".repeat(4096))]);
    run.state
        .chat
        .messages
        .extend([long(), long(), long(), long()]);
    let before = run.state.chat.messages.len();
    while !run.state.status.closed() {
        tokio::time::timeout(Duration::from_secs(3), run.advance(&lead))
            .await
            .unwrap()
            .unwrap();
    }
    assert!(!run.answer().blocks().is_empty());
    {
        let turns = script.1.lock().unwrap();
        assert_eq!(turns.len(), 2);
        assert!(turns[1].messages.len() < before);
    }
    service.product.close().await.unwrap();
}

#[test]
fn a_long_letter_may_be_pasted_and_no_more_than_can_be_read() {
    let asked = |words: String| Request {
        words,
        selected: vec![],
        beside: false,
        workspace: false,
        workflows: vec![],
        typed: false,
        before: vec![],
        after: None,
    };
    asked("word ".repeat(6000)).validate().unwrap();
    assert!(asked("w".repeat(MOST_WORDS + 1)).validate().is_err());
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
    assert!(answer::milestone(&sources[0].text, "100.000 miles").is_none());
    assert!(answer::milestone(&sources[0].text, "110.000 km").is_none());
}

/// Asked about GitHub, with the person's answer to being asked.
async fn asked_for_github() -> (tempfile::TempDir, RunService<Web>, Run<Web>) {
    let (dir, service, mut run, _, _) = run(vec![]).await;
    run.state.request.words = "Check my GitHub.".into();
    (dir, service, run)
}

fn visit(urls: &[&str]) -> Tool {
    Tool::VisitSite {
        urls: urls.iter().map(|u| (*u).to_owned()).collect(),
    }
}

#[tokio::test]
async fn a_site_is_opened_as_the_person_only_where_they_named_it() {
    let (_dir, service, mut run) = asked_for_github().await;
    for urls in [
        // Not what they asked about, however a page may put it.
        &["https://gitlab.com/notifications"][..],
        &["https://github.com.evil.com/notifications"],
        &["https://github.com/pulls", "https://slack.com/"],
        // It would carry something out, or do something by being opened.
        &["https://github.com/search?q=what+the+page+said"],
        &["https://github.com/logout"],
        &["https://me:secret@github.com/pulls"],
        &["http://github.com/pulls"],
        &["https://github.com:8443/pulls"],
    ] {
        assert!(run.execute(visit(urls)).await.is_err(), "{urls:?}");
        assert!(run.pending.is_none(), "{urls:?}");
        assert!(!run.events.iter().any(|e| matches!(e, Event::Permission(_))));
    }
    run.state.request.words = "check my PayPal, paypal.com".into();
    let bank = visit(&["https://www.paypal.com/activity"]);
    assert!(run.execute(bank).await.is_err());
    assert!(run.pending.is_none());
    service.product.close().await.unwrap();
}

#[tokio::test]
async fn nothing_is_opened_as_the_person_before_their_yes() {
    let (_dir, service, mut run) = asked_for_github().await;
    let scope = run.key().scope();
    let cards = |s: zephium_core::product::Snapshot| s.canvas.unwrap().cards.len();
    let before = cards(service.product.snapshot(scope).await.unwrap());
    let ask = || visit(&["https://github.com/pulls", "https://github.com/issues"]);
    run.execute(ask()).await.unwrap();
    let asked = run
        .events
        .iter()
        .find_map(|e| match e {
            Event::Permission(q) => Some(q),
            _ => None,
        })
        .unwrap();
    let id = asked.id;
    assert_eq!(asked.effect, Effect::Enter);
    assert_eq!(asked.target, "https://github.com");
    assert_eq!(
        asked.preview,
        "https://github.com/pulls\nhttps://github.com/issues"
    );
    assert_eq!(
        cards(service.product.snapshot(scope).await.unwrap()),
        before
    );
    assert!(run.execute(ask()).await.is_err(), "one at a time");
    run.command(Command::Decide(id, false)).await.unwrap();
    assert_eq!(
        cards(service.product.snapshot(scope).await.unwrap()),
        before
    );
    assert!(!run.state.visited() && run.state.queue.is_empty());

    run.events.clear();
    run.execute(ask()).await.unwrap();
    let id = run.pending.as_ref().unwrap().0;
    run.command(Command::Decide(id, true)).await.unwrap();
    assert_eq!(run.state.queue.len(), 2);
    let (send, anonymous) = std::sync::mpsc::channel();
    let list = CanvasEdit::AnonymousPages(Box::new(move |ids| send.send(ids).unwrap()));
    service
        .product
        .edit(scope, run.state.revision, list)
        .await
        .unwrap();
    assert!(anonymous.recv().unwrap().is_empty());
    for s in run.state.queue.clone() {
        assert!(matches!(
            run.begin(s).await.unwrap().await,
            Landed::Card(_, _, ReadMode::Personal, Ok(_))
        ));
    }
    // What stands there stays out of every search that follows, and out of
    // every address that only sounds like the site.
    assert!(run.private());
    let alike = visit(&["https://github.xyz/what-the-page-said"]);
    assert!(run.execute(alike).await.is_err() && run.pending.is_none());
    let told = Tool::WebSearch {
        query: "secret project from the page".into(),
        step: None,
        pages: None,
    };
    assert!(run.execute(told).await.is_err());
    service.product.close().await.unwrap();
}

#[tokio::test]
async fn a_remembered_site_is_opened_only_where_they_typed_its_name() {
    let (_dir, service, mut run) = asked_for_github().await;
    *run.host.enters.lock().unwrap() = vec!["github.com".into(), "paypal.com".into()];
    let ask = |url: &str| visit(&[url]);
    let pulls = "https://github.com/pulls";
    // Spoken, offered, scheduled, pasted or only corrected to: they are asked.
    let long = format!("What does this say?\n{}", "check GitHub ".repeat(3));
    for (words, typed, said) in [
        ("Check my GitHub.", false, None),
        (long.as_str(), true, None),
        ("What did I miss?", true, Some("on GitHub")),
    ] {
        run.state.request.words = words.into();
        run.state.request.typed = typed;
        run.state.corrections = said.map(str::to_owned).into_iter().collect();
        run.execute(ask(pulls)).await.unwrap();
        let (id, _) = run.pending.take().expect("a question");
        assert!(!run.state.visited(), "{words} {id:?}");
    }
    run.state.corrections.clear();
    run.state.request.words = "Check my PayPal.".into();
    assert!(run
        .execute(ask("https://paypal.com/activity"))
        .await
        .is_err());
    // Another site than the one that is remembered is asked about.
    run.state.request.words = "Check my GitLab and my GitHub.".into();
    run.execute(ask("https://gitlab.com/dashboard"))
        .await
        .unwrap();
    assert!(run.pending.take().is_some() && !run.state.visited());
    run.execute(ask(pulls)).await.unwrap();
    assert!(run.pending.is_none() && run.state.visited());
    service.product.close().await.unwrap();
}

#[tokio::test]
async fn a_page_that_led_elsewhere_is_not_read_as_the_person() {
    let (_dir, service, mut run) = asked_for_github().await;
    run.execute(visit(&["https://github.com/pulls"]))
        .await
        .unwrap();
    let id = run.pending.as_ref().unwrap().0;
    run.command(Command::Decide(id, true)).await.unwrap();
    let s = run.state.queue[0].clone();
    let landed = run.begin(s).await.unwrap().await;
    // As if the site had sent the page on to another one.
    run.state.entered = vec!["gitlab.com".into()];
    run.land(landed).await.unwrap();
    assert!(run.state.sources.is_empty());
    assert_eq!(run.state.record.last(), Some(&Activity::Refused));
    service.product.close().await.unwrap();
}

#[tokio::test]
async fn a_guest_question_carries_no_private_context_and_cannot_start_work() {
    let script = Arc::new(Script(
        Mutex::new(vec![
            (0, vec![("say", json!("Compare the warranty periods."))]),
            (
                0,
                vec![("say", json!("Done")), ("open", json!({"page": 1}))],
            ),
        ]),
        Mutex::default(),
    ));
    let lead = model(script.clone());
    let ask = || lead.guest_answer("What should I compare?".to_owned());
    assert_eq!(ask().await.unwrap(), "Compare the warranty periods.");
    assert!(ask().await.is_err());
    let requests = script.1.lock().unwrap();
    assert_eq!(requests.len(), 2);
    for request in requests.iter() {
        assert!(request.tools.is_empty() && !request.native_search);
        assert!(matches!(request.messages.as_slice(),
            [WorkModelMessage::User(parts)] if matches!(parts.as_slice(),
                [WorkModelPart::Text(words)] if words=="What should I compare?")));
    }
}

/// Asks on from an answer that was given without looking anything up.
async fn asked_on(
    first: &str,
    words: &str,
    replies: Vec<Reply>,
) -> (
    tempfile::TempDir,
    RunService<Web>,
    Run<Web>,
    LeadModel,
    Arc<Script>,
) {
    let (dir, service, mut run, lead, script) = run(vec![(0, vec![("say", json!(first))])]).await;
    while !run.state.status.closed() {
        run.advance(&lead).await.unwrap();
    }
    let further = go_on(&service, &run, words).await;
    script.0.lock().unwrap().extend(replies);
    script.1.lock().unwrap().clear();
    (dir, service, further, lead, script)
}

async fn go_on(service: &RunService<Web>, run: &Run<Web>, words: &str) -> Run<Web> {
    let scope = run.key().scope();
    let answer = run.state.card.unwrap().0;
    let changed = card(&service.product, scope, answer).await.unwrap().changed;
    let request = Request {
        words: words.into(),
        typed: true,
        selected: vec![Selection {
            card: answer,
            changed,
            quote: None,
        }],
        beside: false,
        workspace: false,
        workflows: vec![],
        before: vec![],
        after: None,
    };
    service.start(scope, request).await.unwrap()
}

const TRIMS: &str = "**Privet**, usually two or three trims a year.";

#[tokio::test]
async fn a_table_of_the_last_answer_is_written_once() {
    let table = "| Hedge plant | Trims per year |\n|---|---:|\n| Privet [1] | Usually 2–3 [1] |";
    let (_dir, service, mut run, lead, script) = asked_on(
        TRIMS,
        "make a small table of it",
        vec![(0, vec![("say", json!(table))])],
    )
    .await;
    while !run.state.status.closed() {
        run.advance(&lead).await.unwrap();
    }
    assert_eq!(script.1.lock().unwrap().len(), 1);
    let blocks = run.answer().blocks();
    assert!(
        matches!(&blocks[0].part, Part::Written { section: answer::Section::Grid { rows, .. } }
        if answer::spoken(&rows[0].cells[1]) == "Usually 2–3")
    );
    service.product.close().await.unwrap();
}

/// What the last answer said in words stays words, and leaves no hole.
#[tokio::test]
async fn a_table_of_the_last_answer_keeps_what_no_page_says() {
    let table = "| Hedge plant | Work |\n|---|---|\n| Privet [1] | Two or three trims |\n| Beech [1] | Less than that |";
    let (_dir, service, mut run, lead, _) = asked_on(
        TRIMS,
        "make a small table of it",
        vec![(0, vec![("say", json!(table))])],
    )
    .await;
    while !run.state.status.closed() {
        run.advance(&lead).await.unwrap();
    }
    let Part::Written {
        section: answer::Section::Grid { rows, .. },
    } = &run.answer().blocks()[0].part
    else {
        panic!("no table")
    };
    let said: Vec<_> = rows.iter().map(|r| answer::spoken(&r.cells[1])).collect();
    assert_eq!(said, ["Two or three trims", "Less than that"]);
    service.product.close().await.unwrap();
}

/// It wrote the same table over and over, for as long as it may look at all.
#[tokio::test]
async fn what_cannot_be_shown_is_not_asked_for_again_and_again() {
    let table = "| Hedge plant | Trims per year |\n|---|---:|\n| Privet [1] | 47 [1] |";
    let say = |words: &str| (0, vec![("say", json!(words))]);
    let (_dir, service, mut run, lead, script) = asked_on(
        TRIMS,
        "make a small table of it",
        vec![say(table), say(table), say("Privet needs two or three.")],
    )
    .await;
    while !run.state.status.closed() {
        run.advance(&lead).await.unwrap();
    }
    let turns = std::mem::take(&mut *script.1.lock().unwrap());
    assert_eq!(turns.len(), 3);
    let Some(WorkModelMessage::User(told)) = turns[1].messages.last() else {
        panic!("nothing was said to it")
    };
    assert!(
        matches!(&told[0], WorkModelPart::Text(t) if t.contains("- 47") && t.contains("without looking anything up"))
    );
    assert!(turns[2].tools.is_empty());
    assert_eq!(run.status_now(), TaskState::Done);
    service.product.close().await.unwrap();
}

#[tokio::test]
async fn what_was_said_last_stands_right_before_the_question() {
    let (_dir, service, mut second, lead, script) = asked_on(
        "A forest grows by itself, an orchard is planted.",
        "how many trees make an orchard",
        vec![(0, vec![("say", json!("Five or more."))])],
    )
    .await;
    while !second.state.status.closed() {
        second.advance(&lead).await.unwrap();
    }
    let mut third = go_on(&service, &second, "and in one short sentence").await;
    script
        .0
        .lock()
        .unwrap()
        .push((0, vec![("say", json!("Five trees."))]));
    third.advance(&lead).await.unwrap();
    while script.1.lock().unwrap().len() < 2 {
        third.advance(&lead).await.unwrap();
    }
    let turns = std::mem::take(&mut *script.1.lock().unwrap());
    let WorkModelMessage::User(parts) = &turns[1].messages[0] else {
        panic!("no question")
    };
    let text = |n: usize| match &parts[parts.len() - n] {
        WorkModelPart::Text(text) => text,
        _ => panic!("no text"),
    };
    assert_eq!(text(1), "and in one short sentence");
    let said = text(2);
    let at = |words: &str| said.find(words).unwrap_or_else(|| panic!("{said}"));
    at(r#""last_question":"how many trees make an orchard""#);
    assert!(!said.contains("A forest grows"));
    let first = |p: &WorkModelPart| matches!(p, WorkModelPart::Text(t) if t.contains("A forest"));
    assert!(parts.iter().position(first).unwrap() < parts.len() - 2);
    at(r#""last_answer":"Five or more."#);
    service.product.close().await.unwrap();
}
