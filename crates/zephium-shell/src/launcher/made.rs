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
        "https://en.wikipedia.org/wiki/Whiplash_(2014_film)",
        "Whiplash (2014 film)",
        "film",
        "Films",
    ),
    (
        "https://doc.rust-lang.org/book/ch04-01.html",
        "What Is Ownership? - The Rust Programming Language",
        "docs",
        "Learning",
    ),
    (
        "https://www.lonelyplanet.com/lisbon-in-four-days",
        "Lisbon in four days",
        "lisbon",
        "Trip to Lisbon",
    ),
    (
        "https://www.zalando.com/walking-boots-low",
        "Walking boots, low",
        "chair",
        "Trip to Lisbon",
    ),
];

const HISTORY: [(&str, &str); 26] = [
    ("https://github.com/", "GitHub"),
    ("https://github.com/rust-lang/rust", "rust-lang/rust"),
    ("https://www.figma.com/files", "Figma"),
    ("https://linear.app/", "Linear"),
    ("https://www.youtube.com/", "YouTube"),
    ("https://mail.google.com/mail/", "Inbox"),
    ("https://calendar.google.com/", "Google Calendar"),
    (
        "https://www.themoviedb.org/movie/244786",
        "Whiplash: cast and crew",
    ),
    (
        "https://www.rottentomatoes.com/m/whiplash_2014",
        "Whiplash, reviews",
    ),
    (
        "https://www.notion.so/lisbon-budget",
        "Lisbon, what it costs",
    ),
    ("https://www.booking.com/lisbon", "Hotels in Lisbon"),
    (
        "https://doc.rust-lang.org/std/pin/",
        "std::pin, pinned pointers",
    ),
    ("https://news.ycombinator.com/", "Hacker News"),
    (
        "https://stackoverflow.com/questions/54383",
        "What does Pin really do",
    ),
    ("https://caldigit.com/ts5", "CalDigit TS5 Plus dock"),
    ("https://calnewport.com/blog", "Cal Newport, blog"),
    ("https://www.calm.com/sleep", "Calm, sleep stories"),
    ("https://cal.com/maya/30min", "30 minutes with Maya"),
    (
        "https://www.imdb.com/title/tt2582802",
        "Whiplash, full cast",
    ),
    (
        "https://open.spotify.com/album/whiplash",
        "Whiplash, the soundtrack",
    ),
    (
        "https://www.youtube.com/watch?v=caravan",
        "Caravan, the last nine minutes of Whiplash",
    ),
    (
        "https://www.nytimes.com/whiplash-review",
        "Drums, Blood and Whiplash",
    ),
    (
        "https://code.visualstudio.com/docs",
        "Visual Studio Code, documentation",
    ),
    ("https://www.codewars.com/kata", "Codewars"),
    ("https://adventofcode.com/2026", "Advent of Code 2026"),
    ("https://www.codecademy.com/rust", "Learn Rust, Codecademy"),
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
            Thing::new(What::Note(id()), "Lisbon, what to pack", 10.)
                .detail("Adapter, the small bag, rain jacket"),
            Thing::new(What::Note(id()), "Questions for Maya", 10.),
            Thing::new(What::Task(id()), "Send Maya the contract", 14.),
            Thing::new(What::Task(id()), "Book the flight to Lisbon", 14.),
        ];
        for (id, name) in &rooms {
            named.push(Thing::new(What::Workspace(*id), name.clone(), 20.));
        }
        let mut habits = Habits::default();
        if !bare {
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
            for page in ["github.com", "figma.com/files"] {
                for _ in 0..9 {
                    habits.learn("", &format!("page:{page}"), now);
                }
            }
        }
        let engine = SearchEngine::DuckDuckGo;
        let shortcuts = ShortcutRegistry::default();
        Self {
            mind: Arc::new(Mind {
                pages: Arc::new(if bare {
                    Memory::default()
                } else {
                    Memory::new(rows, [])
                }),
                named: Arc::new(if bare { Named::default() } else { Named(named) }),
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
            "lisbon", "budget", "whisper", "calendar", "review", "rust", "album", "recipe",
            "whale", "night", "train", "photo", "market", "guide", "history", "calcium",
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
            asks: "Send this message to Hotel Mundial?".into(),
            means: "booking.com · “Two nights from 14 March, a quiet room if you have one.”".into(),
            about: "Trip to Lisbon".into(),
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
            task("Book the flight to Lisbon", ""),
            task("Call the bank about the card", "16:30"),
            task("Water the plants", ""),
        ]
    }
    fn exchanged(&self, _: &str, cx: &mut App) -> Option<Task<Option<Quick>>> {
        let quick = Quick {
            from: Some(("US dollars".into(), "1,200".into())),
            label: "Euros, 27 December".into(),
            value: "1,021.45".into(),
            copy: "1021.45".into(),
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
    let history = History::in_memory();
    history.turn_on();
    let now = jiff::Timestamp::now().as_millisecond();
    for (n, text) in texts.iter().enumerate() {
        let new = New {
            content: Content::Text((*text).to_owned()),
            dress: Vec::new(),
            small: None,
            app: Some((made_app("Notes"), "Notes".to_owned())),
            page: None,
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
    use zephium_host::clipboard::{Content, History, New};
    let history = History::in_memory();
    if on {
        history.turn_on();
        let picture = std::fs::read(desk.join("lisbon.png")).ok();
        let words = |words: &str| Some(Content::Text(words.to_owned()));
        let boots = (
            "https://www.zalando.com/walking-boots-low",
            "Walking boots, low",
        );
        let rust = (PAGES[1].0, PAGES[1].1);
        let none = ("", "");
        let minute = 60_000;
        let day = 24 * 60 * minute;
        let all = [
            (9 * day, words("Rua do Ouro 12, 1100-063 Lisboa"), "Maps", none),
            (4 * day, words("+351 21 884 2000"), "Mail", none),
            (
                2 * day,
                Some(Content::Files(vec![
                    "/Users/maya/Documents/Lisbon/Lisbon tickets.pdf".into(),
                    "/Users/maya/Documents/Lisbon/Lisbon budget.numbers".into(),
                    "/Users/maya/Documents/Lisbon/Alfama at night.jpg".into(),
                    "/Users/maya/Documents/Lisbon/Map.pdf".into(),
                ])),
                "Finder",
                none,
            ),
            (day, words(PAGES[2].0), "Messages", none),
            (
                200 * minute,
                words("Item\tShop\tPrice\nWalking boots\tZalando\t139.95\nRain jacket\tArket\t119.00\nAdapter\tFnac\t12.99"),
                "Numbers",
                none,
            ),
            (95 * minute, words("#E4572E"), "Preview", none),
            (
                48 * minute,
                words("fn main() {\n    let s1 = String::from(\"hello\");\n    let s2 = s1;\n\n    println!(\"{s2}, world!\");\n}"),
                "Zephium",
                rust,
            ),
            (31 * minute, picture.map(Content::Picture), "Preview", none),
            (
                6 * minute,
                words("Ownership is a set of rules that govern how a Rust program manages memory. All programs have to manage the way they use a computer’s memory while running. Some languages have garbage collection that regularly looks for no-longer-used memory as the program runs; in other languages, the programmer must explicitly allocate and free the memory."),
                "Zephium",
                rust,
            ),
            (3 * minute, words("Vx7$kq!2Lm-made-up"), "Terminal", none),
            (minute, words("Leather upper, size 38 to 46, 139,95 €"), "Zephium", boots),
        ];
        let now = jiff::Timestamp::now().as_millisecond();
        for (ago, content, app, page) in all {
            let Some(content) = content else { continue };
            let small = match &content {
                Content::Picture(bytes) => zephium_system::clipboard::small(bytes, 480),
                _ => None,
            };
            let dress = match &content {
                Content::Text(text) if text.len() > 200 => {
                    vec![("public.html".to_owned(), text.clone().into_bytes())]
                }
                _ => Vec::new(),
            };
            let new = New {
                content,
                dress,
                small,
                app: Some((made_app(app), app.to_owned())),
                page: (!page.0.is_empty()).then(|| (page.0.to_owned(), page.1.to_owned())),
            };
            let id = history.keep_at(new, now - ago);
            if ago == 9 * day {
                history.pin(id.unwrap_or_default(), true);
            }
        }
    }
    let board = zephium_system::Clipboard::made_up();
    let clips = Clips::new(board, history, Hands::none(), |_| Front::default(), cx);
    clips.share(cx);
    if on {
        clips
            .copy("Leather upper, size 38 to 46, 139,95 €".into(), cx)
            .detach();
    }
    clips
}

fn made_files(words: &str) -> Vec<zephium_system::File> {
    let home = "/Users/maya";
    let files = [
        ("Documents/Lisbon/Lisbon tickets.pdf", false, 1),
        ("Documents/Lisbon/Lisbon budget.numbers", false, 4),
        ("Documents/Lisbon", true, 4),
        ("Pictures/Lisbon 2024/Alfama at night.jpg", false, 300),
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
