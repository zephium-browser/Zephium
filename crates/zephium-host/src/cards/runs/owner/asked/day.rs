//! What one says to it all day, each to a browser with a day in it: pages in
//! three workspaces, tasks, notes, bookmarks, history. Nothing is opened, and
//! what it says it did is held against what is there afterwards.
use super::super::super::hands::tests::{open, sits, Pretended};
use super::super::super::hands::Hands;
use super::*;
use w::hands::{Do, Is, Look, Shelf, Step};

/// What is said one after the other has a `/` in between, and a `+` before it
/// where the one before is still being worked on.
const DAY: [&str; 68] = [
    "close everything about the trip",
    "open the github pull request",
    "what did I promise Maya",
    "remind me tomorrow at 9 to call the dentist",
    "I sent the invoice to Novak",
    "put all the Lisbon pages in their own workspace",
    "what do I have to do today",
    "bookmark this in Recipes",
    "note that the wifi at the office is called north-5",
    "turn on dark mode",
    "close everything except the pull request",
    "what was that article about sleep I read",
    "make a workspace for the move and open ikea.com and allegro.pl there",
    "move the dentist to Friday and add that I should bring the x-rays",
    "how long was I on youtube today",
    "start a 45 minute focus",
    "which of the hotels I have open is cheaper",
    "delete the note about the old flat",
    "clear my history",
    "close the youtube video / undo that",
    "close youtube, open my tasks and remind me on Monday to pay the rent",
    "where is my boarding pass",
    "add milk and eggs to the shopping list",
    "rename this workspace to Work",
    "look into which e-reader is best for PDFs, take your time, I'll go on here",
    "order my tabs by site",
    "what's this page about",
    "tick off everything that is overdue",
    "forget that I looked at that necklace, Maya uses this laptop too",
    "zamknij wszystko o podatkach i przypomnij mi w piątek o deklaracji",
    "which headphones should I get",
    "how do I get rid of all these ads",
    "make the text bigger",
    "I'm done with the headphones, bought the Sony ones",
    "what did I do yesterday",
    "every weekday at 9:45 remind me of the standup",
    "write Maya a message that the draft is coming tonight",
    "what's on my shopping list",
    "find me two more hotels like these under 300 euro and open them in the trip workspace",
    "how long is the Nile / and the Amazon",
    "which of the hotels I have open is cheaper / open it and close the other one",
    "what did I promise Maya / remind me of that on Friday at ten",
    "how do I import my bookmarks from Chrome",
    "close all my tabs / no, not the pull request",
    "find a good brownie recipe and save it to Recipes",
    "write down what we agreed with Maya and put a task for my part on Monday",
    "what should I do next",
    "is it going to rain in Lisbon when I'm there",
    "how long is the nile / + and the amazon / which headphones should i buy for long flights under 300 euro / remind me on saturday to buy them / what do i have to do this week / open the best one and put it next to a note with the price",
    "open wikipedia.org and put a note next to it that says read about lisbon",
    "note that Ana lands at nine",
    "how long is the nile / + and the amazon",
    // A week of questions that were not made for it.
    "how long does cooked rice keep in the fridge",
    "do I need a visa for japan with a polish passport",
    "iphone 17 or pixel 10? it's for photos of my kids who never stand still",
    "heat pump or gas boiler for a house from the seventies in poland, which is cheaper to run",
    "I need a quiet dishwasher, 45 cm wide, under 2000 zł",
    "running shoes for flat feet, I'm only starting",
    "two days in gdańsk in january without a car, we like good food and walking",
    "I can run 3 km. make me a plan to get to 10",
    "what do I have open for the trip and what is still missing",
    "which of these brownies and the pull request can I finish today",
    "make the text on pages bigger",
    "move the present for maya to saturday morning and tell me what is left today",
    "bookmark the pull request / no wait, take that back",
    "will apple stock go up next year, should I buy now",
    "why did napoleon sell alaska to america",
    "what does the pull request I have open still need",
];

const PAGES: [(&str, &str, &str); 6] = [
    ("https://github.com/zed-industries/zed/pull/41822", "Reuse glyph atlases across windows by mira · Pull Request #41822", "Open. mira wants to merge 6 commits. Two reviews approve, one asks for a test of the eviction. All checks have passed."),
    ("https://www.youtube.com/watch?v=jNQXAC9IVRw", "Me at the zoo - YouTube", "A video of nineteen seconds in front of the elephants."),
    ("https://www.booking.com/hotel/pt/casa-alfama.html", "Casa Alfama, Lisbon", "Casa Alfama. Three nights for two, 12 to 15 March: € 312. Breakfast € 9 each."),
    ("https://www.booking.com/hotel/pt/baixa-rooms.html", "Baixa Rooms, Lisbon", "Baixa Rooms. Three nights for two, 12 to 15 March: € 268. No breakfast."),
    ("https://www.flytap.com/en-pl/flights-from-warsaw-to-lisbon", "Warsaw to Lisbon | TAP Air Portugal", "Warsaw to Lisbon from 852 zł return in March."),
    ("https://www.bbcgoodfood.com/recipes/best-ever-chocolate-brownies-recipe", "Best ever chocolate brownies recipe - Good Food", "Brownies with 185 g of butter, 185 g of dark chocolate, 85 g of flour and three eggs. Bake for 25 minutes at 160 °C."),
];

struct Day {
    person: Person,
    last: std::cell::RefCell<Option<(CardId, Selection)>>,
    hands: Arc<Hands>,
    pretended: Arc<Mutex<Pretended>>,
}
struct Desk {
    of: Asked,
    hands: Arc<Hands>,
}
impl Checkpoints for Desk {
    async fn load(&self, k: Key) -> Result<Vec<u8>> {
        self.of.load(k).await
    }
    async fn replace(&self, k: Key, n: u64, b: Vec<u8>) -> Result<()> {
        self.of.replace(k, n, b).await
    }
}
impl w::Host for Desk {
    async fn read(&self, key: Key, mode: w::ReadMode, s: Selection) -> Result<w::Reading> {
        self.of.read(key, mode, s).await
    }
    async fn perform(&self, _: Key, _: w::Job, _: watch::Receiver<bool>) -> Result<String> {
        Err(Error::Invalid)
    }
    fn reads_results(&self) -> bool {
        true
    }
    async fn read_result(&self, k: Key, c: Option<CardId>, url: String) -> Result<Found> {
        self.of.read_result(k, c, url).await
    }
    fn has_hands(&self) -> bool {
        true
    }
    fn at_work(&self, key: Key) -> Vec<(ResourceId, String)> {
        self.of.at_work(key)
    }
    fn tell(&self, key: Key, run: ResourceId, words: String) -> Result<()> {
        self.of.tell(key, run, words)
    }
    async fn look_here(&self, key: Key, mut look: Look) -> Result<Vec<w::hands::Shown>> {
        let mut shown = vec![];
        let pages = look
            .read
            .extract_if(.., |is| matches!(is, Is::Front | Is::Card(..)));
        for page in pages.collect::<Vec<_>>() {
            let card = match page {
                Is::Card(_, card) => card,
                _ => self.hands.front(key).await.ok_or(Error::Missing)?.0,
            };
            let (url, title) = self.hands.address(key, card).await?;
            let text = PAGES.iter().find(|(at, ..)| *at == url);
            shown.push(w::hands::Shown {
                others: true,
                all: 1,
                rows: vec![w::hands::Thing {
                    is: Some(Is::Card(key.workspace, card)),
                    title,
                    facts: "as it is open now".into(),
                    text: text.map(|t| t.2.into()).unwrap_or_default(),
                    url: Some(url),
                }],
                ..Default::default()
            });
        }
        shown.extend(self.hands.look(key, look).await?);
        Ok(shown)
    }
    async fn do_here(&self, key: Key, steps: Vec<Step>) -> Result<Vec<w::hands::Receipt>> {
        self.hands.clone().act(key, steps).await
    }
}

impl Day {
    async fn new(lead: &LeadModel, web: Arc<Web>) -> Self {
        // One that is kept: a private one has no history.
        let (dir, temp) = ProfileDirectory::throwaway().unwrap();
        drop(dir);
        let dir = ProfileDirectory::open(temp.path().to_owned()).unwrap();
        let person = Person::at(dir, temp, lead, web).await;
        let here = person.scope;
        let hands = person.profile.runs.hands.get().unwrap().clone();
        let product = &hands.product;
        let mut cards = vec![];
        for (url, title, _) in PAGES {
            cards.push(open(product, here, url, title).await);
        }
        let front = cards[5];
        let pretended = Arc::new(Mutex::new(Pretended {
            front: Some((
                front,
                here.workspace.unwrap(),
                PAGES[5].0.into(),
                PAGES[5].1.into(),
            )),
            settings: vec![
                ("look.dark", "Dark mode", "off | on, off".into()),
                ("block.on", "Block ads and trackers", "on | on, off".into()),
                (
                    "look.size",
                    "Text size",
                    "100% | 90%, 100%, 110%, 125%".into(),
                ),
                (
                    "search.engine",
                    "Search engine",
                    "DuckDuckGo | DuckDuckGo, Google, Bing".into(),
                ),
            ],
            shown: vec![],
        }));
        sits(&hands, here, pretended.clone());
        let day = Self {
            person,
            last: Default::default(),
            hands,
            pretended,
        };
        let key = day.key();
        // What lies in two other workspaces, and what was there before.
        let ids = |cards: &[CardId]| -> Vec<_> {
            cards.iter().map(|c| Is::Card(key.workspace, *c)).collect()
        };
        let taxes = [
            ("https://www.podatki.gov.pl/pit/", "PIT - podatki.gov.pl"),
            (
                "https://www.gov.pl/web/finanse/ulgi",
                "Ulgi i odliczenia - Ministerstwo Finansów",
            ),
        ];
        let packing = [
            (
                "https://www.lisbon.vip/transportation",
                "Getting around Lisbon by tram and metro",
            ),
            (
                "https://www.timeout.com/lisbon/restaurants/best-restaurants-in-lisbon",
                "The best restaurants in Lisbon",
            ),
        ];
        for (name, pages) in [("Podatki", taxes), ("Weekend", packing)] {
            let mut there = vec![];
            for (url, title) in pages {
                there.push(open(&day.hands.product, here, url, title).await);
            }
            day.does(Step {
                with: ids(&there),
                names: vec![String::new(); there.len()],
                named: Some(name.into()),
                ..Step::new(Do::Move)
            })
            .await;
        }
        let on = |days: i64| {
            let day = jiff::Zoned::now().date();
            Some(day.saturating_add(jiff::Span::new().days(days)).to_string())
        };
        for (text, due, time) in [
            ("Send the invoice to Novak", on(-2), None),
            ("Dentist", on(1), Some("14:00")),
            ("Buy a present for Maya", on(0), None),
            ("Renew the domain", on(-1), None),
            ("Read the thesis of Piotr", None, None),
        ] {
            day.does(Step {
                text: text.into(),
                day: due,
                time: time.map(Into::into),
                ..Step::new(Do::Task)
            })
            .await;
        }
        for text in [
            "# Talk with Maya\n\n- she likes the new flat\n- I send her the draft of my talk by Thursday\n- I lend her the tripod for the weekend\n- she knows somebody at the museum",
            "# Shopping list\n\n- bread\n- coffee",
            "# Old flat\n\nThe landlord is Mr Kowalski, the deposit was 2400 zł.",
            "# Headphones\n\nUnder €500, must fold, I wear glasses.",
        ] {
            day.does(Step {
                text: text.into(),
                ..Step::new(Do::Note)
            })
            .await;
        }
        for (url, title) in [
            (
                "https://www.nhs.uk/every-mind-matters/mental-health-issues/sleep/",
                "How to fall asleep faster and sleep better - NHS",
            ),
            ("https://news.ycombinator.com/", "Hacker News"),
            (
                "https://www.etsy.com/listing/1/silver-necklace",
                "Silver necklace, handmade - Etsy",
            ),
        ] {
            use zephium_core::ports::store::Store as _;
            day.hands
                .store
                .record_visit(key.profile, url.into(), title.into());
        }
        // What was done until here is not theirs to take back.
        day.hands.forget_undo();
        day
    }

    fn key(&self) -> Key {
        let scope = self.person.scope;
        Key {
            profile: scope.profile,
            space: scope.space,
            workspace: scope.workspace.unwrap(),
            run: ResourceId::generate(),
        }
    }

    async fn does(&self, step: Step) {
        let did = self
            .hands
            .clone()
            .act(self.key(), vec![step])
            .await
            .unwrap();
        assert!(did[0].done, "{did:?}");
    }

    /// Every shelf as it stands, to see what changed.
    async fn all(&self) -> Vec<String> {
        let look = Look {
            at: Shelf::ALL
                .into_iter()
                .filter(|s| !matches!(s, Shelf::Time | Shelf::Agents))
                .collect(),
            find: vec![],
            days: None,
            read: vec![],
        };
        let shown = self.hands.look(self.key(), look).await.unwrap();
        let mut all = vec![];
        for shelf in shown {
            for thing in shelf.rows {
                let of = shelf.shelf.unwrap();
                all.push(format!("{of:?}: {} | {}", thing.title, thing.facts));
            }
        }
        for thing in &self.pretended.lock().unwrap().shown {
            all.push(format!("In front: {thing}"));
        }
        all
    }

    /// What was said last goes along, unless it is still being answered.
    async fn says(&self, words: &str, out: PathBuf) -> (Value, Option<(CardId, Selection)>) {
        let began = Instant::now();
        let meter = Arc::new(Meter {
            lead: self.person.lead.clone(),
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
            page: self
                .person
                .lead
                .page
                .as_deref()
                .map(|p| Arc::new(through(p))),
            ..through(&self.person.lead)
        };
        let Asked(product, web, work) = &*self.person.host;
        let host = Desk {
            of: Asked(product.clone(), web.clone(), work.clone()),
            hands: self.hands.clone(),
        };
        let service = product.runs(Arc::new(host));
        let last = self.last.borrow().clone();
        let request = Request {
            spoken: false,
            does: false,
            picked: None,
            words: words.into(),
            typed: true,
            selected: last.iter().map(|(_, said)| said.clone()).collect(),
            beside: false,
            workspace: false,
            workflows: vec![],
            before: vec![],
            aside: true,
            after: last.map(|(talk, _)| talk),
        };
        let before = self.all().await;
        let mut run = service.start(self.person.scope, request).await.unwrap();
        let mut row = RunView::new(run.key(), words.into());
        row.live = true;
        let key = run.key();
        work.begins(key, words, run.control());
        let mut story = vec![];
        let mut asked = vec![];
        let mut first = None;
        let ended = loop {
            if let Some(q) = row.permission.take() {
                asked.push(q.preview.clone());
                run.control().decide(q.id, true).unwrap();
            } else if run.waits() {
                asked.push(
                    row.asks
                        .as_ref()
                        .map(|a| a.question.clone())
                        .unwrap_or_default(),
                );
                break "waits for an answer".to_owned();
            } else if run.status_now().closed() || run.status_now() == TaskState::Waiting {
                break format!("{:?}", run.status_now());
            }
            let events = tokio::time::timeout(Duration::from_secs(180), run.advance(&lead)).await;
            let events = match events {
                Ok(Ok(events)) => events,
                Ok(Err(e)) => break format!("{e:?}"),
                Err(_) => break "Too slow".into(),
            };
            for event in events {
                let ms = began.elapsed().as_millis();
                match &event {
                    Event::Finding(_, url, _, says) => story.push(format!("{ms} {url}: {says}")),
                    Event::Heard(words) => story.push(format!("{ms} hears: {words}")),
                    Event::Text(words) if row.streaming.is_empty() && !words.is_empty() => {
                        story.push(format!("{ms} writes"))
                    }
                    _ => {}
                }
                row.fold(Update::Agent(event));
            }
            if run.status_now().closed() {
                work.ended(key);
            }
            if !row.did.is_empty() || row.answer.is_some() {
                first.get_or_insert(began.elapsed().as_millis() as u64);
            }
        };
        work.ended(key);
        let done = began.elapsed().as_millis() as u64;
        if let Some(id) = row.answer.or(run.answer_card().map(|(id, _)| id)) {
            let doc = service.document(self.person.scope, id).await.unwrap();
            keep(&out, words, "", None, &doc);
            let write = |name: &str, is: Vec<u8>| std::fs::write(out.join(name), is).unwrap();
            write("did.json", serde_json::to_vec(&row.did).unwrap());
            let read: Vec<_> = row.findings.keys().collect();
            write("read.json", serde_json::to_vec(&read).unwrap());
            row.document = (!doc.answer.blocks().is_empty()).then(|| Arc::new(doc));
        }
        let mut last = None;
        if let Some((said, _)) = run.answer_card() {
            let there = product.snapshot(self.person.scope).await.unwrap().canvas;
            let cards = there.unwrap().cards;
            let kind = zephium_core::product::CardKind::AgentSession(run.key().run);
            let talk = cards.iter().find(|c| c.kind == kind).unwrap().id;
            let said = cards.iter().find(|c| c.id == said).unwrap();
            let said = Selection {
                card: said.id,
                changed: said.changed,
                quote: None,
            };
            last = Some((talk, said));
        }
        let after = self.all().await;
        let gone: Vec<_> = before.iter().filter(|r| !after.contains(r)).collect();
        let new: Vec<_> = after.iter().filter(|r| !before.contains(r)).collect();
        let did = row.did.iter().map(|r| {
            let things: Vec<_> = r.things.iter().map(|t| t.title.as_str()).collect();
            format!(
                "{} {} [{}]",
                if r.done { "+" } else { "-" },
                r.says,
                things.join("; ")
            )
        });
        let calls = meter.calls.lock().unwrap().clone();
        let sources = row.document.as_ref().map(|doc| {
            let named = doc
                .sources
                .iter()
                .map(|s| s.page.as_ref().map(|(url, _)| url));
            named.collect::<Vec<_>>()
        });
        let told = json!({
            "said": words, "ended": ended, "first": first, "done": done,
            "asked": asked, "did": did.collect::<Vec<_>>(),
            "answer": stands(&row).iter().map(|(at, is)| format!("{at}: {is}")).collect::<Vec<_>>(),
            "gone": gone, "new": new,
            "story": story, "sources": sources,
            "cost": meter.cost.load(Ordering::Relaxed), "calls": calls,
        });
        (told, last)
    }
}

#[test]
#[ignore = "asks the live model of a local service"]
fn what_one_says_all_day() {
    at_home();
    let folder = |name: &str| {
        let folder = PathBuf::from(std::env::var(name).unwrap());
        std::fs::create_dir_all(&folder).unwrap();
        folder
    };
    let (out, kept) = (folder("ASKED_OUT"), folder("ASKED_WEB"));
    let cases = std::env::var("ASKED_CASES").unwrap_or_default();
    let cases: Vec<usize> = cases.split(',').filter_map(|n| n.parse().ok()).collect();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let web = Arc::new(Web::new(
            kept,
            #[cfg(target_os = "macos")]
            None,
        ));
        let lead = live().await;
        let next = AtomicUsize::new(0);
        let worker = || async {
            loop {
                let index = next.fetch_add(1, Ordering::SeqCst);
                let Some(words) = DAY.get(index) else { break };
                if !cases.is_empty() && !cases.contains(&(index + 1)) {
                    continue;
                }
                let day = Day::new(&lead, web.clone()).await;
                let mut said = words.split(" / ").enumerate().peekable();
                while let Some((n, words)) = said.next() {
                    let to = |n: usize| out.join(format!("{:02}-{n}", index + 1));
                    let at = said.next_if(|(_, words)| words.starts_with("+ "));
                    // One that is done by then is what they go on from.
                    let first = async {
                        let told = day.says(words, to(n)).await;
                        day.last.replace(told.1.clone());
                        told
                    };
                    let meanwhile = async {
                        tokio::time::sleep(Duration::from_secs(2)).await;
                        match at {
                            Some((n, words)) => Some((n, day.says(&words[2..], to(n)).await)),
                            None => None,
                        }
                    };
                    let (first, second) = tokio::join!(first, meanwhile);
                    for (n, (told, last)) in [Some((n, first)), second].into_iter().flatten() {
                        let file = to(n).with_extension("json");
                        std::fs::write(file, serde_json::to_vec_pretty(&told).unwrap()).unwrap();
                        day.last.replace(last);
                    }
                }
                day.person.leaves().await;
            }
        };
        tokio::join!(worker(), worker(), worker());
    });
    eprintln!("Spent {} millionths", SPENT.load(Ordering::Relaxed));
}
