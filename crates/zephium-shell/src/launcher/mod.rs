//! The launcher: one line and one list over any app. What the words lead to
//! is worked out in `zephium-find`, what the computer has comes from
//! `zephium-system`, and what is Zephium's own is done by its owners, or by a
//! window where only a window can.

mod copied;
mod draw;
mod find;
mod first;
mod front;
mod hands;
mod icons;
mod key;
mod panel;
#[cfg(test)]
mod pictures;
mod piece;
#[cfg(test)]
mod tests;
mod under;
mod with;

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use gpui::{
    App, AppContext as _, Context, Entity, EventEmitter, RenderImage, ScrollHandle, SharedString,
    Subscription, Task, Window,
};
use gpui_component::input::{InputEvent, InputState};
use zephium_find::doing::Doing;
use zephium_find::everywhere::APP;
use zephium_find::words::Reader;
use zephium_find::{habits::Moment, Found, Named, Sources, Thing, What};
use zephium_host::memory::Mind;
use zephium_host::spot::Spot;
use zephium_search::Quick;
use zephium_system::Apps;
use zephium_ui::parts::{Announcer, ButtonKind, Lead};

use commands::{Change, Here};

pub use crate::shell::over::{
    commands, due as due_today, reader, task as task_of, today, waiting, wear,
};
pub(crate) use key::{again, bind, stands};
pub use key::{install, Stands};
#[cfg(test)]
pub(crate) use key::{pretend, show};
pub use panel::Panel;
#[cfg(test)]
pub(crate) use pictures::made_clips;
pub(crate) use piece::{said_days, said_size};
#[cfg(test)]
pub(crate) use tests::made_panel;

/// How long it says that something was done.
const SAID: std::time::Duration = std::time::Duration::from_millis(900);
/// The most that is offered before anything is typed.
const LIKELY: usize = 5;
/// How many files are remembered between two letters.
const FILES: usize = 40;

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
    /// The name of a workspace that is there.
    fn room(&self, id: zephium_core::product::WorkspaceId) -> Option<String>;
    /// How what a command can change stands now.
    fn here(&self, cx: &App) -> Here;
    /// Changes it, and answers whether that was done. Nothing when it takes
    /// the person to a window.
    fn change(&self, change: Change, cx: &mut App) -> Option<Task<bool>>;
    /// A page as it was seen last.
    fn picture(&self, page: &Found, cx: &App) -> Option<Arc<RenderImage>>;
    /// Looks for a kept picture of this page. The answer is `true` when
    /// [`Self::picture`] has one from now on.
    fn find_picture(&self, url: &str, cx: &mut App) -> Task<bool>;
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
    /// Phrases the person's own search engine goes on with.
    fn phrases(&self, words: &str, cx: &mut App) -> Option<Task<Vec<String>>>;
    fn learn(&self, typed: &str, key: String);
    /// This came to that. The next time it is there to go on from.
    fn worked_out(&self, words: String, value: String);
    /// A short word of the person's own for this thing; an empty one takes it
    /// away.
    fn give(&self, word: String, key: String, name: String);
    /// What leaves the person where they are answers whether it was done.
    fn act(&self, deed: Deed, cx: &mut App) -> Option<Task<bool>>;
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
    /// The keys of a command, where they are changed.
    Keys(&'static str),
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
    /// The apps that run, the one in front first.
    running: fn() -> Vec<String>,
    look: Look,
}

/// Looks for files. Asked away from the interface.
pub type Look = Arc<dyn Fn(&str) -> Vec<zephium_system::File> + Send + Sync>;

impl Computer {
    pub fn new(apps: Apps, running: fn() -> Vec<String>, look: Look) -> Self {
        Self::with_apps(Some(apps), running, look)
    }

    fn with_apps(apps: Option<Apps>, running: fn() -> Vec<String>, look: Look) -> Self {
        Self {
            apps: RefCell::new(apps),
            #[cfg(windows)]
            reading: RefCell::default(),
            installed: RefCell::default(),
            named: RefCell::default(),
            icons: RefCell::default(),
            running,
            look,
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
        Self::with_apps(apps, zephium_system::running, Arc::new(look))
    }
}

/// What the keys or the pointer are on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum At {
    Nowhere,
    /// An answer to what waits.
    Answer(usize),
    /// What was just copied, and then what is likely done with it.
    Just(usize),
    /// One of what is likely wanted now.
    Likely(usize),
    /// A task that is due.
    Due(usize),
    Place(usize),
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
    Look(bool),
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
    /// Phrases that came for these words, below everything else.
    phrases: Vec<Found>,
    /// What stands under very little, before the phrases, and the thing it can
    /// be done with.
    under: Vec<Found>,
    under_of: Option<Found>,
    /// Where the web is searched for the words, if it isn't a row.
    web: Option<String>,
    at: At,
    by_keys: bool,
    scroll: ScrollHandle,
    likely: Vec<Found>,
    places: Vec<Found>,
    waits: Vec<Question>,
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
    /// The person is asked whether Zephium may paste for them.
    pastes: Option<copied::Pastes>,
    /// The part of history that was just cleared, by its command.
    cleared: Option<&'static str>,
    files: Named,
    folders: HashSet<String>,
    looking: Option<Task<()>>,
    /// The words files are being looked for with, and the ones to go on with.
    looks_for: Option<(String, Option<String>)>,
    coming: Option<Task<()>>,
    /// Runs until the words rest. The chosen page is shown only then, so that
    /// nobody sees it come and go while they type.
    rests: Option<Task<()>>,
    /// Looks how something stands that was just asked for.
    settles: Option<Task<()>>,
    /// Something on its way, and what is said about it.
    doing: Option<Task<()>>,
    said: Option<(bool, SharedString)>,
    /// What is in front, as it is said to who listens to the screen.
    front: SharedString,
    announcer: Announcer,
    icons: icons::Icons,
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
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(""));
        let icons = icons::Icons::new(computer.icons.take());
        let (here, this) = (window.window_handle(), cx.weak_entity());
        let keys = cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() == here
                && this
                    .update(cx, |this, cx| this.key(&event.keystroke, window, cx))
                    .unwrap_or_default()
            {
                cx.stop_propagation();
            }
        });
        let subs = vec![cx.subscribe_in(&input, window, Self::input_event), keys];
        Self {
            here: around.here(cx),
            around,
            input,
            typed: String::new(),
            before: String::new(),
            rows: Vec::new(),
            phrases: Vec::new(),
            under: Vec::new(),
            under_of: None,
            web: None,
            at: At::Nowhere,
            by_keys: true,
            scroll: ScrollHandle::new(),
            likely: Vec::new(),
            places: Vec::new(),
            waits: Vec::new(),
            asked: cx.background_executor().now(),
            due: Vec::new(),
            computer,
            running: Vec::new(),
            commands: Arc::default(),
            with: None,
            copied: copied::Copied::default(),
            pastes: None,
            cleared: None,
            files: Named::default(),
            folders: HashSet::new(),
            looking: None,
            looks_for: None,
            coming: None,
            doing: None,
            rests: None,
            settles: None,
            said: None,
            front: SharedString::default(),
            announcer: Announcer::default(),
            icons,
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
        self.files = Named::default();
        self.around.refresh(cx);
        self.look_around(cx);
        self.read_copied(cx);
        self.offer(cx);
        self.read_apps(cx);
        cx.notify();
    }

    /// It is closed: only the first icons are kept for the next time.
    fn leave(&mut self) {
        self.keep_figure();
        let first: Vec<_> = self.likely.iter().map(|one| one.what.clone()).collect();
        let kept = self.icons_of(&first);
        self.computer.icons.replace(kept);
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
            self.choices();
        } else if self.copied.level.is_some() {
            self.pieces();
        } else if self.typed.trim().is_empty() {
            self.files = Named::default();
            self.offer(cx);
        } else {
            self.find(cx);
        }
        cx.notify();
    }

    /// The person's things were read again. What is on screen stays as it is
    /// under their finger; the next letter finds the new ones.
    pub fn news(&mut self, cx: &mut Context<Self>) {
        if !self.knew && self.with.is_none() && self.copied.level.is_none() {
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
        self.under_of = None;
        self.phrases.clear();
        self.before.clear();
        self.web = None;
        self.stop_looking();
        self.waits = self.around.waits(cx);
        self.asked = cx.background_executor().now();
        self.due = self.around.due(cx);
        self.places = self.around.places(cx);
        self.places
            .truncate(zephium_ui::parts::field::under::Glances::MANY);
        let shown: HashSet<_> = self.places.iter().filter_map(|p| p.key.clone()).collect();
        // The app they came from is where they are already.
        let front = self.running.first().map(|id| format!("app:{id}"));
        let new = |key: &Option<String>| {
            *key != front && key.as_ref().is_none_or(|key| !shown.contains(key))
        };
        let many = self.free_rows().saturating_sub(self.dues_shown());
        let many = many.min(LIKELY);
        let mut likely = self.sources(|s| s.likely(many + shown.len() + 1));
        likely.retain(|one| new(&one.key));
        if likely.len() < many {
            // Until habits are known: what runs, then what was used last.
            let there: HashSet<_> = likely.iter().filter_map(|t| t.key.clone()).collect();
            let installed = self.computer.installed.borrow().clone();
            let named = self.computer.named.borrow().clone();
            let mut used: Vec<_> = installed
                .iter()
                .filter(|app| app.used.is_some() && !self.running.contains(&app.id))
                .collect();
            used.sort_by_key(|app| app.used);
            let ids = self.running.iter().skip(1);
            let more = ids
                .chain(used.into_iter().map(|app| &app.id))
                .filter_map(|id| {
                    let key = format!("app:{id}");
                    let thing = named.at(&key).filter(|_| !there.contains(&key))?;
                    Some(Found::from(thing))
                });
            likely.extend(more.take(many));
        }
        likely.truncate(many);
        self.likely = likely;
        self.knew = !self.likely.is_empty();
        // Never on an answer: a yes is only given by who went to it.
        self.at = if !self.likely.is_empty() {
            At::Likely(0)
        } else if !self.places.is_empty() {
            At::Place(0)
        } else {
            At::Nowhere
        };
        self.by_keys = true;
    }

    fn sources<R>(&self, ask: impl FnOnce(&Sources) -> R) -> R {
        let mind = self.around.mind();
        let room = |id| self.around.room(id);
        let apps = self.computer.named.borrow().clone();
        ask(&Sources {
            memory: Some(&mind.pages),
            named: &[&apps, &self.commands, &mind.named, &self.files],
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
        // What was said is read, and it doesn't close while someone writes.
        if self.said.take().is_some() {
            self.doing = None;
        }
        self.answer(cx);
    }

    fn row(&self, i: usize) -> Option<&Found> {
        let own = self.rows.len();
        let under = own + self.under.len();
        self.rows
            .get(i)
            .or_else(|| self.under.get(i.checked_sub(own)?))
            .or_else(|| self.phrases.get(i.checked_sub(under)?))
    }

    /// Nothing is left of it but what was said, and it goes in a moment.
    fn is_done(&self) -> bool {
        self.typed.is_empty()
            && self.doing.is_some()
            && self.said.as_ref().is_some_and(|said| said.0)
    }

    fn dues_shown(&self) -> usize {
        self.due.len().min(if self.free_rows() > 4 { 2 } else { 1 })
    }

    fn many(&self) -> usize {
        self.rows.len() + self.under.len() + self.phrases.len()
    }

    /// What the keys are on, if it is something found.
    fn chosen(&self) -> Option<&Found> {
        match self.at {
            At::Row(i) => self.row(i),
            At::Likely(i) => self.likely.get(i),
            At::Place(i) => self.places.get(i),
            At::Due(i) => self.due.get(i),
            At::Answer(_) | At::Just(_) | At::Nowhere => None,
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
        match found.what {
            What::Do(doing) => {
                if let Some(of) = self.under_of.clone() {
                    self.about(of, window, cx);
                }
                return self.does(doing, window, cx);
            }
            What::Again(words) => {
                self.keep_figure();
                self.write(&words, window, cx);
                self.answer(cx);
                return;
            }
            What::Copied(id) => return self.paste(id, false, window, cx),
            _ => {}
        }
        // A search says that nothing these words led to was meant.
        let key = match &found.what {
            What::Search { .. } => Some(String::new()),
            _ => found.key.clone(),
        };
        if let Some(key) = key {
            self.around.learn(self.typed.trim(), key);
        }
        match found.what {
            // The app is asked first: on Windows only the program in front
            // may put another one there.
            What::App(id) => {
                let installed = self.computer.installed.borrow();
                if let Some(app) = installed.iter().find(|a| a.id == id) {
                    zephium_system::open_app(app);
                    cx.emit(Asked::Away);
                    return;
                }
            }
            What::File(path) => {
                zephium_system::open_file(&path);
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
            What::NewTask(words) => return self.deed(Deed::Task(words), window, cx),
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
        // Answering what waits takes nobody anywhere.
        let stays = matches!(deed, Deed::Answer(..));
        let Some(kept) = self.around.act(deed, cx) else {
            cx.emit(if stays { Asked::Back } else { Asked::Away });
            return;
        };
        self.doing = Some(cx.spawn_in(window, async move |this, cx| {
            let kept = kept.await;
            let there = this.update_in(cx, |this, window, cx| {
                this.said = Some((kept, if kept { done } else { failed.into() }));
                if kept && kept_words {
                    // The list stays as it was for this last moment.
                    this.write("", window, cx);
                    this.at = At::Nowhere;
                }
                cx.notify();
            });
            if there.is_err() {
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
        "Today" | "Tomorrow" => day.to_lowercase(),
        _ => day.to_owned(),
    }
}
