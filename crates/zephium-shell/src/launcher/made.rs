//! A made-up person's things, for pictures and measurements. Nothing of the
//! one who works on this computer is read. Apps are system apps on the Mac
//! and empty program files in a temporary folder on Windows.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use futures_util::future::{BoxFuture, FutureExt as _};
use gpui::{App, RenderImage, SharedString, Subscription, Task};
use zephium_core::notes::{NoteCall, NoteRecord, NoteResponse, NoteSummary};
use zephium_core::product::{
    CardId, Error, FieldEntry, FieldTarget, ProfileId, ResourceId, SpaceId, Task as Todo,
    TaskChange, TaskSummary, WorkspaceId,
};
use zephium_core::search::{SearchEngine, ShortcutRegistry};
use zephium_find::words::Reader;
use zephium_find::{habits::Moment, Found, Habits, Memory, Named, Sources, Thing, What};
use zephium_host::memory::{Mind, Now};
use zephium_host::product::Book;
use zephium_search::Quick;
use zephium_system::Apps;
use zephium_ui::parts::{ButtonKind, Lead};

use crate::clips::{Clips, Front, Hands};
use crate::launcher::commands::{Change, Here, Round};
use crate::launcher::{
    leads, run, summary, task_of, today, Around, Computer, Deed, Kept, Question, Shelf, Told,
    Unsaved, Work,
};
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

const HISTORY: [(&str, &str); 27] = [
    (
        "https://handbook.example/messages",
        "Passing messages between threads",
    ),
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

const PACK: &str = "# The coast, what to pack

Two nights, one bag. The ferry goes at **ten past nine**.

- [x] Adapter
- [x] The small bag
- [ ] Rain jacket
- [ ] Walking boots, the low ones

## On the way

Coffee is better at the harbour than on the ferry. The rooms are by the water,
[Harbour Row 12](https://farpost.example/four-days-on-the-coast), second bell.
";
const MAYA: &str = "# Questions for Maya

1. Does the contract start in March or in April?
2. Who sends the first bill?
3. Is the second round of drawings part of it?
";
const NAMES: &str = "# Names for the boat

Lantern, Second Bell, The Last Chorus
";
const CHORUS: &str = "# The Last Chorus

The last nine minutes are one take. The band plays on when the lights go.

> It ends where it began, only louder.
";
const SOUP: &str = "# Soup for six

- Two leeks, one onion
- A litre of stock
- Potatoes, as many as there are
";
const TO_ANSWER: &str = "# Messages to answer

Maya, the landlord, Tom about Sunday
";
/// Notes, and how many minutes ago somebody wrote in them.
const NOTES: [(&str, i64); 6] = [
    (PACK, 42),
    (MAYA, 26 * 60),
    (NAMES, 3 * 24 * 60),
    (CHORUS, 6 * 24 * 60),
    (SOUP, 40 * 24 * 60),
    (TO_ANSWER, 9 * 24 * 60),
];
/// Tasks as somebody types them.
const TASKS: [&str; 10] = [
    "Send Maya the contract today at 11:00 !1",
    "Book the train to the coast today",
    "Call the bank about the card today at 16:30",
    "Water the plants today",
    "Pay the ferry tickets tomorrow",
    "Return the walking boots tomorrow at 10:00",
    "Message Tom about the boat tomorrow",
    "Dentist in 3 days at 9:15",
    "Read the handbook to the end",
    "Find a frame for the harbour picture",
];
const ANSWER: &str = "A pinned value stays where it is in memory for as long as it lives. You need that when a value points at itself, as the state of an async function does: moved, it would point at where it was before.

- `Pin<&mut T>` takes away the safe way to move `T`
- Most types are `Unpin`, so for them it changes nothing
- You meet it when you write a future by hand";

/// What somebody wrote and has to do, kept in memory.
#[derive(Default)]
struct Things {
    notes: Vec<NoteRecord>,
    tasks: Vec<TaskSummary>,
    /// Nothing can be kept, as with a full disk.
    full: bool,
    turns: u64,
}

impl Things {
    fn answer(&mut self, call: NoteCall) -> Result<NoteResponse, Error> {
        let of = |id: &str, notes: &[NoteRecord]| {
            let at = notes.iter().position(|note| note.summary.id == id);
            at.ok_or(Error::Missing)
        };
        if self.full && matches!(call, NoteCall::Create { .. } | NoteCall::Write { .. }) {
            return Err(Error::Missing);
        }
        Ok(match call {
            NoteCall::List { query } => {
                let words = query.search.to_lowercase();
                let fits = |note: &&NoteRecord| note.markdown.to_lowercase().contains(&words);
                let items = self.notes.iter().filter(fits);
                NoteResponse::Page {
                    items: items.map(|note| note.summary.clone()).collect(),
                    next: None,
                }
            }
            NoteCall::Get { id } => NoteResponse::Record {
                record: self.notes[of(&id, &self.notes)?].clone(),
            },
            NoteCall::Create {
                request_id,
                markdown,
            } => {
                let id = ResourceId::generate().to_string();
                let record = self.note(id, markdown, 0);
                let summary = record.summary.clone();
                self.notes.insert(0, record);
                NoteResponse::Applied {
                    request_id,
                    summary,
                }
            }
            NoteCall::Write {
                request_id,
                id,
                base_revision,
                markdown,
                ..
            } => {
                let at = of(&id, &self.notes)?;
                if self.notes[at].summary.revision != base_revision {
                    return Ok(NoteResponse::Conflict {
                        current: self.notes[at].clone(),
                    });
                }
                self.notes[at] = self.note(id, markdown, 0);
                NoteResponse::Applied {
                    request_id,
                    summary: self.notes[at].summary.clone(),
                }
            }
            _ => NoteResponse::Done,
        })
    }

    fn note(&mut self, id: String, markdown: String, ago: i64) -> NoteRecord {
        self.turns += 1;
        let at = jiff::Timestamp::now().as_millisecond() - ago * 60_000;
        let mut lines = markdown.lines().filter(|line| !line.trim().is_empty());
        let title = lines.next().unwrap_or_default();
        let title = title.trim_start_matches(['#', ' ']).to_owned();
        // As the notes' own index says it: without the marks, a link by name.
        let plain = |line: &str| {
            let marks = ["- [x] ", "- [ ] ", "- ", "> "];
            let line = marks
                .iter()
                .fold(line, |line, mark| line.trim_start_matches(mark));
            let named = line
                .strip_prefix('[')
                .and_then(|line| line.split_once("]("));
            match named.and_then(|(name, rest)| Some((name, rest.split_once(')')?.1))) {
                Some((name, rest)) => format!("{name}{rest}"),
                None => line.to_owned(),
            }
        };
        let preview = lines.map(plain).collect::<Vec<_>>().join(" ");
        let preview = preview.replace(['*', '#'], "").replace("  ", " ");
        let summary = NoteSummary {
            path: format!("{title}.md"),
            id,
            revision: self.turns.to_string(),
            title,
            preview,
            pinned: false,
            trashed: false,
            editable: true,
            created_at: at.to_string(),
            modified_at: at.to_string(),
            glance: Default::default(),
        };
        NoteRecord { summary, markdown }
    }
}

pub struct Made {
    #[cfg(windows)]
    programs: tempfile::TempDir,
    mind: RefCell<Arc<Mind>>,
    kept: Arc<std::sync::Mutex<Things>>,
    works: Vec<Work>,
    /// No window is open, and what is asked needs one.
    pub alone: std::cell::Cell<bool>,
    told: RefCell<HashMap<ResourceId, Told>>,
    /// Nothing was ever done with it.
    bare: bool,
    here: RefCell<Here>,
    reader: Rc<Reader>,
    rooms: Vec<(WorkspaceId, String)>,
    pictures: Vec<(CardId, Arc<RenderImage>)>,
    icons: HashMap<String, Arc<RenderImage>>,
    /// How many questions wait, and how many places there are to go back to.
    pub waits: std::cell::Cell<usize>,
    pub places: std::cell::Cell<usize>,
    /// Answers that were read here.
    pub read: Rc<RefCell<Vec<ResourceId>>>,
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
        let icons = PAGES
            .iter()
            .map(|page| page.0)
            .chain(HISTORY.iter().map(|page| page.0));
        let icons = icons
            .filter_map(media::site)
            .filter_map(|site| {
                let name = site.split('.').next()?;
                let bytes = std::fs::read(desk.join(format!("site-{name}.png"))).ok()?;
                Some((site, Arc::new(media::decode(&bytes, 64)?)))
            })
            .collect();
        let mut kept = Things::default();
        if !bare {
            for (words, ago) in NOTES {
                let note = kept.note(ResourceId::generate().to_string(), words.into(), ago);
                kept.notes.push(note);
            }
            let tasks = TASKS
                .iter()
                .filter_map(|words| task_of(words, today(), None));
            kept.tasks = tasks.map(|task| summary(&task)).collect();
        }
        let mut named = things(&kept);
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
        #[cfg(windows)]
        let programs = tempfile::tempdir().unwrap();
        let mut habits = Habits::default();
        if !bare {
            for words in ["250 gbp in usd", "90 chf in pln", "20 usd in eur"] {
                habits.exchanged(words);
            }
            let now = Moment::now();
            #[cfg(windows)]
            let apps = {
                let program = programs.path().join("Paper Boat.exe");
                std::fs::write(&program, "").unwrap();
                [program.to_str().unwrap().to_owned()]
            };
            #[cfg(not(windows))]
            let apps = ["Mail", "Calendar", "Notes", "Music", "Messages"].map(made_app);
            for (n, key) in apps.iter().enumerate() {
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
            #[cfg(windows)]
            programs,
            bare,
            works: if bare { Vec::new() } else { works() },
            told: RefCell::default(),
            alone: Default::default(),
            mind: RefCell::new(Arc::new(Mind {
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
                now: Arc::new(Now {
                    tasks: kept.tasks.clone(),
                    ..Now::default()
                }),
            })),
            kept: Arc::new(std::sync::Mutex::new(kept)),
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
            icons,
            waits: std::cell::Cell::new(waits.into()),
            places: std::cell::Cell::new(PAGES.len()),
            read: Rc::default(),
            acts: Rc::default(),
        }
    }
}

/// The notes and the tasks as they are found.
fn things(kept: &Things) -> Vec<Thing> {
    let notes = kept.notes.iter().filter_map(|note| {
        let id = ResourceId::parse(&note.summary.id)?;
        let thing = Thing::new(What::Note(id), note.summary.title.clone(), 14.);
        Some(thing.detail(note.summary.preview.clone()))
    });
    let tasks = kept.tasks.iter().map(|task| {
        let thing = Thing::new(What::Task(task.id), task.title.clone(), 14.);
        thing.detail(task.due.map(|day| day.to_string()).unwrap_or_default())
    });
    notes.chain(tasks).collect()
}

fn works() -> Vec<Work> {
    use zephium_ui::parts::RunState;
    let work = |title: &str, line: &str, going, state| Work {
        run: ResourceId::generate(),
        title: title.to_owned().into(),
        line: line.to_owned().into(),
        going,
        lead: leads(state),
    };
    vec![
        work(
            "Rooms on the coast under 90 a night",
            "Reading the fourth of nine pages",
            true,
            RunState::Working(zephium_ui::parts::Turning::Caught(1.)),
        ),
        work(
            "What does Pin really do?",
            "Ready to read",
            false,
            RunState::Done,
        ),
    ]
}

const DOWNLOADS: [(&str, &str); 5] = [
    ("Boarding pass, Lisbon.pdf", "tap.pt, today"),
    ("lease for the boat.pdf", "4 of 11 MB"),
    ("harbour-at-night.jpg", "sketchroom.example, yesterday"),
    ("budget 2027.xlsx", "Monday"),
    ("chorus-take-3.wav", "18 December"),
];

impl Made {
    fn place(&self, url: &str) -> Option<Found> {
        let mind = self.mind();
        let sources = Sources {
            memory: Some(&mind.pages),
            named: &[],
            habits: None,
            now: Moment::now(),
            here: None,
            front: None,
            room: &|id| self.room(id),
        };
        sources.place(url)
    }

    /// Nothing can be kept from now on.
    #[allow(dead_code)]
    pub fn fill(&self, full: bool) {
        self.kept.lock().unwrap().full = full;
    }

    /// The notes as they are kept.
    #[allow(dead_code)]
    pub fn notes(&self) -> Vec<String> {
        let kept = self.kept.lock().unwrap();
        kept.notes
            .iter()
            .map(|note| note.markdown.clone())
            .collect()
    }

    /// Somebody else wrote in it, in a window.
    #[allow(dead_code)]
    pub fn write_elsewhere(&self, at: usize, words: &str) {
        let mut kept = self.kept.lock().unwrap();
        let id = kept.notes[at].summary.id.clone();
        kept.notes[at] = kept.note(id, words.to_owned(), 0);
    }

    /// The first of its agents is on this page.
    #[allow(dead_code)]
    pub fn reads(&self, at: usize) {
        let Some(work) = self.works.first() else {
            return;
        };
        let told = Told {
            line: work.line.clone(),
            going: true,
            pages: self.place(PAGES[at].0).into_iter().collect(),
            ..Told::default()
        };
        self.told.borrow_mut().insert(work.run, told);
    }

    /// So much of the answer is there.
    #[allow(dead_code)]
    pub fn says(&self, share: f32) {
        let end = ANSWER.floor_char_boundary((ANSWER.len() as f32 * share) as usize);
        let going = share < 1.;
        let line: SharedString = if share == 0. {
            "Reading handbook.example".into()
        } else if going {
            "Writing the answer".into()
        } else {
            "".into()
        };
        let page = |(url, title, ..): &(&str, &str, &str, &str)| {
            let mut page = Found::from(&Thing::new(What::Page((*url).into()), *title, 0.));
            page.url = Some((*url).to_owned());
            page
        };
        let told = Told {
            waits: self.alone.get(),
            words: ANSWER[..end].to_owned(),
            line,
            going,
            pages: PAGES[1..2].iter().map(page).collect(),
        };
        let runs = self.works.iter().skip(1).map(|work| work.run);
        self.told
            .borrow_mut()
            .extend(runs.map(|run| (run, told.clone())));
    }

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
        let was = self.mind.get_mut();
        let mut tasks = was.now.tasks.clone();
        let more = (0..if pages == 0 { 0 } else { 300 }).filter_map(|i| {
            let word = |n: usize| words[(i / n + i * n) % words.len()];
            let words = format!("The {} {} {i} in {} days", word(1), word(3), i % 30);
            task_of(&words, today(), None)
        });
        tasks.extend(more.map(|task| summary(&task)));
        let named = was.named.0.iter().cloned().chain(notes);
        let mind = Mind {
            pages: Arc::new(Memory::new(rows, [])),
            named: Arc::new(Named(named.collect())),
            inside: was.inside.clone(),
            habits: was.habits.clone(),
            now: Arc::new(Now {
                tasks,
                ..Now::default()
            }),
        };
        *was = Arc::new(mind);
        self
    }
}

/// How the system names an app that comes with it.
#[cfg(not(windows))]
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

/// A source for the made-up clipboard, independent of installed programs.
#[cfg(windows)]
fn made_app(name: &str) -> String {
    name.to_owned()
}

impl Around for Made {
    fn mind(&self) -> Arc<Mind> {
        self.mind.borrow().clone()
    }
    fn refresh(&self, _: &App) {
        let kept = self.kept.lock().unwrap();
        let was = self.mind.borrow().clone();
        let own = |thing: &&Thing| !matches!(thing.what, What::Note(_) | What::Task(_));
        let mut named = things(&kept);
        named.extend(was.named.0.iter().filter(own).cloned());
        self.mind.replace(Arc::new(Mind {
            pages: was.pages.clone(),
            named: Arc::new(Named(named)),
            inside: was.inside.clone(),
            habits: was.habits.clone(),
            now: Arc::new(Now {
                tasks: kept.tasks.clone(),
                ..Now::default()
            }),
        }));
    }
    fn whose(&self) -> Option<ProfileId> {
        None
    }
    fn book(&self, call: Book) -> Kept {
        let kept = self.kept.clone();
        async move {
            let call = match call {
                Book::Call(call) => call,
                Book::Draft(make) => make(),
                _ => return Ok(NoteResponse::Done),
            };
            kept.lock().unwrap().answer(call)
        }
        .boxed()
    }
    fn keep_note(&self, left: Unsaved) -> BoxFuture<'static, Option<NoteSummary>> {
        let kept = self.kept.clone();
        async move {
            let was = left.previous.await;
            if was.is_some() && !left.dirty {
                return was;
            }
            let markdown = left.body.to_string();
            let request_id = String::new();
            let call = match was {
                Some(was) => NoteCall::Write {
                    request_id,
                    id: was.id,
                    base_revision: was.revision,
                    markdown,
                    settle: true,
                },
                None => NoteCall::Create {
                    request_id,
                    markdown,
                },
            };
            match kept.lock().unwrap().answer(call) {
                Ok(NoteResponse::Applied { summary, .. }) => Some(summary),
                _ => None,
            }
        }
        .boxed()
    }
    fn add_task(&self, task: Todo, _: &mut App) -> Task<bool> {
        let mut kept = self.kept.lock().unwrap();
        if !kept.full {
            kept.tasks.push(summary(&task));
        }
        Task::ready(!kept.full)
    }
    fn change_task(&self, task: ResourceId, change: TaskChange, _: &mut App) -> Task<bool> {
        let mut kept = self.kept.lock().unwrap();
        if kept.full {
            return Task::ready(false);
        }
        match change {
            TaskChange::Complete => kept.tasks.retain(|one| one.id != task),
            TaskChange::Day(day) => {
                for one in kept.tasks.iter_mut().filter(|one| one.id == task) {
                    one.due = day;
                }
            }
            TaskChange::Reopen => {
                let was = self.mind.borrow().now.clone();
                let was = was.tasks.iter().find(|one| one.id == task).cloned();
                kept.tasks.extend(was);
            }
            _ => {}
        }
        Task::ready(true)
    }
    fn works(&self, _: &App) -> Vec<Work> {
        self.works.clone()
    }
    fn ask(&self, _: &str, _: &mut App) -> Option<Task<Option<ResourceId>>> {
        Some(Task::ready(self.works.get(1).map(|work| work.run)))
    }
    fn read(&self, run: ResourceId, _: &mut App) {
        self.read.borrow_mut().push(run);
    }
    fn left(&self) {}
    fn told(&self, run: ResourceId, _: &App) -> Option<Told> {
        self.told.borrow().get(&run).cloned()
    }
    fn alone(&self) -> bool {
        self.alone.get()
    }

    fn hear(&self, _: Box<dyn Fn(&mut App)>, _: &mut App) -> Option<Subscription> {
        None
    }
    fn page(&self, _: CardId, _: &App) -> Option<Found> {
        None
    }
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
    fn was_exchanged(&self, _: String) {}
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
    fn shelf(&self, kind: Shelf, words: &str, cx: &App) -> Vec<Found> {
        let words = words.to_lowercase();
        let has = |found: &Found| found.name.to_lowercase().contains(&words);
        let mind = self.mind();
        match kind {
            Shelf::History => {
                let lately = mind.pages.lately(&words, 200);
                lately
                    .iter()
                    .filter_map(|page| self.place(page.url))
                    .collect()
            }
            Shelf::Agents => self.works(cx).iter().map(run).filter(has).collect(),
            Shelf::Downloads => DOWNLOADS
                .iter()
                .filter(|_| !self.bare)
                .map(|(name, detail)| {
                    let what = What::Download((*name).into());
                    Found::from(&Thing::new(what, *name, 0.).detail(*detail))
                })
                .filter(has)
                .collect(),
        }
    }
    fn open_download(&self, _: &str, _: bool, _: &mut App) -> Task<bool> {
        Task::ready(true)
    }
    fn places(&self, _: &App) -> Vec<Found> {
        let mind = self.mind();
        let sources = Sources {
            memory: Some(&mind.pages),
            named: &[],
            habits: None,
            now: Moment::now(),
            here: None,
            front: None,
            room: &|id| self.room(id),
        };
        let page = |(url, ..): &(&str, &str, &str, &str)| sources.place(url);
        PAGES
            .iter()
            .filter_map(page)
            .take(self.places.get())
            .collect()
    }
    fn site_icon(&self, site: &str, _: &App) -> Option<Arc<RenderImage>> {
        self.icons.get(site).cloned()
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
        let contract = Question {
            key: "stop-2".into(),
            asks: "Sign the contract with this name?".into(),
            means: "contract.example, “Maya Lind, Farpost”".into(),
            about: "Work".into(),
            answers: vec![
                ("Stop".into(), ButtonKind::Bare),
                ("Go on".into(), ButtonKind::Usual),
            ],
            ..question.clone()
        };
        let mut all = vec![question, contract];
        all.truncate(self.waits.get());
        all
    }
    fn due(&self, _: &App) -> Vec<Found> {
        let mind = self.mind();
        let due = mind.now.tasks.iter();
        let due = due.filter(|task| task.due == Some(today()));
        due.map(|task| {
            let hour = task.time.clone().unwrap_or_default();
            Found::from(&Thing::new(What::Task(task.id), task.title.clone(), 0.).detail(hour))
        })
        .collect()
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

fn made_files(words: &str) -> zephium_system::files::Read {
    let home = "/Users/maya";
    let files = [
        ("Documents/Coast/Coast tickets.pdf", false, 1),
        ("Documents/Coast/Coast budget.numbers", false, 4),
        ("Documents/Coast", true, 4),
        ("Documents/Coast/The harbour at night.jpg", false, 300),
        ("Documents/Work/Contract Maya, signed.pdf", false, 9),
        ("Developer/pin-notes.md", false, 20),
        ("Developer/ferry/notes", true, 1),
        ("Documents/Work/Tasks for March.pdf", false, 2),
        ("Documents/Coast/Calendar of the tides.pdf", false, 2),
        ("Developer/ferry/clipboard", true, 1),
        ("Boat/Lease for the boat.pdf", false, 3),
        (
            "Downloads/Annual report of the committee for the protection of historic tramways and funiculars, second revised edition with appendices.pdf",
            false,
            40,
        ),
    ];
    let copies = [
        "ferry",
        "ferry-2",
        "ferry-old",
        "ferry-try",
        "harbour",
        "coast",
    ];
    let copies = copies.map(|name| format!("Developer/{name}/parts/boat-host/src/timetable"));
    let copies = copies.iter().map(|path| (path.as_str(), true, 2));
    let examples = ["ferry", "ferry-2", "ferry-old", "harbour"];
    let examples = examples.map(|name| format!("Developer/{name}/examples/hello_world.rs"));
    let examples = examples.iter().map(|path| (path.as_str(), false, 200));
    let files: Vec<_> = files.into_iter().chain(copies).chain(examples).collect();
    let words: Vec<_> = words.split_whitespace().map(str::to_lowercase).collect();
    let fits = |path: &str| {
        let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
        words.iter().all(|w| name.contains(w.as_str()))
    };
    let files = files
        .iter()
        .filter(|f| fits(f.0))
        .map(|(path, folder, used)| zephium_system::File {
            path: if cfg!(windows) {
                format!(r"C:\Users\maya\{}", path.replace('/', r"\"))
            } else {
                format!("{home}/{path}")
            },
            name: path.rsplit('/').next().unwrap_or(path).to_owned(),
            folder: *folder,
            used: Some(*used),
            theirs: !path.contains("/parts/") && !path.contains("/examples/"),
        })
        .collect();
    zephium_system::files::Read { files, all: true }
}

impl Made {
    pub fn computer(&self) -> Computer {
        #[cfg(windows)]
        let apps = Apps::within(vec![self.programs.path().to_owned()]);
        #[cfg(not(windows))]
        let apps = Apps::within(vec!["/System/Applications".into()]);
        #[cfg(windows)]
        let running = Vec::new;
        #[cfg(not(windows))]
        let running = || {
            ["Preview", "Mail", "Music", "Messages"]
                .map(made_app)
                .into()
        };
        Computer::new(apps, running, Arc::new(made_files))
            .of_made(made_document, "/Users/maya".into())
    }
}

/// The upper part of a page on the desk stands for what is in a document, or
/// an empty one where there is no desk.
fn made_document(path: &std::path::Path, _: u32) -> Option<image::RgbaImage> {
    if path.extension()? != "pdf" {
        return None;
    }
    let Ok(desk) = std::env::var("ZEPHIUM_DESK") else {
        return Some(image::RgbaImage::new(300, 400));
    };
    let desk = std::path::PathBuf::from(desk);
    let page = image::open(desk.join("docs.png")).ok()?.to_rgba8();
    let (wide, high) = (page.height() * 3 / 4, page.height());
    let from = page.width() * 7 / 32;
    Some(image::imageops::crop_imm(&page, from, 0, wide, high).to_image())
}
