//! Everyday questions, asked of the live model and the search of a
//! local service, with pages of the open web. What is said, how long it takes and how often
//! something changes that stood there already is written down for each.
//!
//! `ASKED_OUT` is where that goes. `ASKED_WEB` keeps results and pages, so
//! that a later round reads what an earlier one did, and as slowly.
//! `ASKED_WORDS` is a file with questions of one's own, for work that comes to
//! stand on the canvas: `[{"name", "words", "says", "then": [..]}]`.
//! `ASKED_CASES` picks some by their number, `ASKED_LIMIT` is the most all of
//! it may cost, in millionths of a dollar.
use super::*;
use crate::{cards::Profile, contract::Window, ProfileDirectory};
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::PathBuf, sync::atomic::AtomicUsize};
use w::{Checkpoints, Found, LeadModel, Passage};
use zephium_agentic::lead::{
    self, LeadClient, LeadCredential, LeadSecret, LeadStaticCredential, LeadTarget,
};
use zephium_core::work::model::*;

/// The question, and what they say where it asks one back.
const ASKED: [(&str, &str); 14] = [
    (
        "GPUi vs tauri + swiftui",
        "a desktop app for macOS and Windows, I know Rust",
    ),
    ("hello", ""),
    (
        "plan a weekend for me and my wife",
        "Kraków in January, from Warsaw by train, up to 1500 zł",
    ),
    (
        "best headphones for working in a noisy office",
        "over-ear, under 300 euro",
    ),
    ("when do the clocks change in Poland in spring 2027", ""),
    (
        "three days in Lisbon in March for two, under 900 euro with flights from Warsaw",
        "12 to 15 March",
    ),
    ("what's new in the latest rust version", ""),
    ("my mac says zsh: command not found: brew", ""),
    ("how does a heat pump work", ""),
    (
        "write a short polite email to my landlord, the heating is broken for three days",
        "",
    ),
    ("is figma pro worth it", "I design all day"),
    (
        "we were 5 people and the bill was 312 zł, add 10% tip, how much each",
        "",
    ),
    // Pages do not agree about these two.
    ("how long is the Nile, look it up", ""),
    ("how many people speak Polish in the world, look it up", ""),
];

const SERVICE: &str = "http://127.0.0.1:8787";
/// The most the service takes for one search.
const SEARCH: usize = 5_000;
static SPENT: AtomicUsize = AtomicUsize::new(0);

#[cfg(target_os = "macos")]
mod browser;

/// What was read once is read again from here, after as long as it took.
struct Web {
    reader: zephium_public_fetch::PublicReader,
    routes: zephium_public_fetch::RouteSource,
    plain: reqwest::Client,
    kept: PathBuf,
    /// What open sources know, kept between rounds as in the app.
    known: zephium_known::Known,
    #[cfg(target_os = "macos")]
    pages: Option<Arc<browser::Pages>>,
    #[cfg(target_os = "macos")]
    sites: real::Sites,
}
fn found(page: &Value) -> Result<Found> {
    let text = |v: &Value| v.as_str().map(str::to_owned);
    let passages = page["passages"].as_array().ok_or(Error::Unavailable)?;
    Ok(Found {
        title: text(&page["title"]).unwrap_or_default(),
        dated: text(&page["dated"]),
        picture: text(&page["picture"]),
        shown: serde_json::from_value(page["shown"].clone()).unwrap_or_default(),
        passages: (passages.iter())
            .map(|p| Passage {
                heading: p[0].as_bool().unwrap_or_default(),
                text: text(&p[1]).unwrap_or_default(),
            })
            .collect(),
    })
}
impl Web {
    fn new(kept: PathBuf, #[cfg(target_os = "macos")] pages: Option<Arc<browser::Pages>>) -> Self {
        let routes = zephium_public_fetch::RouteSource::new(&tokio::runtime::Handle::current());
        routes.set_app_proxy(None);
        Self {
            reader: zephium_public_fetch::PublicReader::new(Default::default(), routes.clone()),
            routes: routes.clone(),
            plain: reqwest::Client::new(),
            known: zephium_known::Known::new(routes.clone(), Some(kept.join("known"))),
            kept,
            #[cfg(target_os = "macos")]
            pages,
            #[cfg(target_os = "macos")]
            sites: Default::default(),
        }
    }
    /// Whether an earlier look at it said that a browser may open it.
    fn opens(&self, url: &str) -> bool {
        #[cfg(target_os = "macos")]
        if self.pages.is_none() {
            return false;
        }
        let kept = std::fs::read(self.file("page", url)).ok();
        let kept = kept.and_then(|kept| serde_json::from_slice::<Value>(&kept).ok());
        kept.is_some_and(|kept| kept["is"]["opens"] == true)
    }
    #[cfg(target_os = "macos")]
    async fn open(&self, key: Key, url: &str) -> Value {
        let Some(pages) = &self.pages else {
            return Value::Null;
        };
        self.kept("real", url, async {
            let real = real::Real {
                engine: &pages.engine,
                partition: pages.partition,
                native: &pages.native,
                reader: &self.reader,
                sites: &self.sites,
                refuses_cookies: true,
            };
            let admits = |to: &str| {
                url::Url::parse(to).is_ok_and(|to| super::super::pages::public_page(&to))
            };
            let address = url::Url::parse(url).unwrap();
            match real.read(key, &address, &admits).await {
                Ok(found) => saved::told(&found),
                Err(why) => {
                    println!("{url}: opened, {why:?}");
                    Value::Null
                }
            }
        })
        .await
    }
    #[cfg(not(target_os = "macos"))]
    async fn open(&self, _: Key, _: &str) -> Value {
        Value::Null
    }
    fn file(&self, kind: &str, of: &str) -> PathBuf {
        saved::file(&self.kept, kind, of)
    }
    async fn kept<F: Future<Output = Value>>(&self, kind: &str, of: &str, get: F) -> Value {
        let file = self.file(kind, of);
        if let Ok(bytes) = std::fs::read(&file) {
            let kept: Value = serde_json::from_slice(&bytes).unwrap();
            let took = Duration::from_millis(kept["ms"].as_u64().unwrap());
            tokio::time::sleep(took).await;
            return kept["is"].clone();
        }
        let began = Instant::now();
        let is = get.await;
        saved::keep(&self.kept, kind, of, began, is.clone());
        is
    }
    /// With `ASKED_KEPT` nothing is searched: what was found for the words most
    /// like these stands in for it.
    fn alike(&self, query: &str) -> Option<(Duration, Value)> {
        std::env::var_os("ASKED_KEPT")?;
        let words = |of: &str| -> std::collections::HashSet<String> {
            let of = of.split(|c: char| !c.is_alphanumeric());
            of.filter(|w| w.len() > 2).map(str::to_lowercase).collect()
        };
        let asked = words(query);
        let kept = std::fs::read_dir(&self.kept).ok()?.flatten();
        let kept = kept.filter(|f| f.file_name().to_string_lossy().starts_with("search-"));
        let kept = kept.filter_map(|f| {
            let kept: Value = serde_json::from_slice(&std::fs::read(f.path()).ok()?).ok()?;
            // What was found counts too: one asks for it in many words.
            let of = words(kept["of"].as_str()?);
            let is = words(&kept["is"].to_string());
            let (of, is) = (
                of.intersection(&asked).count(),
                is.intersection(&asked).count(),
            );
            // Of something else altogether nothing was found.
            (2 * of.max(is) >= asked.len()).then_some((2 * of + is, kept))
        });
        let best = kept.max_by_key(|(like, _)| *like);
        let Some((3.., best)) = best else {
            println!("{query}: nothing like it");
            return Some((Duration::from_secs(1), json!([])));
        };
        println!("{query}: as for {}", best["of"]);
        let took = Duration::from_millis(best["ms"].as_u64()?);
        Some((took, best["is"].clone()))
    }
    async fn search(&self, query: &str) -> Value {
        if !self.file("search", query).exists()
            && let Some((took, alike)) = self.alike(query)
        {
            tokio::time::sleep(took).await;
            return alike;
        }
        self.kept("search", query, async {
            let ask = json!({"query": query, "mode": "everything", "parts": ["web"],
                "country": "PL", "language": "en"});
            let mut found = vec![];
            // It takes only so many at once.
            for _ in 0..12 {
                let post = self.plain.post(format!("{SERVICE}/v1/search"));
                let post = post.header("content-type", "application/json");
                let got = async { post.body(ask.to_string()).send().await?.text().await };
                found = results(&got.await.unwrap_or_default());
                if !found.is_empty() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            assert!(!found.is_empty(), "no results for {query}");
            SPENT.fetch_add(SEARCH, Ordering::Relaxed);
            json!(found)
        })
        .await
    }
    async fn page(&self, url: &str) -> Value {
        self.kept("page", url, async {
            let Ok(address) = url::Url::parse(url) else {
                return Value::Null;
            };
            self.routes.settled().await;
            let until = Instant::now() + Duration::from_secs(8);
            let read = zephium_public_fetch::read_page(&self.reader, address, until, &|u| {
                super::super::pages::public_page(u)
            });
            let (at, page) = match read.await {
                Ok(read) => read,
                Err(why) => {
                    println!("{url}: {why:?}");
                    return json!({"opens": real::may_open(&why)});
                }
            };
            if zephium_agentic::wall_address_reason(&at).is_some() {
                return Value::Null;
            }
            let found = super::super::pages::found(page);
            let mut page = saved::told(&found);
            page["opens"] = true.into();
            page
        })
        .await
    }
}

/// The results of the service, line by line as the app tells them.
fn results(said: &str) -> Vec<String> {
    let parts = said.lines().filter_map(|line| line.strip_prefix("data: "));
    let parts = parts.filter_map(|part| serde_json::from_str::<Value>(part).ok());
    let line = |item: &Value| {
        let (title, url) = (item["title"].as_str()?, item["url"].as_str()?);
        if !page_reader::public_target(url) {
            return None;
        }
        let mut line = format!("{title} {url}");
        if let Some(says) = item["text"].as_str() {
            line.push_str(" | ");
            let says = says.split_whitespace().collect::<Vec<_>>().join(" ");
            line.extend(says.chars().take(280));
        }
        Some(line)
    };
    parts
        .filter_map(|part| part["items"].as_array().cloned())
        .flat_map(|items| items.iter().filter_map(line).collect::<Vec<_>>())
        .take(12)
        .collect()
}

struct Asked(Product, Arc<Web>, Arc<AtWork>);

mod day;
impl Checkpoints for Asked {
    async fn load(&self, k: Key) -> Result<Vec<u8>> {
        self.0.load(k).await
    }
    async fn replace(&self, k: Key, n: u64, b: Vec<u8>) -> Result<()> {
        self.0.replace(k, n, b).await
    }
}
impl w::Host for Asked {
    async fn read(&self, key: Key, _: w::ReadMode, s: Selection) -> Result<w::Reading> {
        let get = |q| self.0.read(key.scope(), q);
        let View::Card(Some(item)) = get(Query::Card(s.card)).await? else {
            return Err(Error::Missing);
        };
        let text = match item.kind {
            p::CardKind::Search(id) => {
                let View::Search { query, .. } = get(Query::Search(id)).await? else {
                    return Err(Error::Missing);
                };
                let found = self.1.search(&query).await;
                let lines = found.as_array().ok_or(Error::Unavailable)?;
                let lines = lines.iter().filter_map(Value::as_str);
                lines.map(|l| format!("{l}\n")).collect()
            }
            p::CardKind::Page(id) => {
                let View::Page { url, .. } = get(Query::Page(id)).await? else {
                    return Err(Error::Missing);
                };
                let found = match self.opens(&url) {
                    true => self.open_result(key, url).await?,
                    false => self.read_result(key, None, url).await?,
                };
                let words = found.passages.into_iter().map(|p| p.text);
                words.collect::<Vec<_>>().join("\n")
            }
            _ => return Err(Error::Invalid),
        };
        Ok(w::Reading {
            text,
            detail: None,
            actions: vec![],
        })
    }
    async fn perform(&self, _: Key, _: w::Job, _: watch::Receiver<bool>) -> Result<String> {
        Err(Error::Invalid)
    }
    async fn know(&self, _: Key, wants: Vec<w::blocks::Want>) -> Vec<w::blocks::Got> {
        super::super::known::ask(&self.1.known, None, &wants).await
    }
    fn reads_results(&self) -> bool {
        true
    }
    async fn read_result(&self, _: Key, _: Option<CardId>, url: String) -> Result<Found> {
        found(&self.1.page(&url).await)
    }
    fn opens(&self, url: &str) -> bool {
        self.1.opens(url)
    }
    async fn open_result(&self, key: Key, url: String) -> Result<Found> {
        found(&self.1.open(key, &url).await)
    }
    fn at_work(&self, key: Key) -> Vec<(ResourceId, String)> {
        self.2.beside(key)
    }
    fn tell(&self, key: Key, run: ResourceId, words: String) -> Result<()> {
        self.2.tell(key, run, words)
    }
}

/// Counts what is asked of the model, and stops at the limit.
struct Meter {
    lead: LeadModel,
    began: Instant,
    calls: Mutex<Vec<Value>>,
    cost: AtomicUsize,
}
impl WorkModelClient for Meter {
    fn call<'a>(
        &'a self,
        request: WorkModelRequest,
        events: &'a (dyn Fn(WorkModelEvent) + Send + Sync),
    ) -> WorkModelFuture<'a> {
        Box::pin(async move {
            let page = self.lead.page.as_deref();
            let page = page.filter(|p| p.entry.model == request.model);
            let of = page.unwrap_or(&self.lead);
            let limit = std::env::var("ASKED_LIMIT").map_or(400_000, |v| v.parse().unwrap());
            if SPENT.load(Ordering::Relaxed) >= limit {
                return Err(WorkModelError::OverBudget);
            }
            let at = self.began.elapsed().as_millis() as u64;
            // Only how it would begin is asked for, and nothing of it is done.
            let plans = std::env::var_os("ASKED_PLAN").is_some();
            let heard = Mutex::new(vec![]);
            let hear = |event: WorkModelEvent| {
                let at = self.began.elapsed().as_millis() as u64;
                let is = match &event {
                    WorkModelEvent::ToolCall(call) => call.name.clone(),
                    _ => "words".into(),
                };
                let mut heard = heard.lock().unwrap();
                if heard.len() < 24 {
                    heard.push(json!([is, at]));
                }
                drop(heard);
                if !plans {
                    events(event);
                }
            };
            let reply = of.client.call(request, &hear).await;
            let price = of.entry.price.as_ref().unwrap();
            let (cost, said) = match &reply {
                Ok(r) => {
                    let u = r.usage;
                    let kept = u.cached_input_tokens.min(u.input_tokens);
                    let parts = (u.input_tokens - kept) * price.input
                        + kept * price.cached_input
                        + u.output_tokens * price.output;
                    let cost = u.cost_micros.unwrap_or(parts.div_ceil(1_000_000));
                    let does: Vec<_> = (r.assistant.iter())
                        .filter_map(|p| match p {
                            WorkModelPart::ToolCall(c) => Some(json!([c.name, c.arguments])),
                            WorkModelPart::Text(t) => Some(json!(["says", t])),
                            _ => None,
                        })
                        .collect();
                    (
                        cost,
                        json!({"in": u.input_tokens, "kept": kept, "out": u.output_tokens,
                        "does": does, "stop": format!("{:?}", r.stop)}),
                    )
                }
                Err(e) => (0, json!({"failed": format!("{e:?}")})),
            };
            self.cost.fetch_add(cost as usize, Ordering::Relaxed);
            SPENT.fetch_add(cost as usize, Ordering::Relaxed);
            self.calls.lock().unwrap().push(json!({
                "from": at, "to": self.began.elapsed().as_millis() as u64,
                "stronger": page.is_some(), "cost": cost, "is": said,
                "heard": heard.into_inner().unwrap(), "wire": format!("{:?}", of.entry.model.wire),
            }));
            reply.map(|reply| match plans {
                true => WorkModelOutcome {
                    stop: WorkModelStop::EndTurn,
                    assistant: vec![WorkModelPart::Text("Seen.".into())],
                    ..reply
                },
                false => reply,
            })
        })
    }
}

async fn live() -> LeadModel {
    let secret = LeadSecret::new(ResourceId::generate().to_string()).unwrap();
    let credential: Arc<dyn LeadCredential> = Arc::new(LeadStaticCredential::new(secret));
    let secret = credential.secret().await.unwrap();
    let catalog = lead::fetch_cloud_catalog(SERVICE, &secret).await.unwrap();
    let defaults = catalog.defaults.unwrap_or_default();
    let resolve = |role, default: Option<String>| {
        let rows = catalog.models.iter();
        let row = rows
            .filter(|r| r.available && r.entry.roles.contains(&role) && r.entry.supports.tools)
            .max_by_key(|r| (Some(&r.entry.id) == default.as_ref(), r.entry.recommended))
            .unwrap();
        assert!(row.entry.price.is_some());
        let target = LeadTarget::cloud(SERVICE, row.upstream).unwrap();
        let client = LeadClient::new(target, credential.clone(), row.entry.price.clone())
            .with_call_limits(row.idle_timeout_ms, row.max_duration_ms);
        LeadModel {
            entry: row.entry.clone(),
            client: Arc::new(client),
            page: None,
            same_house: false,
        }
    };
    let mut lead = resolve(WorkModelRole::Lead, defaults.lead);
    let page = resolve(WorkModelRole::Page, defaults.page);
    // The quick one for everything, to see what the other is worth.
    let quick = std::env::var_os("ASKED_QUICK").is_some();
    if page.entry.id != lead.entry.id && !quick {
        lead.page = Some(Arc::new(page));
    }
    // What stands on a canvas is planned by the stronger one.
    if std::env::var_os("ASKED_PLAN").is_some()
        && let Some(page) = lead.page.take()
    {
        return Arc::unwrap_or_clone(page);
    }
    lead
}

fn place(place: &Place) -> String {
    match place {
        Place::Known(known) => spoken(known.words()),
        Place::Said(words) => spoken(words),
        Place::Unsaid => "(no page says)".into(),
        Place::Open => "(?)".into(),
        Place::Empty => String::new(),
    }
}

/// Everything that stands there to be read, each piece in its place.
fn stands(row: &RunView) -> BTreeMap<String, String> {
    let mut all = BTreeMap::new();
    let mut put = |at: String, words: String| {
        if !words.trim().is_empty() {
            all.insert(at, words.trim().to_owned());
        }
    };
    if let Some(asks) = row.waits_for() {
        let words = format!("{} [{}]", asks.question, asks.answers.join("] ["));
        put("9 asks".into(), words);
    }
    let Some(doc) = &row.document else {
        return all;
    };
    let layout = match row.live {
        true => doc.layout_so_far(),
        false => doc.layout(),
    };
    put("1 head".into(), layout.head.clone().unwrap_or_default());
    for (i, words) in layout.words.iter().enumerate() {
        put(format!("2 words {i}"), spoken(words));
    }
    for (i, words) in layout.by.iter().enumerate() {
        put(format!("7 based on {i}"), words.clone());
    }
    if let Some(words) = &layout.asks {
        put("8 asks".into(), spoken(words));
    }
    for (i, words) in layout.next.iter().enumerate() {
        put(format!("9 next {i}"), words.clone());
    }
    let mut blocks = layout.rest.clone();
    match &layout.stands {
        Stands::Choice {
            things, pick, each, ..
        } => {
            for (i, thing) in things.iter().enumerate() {
                put(format!("4 thing {i}"), thing.name.clone());
                if *pick == Some(i) {
                    put("4 pick".into(), thing.name.clone());
                }
                for (name, is) in &thing.places {
                    put(format!("4 thing {i} {name}"), place(is));
                }
            }
            put(
                "4 each".into(),
                each.as_deref().map(spoken).unwrap_or_default(),
            );
        }
        Stands::Work {
            name,
            about,
            facts,
            further,
            ..
        } => {
            put("4 name".into(), name.clone().unwrap_or_default());
            let about = about.as_ref().map(|k| spoken(k.words()));
            put("4 about".into(), about.unwrap_or_default());
            for (name, known) in facts {
                put(format!("4 fact {name}"), spoken(known.words()));
            }
            for (i, item) in further.iter().enumerate() {
                put(format!("4 further {i}"), item.name.clone());
            }
        }
        Stands::Note {
            title, text, parts, ..
        } => {
            put("4 note title".into(), title.clone());
            put("4 note".into(), text.clone());
            for (i, part) in parts.iter().enumerate() {
                put(
                    format!("4 part {i}"),
                    format!("{}: {}", part.name, spoken(&part.words)),
                );
            }
        }
        Stands::Parts(parts) => {
            for (i, part) in parts.iter().enumerate() {
                put(
                    format!("4 part {i}"),
                    format!("{} {}: {}", part.at, part.name, spoken(&part.words)),
                );
            }
        }
        Stands::Days { days, costs } => {
            for (i, day) in days.iter().enumerate() {
                put(
                    format!("4 day {i}"),
                    format!("{}. {}", day.name, spoken(&day.note)),
                );
                for (n, stop) in day.stops.iter().enumerate() {
                    put(
                        format!("4 day {i} stop {n:02}"),
                        format!("{} {}: {}", stop.at, stop.name, spoken(&stop.why)),
                    );
                }
            }
            for (i, cost) in costs.iter().flat_map(|c| &c.items).enumerate() {
                let times = cost.times.map(|n| format!(" x{n}")).unwrap_or_default();
                let from = if cost.page == 0 { " (set aside)" } else { "" };
                put(
                    format!("5 cost {i}"),
                    format!("{}: {}{times}{from}", cost.name, cost.value as f64 / 1e6),
                );
            }
        }
        Stands::Waits { items, .. } => {
            for (i, item) in items.iter().enumerate() {
                put(
                    format!("4 wait {i}"),
                    format!("{}: {}", item.name, spoken(&item.why)),
                );
            }
        }
        Stands::Idea {
            steps,
            drawn,
            further,
        } => {
            for (i, step) in steps.iter().enumerate() {
                put(format!("4 step {i}"), spoken(step));
            }
            for (i, item) in further.iter().enumerate() {
                put(format!("4 further {i}"), item.name.clone());
            }
            blocks.push(*drawn);
        }
        Stands::Fact(block) => blocks.push(*block),
        Stands::Page => blocks = doc.answer.blocks().iter().map(|b| b.id).collect(),
        Stands::Said | Stands::Coming => {}
    }
    for id in blocks {
        let Some(block) = doc.answer.blocks().iter().find(|b| b.id == id) else {
            continue;
        };
        for (n, words) in written(block).into_iter().enumerate() {
            put(format!("6 block {id:03} {n:02}"), words);
        }
    }
    all
}

fn written(block: &Block) -> Vec<String> {
    let Part::Written { section } = &block.part else {
        return vec![serde_json::to_string(&block.part).unwrap_or_default()];
    };
    let row = |cells: &[Words]| {
        cells
            .iter()
            .map(|c| spoken(c))
            .collect::<Vec<_>>()
            .join(" | ")
    };
    match section {
        Section::Title { text } | Section::Heading { text } => vec![format!("# {text}")],
        Section::Text { words } => vec![spoken(words)],
        Section::By { parts } => vec![parts.join("; ")],
        Section::List { items, .. } => items.iter().map(|w| format!("- {}", spoken(w))).collect(),
        Section::Facts { items } => (items.iter())
            .map(|f| format!("{}: {}", f.label, spoken(&f.value)))
            .collect(),
        Section::Grid { columns, rows, .. } => std::iter::once(columns.join(" | "))
            .chain(rows.iter().map(|r| row(&r.cells)))
            .collect(),
        Section::Quote { text, .. } => vec![format!("\"{text}\"")],
        Section::Code { text, .. } => vec![format!("```\n{text}\n```")],
        Section::Note { title, text } => vec![format!("[note] {title}"), text.clone()],
        Section::Next { items } => items.iter().map(|i| format!("[next] {i}")).collect(),
        other => vec![serde_json::to_string(other).unwrap()],
    }
}

/// What the pictures of answers are drawn from.
fn keep(out: &std::path::Path, words: &str, says: &str, asks: Option<&w::Asks>, doc: &Document) {
    std::fs::create_dir_all(out).unwrap();
    let write = |name: &str, is: String| std::fs::write(out.join(name), is).unwrap();
    write("asked.txt", words.into());
    if let Some(asks) = asks {
        let lines = [std::slice::from_ref(&asks.question), &asks.answers[..]].concat();
        write("asks.txt", lines.join("\n"));
        write("said.txt", says.into());
    }
    let blocks = serde_json::to_string(doc.answer.blocks()).unwrap();
    write("answer.json", blocks);
    write("pages.json", serde_json::to_string(&doc.sources).unwrap());
    write("made.json", saved::drawn(doc).to_string());
}

/// Somebody at their canvas, and what they ask there.
struct Person {
    profile: Profile,
    scope: Scope,
    lead: LeadModel,
    host: Arc<Asked>,
    _link: Window,
    _held: Box<dyn std::any::Any + Send + Sync>,
}
/// One thing they ask: the words, what they say where it asks back, whether
/// they say it in the chat, and what they change once it is answered, by a
/// word of what it went by.
#[derive(Clone, Copy, Default)]
struct Ask {
    words: &'static str,
    says: &'static str,
    aside: bool,
    then: Option<(&'static str, &'static str)>,
}

impl Person {
    async fn new(lead: &LeadModel, web: Arc<Web>) -> Self {
        let (dir, temp) = ProfileDirectory::throwaway().unwrap();
        Self::at(dir, temp, lead, web).await
    }

    async fn at<T>(dir: ProfileDirectory, temp: T, lead: &LeadModel, web: Arc<Web>) -> Self
    where
        T: std::any::Any + Send + Sync,
    {
        let profile = Profile::prepare(dir).await.unwrap();
        let (mut link, writer) = Window::connect(&profile).await.unwrap();
        // A workspace of its own that has no name yet, as in a window where
        // somebody just asks.
        let mut scope = link.advance().canvas.scope;
        let product = profile.product();
        let base = product.snapshot(scope).await.unwrap().revision;
        let made = p::Intent::CreateWorkspace(String::new());
        let made = product.submit(scope, base, made).await.unwrap();
        scope.workspace = made.workspace;
        Self {
            scope,
            host: Arc::new(Asked(profile.product(), web, Arc::default())),
            lead: lead.clone(),
            profile,
            _link: link,
            _held: Box::new((temp, writer)),
        }
    }

    async fn asks(&self, ask: Ask, out: PathBuf) {
        self.asks_after(ask, None, out).await;
    }

    /// Asks it about what stands there already, and says what came of it.
    async fn asks_after(
        &self,
        ask: Ask,
        before_it: Option<Selection>,
        out: PathBuf,
    ) -> Option<Selection> {
        let Ask { words, says, .. } = ask;
        let scope = self.scope;
        let began = Instant::now();
        let meter = Arc::new(Meter {
            lead: self.lead.clone(),
            began,
            calls: Mutex::default(),
            cost: AtomicUsize::default(),
        });
        let through = |m: &LeadModel| LeadModel {
            entry: m.entry.clone(),
            client: meter.clone(),
            page: None,
            same_house: m.same_house,
        };
        let lead = LeadModel {
            page: self.lead.page.as_deref().map(|p| Arc::new(through(p))),
            ..through(&self.lead)
        };
        let service = self.profile.product().runs(self.host.clone());
        let request = Request {
            spoken: false,
            does: false,
            picked: None,
            words: words.into(),
            typed: false,
            selected: before_it.into_iter().collect(),
            beside: false,
            workspace: false,
            workflows: vec![],
            before: vec![],
            aside: ask.aside,
            after: None,
        };
        let mut run = service.start(scope, request).await.unwrap();
        let key = run.key();
        self.host.2.begins(key, words, run.control());
        let mut row = RunView::new(key, words.into());
        row.live = true;
        let mut before = BTreeMap::<String, String>::new();
        let mut story = vec![];
        let (mut changes, mut changed, mut first) = (0, 0, None);
        let mut asked = None;
        let mut then = ask.then;
        let mut answered = None;
        let mut look =
            |row: &RunView, story: &mut Vec<String>, before: &mut BTreeMap<String, String>| {
                let now = stands(row);
                let ms = began.elapsed().as_millis() as u64;
                let mut here = 0;
                for (at, was) in &*before {
                    match now.get(at) {
                        Some(is) if is.starts_with(was.as_str()) => {}
                        Some(is) => {
                            here += 1;
                            story.push(format!("{ms} CHANGED {at}: {was} => {is}"));
                        }
                        None => {
                            here += 1;
                            story.push(format!("{ms} GONE {at}: {was}"));
                        }
                    }
                }
                for (at, is) in &now {
                    if before.contains_key(at) {
                        continue;
                    }
                    // What comes above something else pushes it down.
                    let above = before.keys().any(|b| b > at && now.contains_key(b));
                    here += usize::from(above);
                    let how = if above { "ABOVE " } else { "" };
                    story.push(format!("{ms} {how}{at}: {is}"));
                }
                changes += usize::from(here > 0);
                changed += here;
                if !now.is_empty() {
                    first.get_or_insert(ms);
                }
                *before = now;
                changes
            };
        let mut stages = vec![];
        let ended = loop {
            let state = run.status_now();
            let ms = began.elapsed().as_millis() as u64;
            if run.waits() && asked.is_none() {
                asked = Some(ms);
                story.push(format!("{ms} THEY SAY: {says}"));
                drop(run);
                let to = service.talk(key).await.unwrap().asks;
                let says = says.into();
                run = service
                    .reply(key, w::Reply { words: says, to })
                    .await
                    .unwrap();
                self.host.2.begins(key, words, run.control());
                before.remove("9 asks");
                continue;
            }
            if state.closed() || matches!(state, TaskState::Waiting | TaskState::NeedsYou) {
                let layout = row.document.as_ref().map(|doc| doc.layout());
                let by = layout.map(|layout| layout.by).unwrap_or_default();
                let change = then.take().and_then(|(word, is)| {
                    let was = by.iter().find(|by| by.contains(word))?;
                    Some(format!("Not “{was}”, but “{is}”."))
                });
                let Some(change) = change else {
                    break Ok(state);
                };
                let moved = look(&row, &mut story, &mut before);
                answered = Some(json!({"done": ms, "changes": moved,
                    "cost": meter.cost.load(Ordering::Relaxed),
                    "answer": stands(&row).iter().map(|(at, is)| format!("{at}: {is}")).collect::<Vec<_>>()}));
                story.push(format!("{ms} THEY CHANGE: {change}"));
                drop(run);
                run = service
                    .reply(
                        key,
                        w::Reply {
                            words: change,
                            to: None,
                        },
                    )
                    .await
                    .unwrap();
                self.host.2.begins(key, words, run.control());
                continue;
            }
            let events = tokio::time::timeout(Duration::from_secs(240), run.advance(&lead)).await;
            let events = match events {
                Ok(Ok(events)) => events,
                Ok(Err(e)) => break Err(format!("{e:?}")),
                Err(_) => break Err("Too slow".into()),
            };
            for event in events {
                if let Event::Step(step) = &event {
                    let ms = began.elapsed().as_millis();
                    if !matches!(step, Activity::Model(_)) {
                        story.push(format!("{ms} ({})", step.words()));
                    }
                }
                let part = matches!(event, Event::Part(..) | Event::Made);
                let made = matches!(event, Event::Made);
                row.fold(Update::Agent(event));
                if let Some(id) = row.answer.filter(|_| part) {
                    let doc = service.document(scope, id).await.unwrap();
                    if made {
                        let ms = began.elapsed().as_millis();
                        let ids: Vec<_> = doc.answer.made().iter().map(|m| &*m.id).collect();
                        let (known, all) = (doc.answer.got().len(), ids.join(" "));
                        let planned: Vec<_> = doc.answer.planned().iter().map(|p| &*p.id).collect();
                        let still = planned.join(" ");
                        story.push(format!(
                            "{ms} BLOCKS {all}, {known} known of, to come: {still}"
                        ));
                        stages.push(json!({"ms": ms as u64, "made": doc.answer.made(),
                            "got": doc.answer.got(), "planned": doc.answer.planned(),
                            "order": doc.answer.order()}));
                    }
                    row.document = doc.answer.is_seen().then(|| Arc::new(doc));
                }
                look(&row, &mut story, &mut before);
            }
            if run.status_now().closed() {
                self.host.2.ended(key);
            }
        };
        self.host.2.ended(key);
        let done = began.elapsed().as_millis() as u64;
        row.fold(Update::End(ended.clone().map_err(|_| Error::Unavailable)));
        if let Some(id) = row.answer.or(run.answer_card().map(|(id, _)| id)) {
            let doc = service.document(scope, id).await.unwrap();
            keep(&out, words, says, row.asks.as_ref(), &doc);
            let stages = serde_json::to_vec(&stages).unwrap();
            std::fs::write(out.join("stages.json"), stages).unwrap();
            row.document = doc.answer.is_seen().then(|| Arc::new(doc));
        }
        look(&row, &mut story, &mut before);
        let searches = |a: &&Activity| matches!(a, Activity::Search(_));
        let calls = meter.calls.lock().unwrap().clone();
        let told = json!({
            "asked": words, "ended": format!("{ended:?}"),
            "first": first, "waited_at": asked, "done": done, "before_the_change": answered,
            "changes": changes, "pieces_changed": changed,
            "searches": row.activity.iter().filter(searches).count(),
            "pages": row.pages, "cost": meter.cost.load(Ordering::Relaxed),
            "answer": stands(&row).iter().map(|(at, is)| format!("{at}: {is}")).collect::<Vec<_>>(),
            "story": story, "calls": calls,
        });
        let file = out.with_extension("json");
        std::fs::write(file, serde_json::to_vec_pretty(&told).unwrap()).unwrap();
        let (said, _) = run.answer_card()?;
        let there = self.profile.product().snapshot(scope).await.ok()?.canvas?;
        let said = there.cards.iter().find(|c| c.id == said)?;
        Some(Selection {
            card: said.id,
            changed: said.changed,
            quote: None,
        })
    }

    async fn leaves(self) {
        self.profile.product().close().await.unwrap();
    }
}

#[test]
#[ignore = "asks the live model of a local service, and the open web"]
fn twelve_everyday_questions() {
    #[cfg(target_os = "macos")]
    browser::alone("questions");
    #[cfg(not(target_os = "macos"))]
    questions();
}

/// Work of one's own from the file `ASKED_WORDS`, and what they say to it once
/// it stands there. Pages are read without a browser.
#[test]
#[ignore = "asks the live model of a local service, and the open web"]
fn work_on_the_canvas() {
    let of = |v: &Value| -> &'static str { v.as_str().unwrap_or_default().to_owned().leak() };
    let words = std::fs::read(std::env::var("ASKED_WORDS").unwrap()).unwrap();
    let words: Vec<Value> = serde_json::from_slice(&words).unwrap();
    without_a_browser(|web, out, cases| async move {
        let lead = live().await;
        let work = words.iter().enumerate().map(|(i, one)| {
            let (lead, web, out, cases) = (&lead, web.clone(), &out, &cases);
            async move {
                if !cases.is_empty() && !cases.contains(&(i + 1)) {
                    return;
                }
                let person = Person::new(lead, web).await;
                let name = of(&one["name"]);
                let mut said = None;
                let first = std::iter::once(&one["words"]);
                let then = one["then"].as_array().into_iter().flatten();
                for (n, words) in first.chain(then).enumerate() {
                    let ask = Ask {
                        words: of(words),
                        says: of(&one["says"]),
                        ..Ask::default()
                    };
                    let out = match n {
                        0 => out.join(name),
                        n => out.join(format!("{name}-then-{n}")),
                    };
                    said = person.asks_after(ask, said, out).await;
                }
                person.leaves().await;
            }
        });
        futures_util::future::join_all(work).await;
    });
}

/// A trip is drawn on the canvas. Meanwhile they ask something else in the
/// chat, and say there what belongs to the trip. Then they change what the
/// trip went by.
#[test]
#[ignore = "asks the live model of a local service, and the open web"]
fn three_side_by_side() {
    #[cfg(target_os = "macos")]
    browser::alone("beside");
    #[cfg(not(target_os = "macos"))]
    beside();
}

fn beside() {
    with(|web, out, _| async move {
        let person = Person::new(&live().await, web).await;
        let trip = Ask {
            words: "plan a weekend in Kraków in January for me and my wife, from Warsaw by train, up to 1500 zł",
            says: "decide yourself",
            then: Some(("night", "two nights, Friday to Sunday")),
            ..Ask::default()
        };
        let talk = |words| Ask {
            words,
            says: "decide yourself",
            aside: true,
            ..Ask::default()
        };
        let later = |after, ask, name: &str| {
            let (person, out) = (&person, out.join(name));
            async move {
                tokio::time::sleep(Duration::from_millis(after)).await;
                person.asks(ask, out).await;
            }
        };
        tokio::join!(
            later(0, trip, "trip"),
            later(1_000, talk("how long is the Nile, look it up"), "river"),
            later(
                2_500,
                talk("we don't eat meat, and only direct trains please"),
                "told"
            ),
        );
        person.leaves().await;
    });
}

fn questions() {
    with(|web, out, cases| ask(cases, out, web));
}

/// Runs it at home, with the pages that were kept.
fn with<F>(it: impl FnOnce(Arc<Web>, PathBuf, Vec<usize>) -> F + Send + 'static)
where
    F: Future<Output = ()> + Send + 'static,
{
    let (runtime, out, kept, cases) = home();
    #[cfg(target_os = "macos")]
    browser::with(&runtime, |pages| async move {
        it(Arc::new(Web::new(kept, Some(pages))), out, cases).await
    });
    #[cfg(not(target_os = "macos"))]
    runtime.block_on(async { it(Arc::new(Web::new(kept)), out, cases).await });
    eprintln!("Spent {} millionths", SPENT.load(Ordering::Relaxed));
}

fn without_a_browser<F>(it: impl FnOnce(Arc<Web>, PathBuf, Vec<usize>) -> F)
where
    F: Future<Output = ()>,
{
    let (runtime, out, kept, cases) = home();
    runtime.block_on(async {
        #[cfg(target_os = "macos")]
        let web = Web::new(kept, None);
        #[cfg(not(target_os = "macos"))]
        let web = Web::new(kept);
        it(Arc::new(web), out, cases).await
    });
    eprintln!("Spent {} millionths", SPENT.load(Ordering::Relaxed));
}

fn home() -> (tokio::runtime::Runtime, PathBuf, PathBuf, Vec<usize>) {
    at_home();
    let folder = |name: &str| {
        let folder = PathBuf::from(std::env::var(name).unwrap());
        std::fs::create_dir_all(&folder).unwrap();
        folder
    };
    let (out, kept) = (folder("ASKED_OUT"), folder("ASKED_WEB"));
    let cases = std::env::var("ASKED_CASES").unwrap_or_default();
    let cases = cases.split(',').filter_map(|n| n.parse().ok()).collect();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    (runtime, out, kept, cases)
}

/// Somebody in Poland whose computer speaks English.
fn at_home() {
    zephium_search::Home {
        country: "PL".into(),
        currency: "PLN".into(),
        name: "Poland".into(),
        there: vec!["Polska".into()],
        signs: vec!["zł".into()],
    }
    .set();
}

async fn ask(cases: Vec<usize>, out: PathBuf, web: Arc<Web>) {
    let lead = live().await;
    let next = AtomicUsize::new(0);
    let worker = || async {
        loop {
            let index = next.fetch_add(1, Ordering::SeqCst);
            if index >= ASKED.len() {
                break;
            }
            if !cases.is_empty() && !cases.contains(&(index + 1)) {
                continue;
            }
            let (words, says) = ASKED[index];
            let ask = Ask {
                words,
                says,
                aside: words == "hello",
                then: None,
            };
            let person = Person::new(&lead, web.clone()).await;
            person
                .asks(ask, out.join(format!("{:02}", index + 1)))
                .await;
            person.leaves().await;
        }
    };
    tokio::join!(worker(), worker(), worker());
}

/// Two sentences to each question in the file `ASKED_WORDS`, from the titles
/// and the words of the pages that stand beside it there.
#[test]
#[ignore = "asks the live model of a local service"]
fn short_answers() {
    #[derive(serde::Deserialize)]
    struct Asked {
        question: String,
        pages: Vec<(String, String)>,
    }
    let asked = std::fs::read(std::env::var("ASKED_WORDS").unwrap()).unwrap();
    let asked: Vec<Asked> = serde_json::from_slice(&asked).unwrap();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let model = live().await;
        for Asked { question, pages } in asked {
            let begun = std::time::Instant::now();
            let said = zephium_product::workspace::brief(&model, &question, &pages).await;
            println!(
                "{question} ({} ms)\n  {said:?}",
                begun.elapsed().as_millis()
            );
        }
    });
}

/// Reads the addresses in the file `ASKED_PAGES` as a run would, first with
/// the reader and then, where that is turned away, in a browser.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "opens pages of the open web"]
fn pages_that_want_a_browser() {
    browser::alone("pages");
}

#[cfg(target_os = "macos")]
fn pages() {
    let list = std::fs::read_to_string(std::env::var("ASKED_PAGES").unwrap()).unwrap();
    let kept = PathBuf::from(std::env::var("ASKED_WEB").unwrap());
    std::fs::create_dir_all(&kept).unwrap();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    browser::with(&runtime, |pages| async move {
        let web = Arc::new(Web::new(kept, Some(pages)));
        let key = Key {
            profile: zephium_core::ids::ProfileId::generate(),
            space: p::SpaceId::generate(),
            workspace: p::WorkspaceId::generate(),
            run: ResourceId::generate(),
        };
        let mut reads = tokio::task::JoinSet::new();
        for url in list.lines().map(str::to_owned) {
            let web = web.clone();
            reads.spawn(async move {
                let began = Instant::now();
                let (mut page, mut how) = (web.page(&url).await, "read");
                if web.opens(&url) {
                    (page, how) = (web.open(key, &url).await, "opened");
                }
                let words =
                    found(&page).map_or(0, |f| f.passages.iter().map(|p| p.text.len()).sum());
                println!("{how} {words} bytes in {:?}: {url}", began.elapsed());
            });
        }
        while reads.join_next().await.is_some() {}
    });
}
