//! A made-up person's things, for pictures and measurements. Nothing of the
//! one who works on this computer is read: apps are those that come with the
//! system, everything else is written here.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, RenderImage, Task};
use zephium_core::product::{
    CardId, FieldEntry, FieldTarget, ProfileId, ResourceId, SpaceId, WorkspaceId,
};
use zephium_core::search::{SearchEngine, ShortcutRegistry};
use zephium_find::words::Reader;
use zephium_find::{habits::Moment, Found, Habits, Memory, Named, Sources, Thing, What};
use zephium_host::memory::Mind;
use zephium_search::Quick;
use zephium_system::Apps;
use zephium_ui::parts::{ButtonKind, Lead};

use crate::clips::{Clips, Front, Hands};
use crate::launcher::commands::{Change, Here, Round};
use crate::launcher::{Around, Computer, Deed, Question};
use crate::media;

const PAGES: [(&str, &str, &str, &str); 4] = [
    (
        "https://screenlight.example/films/the-last-chorus",
        "The Last Chorus (film)",
        "film",
        "Films",
    ),
    (
        "https://handbook.example/ownership",
        "What is ownership? - The language handbook",
        "docs",
        "Learning",
    ),
    (
        "https://farpost.example/four-days-on-the-coast",
        "Four days on the coast",
        "coast",
        "Trip to the coast",
    ),
    (
        "https://northfield.example/walking-boots-low",
        "Walking boots, low",
        "boots",
        "Trip to the coast",
    ),
];

const HISTORY: [(&str, &str); 26] = [
    ("https://patchwork.example/", "Patchwork"),
    (
        "https://patchwork.example/maya/reviews",
        "Code reviews waiting for you",
    ),
    ("https://sketchroom.example/files", "Sketchroom"),
    ("https://postroom.example/inbox", "Inbox"),
    ("https://daybook.example/", "Daybook Calendar"),
    (
        "https://cinedex.example/films/the-last-chorus",
        "The Last Chorus: cast and crew",
    ),
    (
        "https://twothumbs.example/the-last-chorus",
        "The Last Chorus, reviews",
    ),
    (
        "https://tallysheet.example/coast-budget",
        "The coast, what it costs",
    ),
    (
        "https://roomfinder.example/coast",
        "Places to stay on the coast",
    ),
    (
        "https://handbook.example/std/pin",
        "std::pin, pinned pointers",
    ),
    (
        "https://ferrytimes.example/coast",
        "Coast ferry, times and fares",
    ),
    (
        "https://askaround.example/questions/54383",
        "What does Pin really do",
    ),
    (
        "https://calder.example/docks/ten",
        "Calder dock, ten ports in one",
    ),
    ("https://callumreed.example/blog", "Callum Reed, blog"),
    (
        "https://calmnights.example/sleep",
        "Calm nights, sleep stories",
    ),
    (
        "https://meetslot.example/maya/30min",
        "Call with Maya, 30 minutes",
    ),
    (
        "https://cinedex.example/films/the-last-chorus/cast",
        "The Last Chorus, full cast",
    ),
    (
        "https://needle.example/albums/the-last-chorus",
        "The Last Chorus, the soundtrack",
    ),
    (
        "https://reelbox.example/watch?v=encore",
        "Encore, the last nine minutes of The Last Chorus",
    ),
    (
        "https://eveningledger.example/reviews/the-last-chorus",
        "Brass, Sweat and The Last Chorus",
    ),
    (
        "https://sheetmusic.example/the-last-chorus",
        "The Last Chorus, the piano score",
    ),
    (
        "https://quillpad.example/docs",
        "Quillpad code editor, documentation",
    ),
    ("https://codekata.example/", "Codekata"),
    (
        "https://winterpuzzles.example/2026",
        "Code Puzzles of Winter 2026",
    ),
    ("https://codeschool.example/tern", "Learn Tern, Codeschool"),
    (
        "https://skyline-weather.example/coast",
        "Weather on the coast this week",
    ),
];

pub struct Made {
    mind: Arc<Mind>,
    here: RefCell<Here>,
    reader: Rc<Reader>,
    rooms: Vec<(WorkspaceId, String)>,
    pictures: Vec<(CardId, Arc<RenderImage>)>,
    waits: bool,
    /// What was asked of it.
    pub acts: Rc<RefCell<Vec<Deed>>>,
}

impl Made {
    pub fn new(desk: &std::path::Path, waits: bool, bare: bool) -> Self {
        let space = SpaceId::generate();
        let mut rooms: Vec<(WorkspaceId, String)> = Vec::new();
        let (mut rows, mut pictures) = (Vec::new(), Vec::new());
        for (url, title, picture, room) in PAGES {
            let id = match rooms.iter().find(|r| r.1 == room) {
                Some((id, _)) => *id,
                None => {
                    let id = WorkspaceId::generate();
                    rooms.push((id, room.to_owned()));
                    id
                }
            };
            let card = CardId::generate();
            rows.push(FieldEntry {
                title: title.into(),
                address: url.into(),
                target: FieldTarget::Card(space, id, card),
            });
            if let Some(picture) = std::fs::read(desk.join(format!("{picture}.png")))
                .ok()
                .and_then(|bytes| media::decode(&bytes, 800))
            {
                pictures.push((card, Arc::new(picture)));
            }
        }
        for (i, (url, title)) in HISTORY.iter().enumerate() {
            for _ in 0..(1 + (i * 7) % 4 + usize::from(i < 7) * 9) {
                rows.push(FieldEntry {
                    title: (*title).into(),
                    address: (*url).into(),
                    target: FieldTarget::History,
                });
            }
        }
        let id = ResourceId::generate;
        let mut named = vec![
            Thing::new(What::Note(id()), "The coast, what to pack", 10.)
                .detail("Adapter, the small bag, rain jacket"),
            Thing::new(What::Note(id()), "Questions for Maya", 10.),
            Thing::new(What::Task(id()), "Send Maya the contract", 14.),
            Thing::new(What::Task(id()), "Book the train to the coast", 14.),
        ];
        let coast = rooms.iter().find(|room| room.1 == "Trip to the coast");
        let coast = coast.map(|room| room.0);
        for thing in &mut named {
            if thing.name.contains("the train") {
                thing.room = coast;
            }
        }
        let inside = [
            "What to pack",
            "The harbour at night",
            "Rooms near the harbour",
        ]
        .into_iter()
        .zip(coast.into_iter().cycle())
        .map(|(name, room)| {
            let what = What::Card(room, CardId::generate());
            Thing::new(what, name, 12.).within(coast)
        })
        .collect();
        for (id, name) in &rooms {
            named.push(Thing::new(What::Workspace(*id), name.clone(), 20.));
        }
        let mut habits = Habits::default();
        if !bare {
            for (words, value) in [
                ("18 * 24", "432"),
                ("1200 / 7", "171.43"),
                ("139.95 + 119 + 12.99", "271.94"),
                ("250 gbp in usd", ""),
                ("90 chf in pln", ""),
                ("20 usd in eur", ""),
            ] {
                habits.worked_out(words, value);
            }
            let now = Moment::now();
            for (n, app) in ["Mail", "Calendar", "Notes", "Music", "Messages"]
                .iter()
                .enumerate()
            {
                let key = made_app(app);
                for _ in 0..(12 - n) {
                    habits.learn("", &format!("app:{key}"), now);
                }
            }
            for page in ["patchwork.example", "sketchroom.example/files"] {
                for _ in 0..9 {
                    habits.learn("", &format!("page:{page}"), now);
                }
            }
        }
        let engine = SearchEngine::default();
        let shortcuts = ShortcutRegistry::default();
        Self {
            mind: Arc::new(Mind {
                pages: Arc::new(if bare {
                    Memory::default()
                } else {
                    Memory::new(rows, [])
                }),
                named: Arc::new(if bare { Named::default() } else { Named(named) }),
                inside: Arc::new(if bare {
                    Named::default()
                } else {
                    Named(inside)
                }),
                habits: Arc::new(habits),
                now: Arc::default(),
            }),
            here: RefCell::new(Here {
                settings: Arc::default(),
                blocking: true,
                paused: Arc::new([]),
                space: None,
                page: (!bare).then(|| PAGES[2].0.to_owned()),
                note: None,
                focus: None,
            }),
            reader: Rc::new(Reader::new(
                ProfileId::generate(),
                shortcuts,
                engine,
                String::new(),
            )),
            rooms,
            pictures: if bare { Vec::new() } else { pictures },
            waits,
            acts: Rc::default(),
        }
    }
}

impl Made {
    /// The same person after years, with this many pages behind them.
    #[allow(dead_code)]
    pub fn with(mut self, pages: usize) -> Self {
        let words = [
            "coast", "budget", "chorus", "calendar", "review", "tern", "album", "recipe",
            "harbour", "night", "train", "photo", "market", "guide", "history", "calcium",
        ];
        let rows = (0..pages).map(|i| {
            let word = |n: usize| words[(i / n + i * n) % words.len()];
            FieldEntry {
                title: format!("{} {} for {} {}", word(1), word(3), word(7), i % 977),
                address: format!("https://{}{}.example/{}/{i}", word(5), i % 211, word(2)),
                target: FieldTarget::History,
            }
        });
        // Two thousand notes, and as many names as a long list of apps has.
        let notes = (0..if pages == 0 { 0 } else { 2435 }).map(|i| {
            let word = |n: usize| words[(i / n + i * n) % words.len()];
            let name = format!("{} {}, {i}", word(1), word(3));
            Thing::new(What::Note(ResourceId::generate()), name, 10.)
        });
        let named = self.mind.named.0.iter().cloned().chain(notes);
        let mind = Mind {
            pages: Arc::new(Memory::new(rows, [])),
            named: Arc::new(Named(named.collect())),
            inside: self.mind.inside.clone(),
            habits: self.mind.habits.clone(),
            now: Arc::default(),
        };
        self.mind = Arc::new(mind);
        self
    }
}

/// How the system names an app that comes with it.
fn made_app(name: &str) -> String {
    static APPS: std::sync::OnceLock<Vec<zephium_system::App>> = std::sync::OnceLock::new();
    let apps = APPS.get_or_init(|| {
        let mut apps = Apps::within(vec!["/System/Applications".into()]);
        apps.refresh();
        apps.all().to_vec()
    });
    let app = apps.iter().find(|a| a.name == name);
    app.map_or_else(String::new, |a| a.id.clone())
}

impl Around for Made {
    fn mind(&self) -> Arc<Mind> {
        self.mind.clone()
    }
    fn refresh(&self, _: &App) {}
    fn reader(&self) -> Option<Rc<Reader>> {
        Some(self.reader.clone())
    }
    fn room(&self, id: WorkspaceId) -> Option<String> {
        self.rooms.iter().find(|r| r.0 == id).map(|r| r.1.clone())
    }
    fn here(&self, _: &App) -> Here {
        self.here.borrow().clone()
    }
    fn change(&self, change: Change, _: &mut App) -> Option<Task<bool>> {
        use zephium_host::sites::SiteAsk;
        let mut here = self.here.borrow_mut();
        match change {
            Change::Set(set) => {
                let mut settings = (*here.settings).clone();
                settings.values.extend(set);
                here.settings = Arc::new(settings);
            }
            Change::Site(SiteAsk::Blocking(on)) => here.blocking = on,
            Change::Site(SiteAsk::Pause(site)) => here.paused = Arc::new([site]),
            Change::Site(SiteAsk::Resume(_)) => here.paused = Arc::new([]),
            Change::Focus(round) => {
                here.focus = match (round, here.focus) {
                    (Round::Start, _) => Some((25, false)),
                    (Round::Rest, Some((left, rests))) => Some((left, !rests)),
                    _ => None,
                }
            }
            _ => {}
        }
        Some(Task::ready(true))
    }
    fn give(&self, _: String, _: String, _: String) {}
    fn worked_out(&self, _: String, _: String) {}
    fn find_picture(&self, _: &str, _: &mut App) -> Task<bool> {
        Task::ready(false)
    }
    fn picture(&self, page: &Found, _: &App) -> Option<Arc<RenderImage>> {
        let What::Card(_, card) = page.what else {
            return None;
        };
        let kept = self.pictures.iter().find(|p| p.0 == card)?;
        Some(kept.1.clone())
    }
    fn places(&self, _: &App) -> Vec<Found> {
        let sources = Sources {
            memory: Some(&self.mind.pages),
            named: &[],
            habits: None,
            now: Moment::now(),
            here: None,
            front: None,
            room: &|id| self.room(id),
        };
        let page = |(url, ..): &(&str, &str, &str, &str)| sources.place(url);
        PAGES.iter().filter_map(page).collect()
    }
    fn site_icon(&self, _: &str, _: &App) -> Option<Arc<RenderImage>> {
        None
    }
    fn find_site_icon(&self, _: &str, _: &mut App) -> Task<bool> {
        Task::ready(false)
    }
    fn waits(&self, _: &App) -> Vec<Question> {
        let question = Question {
            key: "stop-1".into(),
            lead: Lead::Sign(zephium_ui::sign::Sign::Agent),
            asks: "Send this message to the guest house?".into(),
            means: "farpost.example · “Two nights from 14 March, a quiet room if you have one.”"
                .into(),
            about: "Trip to the coast".into(),
            answers: vec![
                ("Stop".into(), ButtonKind::Bare),
                ("I’ll do it".into(), ButtonKind::Usual),
                ("Send it".into(), ButtonKind::Usual),
            ],
        };
        if self.waits {
            vec![question]
        } else {
            vec![]
        }
    }
    fn due(&self, _: &App) -> Vec<Found> {
        if self.mind.named.0.is_empty() {
            return Vec::new();
        }
        let task = |name: &str, hour: &str| {
            let task = What::Task(ResourceId::generate());
            Found::from(&Thing::new(task, name, 0.).detail(hour))
        };
        vec![
            task("Send Maya the contract", "11:00"),
            task("Book the train to the coast", ""),
            task("Call the bank about the card", "16:30"),
            task("Water the plants", ""),
        ]
    }
    fn exchanged(&self, words: &str, cx: &mut App) -> Option<Task<Option<Quick>>> {
        let (amount, from, to) = zephium_search::money(words)?;
        let rate = |code: &str| match code {
            "EUR" => 1.,
            "USD" => 1.17,
            "GBP" => 0.87,
            "CHF" => 0.93,
            _ => 4.2,
        };
        let number: f64 = amount.parse().ok()?;
        let came = number / rate(&from) * rate(&to);
        let quick = Quick {
            from: Some(("From".into(), format!("{amount} {from}"))),
            label: "Rate on 27 Dec 2026".into(),
            value: match (came as u64 / 1000, came % 1000.) {
                (0, _) => format!("{came:.2} {to}"),
                (many, rest) => format!("{many},{rest:06.2} {to}"),
            },
            copy: format!("{came:.2}"),
        };
        let wait = cx
            .background_executor()
            .timer(std::time::Duration::from_millis(40));
        Some(cx.spawn(async move |_| {
            wait.await;
            Some(quick)
        }))
    }
    fn phrases(&self, words: &str, _: &mut App) -> Option<Task<Vec<String>>> {
        let more = ["in january", "with a dog", "by train", "how long", "map"];
        let phrases = more.iter().map(|m| format!("{words} {m}")).collect();
        Some(Task::ready(phrases))
    }
    fn learn(&self, _: &str, _: String) {}
    fn act(&self, deed: Deed, _: &mut App) -> Option<Task<bool>> {
        self.acts.borrow_mut().push(deed.clone());
        matches!(deed, Deed::Note(_) | Deed::With(..) | Deed::Answer(..)).then(|| Task::ready(true))
    }
}

/// These texts and nothing else, the first one copied last.
#[cfg(test)]
pub fn texts(texts: &[&str], cx: &mut App) {
    use zephium_host::clipboard::{Content, History, New};
    let history = History::passing();
    history.turn_on();
    let now = jiff::Timestamp::now().as_millisecond();
    for (n, text) in texts.iter().enumerate() {
        let new = New {
            app: Some((made_app("Notes"), "Notes".to_owned())),
            ..New::of(Content::Text((*text).to_owned()))
        };
        history.keep_at(new, now - (n as i64 + 1) * 60_000);
    }
    let board = zephium_system::Clipboard::made_up();
    Clips::new(board, history, Hands::none(), |_| Front::default(), cx).share(cx);
}

/// What somebody copied who isn't there. It lies on a clipboard of its own and
/// is held in memory; the one of this computer isn't touched.
#[allow(dead_code)]
pub fn clips(desk: &std::path::Path, on: bool, cx: &mut App) -> Rc<Clips> {
    use zephium_host::clipboard::{Content, History, New, ALWAYS};
    use zephium_host::spot::Spot;
    const LEATHER: &str = "Leather upper, size 38 to 46";
    const PARAGRAPH: &str = "Every value in a program has exactly one owner. When the owner goes out of scope, the value is dropped and its memory is given back, with nothing to call and no collector to wait for. Handing the value to another name moves it, and the old name can no longer be used. To let other code look without taking it, you lend a reference.";
    let history = History::passing();
    if on {
        history.turn_on();
        history.keep_for(ALWAYS);
        let words = |words: &str| New::of(Content::Text(words.to_owned()));
        let picture = |name: &str| {
            let bytes = std::fs::read(desk.join(name)).ok()?;
            let small = zephium_system::look(&bytes, 960, false).map(|l| (l.small, l.sides));
            Some(New {
                small,
                ..New::of(Content::Picture(bytes.into()))
            })
        };
        let from = |new: New, app: &str| New {
            app: Some((made_app(app), app.to_owned())),
            ..new
        };
        let on_page = |new: New, app: &str, page: usize| New {
            page: Some((PAGES[page].0.to_owned(), PAGES[page].1.to_owned())),
            ..from(new, app)
        };
        let spot = |before: &str, text: &str, after: &str| {
            Some(Spot {
                before: before.to_owned(),
                text: text.to_owned(),
                after: after.to_owned(),
            })
        };
        let minute = 60_000;
        let day = 24 * 60 * minute;
        let files = [
            "Coast tickets.pdf",
            "Coast budget.numbers",
            "The harbour at night.jpg",
            "Map.pdf",
        ]
        .map(|name| format!("/Users/maya/Documents/Coast/{name}"));
        let all = [
            (9 * day, Some(from(words("Harbour Row 12, second bell"), "Maps"))),
            (4 * day, Some(from(words("+00 21 884 2000"), "Mail"))),
            (
                2 * day + 90 * minute,
                Some(New {
                    far: true,
                    ..words("Meet at the harbour gate, ten past nine")
                }),
            ),
            (
                2 * day,
                Some(from(New::of(Content::Files(files.into())), "Finder")),
            ),
            (day, Some(from(words(PAGES[2].0), "Messages"))),
            (
                200 * minute,
                Some(from(
                    words("Item\tShop\tPrice\nWalking boots\tNorthfield\t139.95\nRain jacket\tThread & Tide\t119.00\nAdapter\tLamplight Supply\t12.99"),
                    "Notes",
                )),
            ),
            (95 * minute, Some(from(words("#E4572E"), "Preview"))),
            (
                48 * minute,
                Some(on_page(
                    words("fn main() {\n    let s1 = String::from(\"hello\");\n    let s2 = s1;\n\n    println!(\"{s2}, world!\");\n}"),
                    "Zephium",
                    1,
                )),
            ),
            (
                31 * minute,
                picture("boots-photo.png").map(|new| on_page(new, "Preview", 3)),
            ),
            (
                14 * minute,
                picture("shot.png").map(|new| New { shot: true, ..new }),
            ),
            (
                6 * minute,
                Some(New {
                    spot: spot(
                        "What the handbook says first: ",
                        PARAGRAPH,
                        " The next chapter shows it.",
                    ),
                    ..on_page(words(PARAGRAPH), "Zephium", 1)
                }),
            ),
            (
                3 * minute,
                Some(from(words("Vx7$kq!2Lm-made-up"), "Terminal")),
            ),
            (
                minute,
                Some(New {
                    spot: spot(
                        "Low walking boots with a stitched sole. ",
                        LEATHER,
                        ". Resoled for free in the first two years.",
                    ),
                    ..on_page(words(LEATHER), "Zephium", 3)
                }),
            ),
        ];
        let now = jiff::Timestamp::now().as_millisecond();
        for (ago, new) in all {
            let Some(mut new) = new else { continue };
            if let Content::Text(text) = &new.content
                && text.len() > 200
            {
                new.dress = vec![("public.html".to_owned(), text.clone().into_bytes())];
            }
            let shot = new.shot;
            let id = history.keep_at(new, now - ago).unwrap_or_default();
            if shot {
                history.has_words(
                    id,
                    "Walking boots, low\nLeather upper\nAdd to basket".into(),
                );
            }
            if ago == 9 * day {
                history.pin(id, true);
            }
        }
    }
    let board = zephium_system::Clipboard::made_up();
    let clips = Clips::new(board, history, Hands::none(), |_| Front::default(), cx);
    clips.share(cx);
    if on {
        clips.copy(LEATHER.into(), cx).detach();
    }
    clips
}

fn made_files(words: &str) -> Vec<zephium_system::File> {
    let home = "/Users/maya";
    let files = [
        ("Documents/Coast/Coast tickets.pdf", false, 1),
        ("Documents/Coast/Coast budget.numbers", false, 4),
        ("Documents/Coast", true, 4),
        ("Documents/Coast/The harbour at night.jpg", false, 300),
        ("Documents/Work/Contract Maya, signed.pdf", false, 9),
        ("Developer/pin-notes.md", false, 20),
        (
            "Downloads/Annual report of the committee for the protection of historic tramways and funiculars, second revised edition with appendices.pdf",
            false,
            40,
        ),
    ];
    let words: Vec<_> = words.split_whitespace().map(str::to_lowercase).collect();
    let fits = |path: &str| {
        let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
        words.iter().all(|w| name.contains(w.as_str()))
    };
    files
        .iter()
        .filter(|f| fits(f.0))
        .map(|(path, folder, used)| zephium_system::File {
            path: format!("{home}/{path}"),
            name: path.rsplit('/').next().unwrap_or(path).to_owned(),
            folder: *folder,
            used: Some(*used),
        })
        .collect()
}

/// A computer with only what every computer of this kind has.
pub fn computer() -> Computer {
    Computer::new(
        Apps::within(vec!["/System/Applications".into()]),
        || vec![made_app("Preview"), made_app("Mail"), made_app("Music")],
        Arc::new(made_files),
    )
}
