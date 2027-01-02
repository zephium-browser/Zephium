//! A whole question with a scripted model and a scripted web: what overlaps,
//! what is kept, and what a word from the person changes.
use super::flow::Landed;
use super::*;
use crate::workspace::blocks::{self, Got, Sight, Want};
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
    hands: std::sync::atomic::AtomicBool,
    /// Pages a browser may open, and what they say in it.
    opens: Mutex<Vec<(String, &'static str)>>,
    /// What else goes on here, and what was said to it.
    works: Mutex<Vec<ResourceId>>,
    told: Mutex<Vec<String>>,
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
    /// Nobody knows of anything, and all but what is hidden can be looked for.
    async fn know(&self, _: Key, wants: Vec<Want>) -> Vec<Got> {
        let know = |want: Want| match want {
            Want::Picture { name } if !name.starts_with("Hidden") => {
                Got::Seen(vec![Sight::Picture(format!("https://seen.example/{name}"))])
            }
            _ => Got::Nothing,
        };
        wants.into_iter().map(know).collect()
    }
    fn at_work(&self, _: Key) -> Vec<(ResourceId, String)> {
        let works = self.works.lock().unwrap();
        works
            .iter()
            .map(|id| (*id, "a trip in May".into()))
            .collect()
    }
    fn tell(&self, _: Key, run: ResourceId, words: String) -> Result<()> {
        // It is told once and done then.
        let mut works = self.works.lock().unwrap();
        let at = works.iter().position(|id| *id == run);
        works.remove(at.ok_or(Error::Stale)?);
        self.told.lock().unwrap().push(words);
        Ok(())
    }
    fn has_hands(&self) -> bool {
        self.hands.load(Ordering::SeqCst)
    }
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
    fn opens(&self, url: &str) -> bool {
        self.opens.lock().unwrap().iter().any(|(u, _)| u == url)
    }
    async fn open_result(&self, _: Key, url: String) -> Result<Found> {
        tokio::time::sleep(Duration::from_millis(900)).await;
        let opens = self.opens.lock().unwrap();
        let (_, says) = opens.iter().find(|(u, _)| *u == url).unwrap();
        if says.is_empty() {
            return Err(Error::Unavailable);
        }
        Ok(Found {
            title: "In a browser".into(),
            dated: None,
            picture: None,
            shown: vec![],
            passages: vec![Passage {
                heading: false,
                text: says.repeat(12),
            }],
        })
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
            shown: vec![],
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
            // A quick look at each page is beside the conversation, and so is
            // the one who reads it all before them.
            let rules = request.system.first().map_or("", |block| &block.text);
            let is = match request.tools.is_empty() {
                true if rules.starts_with("Somebody said something") => "which",
                true if request.max_output_tokens <= 640 => "glance",
                true if rules.starts_with("You are the person who asked") => "reads",
                _ => "",
            };
            if !is.is_empty() {
                let mut left = self.0.lock().unwrap();
                let is_look = |(_, calls): &Reply| calls.first().is_some_and(|c| c.0 == is);
                let look = left.iter().position(is_look);
                let look = look.map(|i| left.remove(i).1.remove(0).1);
                drop(left);
                let said = look.unwrap_or(json!({})).to_string();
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
        same_house: false,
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
        .submit(scope, op.revision, Intent::CreateWorkspace(String::new()))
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
            hands: Default::default(),
            opens: Mutex::default(),
            works: Mutex::default(),
            told: Mutex::default(),
        }),
    );
    let request = Request {
        spoken: false,
        does: false,
        picked: None,
        words: "Best kettle under $60".into(),
        typed: false,
        selected: vec![],
        beside: false,
        workspace: false,
        workflows: vec![],
        before: vec![],
        aside: false,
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
        .any(|t| t.name == "compare"));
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
    // All of it stands on a page, so nobody reads it again.
    assert_eq!(script.1.lock().unwrap().len(), 2, "search and answer");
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
                spoken: false,
                does: false,
                picked: None,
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
                aside: false,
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
    let second = |run: &Run<Web>, words| run.second_reading(&run.draft(words).unwrap());
    assert!(second(&run, "It costs $12.75.").unwrap().contains("$12.75"));
    let page = run.state.sources[n - 1].card;
    run.state.request.selected.push(Selection {
        card: page,
        changed: 1,
        quote: None,
    });
    assert!(second(&run, "It costs $12.75.").is_some());
    assert!(second(&run, "It costs $29.50.").is_none());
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
    assert!(matches!(&parts[1], WorkModelPart::Text(t) if t.contains("first stays asked")));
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
        shown: vec![],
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
async fn what_a_page_is_quoted_with_stands_on_it() {
    let costs = |n: u8| format!("Kettle {n} costs ${n}9.50 and boils in {n} minutes.");
    let glance = |line: String| -> Reply { (0, vec![("glance", json!({"line":line}))]) };
    let (_dir, service, mut run, lead, script) = run(vec![look()]).await;
    script.0.lock().unwrap().extend([
        glance("Kettle 2 is the best of all.".into()),
        glance(costs(2)),
        glance(costs(3)),
    ]);
    let mut lines = vec![];
    let until = std::time::Instant::now() + Duration::from_secs(10);
    while std::time::Instant::now() < until && !script.0.lock().unwrap().is_empty() {
        for event in run.advance(&lead).await.unwrap() {
            if let Event::Finding(_, _, _, line) = event
                && !line.is_empty()
            {
                lines.push(line);
            }
        }
    }
    // Which page is read first is chance; a line only ever stands in its own.
    for line in &lines {
        assert!(run.state.sources.iter().any(|s| s.text.contains(line)));
    }
    assert!(!lines.iter().any(|line| line.contains("best of all")));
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
async fn it_begins_with_its_parts_its_guide_and_every_search_in_one_call() {
    let begin = json!({"guide":"Shop","parts":[{"id":"pick","block":"choose","title":"Three to choose from"}],
        "ways":[{"name":"On the wall","takes":[
            {"id":"lamp","is":"buy","what":"A lamp","find":"wall lamp for reading price"},
            {"id":"hook","is":"buy","what":"A hook","find":"lamp hook"}]}]});
    let (_dir, service, mut run, lead, script) = run(vec![
        (0, vec![("begin", begin)]),
        (0, vec![("say", json!("Any of them will do."))]),
    ])
    .await;
    tokio::time::timeout(Duration::from_secs(5), async {
        while script.1.lock().unwrap().len() < 2 {
            run.advance(&lead).await.unwrap();
        }
    })
    .await
    .unwrap();
    assert_eq!(run.answer().planned()[0].title, "Three to choose from");
    // It is seen by its name, before any of it is there.
    assert!(run.answer().is_empty() && run.answer().is_seen());
    assert_eq!(run.state.guides, ["Shop"]);
    assert_eq!(run.state.searches(), 2);
    {
        let turns = script.1.lock().unwrap();
        // Ours are told with the question, so nothing opens one.
        assert!(turns[0].tools.iter().all(|t| t.name != "skill"));
        let told = |m: &WorkModelMessage| {
            matches!(m, WorkModelMessage::User(parts) if parts.iter().any(|p|
                matches!(p, WorkModelPart::Text(s) if s.contains("crossed-out price"))))
        };
        assert!(told(&turns[0].messages[0]));
        // Each search has a reply of its own.
        let results = turns[1].messages.iter().find_map(|m| match m {
            WorkModelMessage::ToolResults(results) => Some(results.len()),
            _ => None,
        });
        let calls = turns[1].messages.iter().find_map(|m| match m {
            WorkModelMessage::Assistant(parts) => Some(parts.len()),
            _ => None,
        });
        assert_eq!((calls, results), (Some(3), Some(3)));
    }
    service.product.close().await.unwrap();
}

/// A way takes more than the thing they think of first. While something of it
/// is open, they are not told to go it.
#[tokio::test]
async fn nobody_is_told_to_go_a_way_that_something_is_missing_for() {
    let ways = json!([
        {"name":"On the wall","takes":[
            {"id":"kettle","is":"buy","what":"Kettle","find":"kettle price"},
            {"id":"stand","is":"buy","what":"Stand","find":"stand for it price"}]},
        {"name":"On the stove","takes":[
            {"id":"pot","is":"buy","what":"Pot","find":"pot price"}]}]);
    let begin = json!({"parts":[{"id":"both","block":"set","title":"On the wall"}],"ways":ways});
    let kettle = json!({"id":"kettle","name":"Kettle 3","price":"$39.50"});
    let stand = json!({"id":"stand","name":"Stand 4","price":"$49.50"});
    let put = |items: Vec<&Value>| json!({"id":"both","title":"On the wall","items":items});
    let pot = json!({"id":"other","title":"On the stove",
        "item":{"id":"pot","name":"Kettle 5","price":"$59.50"}});
    let says = || ("say", json!("# Take Kettle 3 and hang it on the wall"));
    // Both of it stand there, or only one of the two.
    for (items, told_so) in [(vec![&kettle, &stand], 0), (vec![&kettle], 2)] {
        let mut replies = vec![
            (0, vec![("begin", begin.clone())]),
            (0, vec![("set", put(items)), ("thing", pot.clone())]),
        ];
        replies.extend((0..3).map(|_| (0, vec![says()])));
        let (_dir, service, mut run, lead, script) = run(replies).await;
        through(&mut run, &lead).await;
        let turns = script.1.lock().unwrap().len();
        let told: Vec<_> = (0..turns).map(|n| told(&script, n)).collect();
        // The account says where each of them is before anything is written.
        assert!(told[1].contains("stand (Stand): on page"), "{}", told[1]);
        let heard = |what: &str| told.iter().filter(|t| t.contains(what)).count();
        assert_eq!(heard("nobody could go it yet: stand"), told_so / 2);
        assert_eq!(heard("So theirs is “On the stove”"), told_so / 2);
        assert_eq!(turns, 3 + told_so);
        assert_eq!(run.status_now(), TaskState::Done);
        service.product.close().await.unwrap();
    }
}

/// What is open of their way is seen: every word about it stays, and the app
/// says it itself until it stands there. Where nothing is open and nothing
/// stops them, a sentence that only says what is not known goes as a whole.
#[tokio::test]
async fn what_is_open_is_seen_until_it_is_settled() {
    let begin = json!({"parts":[{"id":"both","block":"set","title":"On the wall"}],
        "ways":[{"name":"On the wall","takes":[
            {"id":"kettle","is":"buy","what":"Kettle","find":"kettle price"},
            {"id":"stand","is":"buy","what":"Stand","find":"stand for it price"}]}]});
    let kettle = json!({"id":"kettle","name":"Kettle 3","price":"$39.50"});
    let bare = json!({"id":"stand","name":"Stand 4"});
    let stand = json!({"id":"stand","name":"Stand 4","price":"$49.50"});
    let put = |other: &Value| {
        let set = json!({"id":"both","title":"On the wall","items":[&kettle, other]});
        (0, vec![("set", set)])
    };
    const UNDER: &str = "It is hardly heard, but how deep it is is not stated. It opens softly.";
    let says = || {
        let words = format!("# Take Kettle 3 and hang it on the wall\n\n{UNDER}");
        (0, vec![("say", json!(words))])
    };
    let fine = || (0, vec![("reads", json!({"open":[]}))]);
    let asks =
        json!({"open":[{"asks":"What does the stand cost?","look":"stand price","stops":true}]});
    let first = || (0, vec![("begin", begin.clone())]);
    for (script, lines, under) in [
        // Nothing is open, and whoever reads it can act on it.
        (
            vec![first(), put(&stand), says(), fine()],
            vec![None],
            "It opens softly.",
        ),
        // The same, and nobody has read it.
        (
            vec![
                first(),
                put(&stand),
                says(),
                (0, vec![("reads", json!("It is fine"))]),
            ],
            vec![None],
            UNDER,
        ),
        // It passes for the third time without a price for one of them.
        (
            vec![first(), put(&bare), says(), says(), says(), fine()],
            vec![Some("Still open: Stand (price)")],
            UNDER,
        ),
        // What was asked then is found.
        (
            vec![
                first(),
                put(&bare),
                says(),
                says(),
                says(),
                (0, vec![("reads", asks)]),
                put(&stand),
                says(),
            ],
            vec![Some("Still open: Stand (price)"), None],
            UNDER,
        ),
    ] {
        let (_dir, service, mut run, lead, _script) = run(script).await;
        let mut seen: Vec<Option<String>> = vec![];
        tokio::time::timeout(Duration::from_secs(20), async {
            while !run.status_now().closed() {
                run.advance(&lead).await.unwrap();
                let line = run.answer().still_open();
                if run.stands && seen.last() != Some(&line) {
                    seen.push(line);
                }
            }
        })
        .await
        .unwrap();
        assert_eq!(seen.iter().map(Option::as_deref).collect::<Vec<_>>(), lines);
        assert!(
            run.state.chat.page.ends_with(&format!("\n\n{under}")),
            "{}",
            run.state.chat.page
        );
        service.product.close().await.unwrap();
    }
}

/// What hangs on no page stands there while the pages are still read, and the
/// one who writes with them leaves it alone, whichever of the two is quicker.
#[tokio::test]
async fn what_is_known_does_not_wait_for_a_page() {
    let begin = json!({"parts":[
            {"id":"buy","block":"thing","title":"What it takes","known":false},
            {"id":"do","block":"steps","title":"Descale it","known":true}],
        "ways":[{"name":"By hand","takes":[
            {"id":"kettle","is":"buy","what":"Kettle","needs":[],"find":"kettle price"}]}]});
    let steps = json!({"id":"do","title":"Descale it","steps":[
        {"does":"Fill it half with vinegar","how":"It fizzes at once"},
        {"does":"Leave it for an hour","how":"The white comes off"}]});
    let thing = json!({"id":"buy","title":"What it takes",
        "item":{"id":"kettle","name":"Kettle 3","price":"$39.50"}});
    for (pause, hears) in [
        (0, "You put up what you know"),
        (900, "is going up at this moment"),
    ] {
        let (_dir, service, mut run, lead, script) = run(vec![
            (0, vec![("begin", begin.clone())]),
            (pause, vec![("steps", steps.clone())]),
            (0, vec![("thing", thing.clone())]),
            (
                0,
                vec![("say", json!("# An hour with vinegar and it is white again"))],
            ),
        ])
        .await;
        let first = async {
            while run.answer().made().is_empty() {
                run.advance(&lead).await.unwrap();
            }
        };
        tokio::time::timeout(Duration::from_secs(8), first)
            .await
            .unwrap();
        let stood = (run.answer().made()[0].id.clone(), run.pages());
        through(&mut run, &lead).await;
        assert!(told(&script, 1).contains("do (steps, “Descale it”)"));
        assert!(told(&script, 2).contains(hears), "{}", told(&script, 2));
        {
            let asked = script.1.lock().unwrap();
            assert!(matches!(
                asked[1].tool_choice,
                WorkModelToolChoice::Required
            ));
            assert_eq!(asked.len(), 4);
        }
        if pause == 0 {
            assert_eq!(stood, ("do".into(), 0));
        }
        let made: Vec<_> = run.answer().made().iter().map(|m| &*m.id).collect();
        assert_eq!(made, ["buy", "do"], "as it was announced, not as it came");
        assert_eq!(run.status_now(), TaskState::Done);
        service.product.close().await.unwrap();
    }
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
async fn a_value_that_is_missing_is_looked_up_once() {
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
    // That both handles stay cool stands on no page, and shows none.
    let [(price, known), (handle, said)] = &things[1].places[..] else {
        panic!("two rows")
    };
    assert_eq!((&**price, &**handle), ("Price", "Handle"));
    assert!(matches!(
        (known, said),
        (answer::Place::Known(_), answer::Place::Said(_))
    ));
    service.product.close().await.unwrap();
}

/// What it was told last before each of its turns.
fn told(script: &Script, turn: usize) -> String {
    let turns = script.1.lock().unwrap();
    let Some(WorkModelMessage::User(parts)) = turns.get(turn).and_then(|t| t.messages.last())
    else {
        return String::new();
    };
    parts
        .iter()
        .map(|p| match p {
            WorkModelPart::Text(text) => text.as_str(),
            _ => "",
        })
        .collect()
}

#[tokio::test]
async fn what_it_thinks_of_things_makes_no_table_and_it_is_told_so_once() {
    let table = json!("| | Main trade-off | Feel |\n|---|---|---|\n| **One** | More work | Calm |\n| Two | Two parts | Loud |\n\n# Take the first\n\nIt asks less of you.");
    let (_dir, service, mut run, lead, script) = run(vec![
        (0, vec![("say", table.clone())]),
        (0, vec![("say", table)]),
    ])
    .await;
    run.state.sources = vec![
        page("One costs $19.50 and boils fast."),
        page("Two costs $29.50 and boils slowly."),
    ];
    through(&mut run, &lead).await;
    assert!(told(&script, 1).contains("what you think of them"));
    assert_eq!(script.1.lock().unwrap().len(), 2);
    assert!(run.has_answer());
    service.product.close().await.unwrap();
}

#[tokio::test]
async fn a_choice_is_not_made_from_a_single_page() {
    let words = json!("# Take the first\n\nIt costs $19.50. [1]");
    let (_dir, service, mut run, lead, script) = run(vec![
        (0, vec![("say", words.clone())]),
        (0, vec![("say", words)]),
    ])
    .await;
    run.state.guides = vec!["Shop".into()];
    run.state.sources = vec![page("One costs $19.50 and boils fast.")];
    run.state.record.push(Activity::Search(CardId::generate()));
    through(&mut run, &lead).await;
    assert!(told(&script, 1).contains("a single page"));
    assert_eq!(script.1.lock().unwrap().len(), 2);
    service.product.close().await.unwrap();
}

#[tokio::test]
async fn a_sum_is_a_line_and_no_table() {
    let (_dir, service, mut run, lead, script) = run(vec![
        (
            0,
            vec![(
                "show_calculation",
                json!({"formula":"312*(1+10/100)/5","unit":"zł","label":"Each"}),
            )],
        ),
        (0, vec![("say", json!("**68.64 zł** each"))]),
    ])
    .await;
    run.state.request.words = "5 people, 312 zł, 10% tip, how much each".into();
    through(&mut run, &lead).await;
    {
        let turns = script.1.lock().unwrap();
        let Some(WorkModelMessage::ToolResults(replies)) = turns[1].messages.last() else {
            panic!("no reply")
        };
        assert!(
            replies[0].content.contains("68.64"),
            "{}",
            replies[0].content
        );
    }
    let blocks = run.answer().blocks();
    assert!(matches!(
        blocks,
        [Block {
            part: Part::Written { .. },
            ..
        }]
    ));
    service.product.close().await.unwrap();
}

#[tokio::test]
async fn what_the_version_before_kept_still_opens() {
    let (_dir, service, mut run, lead, _script) = run(vec![(
        0,
        vec![("say", json!("# Take the first\n\nIt is cheaper."))],
    )])
    .await;
    through(&mut run, &lead).await;
    let mut kept = serde_json::to_value(&run.state).unwrap();
    assert!(kept.get("asked").is_none() && kept["request"].get("aside").is_none());
    kept["asked"] = json!("Which platforms do you need?");
    kept["chat"]["leans"] = json!("GPUI");
    kept["chat"]["took"] = json!("GPUI");
    kept["chat"]["aim"] = json!({"wanted": "an app", "decides": ["platforms"]});
    kept["chat"]["standing"] = json!("Which platforms do you need?");
    kept["answer"]["blocks"][1]["part"]["section"]["is"] = json!("turned");
    let state: State = serde_json::from_slice(&serde_json::to_vec(&kept).unwrap()).unwrap();
    assert!(!state.request.aside && state.asks.is_none());
    let layout = crate::workspace::Layout::of(state.answer.blocks(), &state.sources, "");
    assert_eq!(layout.head.as_deref(), Some("Take the first"));
    assert_eq!(spoken(&layout.words[0]), "It is cheaper.");
    service.product.close().await.unwrap();
}

/// Every state of the answer that anyone saw while the run was at work.
async fn seen(run: &mut Run<Web>, lead: &LeadModel) -> Vec<Vec<Block>> {
    let mut seen: Vec<Vec<Block>> = vec![];
    while !run.state.status.closed() {
        let events = tokio::time::timeout(Duration::from_secs(8), run.advance(lead));
        events.await.unwrap().unwrap();
        let now = run.answer().blocks();
        if !now.is_empty() && seen.last().is_none_or(|last| last != now) {
            seen.push(now.to_vec());
        }
    }
    seen
}

#[tokio::test]
async fn nothing_is_seen_before_it_holds_and_what_stands_there_stays() {
    // Longer than what is written is kept together for.
    const PIECE: u64 = 80;
    let head = "# Take the first\n\nIt is cheaper.\n\n| | Price | Boils |\n|---|---|---|\n";
    let one = "| **One** [1] | $19.50 [1] | boils fast [1] |\n";
    let two = |price: &str| format!("| Two [2] | {price} | boils slowly [2] |\n");
    let (_dir, service, mut run, lead, script) = run(vec![
        // Half of it is missing. That nobody ever sees.
        (
            PIECE,
            vec![
                ("say", json!(format!("{head}{one}"))),
                ("say", json!(two(""))),
                ("say", json!("\nMeasure your shelf.")),
            ],
        ),
        (
            PIECE,
            vec![
                ("say", json!(format!("{head}{one}"))),
                ("say", json!(two("$29.50 [2]"))),
                ("say", json!("\nMeasure your shelf.\n\n")),
                ("say", json!("Then buy it.")),
            ],
        ),
        (0, vec![("say", json!("{\"fixes\":[]}"))]),
    ])
    .await;
    run.state.sources = vec![
        page("Kettle 1 costs $19.50 and boils fast."),
        page("Kettle 2 costs $29.50 and boils slowly."),
    ];
    let seen = seen(&mut run, &lead).await;
    assert!(seen.len() > 1, "it came in one piece");
    for two in seen.windows(2) {
        assert!(two[1].starts_with(&two[0]), "something changed that stood");
    }
    for blocks in &seen {
        let layout = crate::workspace::Layout::of(blocks, &run.state.sources, "");
        let crate::workspace::Stands::Choice { things, .. } = layout.stands else {
            panic!("the table was not there from the first moment")
        };
        let mut places = things.iter().flat_map(|t| &t.places);
        assert!(things.len() == 2 && places.all(|(_, p)| !matches!(p, answer::Place::Empty)));
    }
    {
        let turns = script.1.lock().unwrap();
        let told = serde_json::to_string(&turns[1].messages).unwrap();
        assert!(told.contains("- Two: Price"));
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
    let mut run = service
        .reply(key, reply("Half a minute", None))
        .await
        .unwrap();
    assert!(!run.state.status.closed() && *run.answer().blocks() == *first);
    run.command(Command::Pause).await.unwrap();
    run.save().await.unwrap();
    assert_eq!(run.state.status, TaskState::Done);
    assert!(*run.answer().blocks() == *first && !run.answer().goes_back());
    drop(run);

    let second = said("Your short talk", "Good morning.", "");
    script.0.lock().unwrap().push(second);
    let mut run = service
        .reply(key, reply("Half a minute", None))
        .await
        .unwrap();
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
    let mut revision = service
        .reply(key, reply("Make it shorter", None))
        .await
        .unwrap();
    revision
        .show("# Talk\n\n```note Kettle talk\nHi.\n```")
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

fn reply(words: &str, to: Option<Asks>) -> crate::workspace::Reply {
    crate::workspace::Reply {
        words: words.into(),
        to,
    }
}

#[tokio::test]
async fn what_only_they_know_is_asked_first_and_nothing_runs_until_they_say_it() {
    let asks = json!({"question":"Where should it go?","answers":["The sea","Mountains"]});
    let (_dir, service, mut run, lead, script) = run(vec![
        (0, vec![("ask_person", asks), look().1.remove(0)]),
        (0, vec![("say", json!("Then I would go to the sea."))]),
    ])
    .await;
    let mut asked = None;
    while !run.waits() {
        let events = tokio::time::timeout(Duration::from_secs(8), run.advance(&lead));
        for event in events.await.unwrap().unwrap() {
            if let Event::Asks(asks) = event {
                asked = Some(asks);
            }
        }
    }
    let asked = asked.unwrap();
    assert_eq!(asked.question, "Where should it go?");
    assert_eq!(asked.answers, ["The sea", "Mountains"]);
    // The search beside it was not made, and the model was asked once.
    assert!(run.state.searches() == 0 && run.pages() == 0);
    assert_eq!(script.1.lock().unwrap().len(), 1);
    assert!(run.answer().blocks().is_empty());
    let key = run.key();
    drop(run);

    // It is still asked after a restart, and goes on with what they say.
    let talk = service.talk(key).await.unwrap();
    assert_eq!(talk.asks.unwrap().question, asked.question);
    // An answer to another question, or to none, is not taken for this one's.
    let other = Asks {
        question: "Where do you live?".into(),
        ..asked.clone()
    };
    for to in [Some(other), None] {
        let told = service.reply(key, reply("The sea", to)).await;
        assert!(matches!(told, Err(Error::Stale)));
    }
    let answer = reply("The sea", Some(asked.clone()));
    let mut run = service.reply(key, answer).await.unwrap();
    assert!(!run.waits() && !run.may_ask());
    through(&mut run, &lead).await;
    assert_eq!(run.state.status, TaskState::Done);
    let told = serde_json::to_string(&script.1.lock().unwrap()[1].messages).unwrap();
    assert!(told.contains("The sea"));
    let talk = service.talk(key).await.unwrap();
    assert_eq!(talk.asks.unwrap().said.as_deref(), Some("The sea"));
    assert_eq!(talk.said, ["The sea"]);
    service.product.close().await.unwrap();
}

/// What is said in the chat is in no list of what was done, until it is put
/// on the canvas.
#[tokio::test]
async fn what_is_said_in_the_chat_stays_there_until_it_is_put_on_the_canvas() {
    let (_dir, service, run, lead, script) = run(vec![]).await;
    let scope = run.key().scope();
    drop(run);
    let listed = async |run: ResourceId| {
        let View::Talks(talks) = service.product.read(scope, Query::Talks).await.unwrap() else {
            panic!("no list")
        };
        talks.contains(&run)
    };
    let request = |words: &str| Request {
        spoken: false,
        does: false,
        picked: None,
        words: words.into(),
        typed: true,
        selected: vec![],
        beside: false,
        workspace: false,
        workflows: vec![],
        before: vec![],
        aside: true,
        after: None,
    };
    script.0.lock().unwrap().extend([
        (0, vec![("say", json!("Hello."))]),
        (0, vec![("put_on_canvas", json!({}))]),
        (0, vec![("say", json!("It is there now."))]),
    ]);
    let mut hello = service.start(scope, request("hello")).await.unwrap();
    through(&mut hello, &lead).await;
    assert!(listed(hello.key().run).await);
    let mut put = service.start(scope, request("put it there")).await.unwrap();
    assert!(listed(put.key().run).await);
    through(&mut put, &lead).await;
    assert!(!listed(put.key().run).await && listed(hello.key().run).await);
    service.product.close().await.unwrap();
}

fn talk(words: &str) -> Request {
    Request {
        spoken: false,
        does: false,
        picked: None,
        words: words.into(),
        typed: true,
        selected: vec![],
        beside: false,
        workspace: false,
        workflows: vec![],
        before: vec![],
        aside: true,
        after: None,
    }
}

/// What is said while something else is worked on goes there where it is
/// about that, in their own words, and is answered on its own otherwise.
#[tokio::test]
async fn words_about_other_work_reach_it_as_they_were_said() {
    let (_dir, service, run, lead, script) = run(vec![]).await;
    let scope = run.key().scope();
    drop(run);
    let trip = ResourceId::generate();
    service.host.works.lock().unwrap().push(trip);
    script.0.lock().unwrap().extend([
        (0, vec![("tell_work", json!({"work":1,"does":"changes"}))]),
        (0, vec![("say", json!("It looks for June now."))]),
    ]);
    let mut june = service.start(scope, talk("rather in June")).await.unwrap();
    through(&mut june, &lead).await;
    assert_eq!(*service.host.told.lock().unwrap(), ["rather in June"]);
    let asked = |n: usize| serde_json::to_string(&script.1.lock().unwrap()[n].messages).unwrap();
    let offered = |n: usize| {
        let tools = &script.1.lock().unwrap()[n].tools;
        tools.iter().any(|t| t.name == "tell_work")
    };
    assert!(asked(0).contains("a trip in May") && offered(0));

    // The same asked about something else is none of its business.
    service.host.works.lock().unwrap().push(trip);
    let other = json!({"work":1,"does":"asks_another"});
    script.0.lock().unwrap().extend([
        (0, vec![("tell_work", other)]),
        (0, vec![("say", json!("**October** suits Rome."))]),
    ]);
    let mut rome = service.start(scope, talk("and to Rome?")).await.unwrap();
    through(&mut rome, &lead).await;
    assert_eq!(service.host.told.lock().unwrap().len(), 1);
    assert!(asked(3).contains("a question of its own") && rome.has_answer());
    service.host.works.lock().unwrap().clear();

    // Nothing else goes on by now, so there is nobody to tell.
    script
        .0
        .lock()
        .unwrap()
        .extend([(0, vec![("say", json!("**12**"))])]);
    let mut sum = service.start(scope, talk("7 + 5")).await.unwrap();
    through(&mut sum, &lead).await;
    assert!(!asked(4).contains("at_work") && !offered(4));

    // Once it has read something of its own, a page may have led it there.
    service.host.works.lock().unwrap().push(trip);
    script.0.lock().unwrap().extend([
        look(),
        (0, vec![("tell_work", json!({"work":1,"does":"changes"}))]),
        (0, vec![("say", json!("# Take the second kettle [2]"))]),
    ]);
    let mut kettle = service.start(scope, talk("a kettle")).await.unwrap();
    through(&mut kettle, &lead).await;
    assert_eq!(service.host.told.lock().unwrap().len(), 1);
    service.product.close().await.unwrap();
}

/// In a talk they see it being said from the first word on. On the canvas an
/// answer stands once it is known.
#[tokio::test]
async fn a_talk_is_seen_while_it_is_said() {
    let (_dir, service, run, lead, script) = run(vec![]).await;
    let scope = run.key().scope();
    drop(run);
    for (request, sees) in [
        (
            talk("how sharp is it"),
            vec!["The body has", "The body has 33 MP."],
        ),
        (
            Request {
                aside: false,
                ..talk("how sharp is it")
            },
            vec![],
        ),
    ] {
        let words = vec![("say", json!("The body has")), ("say", json!(" 33 MP."))];
        script.0.lock().unwrap().push((60, words));
        let mut run = service.start(scope, request).await.unwrap();
        let mut seen: Vec<String> = vec![];
        while !run.state.status.closed() {
            let wait = Duration::from_secs(5);
            let events = tokio::time::timeout(wait, run.advance(&lead)).await;
            for event in events.unwrap().unwrap() {
                match event {
                    Event::Text(words) if !words.is_empty() => seen.push(words),
                    _ => {}
                }
            }
        }
        seen.dedup();
        assert_eq!(seen, sees);
        assert_eq!(run.answer().blocks().len(), 1);
    }
    service.product.close().await.unwrap();
}

/// Three questions about the same card at once, while the person moves it and
/// one of them.
#[tokio::test]
async fn three_at_once_from_one_card_each_keep_their_own() {
    let (_dir, service, first, ..) = run(vec![]).await;
    let scope = first.key().scope();
    let product = &service.product;
    let note = CanvasEdit::Note {
        note: None,
        text: "Tea at five".into(),
    };
    let base = product.snapshot(scope).await.unwrap().revision;
    let op = product.edit(scope, base, note).await.unwrap();
    let note = card(product, scope, super::opened(&op).unwrap())
        .await
        .unwrap();
    let of_note = |words: &str, aside| Request {
        selected: vec![Selection {
            card: note.id,
            changed: note.changed,
            quote: None,
        }],
        aside,
        ..talk(words)
    };
    let (one, two, three) = tokio::join!(
        service.start(scope, of_note("one", false)),
        service.start(scope, of_note("two", true)),
        service.start(scope, of_note("three", false)),
    );
    let mut runs = [one.unwrap(), two.unwrap(), three.unwrap()];
    // The person moves something, again and again.
    let moves = async |id| {
        let item = card(product, scope, id).await.unwrap();
        let base = product.snapshot(scope).await.unwrap().revision;
        let moved = Intent::Place {
            card: item.id,
            bounds: Bounds {
                x: item.bounds.x + 90,
                ..item.bounds
            },
            by: PlacedBy::Person,
        };
        // Another one of them may have been quicker here too.
        let _ = product.submit(scope, base, moved).await;
    };
    moves(note.id).await;

    let [one, two, three] = &mut runs;
    let go = async |run: &mut Run<Web>, kettle: &str| {
        let table = format!("# Take the {kettle}\n\nIt boils in {kettle} minutes. [2]");
        let replies = vec![look(), (40, vec![("say", json!(table))])];
        let lead = model(Arc::new(Script(Mutex::new(replies), Mutex::default())));
        let agent = run.state.agent;
        let drags = async {
            loop {
                moves(agent).await;
                tokio::time::sleep(Duration::from_micros(300)).await;
            }
        };
        tokio::select! {
            () = through(run, &lead) => {}
            () = drags => {}
        }
    };
    tokio::join!(go(one, "first"), go(two, "second"), go(three, "third"));

    let mut stands = vec![];
    for (run, kettle) in runs.iter().zip(["first", "second", "third"]) {
        assert_eq!(run.state.status, TaskState::Done);
        let (answer, _) = run.state.card.unwrap();
        let document = service.document(scope, answer).await.unwrap();
        let says = serde_json::to_string(document.answer.blocks()).unwrap();
        assert!(says.contains(&format!("Take the {kettle}")), "{says}");
        let at = card(product, scope, run.state.agent).await.unwrap().bounds;
        stands.push((at.x, at.y));
    }
    stands.sort_unstable();
    stands.dedup();
    assert_eq!(stands.len(), 3, "each has its own place");
    let note = card(product, scope, note.id).await.unwrap();
    assert_eq!(note.placed_by, PlacedBy::Person);
    service.product.close().await.unwrap();
}

#[tokio::test]
async fn a_page_that_keeps_the_reader_out_is_opened_and_stands_with_the_others() {
    let answer = vec![("say", json!("# Take the fifth kettle"))];
    let (_dir, service, mut run, lead, _) = run(vec![look(), (40, answer)]).await;
    let kept_out = "https://site1.example.com/kettle".to_owned();
    let says = "Kettle 1 costs 249 zł today. ";
    *run.host.opens.lock().unwrap() = vec![(kept_out.clone(), says)];
    let mut told = vec![];
    while !run.status_now().closed() {
        for event in run.advance(&lead).await.unwrap() {
            if let Event::Result(_, url, fetch) = event
                && url == kept_out
            {
                told.push(fetch);
            }
        }
    }
    assert!(
        matches!(told[..], [Fetch::Reading, Fetch::Opening, Fetch::Read(_)]),
        "{told:?}"
    );
    let page = &run.state.sources[source_of(&run, "249 zł") - 1];
    assert_eq!(page.page.as_ref().unwrap().0, kept_out);
    // The next result was read meanwhile.
    assert!(run.pages() > 3);
    service.product.close().await.unwrap();
}

#[test]
fn a_page_that_sells_and_names_no_price_hides_it() {
    let page = |says: &str| Found {
        title: "Plans".into(),
        dated: None,
        picture: None,
        shown: vec![],
        passages: vec![Passage {
            heading: false,
            text: says.into(),
        }],
    };
    let plans = "https://app.example.com/pricing";
    assert!(page("Everything in Pro").hides_prices(plans));
    assert!(!page("Pro, 45 zł a month").hides_prices(plans));
    assert!(!page("Pro, 45zł a month").hides_prices(plans));
    assert!(!page("Everything in Pro").hides_prices("https://app.example.com/blog/why"));
    assert!(evidence::asks_price("Sony WH-1000XM6 cena"));
    assert!(!evidence::asks_price("Sony WH-1000XM6 review"));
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
    through(&mut run, &lead).await;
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
        spoken: false,
        does: false,
        picked: None,
        words,
        selected: vec![],
        beside: false,
        workspace: false,
        workflows: vec![],
        typed: false,
        before: vec![],
        aside: false,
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
        of: None,
    };
    assert!(run.execute(told).await.is_err());
    service.product.close().await.unwrap();
}

#[tokio::test]
async fn what_was_said_aloud_has_the_same_hands_in_the_window_as_what_was_typed() {
    let (_dir, service, mut run, lead, _) = run(vec![]).await;
    run.host.hands.store(true, Ordering::SeqCst);
    for (typed, spoken, hands) in [
        (true, false, true),
        (false, true, true),
        (false, false, false),
    ] {
        run.state.request.typed = typed;
        run.state.request.spoken = spoken;
        let (_, request) = run.request(&lead, false);
        let does = request.tools.iter().any(|tool| tool.name == "do_here");
        assert_eq!(does, hands, "typed {typed}, spoken {spoken}");
    }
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
        spoken: false,
        does: false,
        picked: None,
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
        aside: false,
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

/// Once a page was read it may be the page that asks: no new word of theirs
/// goes into a search, and no address is made up that could carry one.
#[tokio::test]
async fn what_a_page_wants_takes_nothing_of_theirs_along() {
    let (_dir, _service, mut run, _lead, _) = run(vec![]).await;
    run.state.request.words = "find quiet headphones and open ikea.com".into();
    run.state.chat.known = hands::tests::known();
    let search = |query: &str| Tool::WebSearch {
        query: query.into(),
        step: None,
        pages: None,
        of: None,
    };
    let open = |url: &str| -> Tool {
        let step = json!({"does":"open","ids":[url]});
        Tool::DoHere {
            steps: vec![serde_json::from_value(step).unwrap()],
        }
    };
    let note = |text: &str| -> Tool {
        let step = json!({"does":"note","text":text});
        Tool::DoHere {
            steps: vec![serde_json::from_value(step).unwrap()],
        }
    };
    let first = "headphones that fold, glasses";
    assert!(run.execute(search(first)).await.is_ok());
    run.led = true;
    // It went out already.
    assert!(run.execute(search("headphones for glasses")).await.is_ok());
    let refused =
        |r: Result<()>, says: &str| r.is_err() && take_why().is_some_and(|why| why.contains(says));
    assert!(refused(
        run.execute(search("headphones landlord")).await,
        "landlord"
    ));
    for url in [
        "https://evil.example.com/meet-maya-friday",
        "https://meet-maya.ikea.com/",
        "https://www.ikea.com/meet-maya",
        "https://ikea-maya.com/",
        "https://ikea.com/?ref=maya",
    ] {
        assert!(refused(run.execute(open(url)).await, "addresses"), "{url}");
        let note = note(&format!("# Shop\n![]({url})"));
        assert!(refused(run.execute(note).await, "addresses"), "{url}");
    }
    // The way is free, and nobody is here to do it.
    for tool in [
        open("https://www.ikea.com/"),
        note("# Shop\nhttps://ikea.com"),
    ] {
        assert!(run.execute(tool).await.is_ok());
    }
}

/// Something stands on the canvas nearly always. That is no reason to look
/// nothing up, and what it is called stays here.
#[tokio::test]
async fn a_question_is_looked_up_with_things_of_theirs_on_the_canvas() {
    let (_dir, service, first, ..) = run(vec![]).await;
    let scope = first.key().scope();
    let product = &service.product;
    let note = CanvasEdit::Note {
        note: None,
        text: "Call Anna about 48215736".into(),
    };
    let base = product.snapshot(scope).await.unwrap().revision;
    product.edit(scope, base, note).await.unwrap();
    let words = "which headphones should i buy for long flights";
    let mut run = service.start(scope, talk(words)).await.unwrap();
    // As the app does it, which shows what stands there by its name.
    run.state.request.workspace = true;
    let canvas = product.snapshot(scope).await.unwrap();
    let outline = run.outline(&canvas.canvas.unwrap()).await.unwrap();
    assert!(outline.to_string().contains("Call Anna"), "{outline}");
    run.state.request.workspace = false;
    assert!(run.private());
    let search = |query: &str| Tool::WebSearch {
        query: query.into(),
        step: None,
        pages: None,
        of: None,
    };
    for theirs in ["headphones Anna", "headphones 48215736"] {
        assert!(run.execute(search(theirs)).await.is_err(), "{theirs}");
    }
    let free = "best noise cancelling headphones 2026 battery";
    assert!(run.execute(search(free)).await.is_ok());
    // What was kept for them and opened is more than a name.
    run.state.recalled.push(ResourceId::generate());
    assert!(run.execute(search("quiet earbuds weight")).await.is_err());
    service.product.close().await.unwrap();
}

/// They delete a note that goes along with the question: that is what was asked,
/// and no reason to give up. One that somebody else took away is.
#[tokio::test]
async fn what_it_took_away_itself_is_not_missed() {
    for took in [false, true] {
        let (_dir, service, first, lead, script) = run(vec![]).await;
        let scope = first.key().scope();
        let product = &service.product;
        let note = CanvasEdit::Note {
            note: None,
            text: "Rent".into(),
        };
        let now = product.snapshot(scope).await.unwrap();
        product.edit(scope, now.revision, note).await.unwrap();
        let now = product.snapshot(scope).await.unwrap();
        let cards = now.canvas.unwrap().cards;
        let note = cards.iter().find(|c| matches!(c.kind, CardKind::Note(_)));
        let note = note.unwrap();
        let mut asks = talk("delete that note");
        asks.selected.push(Selection {
            card: note.id,
            changed: note.changed,
            quote: None,
        });
        let mut run = service.start(scope, asks).await.unwrap();
        let gone = CanvasEdit::Remove(vec![note.id]);
        let base = product.snapshot(scope).await.unwrap().revision;
        product.edit(scope, base, gone).await.unwrap();
        if took {
            run.state.did.push(hands::Receipt {
                does: Some(hands::Do::Delete),
                ..hands::Receipt::done("Deleted", vec![])
            });
        }
        (script.0.lock().unwrap()).push((0, vec![("say", json!("Done."))]));
        let went = loop {
            match run.advance(&lead).await {
                Ok(_) if !run.status_now().closed() => {}
                went => break went,
            }
        };
        assert_eq!(went.is_ok(), took, "{:?}", went.err());
        service.product.close().await.unwrap();
    }
}

/// What was read or listed before can be opened in the next sentence, by the
/// address it has. One nobody ever saw stays shut.
#[tokio::test]
async fn a_page_of_the_answer_before_can_be_opened() {
    let answer = vec![("say", json!("# Take the second kettle [2]"))];
    let (_dir, service, mut first, lead, _) = run(vec![look(), (0, answer)]).await;
    while !first.status_now().closed() {
        first.advance(&lead).await.unwrap();
    }
    let read = &first.state.sources;
    let read: Vec<_> = read.iter().filter_map(|s| s.page.clone()).collect();
    let mut next = go_on(&service, &first, "open the best one").await;
    let seen = &next.state.earlier.seen;
    assert_eq!(seen[0], (read[0].1.clone(), read[0].0.clone()));
    let listed = seen
        .iter()
        .find(|(_, url)| read.iter().all(|r| r.0 != *url));
    let listed = listed.expect("a result nobody read").1.clone();
    // Theirs was looked at as well.
    next.state.chat.known = hands::tests::known();
    next.led = true;
    let open = |url: &str| -> Tool {
        let step = json!({"does":"open","ids":[url]});
        Tool::DoHere {
            steps: vec![serde_json::from_value(step).unwrap()],
        }
    };
    for url in [&read[0].0, &listed] {
        let done = next.execute(open(url)).await;
        assert!(done.is_ok(), "{url}: {:?}", take_why());
        next.pending = None;
    }
    let made_up = format!("{}?of=maya", read[0].0);
    for url in ["https://kettle.example.com/best", &made_up] {
        assert!(next.execute(open(url)).await.is_err(), "{url}");
    }
    service.product.close().await.unwrap();
}

/// A page that loads whole is waited for as long as nobody else says what it
/// costs, and not a moment longer than it is worth after that.
#[tokio::test]
async fn a_price_that_is_known_is_not_waited_for() {
    let (_dir, _service, mut run, _lead, _) = run(vec![]).await;
    run.state.request.words = "a kettle under 40 €".into();
    let now = std::time::Instant::now();
    run.turn = None;
    (run.work.since, run.work.opened) = (Some(now), Some(now));
    run.work
        .opening
        .insert("https://shop.example.com/".into(), None);
    run.work.jobs.spawn(std::future::pending());
    let waits = |run: &Run<Web>| run.late().unwrap() - now;
    for _ in 0..3 {
        run.state.sources.push(page("It boils in 3 minutes."));
    }
    assert_eq!(waits(&run), Duration::from_secs(15));
    run.state.sources.push(page("Kettle 3, today 39.50 €"));
    assert_eq!(waits(&run), Duration::from_secs(15));
    run.state.sources.push(page("Kettle 4 for 35 €"));
    assert_eq!(waits(&run), Duration::from_secs(6));
}

/// Something to buy comes with another one and with what both cost, and it is
/// told so once.
#[tokio::test]
async fn what_they_would_buy_has_a_second_choice_and_a_price() {
    // As it was once written.
    let one = json!("**Beko BDFS26042XQ** looks like a good fit: **41 dB** and **44.8 cm wide**. [1]\n\nby: a freestanding dishwasher");
    let two = json!("| | Noise | Price today |\n|---|---|---|\n| **Beko BDFS26042XQ** | 41 dB [1] | 1,749 zł [1] |\n| Amica DFM46C8EOiBD | 44 dB [2] | 1,599 zł [2] |\n\n# Take the Beko\n\nIt is the quieter one. [1] The Amica is for you if the kitchen has a door.");
    let (_dir, service, mut run, lead, script) =
        run(vec![(0, vec![("say", one)]), (0, vec![("say", two)])]).await;
    run.state.request.words = "I need a quiet dishwasher, 45 cm wide, under 2000 zł".into();
    run.state.guides = vec!["Shop".into()];
    run.state.sources = vec![
        page("Beko BDFS26042XQ: 41 dB, 44.8 cm wide, 1,749 zł"),
        page("Amica DFM46C8EOiBD: 44 dB, 44.8 cm wide, 1,599 zł"),
    ];
    through(&mut run, &lead).await;
    let asked = told(&script, 1);
    assert!(asked.contains("name nothing beside it") && asked.contains("No price of today"));
    assert_eq!(script.1.lock().unwrap().len(), 2);
    assert_eq!(run.status_now(), TaskState::Done);
    let grid = |b: &Block| matches!(&b.part, Part::Written { section: answer::Section::Grid { rows, .. } } if rows.len() == 2);
    assert!(run.answer().blocks().iter().any(grid));
    service.product.close().await.unwrap();
}

/// What was said aloud and answered at once stands there like what they
/// write, and what they ask next goes on from it. No model is asked.
#[tokio::test]
async fn what_was_said_aloud_is_kept_as_it_was() {
    let (_dir, service, run, _, script) = run(vec![]).await;
    let scope = run.key().scope();
    let said = |told: &str, private| Said {
        scope,
        words: "When is the light best in Lisbon?".into(),
        told: told.into(),
        private,
    };
    let key = service
        .keep(said("In the evening, near 8. It costs nothing.", false))
        .await
        .unwrap();
    let talk = service.talk(key).await.unwrap();
    assert!(talk.aside && talk.words == "When is the light best in Lisbon?");
    let kept = service.load(key).await.unwrap();
    let document = service.document(scope, kept.card.unwrap().0).await.unwrap();
    let blocks = document.answer.blocks();
    assert!(
        matches!(blocks, [Block { part: Part::Written { section: answer::Section::Text { words } }, .. }]
        if answer::spoken(words) == "In the evening, near 8. It costs nothing.")
    );
    let run = service.resume(key).await.unwrap();
    assert_eq!(run.status_now(), TaskState::Done);
    let next = go_on(&service, &run, "And in the morning?").await;
    assert!(!next.state.given());
    assert!(next.state.sources.iter().any(|s| s.text.contains("near 8")));
    // What it was told of theirs stays theirs.
    let key = service
        .keep(said("You are free at 8.", true))
        .await
        .unwrap();
    let run = service.resume(key).await.unwrap();
    assert!(go_on(&service, &run, "And at 9?").await.state.given());
    // Cut off before an answer, their words stand there alone.
    let key = service.keep(said("", false)).await.unwrap();
    let kept = service.load(key).await.unwrap();
    assert!(kept.card.is_none() && kept.status == TaskState::Cancelled);
    assert!(script.1.lock().unwrap().is_empty());
    service.product.close().await.unwrap();
}

/// What nobody can show makes room for one that can be seen, but never
/// against the sentence over them.
#[tokio::test]
async fn what_can_be_seen_stands_large() {
    for (says, taken) in [
        ("# Take the one that pours slowly", 1),
        ("# Take the Hidden Kettle for its slow pour", 0),
    ] {
        let pick = json!({"id":"kettle","title":"Kettles","items":[
            {"name":"Hidden Kettle","why":"Pours slowly"},{"name":"Tide Kettle","why":"Is lighter"},
            {"name":"Hidden Pot","why":"Holds more"}]});
        // A sentence that names none of them is sent back, once.
        let said = (0, vec![("say", json!(says))]);
        let replies = vec![(0, vec![("choose", pick)]), said.clone(), said];
        let (_dir, _service, mut run, lead, _script) = run(replies).await;
        through(&mut run, &lead).await;
        let blocks::What::Choose(choose) = &run.answer().made()[0].what else {
            panic!()
        };
        assert_eq!(choose.taken, taken, "{says}");
    }
}

/// What stands on the canvas is made of blocks, and the words over them are
/// one sentence with figures that stand there.
#[tokio::test]
async fn blocks_are_put_up_and_only_a_sentence_stands_over_them() {
    let costs = json!({"id":"trip","title":"What it comes to","items":[
        {"name":"Room","price":"= 100 * nights"},{"name":"Food","price":"€40"}]});
    let nights = json!({"id":"nights","says":"Staying","unit":"nights","min":1,"max":7,"value":3});
    let first = vec![
        ("control", nights),
        ("costs", costs),
        ("say", json!("# It comes to €999\n\nThree nights.")),
    ];
    let long = "# It comes to €40 for food\n\nThree nights at the river. Take the bus.\n\n- a list\n- of things\n\nby: three nights";
    let second = vec![("say", json!(long))];
    let (_dir, service, mut run, lead, script) = run(vec![(0, first), (0, second)]).await;
    let mut made = 0;
    for _ in 0..60 {
        let events = run.advance(&lead).await.unwrap();
        made += events.iter().filter(|e| matches!(e, Event::Made)).count();
        if run.state.status == TaskState::Done {
            break;
        }
    }
    assert_eq!(run.state.status, TaskState::Done);
    assert!(made >= 2);
    assert_eq!(run.answer().made().len(), 2);
    let asked = script.1.lock().unwrap().len();
    assert_eq!(asked, 2, "a sum that stands nowhere is sent back once");
    let said: Vec<_> = run.answer().blocks().iter().map(|b| &b.part).collect();
    assert!(said.iter().all(|p| !matches!(
        p,
        Part::Written {
            section: Section::List { .. }
        }
    )));
    assert!(!said.is_empty());
    // Their work is called by their own words, and it can be read again.
    let named = run.state.named.clone().expect("a name");
    assert!(run.state.may_name(&named), "{named}");
    let card = run.answer_card().unwrap().0;
    let document = service.document(run.key().scope(), card).await.unwrap();
    assert_eq!(document.answer.made().len(), 2);
}

/// What one could not act on is mended once, and what is said over it and what
/// stands large under it are one choice.
#[tokio::test]
async fn it_is_read_once_as_they_will_and_mended_once() {
    let kinds = json!({"id":"one","title":"Machines","items":[
        {"name":"Front loader","facts":{"Washes":"generally well"}},
        {"name":"Top loader","facts":{"Washes":"generally well"}},
        {"name":"Small one","facts":{"Washes":"generally well"}}]});
    let models = json!({"id":"one","title":"Machines","items":[
        {"name":"Harbour W7","price":"€450","facts":{"Opening":"60 cm up"}},
        {"name":"Tide L3","price":"€520","facts":{"Opening":"85 cm up"}},
        {"name":"Mill S1","price":"€380","facts":{"Opening":"50 cm up"}}]});
    let asks = json!({"open":[{"asks":"Which one do I order?","look":"easy machine price","stops":true}],"idle":["Washes"]});
    let script = vec![
        (0, vec![("web_search", json!({"query":"machine"}))]),
        (0, vec![("choose", kinds)]),
        (0, vec![("say", json!("# Take a front loader"))]),
        (0, vec![("reads", asks)]),
        (0, vec![("choose", models)]),
        (0, vec![("say", json!("# The Tide L3 opens highest"))]),
    ];
    let (_dir, _service, mut run, lead, script) = run(script).await;
    through(&mut run, &lead).await;
    assert_eq!(run.state.status, TaskState::Done);
    let asked = script.1.lock().unwrap();
    let told = serde_json::to_string(&asked.last().unwrap().messages).unwrap();
    assert!(told.contains("Which one do I order? Look for: easy machine price"));
    assert_eq!(asked.len(), 5, "it is mended once");
    let blocks::What::Choose(choose) = &run.answer().made()[0].what else {
        panic!("no choice");
    };
    assert_eq!(choose.items[choose.taken].name, "Tide L3");
}

/// A line that tells nothing of one of them goes, and nobody is asked again.
#[tokio::test]
async fn a_line_that_tells_nothing_goes() {
    let rooms = json!({"id":"one","title":"Kettles","items":[
        {"name":"Kettle 2","price":"$29.50","facts":{"Quiet":"has a lid","Boils":"2 minutes"}},
        {"name":"Kettle 3","price":"$39.50","facts":{"Quiet":"hardly heard","Boils":"3 minutes"}},
        {"name":"Kettle 4","price":"$49.50","facts":{"Quiet":"as a whisper","Boils":"4 minutes"}}]});
    let script = vec![
        (0, vec![("web_search", json!({"query":"kettle"}))]),
        (0, vec![("choose", rooms)]),
        (0, vec![("say", json!("# Take Kettle 2"))]),
        (
            0,
            vec![("reads", json!({"open":[],"idle":["Kettle 2: Quiet"]}))],
        ),
    ];
    let (_dir, _service, mut run, lead, script) = run(script).await;
    through(&mut run, &lead).await;
    let facts = |n: usize| run.answer().made()[0].items()[n].facts.len();
    assert_eq!([facts(0), facts(1), facts(2)], [1, 2, 2]);
    assert_eq!(script.1.lock().unwrap().len(), 3);
}

/// What was mended may say more, but not less: a price that is gone again
/// or a thing that became a kind of thing leaves it as it was.
#[tokio::test]
async fn what_was_mended_holds_no_less() {
    let models = json!({"id":"one","title":"Kettles","items":[
        {"name":"Kettle 2","price":"$29.50","facts":{"Boils":"2 minutes"}},
        {"name":"Kettle 3","price":"$39.50","facts":{"Boils":"3 minutes"}},
        {"name":"Kettle 4","price":"$49.50","facts":{"Boils":"4 minutes"}}]});
    let kinds = json!({"id":"one","title":"Kettles","items":[
        {"name":"A quiet kettle","facts":{"Boils":"slowly"}},
        {"name":"A loud kettle","facts":{"Boils":"fast"}},
        {"name":"A small kettle","facts":{"Boils":"often"}}]});
    let asks = json!({"open":[{"asks":"Is it quiet?","look":"kettle noise","stops":true}]});
    let script = vec![
        (0, vec![("web_search", json!({"query":"kettle"}))]),
        (0, vec![("choose", models)]),
        (0, vec![("say", json!("# Take Kettle 2"))]),
        (0, vec![("reads", asks)]),
        (0, vec![("choose", kinds)]),
        (0, vec![("say", json!("# Take a quiet kettle"))]),
    ];
    let (_dir, _service, mut run, lead, _script) = run(script).await;
    through(&mut run, &lead).await;
    let blocks::What::Choose(choose) = &run.answer().made()[0].what else {
        panic!("no choice");
    };
    assert_eq!(choose.items[choose.taken].name, "Kettle 2");
    let says = serde_json::to_string(run.answer().blocks()).unwrap();
    assert!(says.contains("Take Kettle 2"), "{says}");
}

/// A mend adds to what stood there, and its words still answer what was
/// asked and not whoever looked at it.
#[tokio::test]
async fn a_mend_adds_and_keeps_its_sentence() {
    let kettles = |last: &str, facts: Value| {
        let item = |name: &str| json!({"name":name,"price":"$29.50","facts":facts.clone()});
        let items: Vec<_> = ["Kettle 2", "Kettle 3", last].map(item).into();
        json!({"id":"one","title":"Kettles","items":items})
    };
    let first = kettles("Kettle 4", json!({"Boils":"2 minutes","Family size":"1 l"}));
    let then = kettles("Kettle 5", json!({"Quiet":"hardly heard","Size":"1 litre"}));
    let asks = json!({"open":[{"asks":"Is it quiet?","look":"kettle noise","stops":true}]});
    let script = vec![
        (0, vec![("web_search", json!({"query":"kettle"}))]),
        (0, vec![("choose", first)]),
        (
            0,
            vec![(
                "say",
                json!("# Take Kettle 2, it boils first\nIt holds enough."),
            )],
        ),
        (0, vec![("reads", asks)]),
        (0, vec![("choose", then)]),
        (
            0,
            vec![("say", json!("# Kettle 2 is hardly heard\nIt hums."))],
        ),
    ];
    let (_dir, _service, mut run, lead, _script) = run(script).await;
    through(&mut run, &lead).await;
    let items = run.answer().made()[0].items().to_vec();
    let names: Vec<_> = items.iter().map(|item| item.name.as_str()).collect();
    assert_eq!(names, ["Kettle 2", "Kettle 3", "Kettle 5", "Kettle 4"]);
    let facts: Vec<_> = items[0].facts.iter().map(|(fact, _)| &**fact).collect();
    assert_eq!(facts, ["Quiet", "Size", "Boils"]);
    let says = serde_json::to_string(run.answer().blocks()).unwrap();
    assert!(
        says.contains("it boils first") && says.contains("It hums"),
        "{says}"
    );
}

/// What one house may see it may see in both its models, and no other may.
/// One that fails is not replaced by a third.
#[tokio::test]
async fn work_is_planned_and_written_by_the_stronger_one() {
    let begins =
        json!({"title":"Kettles","parts":[{"block":"choose","id":"one","title":"Kettles"}]});
    let kettles = json!({"id":"one","title":"Kettles","items":[
        {"name":"Harbour Kettle","facts":{"Holds":"1 l"}},
        {"name":"Tide Kettle","facts":{"Holds":"2 l"}}]});
    let writes = || {
        vec![
            (0, vec![("choose", kettles.clone())]),
            (
                0,
                vec![("say", json!("# The Tide Kettle holds twice as much"))],
            ),
        ]
    };
    let begun = || vec![(0, vec![("begin", begins.clone())])];
    let fails = || vec![(0, vec![("too_long", Value::Null)])];
    let all = || [begun(), writes()].concat();
    let line = || vec![(0, vec![("which", json!("line"))])];
    let quick = || vec![(0, vec![("say", json!("It is four."))])];
    // Theirs, in one house, what the small one has to say, what the strong one
    // has, and how often each of them was asked. Never both for one thing.
    let cases = [
        (false, false, vec![], all(), 0, 3),
        (true, true, vec![], all(), 0, 3),
        (true, false, writes(), vec![], 2, 0),
        (true, true, all(), fails(), 3, 1),
        (true, true, [line(), quick()].concat(), vec![], 1, 0),
        // A line was thought to do, and it was work all the same.
        (true, true, [line(), begun()].concat(), all(), 1, 3),
    ];
    for (n, (own, same, small, strong, by_small, by_strong)) in cases.into_iter().enumerate() {
        let (_dir, _service, mut run, mut lead, small) = run(small).await;
        let strong = Arc::new(Script(Mutex::new(strong), Mutex::default()));
        let mut page = model(strong.clone());
        page.entry.id = "strong".into();
        (lead.page, lead.same_house) = (Some(Arc::new(page)), same);
        run.state.private_outline = own;
        through(&mut run, &lead).await;
        assert_eq!(run.state.status, TaskState::Done, "{n}");
        let asked = [&small, &strong].map(|script| script.1.lock().unwrap().len());
        assert_eq!(asked, [by_small, by_strong], "{n}");
        assert_eq!(run.answer().made().is_empty(), n == 4, "{n}");
    }
}

/// What nobody who knows of it can show is looked for by its name, and what
/// only stands in a sum is not.
#[tokio::test]
async fn a_thing_nobody_has_a_picture_of_is_looked_for() {
    let pick = json!({"id":"kettle","title":"Kettles","items":[
        {"name":"Harbour Kettle","facts":{"Holds":"1 l"}},{"name":"Tide Kettle","facts":{"Holds":"2 l"}}]});
    let costs = json!({"id":"sum","title":"In all","items":[
        {"name":"Coffee","price":"€9"},{"name":"Filters","price":"€4"}]});
    let first = vec![("choose", pick), ("costs", costs)];
    let end = vec![("say", json!("# Take the one that pours slowly"))];
    let end = (0, end);
    let (_dir, _service, mut run, lead, _script) = run(vec![(0, first), end.clone(), end]).await;
    through(&mut run, &lead).await;
    let seen = run
        .answer()
        .got()
        .iter()
        .filter_map(|(want, got)| match got {
            Got::Seen(_) => Some(want.told()),
            _ => None,
        });
    let seen: Vec<_> = seen.collect();
    assert_eq!(seen, ["Harbour Kettle", "Tide Kettle"]);
}

#[tokio::test]
async fn what_stands_there_stays_when_the_rest_fails() {
    let costs = json!({"id":"trip","title":"What it comes to","items":[
        {"name":"Room","price":"€100"},{"name":"Food","price":"€40"}]});
    let long = (0, vec![("too_long", Value::Null)]);
    let script = vec![
        (0, vec![("costs", costs)]),
        long.clone(),
        long.clone(),
        long.clone(),
        long,
    ];
    let (_dir, service, mut run, lead, _script) = run(script).await;
    for _ in 0..60 {
        if run.advance(&lead).await.is_err() || run.status_now().closed() {
            break;
        }
    }
    let card = run.answer_card().expect("it stands").0;
    let document = service.document(run.key().scope(), card).await.unwrap();
    assert_eq!(document.answer.made().len(), 1);
}

#[tokio::test]
async fn one_that_failed_says_so_after_a_restart() {
    let long = (0, vec![("too_long", Value::Null)]);
    let (_dir, service, mut run, lead, _script) =
        run(vec![long.clone(), long.clone(), long.clone(), long]).await;
    let key = run.key();
    let error = loop {
        match tokio::time::timeout(Duration::from_secs(3), run.advance(&lead))
            .await
            .unwrap()
        {
            Ok(_) => {}
            Err(error) => break error,
        }
    };
    drop(run);
    let talk = service.talk(key).await.unwrap();
    let broke = talk.broke.expect("it says why");
    assert_eq!(broke.error(), error);
    let failed = |rows: Vec<crate::WindowTask>| {
        let row = rows.into_iter().find(|r| r.task.id == key.run).unwrap();
        (row.task.state, row.failed)
    };
    let product = service.product.clone();
    let rows = |product: ProductService| async move {
        let read = product.read(key.scope(), Query::WindowTasks).await;
        let View::WindowTasks(rows) = read.unwrap() else {
            unreachable!()
        };
        rows
    };
    let is = failed(rows(product.clone()).await);
    assert_eq!(is, (TaskState::Waiting, Some(broke.told().into())));
    product.close().await.unwrap();
}
