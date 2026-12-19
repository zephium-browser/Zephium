//! Plans and writes answers with the live model of a local service, from
//! pages that real runs read. Nothing is searched, opened or loaded.
//!
//! `AGENT_PAGES` holds one `<name>.json` of sources for each question and
//! `AGENT_OUT` takes what came of each time; `AGENT_TIMES` is how often.
use super::*;
use zephium_agentic::lead::{
    self, LeadClient, LeadCredential, LeadSecret, LeadStaticCredential, LeadTarget,
};

const LOCAL: &str = "http://127.0.0.1:8787";
const ORIGINAL: [(&str, &str); 4] = [
    (
        "cars",
        "Which of these is cheaper to run for a year: a Tesla Model 3 or a VW ID.3 in Germany, 12,000 km?",
    ),
    (
        "headphones",
        "Best noise cancelling headphones for long flights with glasses, under $450",
    ),
    (
        "lisbon",
        "A weekend in Lisbon in March for two, flying from Berlin, about 900 euros",
    ),
    (
        "gpui",
        "How does GPUI compare with Tauri for a canvas application?",
    ),
];

/// The pages are there already; nothing else is.
struct Pages(ProductService);

impl Checkpoints for Pages {
    async fn load(&self, key: Key) -> Result<Vec<u8>> {
        self.0.load(key).await
    }
    async fn replace(&self, key: Key, previous: u64, bytes: Vec<u8>) -> Result<()> {
        self.0.replace(key, previous, bytes).await
    }
}

impl Host for Pages {
    async fn read(&self, _: Key, _: ReadMode, _: Selection) -> Result<Reading> {
        Err(Error::Unavailable)
    }
    async fn perform(&self, _: Key, _: Job, _: watch::Receiver<bool>) -> Result<String> {
        Err(Error::Invalid)
    }
    fn reads_results(&self) -> bool {
        true
    }
}

async fn live() -> LeadModel {
    let secret = LeadSecret::new(ResourceId::generate().to_string()).unwrap();
    let credential: Arc<dyn LeadCredential> = Arc::new(LeadStaticCredential::new(secret));
    let secret = credential.secret().await.unwrap();
    let catalog = lead::fetch_cloud_catalog(LOCAL, &secret).await.unwrap();
    let default = catalog.defaults.and_then(|d| d.lead);
    let row = catalog
        .models
        .into_iter()
        .filter(|r| {
            r.available && r.entry.supports.tools && r.entry.roles.contains(&WorkModelRole::Lead)
        })
        .max_by_key(|r| (Some(&r.entry.id) == default.as_ref(), r.entry.recommended))
        .unwrap();
    let target = LeadTarget::cloud(LOCAL, row.upstream).unwrap();
    let client = LeadClient::new(target, credential, row.entry.price.clone())
        .with_call_limits(row.idle_timeout_ms, row.max_duration_ms);
    LeadModel {
        entry: row.entry,
        client: Arc::new(client),
    }
}

struct Meter {
    client: Arc<dyn WorkModelClient>,
    tokens: Mutex<(u64, u64)>,
}

impl WorkModelClient for Meter {
    fn call<'a>(
        &'a self,
        request: WorkModelRequest,
        events: &'a (dyn Fn(WorkModelEvent) + Send + Sync),
    ) -> WorkModelFuture<'a> {
        Box::pin(async move {
            let reply = self.client.call(request, events).await?;
            let mut used = self.tokens.lock().unwrap();
            used.0 += reply.usage.input_tokens;
            used.1 += reply.usage.output_tokens;
            Ok(reply)
        })
    }
}

async fn once(lead: &LeadModel, words: &str, pages: &str) -> Value {
    let meter = Arc::new(Meter {
        client: lead.client.clone(),
        tokens: Mutex::default(),
    });
    let lead = &LeadModel {
        entry: lead.entry.clone(),
        client: meter.clone(),
    };
    let (_directory, product, scope) = opened().await;
    let service = RunService::new(product.clone(), Arc::new(Pages(product)));
    let request = Request {
        words: words.into(),
        selected: vec![],
        workspace: false,
        workflows: vec![],
    };
    let mut run = service.start(scope, request).await.unwrap();
    let began = std::time::Instant::now();
    let mut failed = None;
    let mut refused = vec![];
    for _ in 0..2 {
        let planned = model::request(
            &run.state,
            lead,
            json!({}),
            json!([]),
            true,
            model::Stage::Look,
        )
        .unwrap();
        let mut turn = model::start(lead, planned, || {});
        let mut reasons = vec![];
        while let Some(call) = turn.calls.recv().await {
            for (tool, _) in model::parse(call).unwrap_or_default() {
                match tool {
                    Ok(
                        tool @ Tool::Plan {
                            design: Some(_), ..
                        },
                    ) => {
                        take_why();
                        if run.execute(tool).await.is_err() {
                            reasons.push(take_why().unwrap_or_else(|| "invalid plan".into()));
                        }
                    }
                    Err(reason) => reasons.push(reason),
                    _ => {}
                }
            }
        }
        if !matches!(turn.end.join_next().await, Some(Ok(Ok(_)))) {
            failed = Some("plan failed".into());
            break;
        }
        if run.answer().design.is_some() {
            run.state.refusal = None;
            break;
        }
        reasons.push("Call look again with the corrected plan.".into());
        refused.push(reasons.join("; "));
        run.state.refusal = refused.last().cloned();
    }
    if run.answer().design.is_none() {
        failed.get_or_insert("invalid plan".into());
    }
    let planned = began.elapsed().as_millis();
    let mut sources: Vec<Source> = serde_json::from_str(pages).unwrap();
    sources.retain(|s| !matches!(s.kind, CardKind::Image(_)));
    run.state.sources = sources;
    run.looked = true;
    run.queries.push(words.into());
    // There is nothing more to find here.
    run.dug = true;
    let mut verdict_ms = None;
    while run.status_now() == TaskState::Running && failed.is_none() {
        match tokio::time::timeout(Duration::from_secs(150), run.advance(lead)).await {
            Ok(Ok(_)) => {}
            Ok(Err(e)) => failed = Some(format!("{e:?}")),
            Err(_) => failed = Some("too slow".into()),
        }
        if verdict_ms.is_none()
            && run
                .answer()
                .blocks()
                .iter()
                .any(|b| matches!(b.part, Part::Text { .. }))
        {
            verdict_ms = Some(began.elapsed().as_millis());
        }
        if let Some(r) = &run.state.refusal
            && refused.last() != Some(r)
        {
            refused.push(r.clone());
        }
    }
    let outputs = run.outputs().unwrap_or_default();
    let blocks: Vec<Value> = run
        .answer()
        .blocks()
        .iter()
        .map(|b| {
            let out = outputs.get(&b.id);
            json!({
                "block": b,
                "said": out.and_then(|o| answer::plain(&b.part, o, run.answer().language())),
                "pick": match out {
                    Some(Output::Table(_, pick)) => json!(pick),
                    _ => Value::Null,
                },
            })
        })
        .collect();
    let result = json!({
        "design":run.answer().design,
        "done": run.status_now() == TaskState::Done,
        "tokens": *meter.tokens.lock().unwrap(),
        "planned_ms": planned,
        "verdict_ms": verdict_ms,
        "ms": began.elapsed().as_millis(),
        "plan": run.state.plan,
        "failed": failed,
        "refused": refused,
        "blocks": blocks,
    });
    service.product.close().await.unwrap();
    result
}

#[test]
#[ignore = "asks the live model of a local service"]
fn answers_from_pages_that_were_read() {
    let folder = |name: &str| std::path::PathBuf::from(std::env::var(name).unwrap());
    let (pages, out) = (folder("AGENT_PAGES"), folder("AGENT_OUT"));
    let times: usize = std::env::var("AGENT_TIMES").unwrap().parse().unwrap();
    assert!((1..=100).contains(&times));
    std::fs::create_dir_all(&out).unwrap();
    let only = std::env::var("AGENT_ONLY").unwrap_or_default();
    // The question set is frozen before writing. Its answer key stays
    // separate and is never part of a request.
    let mut questions = ORIGINAL.to_vec();
    let extra = std::fs::read_to_string(pages.join("questions.tsv")).unwrap_or_default();
    for line in extra.lines() {
        let [_, name, words] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("expected group, name and question");
        };
        assert!(!name.is_empty() && name.bytes().all(|c| c.is_ascii_alphanumeric()));
        questions.push((name, words));
    }
    let jobs: Vec<(usize, &str, &str)> = (1..=times)
        .flat_map(|n| questions.iter().map(move |&(name, words)| (n, name, words)))
        .filter(|(_, name, _)| only.is_empty() || only.split(',').any(|o| o == *name))
        .collect();
    let next = AtomicUsize::new(0);
    // Reasons for a refusal are kept by thread, so each run has its own.
    std::thread::scope(|s| {
        for _ in 0..3 {
            s.spawn(|| {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap();
                runtime.block_on(async {
                    let lead = live().await;
                    while let Some((n, name, words)) = jobs.get(next.fetch_add(1, Ordering::SeqCst))
                    {
                        let path = pages.join(format!("{name}.json"));
                        assert!(path.metadata().unwrap().len() <= 512 * 1024);
                        let read = std::fs::read_to_string(path).unwrap();
                        let told = once(&lead, words, &read).await;
                        let file = out.join(format!("{name}-{n}.json"));
                        std::fs::write(file, serde_json::to_vec_pretty(&told).unwrap()).unwrap();
                    }
                });
            });
        }
    });
}
