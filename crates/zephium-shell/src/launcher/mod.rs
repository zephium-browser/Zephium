//! The launcher: one line over any app, and what its words lead to below it.
//! What that is, is worked out in `zephium-find`, what the computer has comes from
//! `zephium-system`, and what is Zephium's own is done by its owners, or by a
//! window where only a window can.

#[cfg(windows)]
mod backdrop;
mod beside;
mod copied;
mod deeds;
mod dock;
mod draw;
mod find;
mod first;
pub(crate) mod folders;
mod foot;
mod front;
mod give;
mod hands;
mod icons;
mod key;
mod leaf;
mod meaning;
mod notes;
mod panel;
#[cfg(test)]
mod pictures;
mod piece;
mod press;
mod shelf;
mod talk;
mod tasks;
#[cfg(test)]
mod tests;
mod under;
mod with;

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use futures_util::future::BoxFuture;
use gpui::{
    App, AppContext as _, Context, Entity, EventEmitter, RenderImage, ScrollHandle, SharedString,
    Subscription, Task, Window,
};
use gpui_component::input::{InputEvent, InputState};
use zephium_core::notes::NoteSummary;
use zephium_core::product::{CardId, ProfileId, ResourceId, Task as Todo, TaskChange};
use zephium_find::doing::Doing;
use zephium_find::everywhere::APP;
use zephium_find::words::Reader;
use zephium_find::{habits::Moment, Files, Found, Named, Sources, Thing, What};
use zephium_host::memory::Mind;
use zephium_host::product::Book;
use zephium_host::spot::Spot;
use zephium_search::Quick;
use zephium_system::Apps;
use zephium_ui::parts::{Announcer, ButtonKind, Lead};

use crate::shell::places::books::Written;
use commands::{Change, Here};

pub use crate::shell::over::{
    commands, due as due_today, reader, task as task_of, today, told as told_of, waiting, wear,
    work as work_of,
};
pub use folders::remember;
pub(crate) use folders::Stand;
#[cfg(all(windows, debug_assertions, feature = "check-app"))]
pub use key::check_unregistered;
pub(crate) use key::{
    again, all as all_keys, give, hear, key_of, left, look_after, may_give, seen_to_work,
    shown_with, stands, take_away, try_give, unsaved, warns, Has, Hearing, No, REFUSED,
};
#[cfg(windows)]
pub use key::{enabled, saving, when_disabled};
pub use key::{found as key_found, install, Stands};
#[cfg(test)]
pub(crate) use key::{lent, opens_with, pretend, show};
pub use panel::Panel;
#[cfg(test)]
pub(crate) use pictures::made_clips;
pub(crate) use piece::{said_days, said_size};
pub use press::{thing, To};
#[cfg(test)]
pub(crate) use tests::made_panel;

pub use crate::shell::creature::leads;
pub use crate::shell::downloads::found as came;
pub use crate::shell::places::books::{Kept, Unsaved};
pub use shelf::{run, Kind as Shelf};
pub use tasks::summary;

/// How long it says that something was done.
const SAID: std::time::Duration = std::time::Duration::from_millis(900);
/// And for how long while it stays open.
const TOLD: std::time::Duration = std::time::Duration::from_millis(2400);
/// The most apps offered before anything is typed.
const LIKELY: usize = zephium_ui::parts::launcher::Row::SEEN;
/// Habits that are looked through for them.
const HABITS: usize = 64;
/// How many files are remembered between two letters. On Windows each is a
/// question of its own.
const FILES: usize = if cfg!(windows) { 160 } else { 1000 };

/// What the launcher has around it: the person's own things, and what does
/// with them as it is asked.
pub trait Around {
    fn private(&self) -> bool {
        false
    }
    fn mind(&self) -> Arc<Mind>;
    /// Reads the person's things again. What was known serves until then.
    fn refresh(&self, cx: &App);
    fn reader(&self) -> Option<Rc<Reader>>;
    /// Whose things these are.
    fn whose(&self) -> Option<ProfileId>;
    /// Asks the notes for something, or to keep what was written.
    fn book(&self, call: Book) -> Kept;
    /// Keeps what was written last, when nobody is there to see to it.
    fn keep_note(&self, left: Unsaved) -> BoxFuture<'static, Option<NoteSummary>>;
    fn add_task(&self, task: Todo, cx: &mut App) -> Task<bool>;
    fn change_task(&self, task: ResourceId, change: TaskChange, cx: &mut App) -> Task<bool>;
    /// What agents do for the person, and what they are done with.
    fn works(&self, cx: &App) -> Vec<Work>;
    /// Asks an agent, and answers with the run it became. Nothing where only
    /// a window can.
    fn ask(&self, words: &str, cx: &mut App) -> Option<Task<Option<ResourceId>>>;
    /// Its answer was read here to the end, so no window has to show it.
    fn read(&self, run: ResourceId, cx: &mut App);
    /// How far that run is. Nothing for one that isn't known here.
    fn told(&self, run: ResourceId, cx: &App) -> Option<Told>;
    /// No window is open that would show what an agent waits for.
    fn alone(&self) -> bool {
        false
    }
    /// Calls whenever something may have changed in what agents do.
    fn hear(&self, news: Box<dyn Fn(&mut App)>, cx: &mut App) -> Option<Subscription>;
    /// A page on a workspace, as it is known.
    fn page(&self, card: CardId, cx: &App) -> Option<Found>;
    /// The name of a workspace that is there.
    fn room(&self, id: zephium_core::product::WorkspaceId) -> Option<String>;
    /// How what a command can change stands now.
    fn here(&self, cx: &App) -> Here;
    /// Changes it, and answers whether that was done. Nothing when it takes
    /// the person to a window.
    fn change(&self, change: Change, cx: &mut App) -> Option<Task<bool>>;
    /// The top of a page, by which one knows it.
    fn picture(&self, page: &Found, cx: &App) -> Option<Arc<RenderImage>>;
    /// Looks for a kept picture of this page. The answer is `true` when
    /// [`Self::picture`] may have one from now on.
    fn find_picture(&self, url: &str, cx: &mut App) -> Task<bool>;
    /// It is closed: nothing that is only looked at is held any longer.
    fn left(&self);
    /// What is on one of the shelves for these words, the last first.
    fn shelf(&self, kind: Shelf, words: &str, cx: &App) -> Vec<Found>;
    /// Where files are saved that come down.
    fn downloads_folder(&self) -> String {
        own_downloads()
    }
    /// Opens something that came down, or shows where it lies.
    fn open_download(&self, id: &str, show: bool, cx: &mut App) -> Task<bool>;
    /// Where the person was in Zephium, the last place first.
    fn places(&self, cx: &App) -> Vec<Found>;
    fn site_icon(&self, site: &str, cx: &App) -> Option<Arc<RenderImage>>;
    /// The same for a site's kept icon and [`Self::site_icon`].
    fn find_site_icon(&self, url: &str, cx: &mut App) -> Task<bool>;
    fn waits(&self, cx: &App) -> Vec<Question>;
    /// The person's tasks that are due, with their hour as the detail.
    fn due(&self, cx: &App) -> Vec<Found>;
    /// An amount in another currency, by today's rates.
    fn exchanged(&self, words: &str, cx: &mut App) -> Option<Task<Option<Quick>>>;
    /// Phrases the person's own search engine goes on with. The words go there
    /// for it, so it is only asked while a search is what they lead to.
    fn phrases(&self, words: &str, cx: &mut App) -> Option<Task<Vec<String>>>;
    fn learn(&self, typed: &str, key: String);
    /// They worked this amount out here. Its currencies are offered the next
    /// time.
    fn was_exchanged(&self, words: String);
    /// A short word of the person's own for this thing; an empty one takes it
    /// away.
    fn give(&self, word: String, key: String, name: String);
    /// What leaves the person where they are answers whether it was done.
    fn act(&self, deed: Deed, cx: &mut App) -> Option<Task<bool>>;
}

/// The system's own folder for them, wherever it was moved.
pub fn own_downloads() -> String {
    if cfg!(windows) {
        return "shell:Downloads".to_owned();
    }
    let home = std::env::home_dir().unwrap_or_default();
    home.join("Downloads").display().to_string()
}

/// Something that waits for the person, with its answers.
#[derive(Clone)]
pub struct Question {
    pub key: SharedString,
    pub lead: Lead,
    pub asks: SharedString,
    pub means: SharedString,
    pub about: SharedString,
    /// The last one is the plain next step.
    pub answers: Vec<(SharedString, ButtonKind)>,
}

/// Something an agent does or did for the person.
#[derive(Clone)]
pub struct Work {
    pub run: ResourceId,
    pub title: SharedString,
    /// What it does, or what came of it.
    pub line: SharedString,
    pub lead: Lead,
    pub going: bool,
}

impl PartialEq for Work {
    fn eq(&self, other: &Self) -> bool {
        let of = |work: &Self| (work.run, work.going);
        of(self) == of(other) && self.title == other.title && self.line == other.line
    }
}

/// What an agent answered, as far as it is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Told {
    pub words: String,
    /// What it does now, waits for or failed at.
    pub line: SharedString,
    pub going: bool,
    /// It goes on once the person did something that a window shows.
    pub waits: bool,
    /// The pages it read for it.
    pub pages: Vec<Found>,
}

/// What Zephium does for the launcher.
#[derive(Clone, Debug, PartialEq)]
pub enum Deed {
    Go(What),
    /// Opens it and leaves the person where they are.
    Behind(String),
    Ask(String),
    Note(String),
    Task(String),
    /// Back to a page, and there to where these words stood.
    Return {
        url: String,
        spot: Option<Spot>,
    },
    /// Something else than opening it.
    With(Box<Found>, Doing),
    Settings(commands::Group),
    /// One of the answers to a question, by its words.
    Answer(SharedString, SharedString),
    See(SharedString),
}

impl Deed {
    pub fn allowed_in_private(&self) -> bool {
        matches!(
            self,
            Self::Behind(_)
                | Self::Return { .. }
                | Self::Go(
                    What::Page(_)
                        | What::Site(_)
                        | What::Search { .. }
                        | What::Card(..)
                        | What::Workspace(_)
                        | What::Command(_)
                )
                | Self::With(_, Doing::Beside | Doing::Close | Doing::Place)
        )
    }
}

#[test]
fn private_links_stay_available_without_sending_or_saving_words() {
    let link = "https://example.org".to_owned();
    assert!(Deed::Go(What::Page(link.clone())).allowed_in_private());
    assert!(Deed::Behind(link.clone()).allowed_in_private());
    assert!(!Deed::Ask(link.clone()).allowed_in_private());
    assert!(!Deed::Note(link).allowed_in_private());
}

/// The computer's own things, kept from one time the launcher is open to the
/// next. A run for trying things out brings its own.
pub struct Computer {
    /// Away during a read. On Windows even locating the folders waits for
    /// the first background read.
    apps: RefCell<Option<Apps>>,
    #[cfg(windows)]
    reading: RefCell<Option<futures_util::future::WeakShared<Task<bool>>>>,
    installed: RefCell<Arc<[zephium_system::App]>>,
    named: RefCell<Arc<Named>>,
    /// The icons of what is offered first, so it opens with them.
    icons: RefCell<icons::Kept>,
    /// The note they wrote in last, and words that aren't kept yet.
    left: RefCell<Option<notes::Left>>,
    owed: RefCell<Vec<notes::Owed>>,
    /// The apps that run, the one in front first.
    running: fn() -> Vec<String>,
    look: Look,
    /// What the computer's own dictionary says of a word, if it has one.
    meaning: Option<fn(&str) -> Option<String>>,
    /// What is in a file, so large. Asked away from the interface.
    document: fn(&std::path::Path, u32) -> Option<image::RgbaImage>,
    /// Where the person's own files are.
    home: Option<std::path::PathBuf>,
}

/// Looks for files. Asked away from the interface.
pub type Look = Arc<dyn Fn(&str) -> zephium_system::files::Read + Send + Sync>;

impl Computer {
    pub fn new(apps: Apps, running: fn() -> Vec<String>, look: Look) -> Self {
        Self::with_apps(Some(apps), running, look)
    }

    /// A made-up person's documents and home, for pictures and measurements.
    #[cfg(any(test, feature = "check-app", feature = "measure"))]
    pub fn of_made(
        mut self,
        document: fn(&std::path::Path, u32) -> Option<image::RgbaImage>,
        home: std::path::PathBuf,
    ) -> Self {
        self.document = document;
        self.home = Some(home);
        self
    }

    fn with_apps(apps: Option<Apps>, running: fn() -> Vec<String>, look: Look) -> Self {
        Self {
            apps: RefCell::new(apps),
            #[cfg(windows)]
            reading: RefCell::default(),
            installed: RefCell::default(),
            named: RefCell::default(),
            icons: RefCell::default(),
            left: RefCell::default(),
            owed: RefCell::default(),
            running,
            look,
            meaning: None,
            document: zephium_host::documents::picture,
            home: std::env::home_dir(),
        }
    }

    /// Looks for apps that came or went, and says when there are any.
    fn read_again(self: &Rc<Self>, cx: &mut App) -> Task<bool> {
        #[cfg(windows)]
        if let Some(read) = self.reading.borrow().as_ref().and_then(|r| r.upgrade()) {
            // Opening during warm-up must also get the first set of rows.
            return cx.spawn(async move |_| read.await);
        }
        let apps = self.apps.take();
        #[cfg(not(windows))]
        if apps.is_none() {
            return Task::ready(false);
        }
        let read = cx.background_spawn(async move {
            let mut apps = apps.unwrap_or_default();
            let named = apps.refresh().then(|| named(&apps));
            (apps, named)
        });
        let this = self.clone();
        let finish = cx.spawn(async move |_| {
            let (apps, named) = read.await;
            #[cfg(windows)]
            this.reading.take();
            this.installed.replace(apps.all().clone());
            this.apps.replace(Some(apps));
            let new = named.is_some();
            if let Some(named) = named {
                this.named.replace(Arc::new(named));
            }
            new
        });
        #[cfg(windows)]
        {
            use futures_util::FutureExt as _;
            let read = finish.shared();
            self.reading.replace(read.downgrade());
            cx.spawn(async move |_| read.await)
        }
        #[cfg(not(windows))]
        finish
    }
}

impl Default for Computer {
    fn default() -> Self {
        let look = |words: &str| zephium_system::files::find(words, None, FILES);
        let apps = (!cfg!(windows)).then(Apps::default);
        Self {
            meaning: zephium_system::MEANING,
            ..Self::with_apps(apps, zephium_system::running, Arc::new(look))
        }
    }
}

/// What the keys or the pointer are on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum At {
    Nowhere,
    /// An answer to what waits.
    Answer(usize),
    Row(usize),
}

/// Where somebody was in the launcher before the list was about one thing.
struct Was {
    typed: String,
    at: At,
    rows: Vec<Found>,
}

#[derive(Debug)]
pub enum Asked {
    /// The person goes on where they were.
    Back,
    /// What they asked for takes them somewhere else.
    Away,
    /// It is light now, or dark.
    #[cfg(target_os = "macos")]
    Look(bool),
    /// The piece below the line is so high from this frame on.
    #[cfg(target_os = "macos")]
    Stands(gpui::Pixels),
}
impl EventEmitter<Asked> for Launcher {}

pub struct Launcher {
    around: Rc<dyn Around>,
    input: Entity<InputState>,
    /// The words the rows are for.
    typed: String,
    /// The words before the last letter, while the list goes on from them.
    before: String,
    rows: Vec<Found>,
    /// Below the rows: other figures, then the ways the words can go from
    /// here, then what else was found.
    under: Vec<Found>,
    /// What came only after the list was there: files, and how the person's
    /// engine goes on. Nothing moves for it.
    late: Vec<Found>,
    /// Where the web is searched for the words, if it isn't a row.
    web: Option<String>,
    at: At,
    by_keys: bool,
    scroll: ScrollHandle,
    likely: Vec<Found>,
    /// Which numbers the system leaves for the key that is held.
    numbers: [bool; 9],
    /// A window of Zephium is what it was called over.
    over_own: bool,
    places: Vec<Found>,
    waits: Vec<Question>,
    /// The one of them that is asked first.
    wait: usize,
    /// Since when the question is on screen.
    asked: Instant,
    due: Vec<Found>,
    computer: Rc<Computer>,
    running: Vec<String>,
    commands: Arc<Named>,
    here: Here,
    /// What the list is about, when it is about one thing.
    with: Option<with::With>,
    copied: copied::Copied,
    notes: notes::Notes,
    tasks: tasks::Tasks,
    shelf: shelf::Shelf,
    /// An agent's answer is read.
    talk: Option<talk::Talk>,
    /// Something gets a key: the next one that is pressed.
    gives: Option<give::Gives>,
    works: Vec<Work>,
    /// The person's things were changed here and not read again since.
    stale: bool,
    /// Nothing may move.
    still: bool,
    /// The key for shortcuts is held, and each thing shows its own.
    held: bool,
    holds: Option<Task<()>>,
    /// What is seen beside the rows.
    seen: beside::Seen,
    /// The lower edge of the piece.
    foot: foot::Foot,
    /// The system lays its material under both pieces.
    material: bool,
    #[cfg(windows)]
    backdrop: Option<backdrop::Backdrop>,
    /// A word that is looked up in the computer's own dictionary.
    meaning: Option<meaning::Meaning>,
    /// The person is asked whether Zephium may paste for them.
    pastes: Option<copied::Pastes>,
    /// The part of history that was just cleared, by its command.
    cleared: Option<&'static str>,
    files: Files,
    folders: HashSet<String>,
    looking: Option<Task<()>>,
    /// The words files are being looked for with, and the ones to go on with.
    looks_for: Option<(String, Option<String>)>,
    coming: Option<Task<()>>,
    /// Files that come in after the phrases, and how long they wait for them.
    after: Option<Vec<Found>>,
    waiting: Option<Task<()>>,
    /// Runs until the words rest. Pictures and phrases are asked for only then,
    /// so that nobody sees them come and go while they type.
    rests: Option<Task<()>>,
    /// Looks how something stands that was just asked for.
    settles: Option<Task<()>>,
    /// Something on its way, and what is said about it.
    doing: Option<Task<()>>,
    said: Option<(bool, SharedString)>,
    /// Until what was done needs no more words.
    saying: Option<Task<()>>,
    /// What is in front, as it is said to who listens to the screen.
    front: SharedString,
    announcer: Announcer,
    icons: icons::Icons,
    #[cfg(target_os = "macos")]
    dark: bool,
    /// Whether the list may still change by itself: nothing was typed since
    /// it opened without knowing anything.
    knew: bool,
    _subs: Vec<Subscription>,
}

impl Launcher {
    pub fn new(
        around: Rc<dyn Around>,
        computer: Rc<Computer>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        crate::shell::creature::signs();
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(""));
        let icons = icons::Icons::new(computer.icons.take());
        let (here, this) = (window.window_handle(), cx.weak_entity());
        let keys = cx.intercept_keystrokes(move |event, window, cx| {
            if cfg!(windows) && event.input_preference == gpui::InputPreference::CharacterInput {
                return;
            }
            if window.window_handle() == here
                && this
                    .update(cx, |this, cx| this.key(&event.keystroke, window, cx))
                    .unwrap_or_default()
            {
                cx.stop_propagation();
            }
        });
        let mut subs = vec![cx.subscribe_in(&input, window, Self::input_event), keys];
        let this = cx.weak_entity();
        let news = move |cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.heard(cx));
            let needs = this.read_with(cx, |this, _| this.needs_window());
            if needs.unwrap_or_default() {
                let _ = here.update(cx, |_, window, cx| {
                    this.update(cx, |this, cx| this.show_what_waits(window, cx))
                });
            }
        };
        subs.extend(around.hear(Box::new(news), cx));
        subs.push(cx.observe_global_in::<Written>(window, Self::note_written));
        Self {
            here: around.here(cx),
            around,
            input,
            typed: String::new(),
            before: String::new(),
            rows: Vec::new(),
            under: Vec::new(),
            late: Vec::new(),
            web: None,
            at: At::Nowhere,
            by_keys: true,
            scroll: ScrollHandle::new(),
            likely: Vec::new(),
            numbers: [true; 9],
            over_own: false,
            places: Vec::new(),
            waits: Vec::new(),
            wait: 0,
            asked: cx.background_executor().now(),
            due: Vec::new(),
            computer,
            running: Vec::new(),
            commands: Arc::default(),
            with: None,
            copied: copied::Copied::default(),
            notes: notes::Notes::default(),
            tasks: tasks::Tasks::default(),
            shelf: shelf::Shelf::default(),
            talk: None,
            gives: None,
            works: Vec::new(),
            held: false,
            holds: None,
            seen: beside::Seen::default(),
            foot: foot::Foot::default(),
            material: cfg!(target_os = "macos"),
            #[cfg(windows)]
            backdrop: None,
            meaning: None,
            stale: false,
            still: zephium_ui::tokens::ActiveLook::look(&**cx).reduce_motion,
            pastes: None,
            cleared: None,
            files: Files::default(),
            folders: HashSet::new(),
            looking: None,
            looks_for: None,
            coming: None,
            after: None,
            waiting: None,
            doing: None,
            rests: None,
            settles: None,
            said: None,
            saying: None,
            front: SharedString::default(),
            announcer: Announcer::default(),
            icons,
            #[cfg(target_os = "macos")]
            dark: zephium_ui::tokens::ActiveLook::look(&**cx).is_dark(),
            knew: false,
            _subs: subs,
        }
    }

    /// It comes on screen: what it knew is shown at once, and read again
    /// behind it.
    pub fn come(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.write("", window, cx);
        self.input.update(cx, |input, cx| input.focus(window, cx));
        self.running = (self.computer.running)();
        self.files = Files::default();
        self.around.refresh(cx);
        self.look_around(cx);
        self.read_copied(cx);
        self.offer(cx);
        self.read_apps(cx);
        self.go_on_writing(window, cx);
        cx.notify();
    }

    /// It is closed: the first icons are kept for the next time, and the note
    /// that was written in.
    fn leave(&mut self, cx: &mut Context<Self>) {
        self.keep_money();
        self.answer_was_read(cx);
        self.gives = None;
        self.put_away(self.notes.is_wide(), cx);
        let first: Vec<_> = self.likely.iter().map(|one| one.what.clone()).collect();
        let kept = self.icons_of(&first);
        self.computer.icons.replace(kept);
        self.around.left();
    }

    /// How what can be changed stands.
    fn look_around(&mut self, cx: &App) {
        self.here = self.around.here(cx);
        self.commands = Arc::new(commands::commands(&self.here));
    }

    /// Puts words in the line. The list is for whoever asks to make.
    fn write(&mut self, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.typed = words.to_owned();
        self.input.update(cx, |input, cx| {
            if input.value() != words {
                input.set_value(words.to_owned(), window, cx);
            }
        });
    }

    fn was(&self) -> Was {
        Was {
            typed: self.typed.clone(),
            at: self.at,
            rows: self.rows.clone(),
        }
    }

    /// What led here, for something else that takes the list. One level never
    /// lies on another.
    fn up_from_here(&mut self, cx: &mut Context<Self>) -> Was {
        self.gives = None;
        let mut was = self.with.take().and_then(with::With::led);
        let talked = self.end_talk();
        self.put_away(false, cx);
        for led in [
            talked,
            self.copied.end(),
            self.notes.end(),
            self.tasks.end(),
            self.shelf.end(),
        ] {
            was = led.or(was);
        }
        self.stop_looking();
        was.unwrap_or_else(|| self.was())
    }

    /// The list is about the notes, the tasks or what was copied.
    fn is_turned(&self) -> bool {
        self.copied.level.is_some()
            || self.notes.is_open()
            || self.tasks.is_open()
            || self.shelf.kind().is_some()
            || self.talk.is_some()
    }

    /// Reads what the person has, where it was changed here.
    fn know_again(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.stale) {
            self.around.refresh(cx);
        }
    }

    /// The words, the rows and the place among them are what they were.
    fn be_again(&mut self, was: Was, window: &mut Window, cx: &mut Context<Self>) {
        self.write(&was.typed, window, cx);
        self.rows = was.rows;
        self.before = was.typed.trim().to_lowercase();
        self.answer(cx);
        if self.typed.trim().is_empty() || matches!(was.at, At::Row(i) if i < self.many()) {
            self.at = was.at;
        }
        self.scroll_to_chosen();
    }

    /// The list for the words as they are.
    fn answer(&mut self, cx: &mut Context<Self>) {
        if self.with.is_some() {
            self.choices(cx);
        } else if self.copied.level.is_some() {
            self.pieces();
        } else if self.notes.is_open() {
            self.find_notes(cx);
        } else if self.tasks.is_open() {
            self.find_tasks();
        } else if self.shelf.kind().is_some() {
            self.find_on_shelf(cx);
        } else if self.talk.is_some() {
            // The words are the next question.
        } else if self.typed.trim().is_empty() {
            self.files = Files::default();
            self.offer(cx);
        } else {
            self.find(cx);
        }
        cx.notify();
    }

    /// The person's things were read again. What is on screen stays as it is
    /// under their finger; the next letter finds the new ones.
    pub fn news(&mut self, cx: &mut Context<Self>) {
        self.tasks_came(cx);
        if self.notes.is_open() {
            self.notes_came(cx);
        } else if self.shelf.kind().is_some() {
            self.shelf_came(cx);
        } else if !self.knew && self.with.is_none() && !self.is_turned() {
            self.answer(cx);
        }
    }

    fn read_apps(&mut self, cx: &mut Context<Self>) {
        let first = self.computer.named.borrow().0.is_empty();
        let read = self.computer.read_again(cx);
        cx.spawn(async move |this, cx| {
            if read.await && first {
                let _ = this.update(cx, |this, cx| {
                    this.knew = false;
                    this.news(cx);
                });
            }
        })
        .detach();
    }

    /// What is offered before anything is typed.
    fn offer(&mut self, cx: &mut Context<Self>) {
        self.rows.clear();
        self.under.clear();
        self.late.clear();
        self.before.clear();
        self.web = None;
        self.meaning = None;
        self.rests = None;
        self.stop_looking();
        self.wait = 0;
        self.waits = self.around.waits(cx);
        self.asked = cx.background_executor().now();
        self.due = self.around.due(cx);
        self.places = self.around.places(cx);
        if self.over_own {
            // Nobody wants to go where they are.
            let here = self.around.here(cx).page;
            let here = here.and_then(|url| What::Page(url).key());
            let is = |place: &Found| here.is_some() && place.key == here;
            self.places.retain(|place| !is(place));
        }
        self.seen = beside::Seen::default();
        self.likely = self.likely_apps();
        self.knew = !self.likely.is_empty();
        self.see_next(cx);
        // Never an answer: a yes is only given by who went to it.
        self.at = At::Row(0);
        self.by_keys = true;
    }

    /// The apps of this hour, and until habits are known what runs, what was
    /// used last, and then all there are.
    fn likely_apps(&self) -> Vec<Found> {
        // The app they came from is where they are already.
        let front = self.running.first().map(|id| format!("app:{id}"));
        let is_app = |key: &Option<String>| {
            key.as_ref().is_some_and(|key| key.starts_with("app:")) && *key != front
        };
        let mut likely = if self.around.private() {
            Vec::new()
        } else {
            self.sources(|s| s.likely(HABITS))
        };
        likely.retain(|one| is_app(&one.key));
        likely.truncate(LIKELY);
        let installed = self.computer.installed.borrow().clone();
        let named = self.computer.named.borrow().clone();
        let mut used: Vec<_> = installed
            .iter()
            .filter(|app| !self.running.contains(&app.id))
            .collect();
        used.sort_by_key(|app| app.used.unwrap_or(u32::MAX));
        let ids = self.running.iter().skip(1);
        for id in ids.chain(used.into_iter().map(|app| &app.id)) {
            if likely.len() == LIKELY {
                break;
            }
            let key = format!("app:{id}");
            let there = likely.iter().any(|one| one.key.as_ref() == Some(&key));
            if let Some(thing) = named.at(&key).filter(|_| !there) {
                likely.push(Found::from(thing));
            }
        }
        likely
    }

    fn sources<R>(&self, ask: impl FnOnce(&Sources) -> R) -> R {
        let mind = self.around.mind();
        let room = |id| self.around.room(id);
        let apps = self.computer.named.borrow().clone();
        ask(&Sources {
            memory: Some(&mind.pages),
            named: &[&apps, &self.commands, &mind.named, &self.files.named],
            habits: Some(&mind.habits),
            now: Moment::now(),
            here: None,
            front: None,
            room: &room,
        })
    }

    fn input_event(
        &mut self,
        _: &Entity<InputState>,
        event: &InputEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(event, InputEvent::Change) {
            return;
        }
        let typed = self.input.read(cx).value().to_string();
        if typed == self.typed {
            return;
        }
        self.typed = typed;
        self.foot.stays();
        self.tasks.day = None;
        self.typed_over_note(cx);
        // What was said is read, and it doesn't close while someone writes.
        if self.said.take().is_some() {
            self.doing = None;
        }
        self.answer(cx);
    }

    fn row(&self, i: usize) -> Option<&Found> {
        let i = i.checked_sub(self.heads())?;
        let own = self.rows.len();
        let under = own + self.under.len();
        self.rows
            .get(i)
            .or_else(|| self.under.get(i.checked_sub(own)?))
            .or_else(|| self.late.get(i.checked_sub(under)?))
    }

    /// Nothing is left of it but what was said, and it goes in a moment.
    fn is_done(&self) -> bool {
        self.typed.is_empty()
            && self.doing.is_some()
            && self.said.as_ref().is_some_and(|said| said.0)
    }

    fn many(&self) -> usize {
        self.heads() + self.rows.len() + self.under.len() + self.late.len()
    }

    /// What the keys are on, if it is something found.
    fn chosen(&self) -> Option<&Found> {
        match self.at {
            At::Row(i) => self.row(i),
            At::Answer(_) | At::Nowhere => None,
        }
    }

    /// It runs, or is open somewhere.
    fn is_open(&self, what: &What) -> bool {
        match what {
            What::App(id) => self.running.contains(id),
            What::Card(..) => true,
            _ => false,
        }
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        cx.emit(Asked::Back);
    }

    fn pick(&mut self, found: Found, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_at_rest() {
            // Nobody named it, so it is only gone to: nothing is ticked or
            // pasted by the first Return.
            match found.what {
                What::Copied(id) => return self.open_copied(Some(id), window, cx),
                What::Task(id) => return self.open_tasks_at(id, window, cx),
                _ => {}
            }
        }
        match found.what {
            What::Do(doing) => return self.does(doing, window, cx),
            What::Copied(id) => return self.paste(id, false, window, cx),
            What::Files => return self.about(found, window, cx),
            What::Task(id) => return self.tick_task(id, !self.is_ticked(id), cx),
            What::Run(_) => return self.open_talk(&found, window, cx),
            What::Download(id) => return self.open_file(&id, false, window, cx),
            What::NewNote(words) => return self.begin_note(&words, window, cx),
            What::NewTask(_) if self.tasks.is_open() => return self.add_written(window, cx),
            What::NewTask(words) => return self.keep_task(&words, window, cx),
            What::Ask(words) => return self.ask_here(words, window, cx),
            _ => {}
        }
        // A search says that nothing these words led to was meant.
        let key = match &found.what {
            What::Search { .. } => Some(String::new()),
            _ => found.key.clone(),
        };
        if let Some(key) = key {
            self.around.learn(self.led_by(), key);
        }
        match found.what {
            // The app is asked first: on Windows only the program in front
            // may put another one there.
            What::App(id) => {
                let installed = self.computer.installed.borrow();
                if let Some(app) = installed.iter().find(|a| a.id == id) {
                    crate::outside::open_app(app);
                    cx.emit(Asked::Away);
                    return;
                }
            }
            What::File(path) => {
                crate::outside::open_file(&path);
                cx.emit(Asked::Away);
                return;
            }
            // Not worked out yet.
            What::Answer(quick) if quick.copy.is_empty() => return,
            What::Answer(quick) => {
                copy(quick.copy, cx);
            }
            What::Command(id) => return self.turn(id, None, window, cx),
            What::Turn(id, want) => return self.turn(id, Some(want), window, cx),
            What::Note(id) => return self.open_note(id, window, cx),
            what => return self.deed(Deed::Go(what), window, cx),
        }
        self.close(cx);
    }

    /// The launcher closes with it, or says for a moment that it was done.
    fn deed(&mut self, deed: Deed, window: &mut Window, cx: &mut Context<Self>) {
        if self.doing.is_some() {
            return;
        }
        if self.around.private() && !deed.allowed_in_private() {
            self.said = Some((false, "This action needs a regular window.".into()));
            cx.notify();
            return;
        }
        let (done, failed) = said(&deed);
        // The words went into it; what else was typed was only to find it.
        let kept_words = matches!(deed, Deed::Note(_) | Deed::Task(_));
        // Among notes or tasks one goes on with the next.
        let goes_on = self.notes.is_open() || self.tasks.is_open();
        // Answering what waits takes nobody anywhere.
        let stays = matches!(deed, Deed::Answer(..));
        let Some(kept) = self.around.act(deed, cx) else {
            cx.emit(if stays { Asked::Back } else { Asked::Away });
            return;
        };
        self.finish(kept, (done, failed), kept_words, goes_on, window, cx);
    }

    /// Adds these words as a task, on the day that was chosen for it.
    fn keep_task(&mut self, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        let day = self.tasks.day.filter(|_| !self.around.private());
        let Some(task) = day.and_then(|_| self.new_task(words)) else {
            return self.deed(Deed::Task(words.to_owned()), window, cx);
        };
        if self.doing.is_none() {
            let said = said(&Deed::Task(String::new()));
            let kept = self.around.add_task(task, cx);
            self.finish(kept, said, true, false, window, cx);
        }
    }

    /// Waits for it, and says what came of it.
    fn finish(
        &mut self,
        kept: Task<bool>,
        (done, failed): (SharedString, &'static str),
        kept_words: bool,
        goes_on: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.doing = Some(cx.spawn_in(window, async move |this, cx| {
            let kept = kept.await;
            let there = this.update_in(cx, |this, window, cx| {
                if goes_on {
                    this.doing = None;
                    this.stale = true;
                    if kept {
                        this.go_back(window, cx);
                    }
                    if kept {
                        this.tell(done.to_string(), cx);
                    } else {
                        this.said = Some((false, failed.into()));
                    }
                    this.know_again(cx);
                    cx.notify();
                    return true;
                }
                this.said = Some((kept, if kept { done } else { failed.into() }));
                if kept && kept_words {
                    // The list stays as it was for this last moment.
                    this.write("", window, cx);
                    this.at = At::Nowhere;
                }
                cx.notify();
                false
            });
            if there.unwrap_or(true) {
                return;
            }
            cx.background_executor().timer(SAID).await;
            let _ = this.update(cx, |this, cx| {
                this.doing = None;
                // What wasn't kept is still there to try again.
                if kept {
                    this.close(cx);
                } else {
                    this.said = None;
                    cx.notify();
                }
            });
        }));
    }

    /// Opens something that came down, or shows where it lies.
    fn open_file(&mut self, id: &str, show: bool, window: &mut Window, cx: &mut Context<Self>) {
        let opened = self.around.open_download(id, show, cx);
        self.doing = Some(cx.spawn_in(window, async move |this, cx| {
            let opened = opened.await;
            let _ = this.update(cx, |this, cx| {
                this.doing = None;
                if opened {
                    return cx.emit(Asked::Away);
                }
                this.said = Some((false, "It isn’t there any more".into()));
                cx.notify();
            });
        }));
    }

    fn search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let words = self.typed.trim().to_owned();
        let web = self
            .web
            .clone()
            .or_else(|| self.around.reader()?.web(&words));
        if let Some(url) = web.filter(|_| !words.is_empty()) {
            let search = What::Search {
                url,
                words: words.clone(),
            };
            self.pick(Found::from(&Thing::new(search, words, 0.)), window, cx);
        }
    }
}

/// Puts words on the clipboard, and with what was copied before.
fn copy(words: String, cx: &mut App) {
    match crate::clips::Clips::of(cx) {
        Some(clips) => clips.copy(words, cx).detach(),
        None => cx.write_to_clipboard(gpui::ClipboardItem::new_string(words)),
    }
}

/// What is said once it was done, and when it couldn't be.
fn said(deed: &Deed) -> (SharedString, &'static str) {
    match deed {
        Deed::Go(_) => ("Opened".into(), "The window is closed."),
        Deed::Note(_) => ("Note added".into(), "The note couldn’t be kept"),
        Deed::Behind(_) => ("Opened for later".into(), "The page couldn’t be opened"),
        Deed::With(of, doing) => {
            let failed = "That couldn’t be done. Try again.";
            let done = match doing {
                Doing::Done => "Done".into(),
                Doing::Day(day) => {
                    let day = crate::shell::places::words::say_day(*day, today());
                    format!("Moved to {}", in_words(&day)).into()
                }
                Doing::Write(_) => format!("Added to “{}”", of.name).into(),
                Doing::Task(_) => format!("Task added to {}", of.name).into(),
                Doing::Bookmark(true) => "In your bookmarks".into(),
                Doing::Bookmark(false) => "Out of your bookmarks".into(),
                Doing::Forget => "Out of your history".into(),
                _ => SharedString::default(),
            };
            (done, failed)
        }
        _ => ("Task added".into(), "The task couldn’t be kept"),
    }
}

/// Apps as things with a name. One that was used lately is likelier.
fn named(apps: &Apps) -> Named {
    let thing = |app: &zephium_system::App| {
        let lately = match app.used {
            Some(0..=2) => 12.,
            Some(3..=14) => 6.,
            Some(15..=90) => 0.,
            _ => -24.,
        };
        // Typed over other apps, a name is an app's first.
        let thing = Thing::new(What::App(app.id.clone()), app.name.clone(), APP + lately);
        app.also.iter().fold(thing, |thing, name| thing.also(name))
    };
    Named(apps.all().iter().map(thing).collect())
}

/// "Tomorrow" within a sentence; days and months keep their first letter.
fn in_words(day: &str) -> String {
    match day {
        "Now" | "Today" | "Tomorrow" | "Yesterday" => day.to_lowercase(),
        _ => day.to_owned(),
    }
}
