//! The launcher: one line and one list over any app. What the words lead to
//! is worked out in `zephium-find`, what the computer has comes from
//! `zephium-system`, and what is Zephium's own is done by a window of it.

mod draw;
mod icons;
mod key;
mod panel;
#[cfg(test)]
mod pictures;

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    App, AppContext as _, Context, Entity, EventEmitter, Keystroke, RenderImage, ScrollHandle,
    SharedString, Subscription, Task, Window,
};
use gpui_component::input::{InputEvent, InputState};
use zephium_core::product::CardId;
use zephium_find::words::Reader;
use zephium_find::{everywhere, habits::Moment, Found, Named, Sources, Thing, What};
use zephium_host::memory::Mind;
use zephium_search::Quick;
use zephium_system::Apps;
use zephium_ui::parts::launcher::Tiles;
use zephium_ui::parts::{ButtonKind, Lead};

pub use crate::shell::over::{commands, reader};
pub use key::install;
pub(crate) use key::{bind, refused};
pub use panel::Panel;

/// The most rows of one list.
const MOST: usize = 40;
/// Files are looked for from this many letters on.
const FILES_FROM: usize = 2;
/// How long it says that something was kept.
const SAID: std::time::Duration = std::time::Duration::from_millis(900);
/// How many files are remembered between two letters.
const FILES: usize = 40;

/// What the launcher has around it: the person's own things, and a window
/// that does what is asked.
pub trait Around {
    fn mind(&self) -> Arc<Mind>;
    /// Reads the person's things again. What was known serves until then.
    fn refresh(&self, cx: &App);
    fn reader(&self) -> Option<Rc<Reader>>;
    /// The name of a workspace that is there.
    fn room(&self, id: zephium_core::product::WorkspaceId) -> Option<String>;
    /// Commands of the app itself.
    fn commands(&self) -> Arc<Named>;
    /// A picture of an open page as it was seen last.
    fn picture(&self, card: CardId, cx: &App) -> Option<Arc<RenderImage>>;
    /// Where the person was in Zephium, the last place first.
    fn places(&self, cx: &App) -> Vec<Found>;
    fn site_icon(&self, site: &str, cx: &App) -> Option<Arc<RenderImage>>;
    /// Looks for a site's kept icon. The answer is `true` when there is one
    /// that [`Self::site_icon`] has from now on.
    fn find_site_icon(&self, url: &str, cx: &mut App) -> Task<bool>;
    fn waits(&self, cx: &App) -> Vec<Question>;
    /// The person's tasks that are due, with their hour as the detail.
    fn due(&self, cx: &App) -> Vec<Found>;
    /// An amount in another currency, by today's rates.
    fn exchanged(&self, words: &str, cx: &mut App) -> Option<Task<Option<Quick>>>;
    /// Phrases the person's own search engine goes on with.
    fn phrases(&self, words: &str, cx: &mut App) -> Option<Task<Vec<String>>>;
    fn learn(&self, typed: &str, key: String);
    /// A note, a task or a page for later answers whether it was kept, and
    /// leaves the person where they are.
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
    pub answers: Vec<(SharedString, ButtonKind)>,
}

/// What a window of Zephium does for the launcher.
#[derive(Clone, Debug, PartialEq)]
pub enum Deed {
    Go(What),
    /// Opens it and leaves the person where they are.
    Behind(String),
    Ask(String),
    Note(String),
    Task(String),
    /// One of the answers to a question, by its words.
    Answer(SharedString, SharedString),
    See(SharedString),
}

/// The computer's own things, kept from one time the launcher is open to the
/// next. A run for trying things out brings its own.
pub struct Computer {
    /// Away while it looks for apps that came or went.
    apps: RefCell<Option<Apps>>,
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
        Self {
            apps: RefCell::new(Some(apps)),
            installed: RefCell::default(),
            named: RefCell::default(),
            icons: RefCell::default(),
            running,
            look,
        }
    }

    /// Looks for apps that came or went, and says when there are any.
    fn read_again(self: &Rc<Self>, cx: &mut App) -> Task<bool> {
        let Some(mut apps) = self.apps.take() else {
            return Task::ready(false);
        };
        let read = cx.background_spawn(async move {
            let named = apps.refresh().then(|| named(&apps));
            (apps, named)
        });
        let this = self.clone();
        cx.spawn(async move |_| {
            let (apps, named) = read.await;
            this.installed.replace(apps.all().clone());
            this.apps.replace(Some(apps));
            let new = named.is_some();
            if let Some(named) = named {
                this.named.replace(Arc::new(named));
            }
            new
        })
    }
}

impl Default for Computer {
    fn default() -> Self {
        let look = |words: &str| zephium_system::files::find(words, None, FILES);
        Self::new(Apps::default(), zephium_system::running, Arc::new(look))
    }
}

/// What the keys or the pointer are on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum At {
    /// An answer to what waits.
    Answer(usize),
    Tile(usize),
    Place(usize),
    /// A task that is due.
    Due(usize),
    Row(usize),
}

pub enum Asked {
    /// The person goes on where they were.
    Back,
    /// What they asked for takes them somewhere else.
    Away,
}
impl EventEmitter<Asked> for Launcher {}

pub struct Launcher {
    around: Rc<dyn Around>,
    input: Entity<InputState>,
    /// The words the rows are for.
    typed: String,
    rows: Vec<Found>,
    /// Phrases that came for these words, below everything else.
    phrases: Vec<Found>,
    /// Where the web is searched for the words, if it isn't a row.
    web: Option<String>,
    at: At,
    by_keys: bool,
    scroll: ScrollHandle,
    tiles: Vec<Found>,
    places: Vec<Found>,
    waits: Vec<Question>,
    due: Vec<Found>,
    computer: Rc<Computer>,
    running: Vec<String>,
    files: Named,
    folders: HashSet<String>,
    looking: Option<Task<()>>,
    /// The words files are being looked for with, and the ones to go on with.
    looks_for: Option<(String, Option<String>)>,
    coming: Option<Task<()>>,
    /// A note or a task on its way, and what is said about it.
    doing: Option<Task<()>>,
    said: Option<(bool, SharedString)>,
    icons: icons::Icons,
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
            around,
            input,
            typed: String::new(),
            rows: Vec::new(),
            phrases: Vec::new(),
            web: None,
            at: At::Tile(0),
            by_keys: true,
            scroll: ScrollHandle::new(),
            tiles: Vec::new(),
            places: Vec::new(),
            waits: Vec::new(),
            due: Vec::new(),
            computer,
            running: Vec::new(),
            files: Named::default(),
            folders: HashSet::new(),
            looking: None,
            looks_for: None,
            coming: None,
            doing: None,
            said: None,
            icons,
            knew: false,
            _subs: subs,
        }
    }

    /// It comes on screen: what it knew is shown at once, and read again
    /// behind it.
    pub fn come(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| {
            if !input.value().is_empty() {
                input.set_value("", window, cx);
            }
            input.focus(window, cx);
        });
        self.typed.clear();
        self.running = (self.computer.running)();
        self.files = Named::default();
        self.around.refresh(cx);
        self.offer(cx);
        self.read_apps(cx);
        cx.notify();
    }

    /// It is closed: only the first icons are kept for the next time.
    fn leave(&mut self) {
        let first: Vec<_> = self.tiles.iter().map(|tile| tile.what.clone()).collect();
        let kept = self.icons_of(&first);
        self.computer.icons.replace(kept);
    }

    /// The person's things were read again. What is on screen stays as it is
    /// under their finger; the next letter finds the new ones.
    pub fn news(&mut self, cx: &mut Context<Self>) {
        if !self.knew {
            if self.typed.is_empty() {
                self.offer(cx);
            } else {
                self.find(cx);
            }
            cx.notify();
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
        self.phrases.clear();
        self.web = None;
        self.looking = None;
        self.coming = None;
        self.waits = self.around.waits(cx);
        self.due = self.around.due(cx);
        // The app they came from is where they are already.
        let front = self.running.first().map(|id| format!("app:{id}"));
        let mut tiles = self.sources(|s| s.likely(Tiles::MANY + 1));
        tiles.retain(|t| t.key != front);
        if tiles.len() < Tiles::MANY {
            // Until habits are known: what runs, then what was used last.
            let there: HashSet<_> = tiles.iter().filter_map(|t| t.key.clone()).collect();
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
            tiles.extend(more.take(Tiles::MANY));
        }
        tiles.truncate(Tiles::MANY);
        let shown: HashSet<_> = tiles.iter().filter_map(|t| t.key.clone()).collect();
        self.places = self.around.places(cx);
        self.places
            .retain(|p| p.key.as_ref().is_none_or(|key| !shown.contains(key)));
        self.places
            .truncate(zephium_ui::parts::field::under::Glances::MANY);
        self.tiles = tiles;
        self.knew = !self.tiles.is_empty();
        self.at = if self.tiles.is_empty() && !self.places.is_empty() {
            At::Place(0)
        } else {
            At::Tile(0)
        };
        self.by_keys = true;
    }

    fn sources<R>(&self, ask: impl FnOnce(&Sources) -> R) -> R {
        let mind = self.around.mind();
        let commands = self.around.commands();
        let room = |id| self.around.room(id);
        let apps = self.computer.named.borrow().clone();
        ask(&Sources {
            memory: Some(&mind.pages),
            named: &[&apps, &commands, &mind.named, &self.files],
            habits: Some(&mind.habits),
            now: Moment::now(),
            here: None,
            front: None,
            room: &room,
        })
    }

    /// The words changed: the whole list is worked out before the next frame.
    fn find(&mut self, cx: &mut Context<Self>) {
        let Some(reader) = self.around.reader() else {
            return;
        };
        let list = self.sources(|s| everywhere(&self.typed, &reader, s, MOST));
        self.rows = list.rows;
        let exchanged = self.exchange(cx);
        self.web = list.web;
        self.phrases.clear();
        self.at = At::Row(0);
        self.by_keys = true;
        self.scroll
            .set_offset(gpui::point(gpui::px(0.), gpui::px(0.)));
        self.knew = !self.computer.named.borrow().0.is_empty();
        if !exchanged {
            self.look_for_files(cx);
            self.go_on(cx);
        }
    }

    /// Today's rates may take a moment. The place of the amount is held from
    /// the first frame, so nothing is pushed down when it comes.
    fn exchange(&mut self, cx: &mut Context<Self>) -> bool {
        let words = self.typed.trim().to_owned();
        if !zephium_search::currency_query(&words) {
            return false;
        }
        let Some(amount) = self.around.exchanged(&words, cx) else {
            return false;
        };
        let held = What::Answer(Box::new(Quick {
            from: None,
            label: String::new(),
            value: String::new(),
            copy: String::new(),
        }));
        self.rows.insert(0, Found::from(&Thing::new(held, "", 0.)));
        self.coming = Some(cx.spawn(async move |this, cx| {
            let amount = amount.await;
            let _ = this.update(cx, |this, cx| {
                if this.typed.trim() != words || this.rows.is_empty() {
                    return;
                }
                match amount {
                    Some(quick) => this.rows[0].what = What::Answer(Box::new(quick)),
                    None => {
                        this.rows.remove(0);
                    }
                }
                cx.notify();
            });
        }));
        true
    }

    /// Whether the words are something to look for, and not already done.
    fn open_ended(&self) -> bool {
        !matches!(
            self.rows.first().map(|r| &r.what),
            Some(What::Answer(_) | What::Focus(_) | What::NewTask(_) | What::Site(_))
        ) || self.rows.len() > 1
    }

    /// One look at a time; the last words are looked for after it.
    fn look_for_files(&mut self, cx: &mut Context<Self>) {
        let words = self.typed.trim().to_owned();
        if words.chars().count() < FILES_FROM
            || !self.open_ended()
            || !zephium_core::navigation::is_query(&words)
        {
            return;
        }
        if let Some((_, next)) = &mut self.looks_for {
            *next = Some(words);
            return;
        }
        self.looks_for = Some((words.clone(), None));
        let look = self.computer.look.clone();
        self.looking = Some(cx.spawn(async move |this, cx| {
            let mut words = words;
            loop {
                let (ask, look) = (words.clone(), look.clone());
                let files = cx
                    .background_executor()
                    .spawn(async move {
                        let files = look(&ask);
                        let folders = files.iter().filter(|f| f.folder);
                        let folders: HashSet<_> = folders.map(|f| f.path.clone()).collect();
                        (files.into_iter().map(file).collect(), folders)
                    })
                    .await;
                let next = this.update(cx, |this, cx| {
                    this.files_came(files, &words, cx);
                    let next = this.looks_for.take().and_then(|(_, next)| next)?;
                    this.looks_for = Some((next.clone(), None));
                    Some(next)
                });
                match next {
                    Ok(Some(next)) => words = next,
                    _ => return,
                }
            }
        }));
    }

    /// Files for these words, or for the ones before them. They come in below
    /// what is there, so nothing moves; the next letter puts them in order.
    fn files_came(
        &mut self,
        (files, folders): (Vec<Thing>, HashSet<String>),
        words: &str,
        cx: &mut Context<Self>,
    ) {
        self.files = Named(files);
        self.folders.extend(folders);
        if self.typed.trim() != words {
            return;
        }
        let there: HashSet<String> = self.rows.iter().filter_map(|r| r.key.clone()).collect();
        let found = self.sources(|s| {
            let only = Sources {
                memory: None,
                named: &[&self.files],
                ..*s
            };
            only.own(words, MOST)
        });
        let new = found
            .into_iter()
            .filter(|f| f.key.as_ref().is_none_or(|key| !there.contains(key)));
        let before = self.rows.len();
        self.rows.extend(new.take(MOST.saturating_sub(before)));
        let added = self.rows.len() - before;
        if let At::Row(at) = self.at
            && at >= before
        {
            self.at = At::Row(at + added);
        }
        if added > 0 {
            cx.notify();
        }
    }

    /// How the person's own engine goes on, when nothing here is meant.
    fn go_on(&mut self, cx: &mut Context<Self>) {
        self.coming = None;
        if !matches!(
            self.rows.first().map(|r| &r.what),
            Some(What::Search { .. })
        ) {
            return;
        }
        let words = self.typed.trim().to_owned();
        let Some(phrases) = self.around.phrases(&words, cx) else {
            return;
        };
        self.coming = Some(cx.spawn(async move |this, cx| {
            let phrases = phrases.await;
            let _ = this.update(cx, |this, cx| this.phrases_came(phrases, &words, cx));
        }));
    }

    fn phrases_came(&mut self, phrases: Vec<String>, words: &str, cx: &mut Context<Self>) {
        let Some(reader) = self.around.reader() else {
            return;
        };
        if self.typed.trim() != words {
            return;
        }
        let phrases = phrases
            .into_iter()
            .filter(|p| !p.eq_ignore_ascii_case(words));
        self.phrases = phrases
            .filter_map(|phrase| {
                let url = reader.web(&phrase)?;
                let search = What::Search {
                    url,
                    words: phrase.clone(),
                };
                Some(Found::from(&Thing::new(search, phrase, 0.)))
            })
            .collect();
        cx.notify();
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
        if self.typed.trim().is_empty() {
            self.files = Named::default();
            self.offer(cx);
        } else {
            self.find(cx);
        }
        cx.notify();
    }

    fn row(&self, i: usize) -> Option<&Found> {
        let own = self.rows.len();
        self.rows.get(i).or_else(|| self.phrases.get(i - own))
    }

    /// How many due tasks there is room for below the rest.
    fn dues_shown(&self) -> usize {
        self.due
            .len()
            .min(if self.waits.is_empty() { 3 } else { 1 })
    }

    fn many(&self) -> usize {
        self.rows.len() + self.phrases.len()
    }

    /// What the keys are on, if it is something found.
    fn chosen(&self) -> Option<&Found> {
        match self.at {
            At::Row(i) => self.row(i),
            At::Tile(i) => self.tiles.get(i),
            At::Place(i) => self.places.get(i),
            At::Due(i) => self.due.get(i),
            At::Answer(_) => None,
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

    /// What Return does with it, in a word.
    fn verb(&self, what: &What) -> &'static str {
        match what {
            What::App(_) if self.is_open(what) => "Switch",
            What::Card(..) | What::Workspace(_) => "Go there",
            What::Search { .. } => "Search",
            What::Answer(_) => "Copy",
            What::Focus(_) | What::Workflow(_) => "Start",
            What::NewTask(_) => "Add",
            What::Command(_) => "Do it",
            _ => "Open",
        }
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        cx.emit(Asked::Back);
    }

    fn pick(&mut self, found: Found, cx: &mut Context<Self>) {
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
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(quick.copy));
            }
            what => return self.deed(Deed::Go(what), cx),
        }
        self.close(cx);
    }

    /// The launcher closes with it, or says for a moment that it was kept.
    fn deed(&mut self, deed: Deed, cx: &mut Context<Self>) {
        if self.doing.is_some() {
            return;
        }
        let (done, failed) = match &deed {
            Deed::Note(_) => ("Note added", "The note couldn’t be kept"),
            Deed::Behind(_) => ("Opened for later", "The page couldn’t be opened"),
            _ => ("Task added", "The task couldn’t be kept"),
        };
        // Answering what waits takes nobody anywhere.
        let stays = matches!(deed, Deed::Answer(..));
        let Some(kept) = self.around.act(deed, cx) else {
            cx.emit(if stays { Asked::Back } else { Asked::Away });
            return;
        };
        self.doing = Some(cx.spawn(async move |this, cx| {
            let kept = kept.await;
            let said = this.update(cx, |this, cx| {
                this.said = Some((kept, if kept { done } else { failed }.into()));
                cx.notify();
            });
            if said.is_err() {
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

    fn search(&mut self, cx: &mut Context<Self>) {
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
            self.pick(Found::from(&Thing::new(search, words, 0.)), cx);
        }
    }

    fn accept(&mut self, cx: &mut Context<Self>) {
        if let At::Answer(i) = self.at {
            if let Some(question) = self.waits.first()
                && let Some((words, _)) = question.answers.get(i)
            {
                self.deed(Deed::Answer(question.key.clone(), words.clone()), cx);
            }
        } else if let Some(found) = self.chosen().cloned() {
            self.pick(found, cx);
        }
    }

    /// Keys come here before the app's own, which mean its windows: with the
    /// launcher over another app, closing or quitting is never meant for them.
    fn key(&mut self, stroke: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let keys = &stroke.modifiers;
        let words = self.typed.trim().to_owned();
        let some = !words.is_empty();
        let key = match stroke.key.as_str() {
            "n" if keys.control && !keys.secondary(cx) => "down",
            "p" if keys.control && !keys.secondary(cx) => "up",
            key => key,
        };
        match key {
            "escape" => {
                if self.typed.is_empty() {
                    self.close(cx);
                } else {
                    self.input
                        .update(cx, |input, cx| input.set_value("", window, cx));
                    self.typed.clear();
                    self.offer(cx);
                }
            }
            "enter" if keys.secondary(cx) && some => self.deed(Deed::Ask(words), cx),
            "enter" if keys.shift && some => self.search(cx),
            "enter" if keys.alt => match self.chosen().and_then(|f| address(&f.what)) {
                Some(url) => self.deed(Deed::Behind(url), cx),
                None => self.accept(cx),
            },
            "enter" => self.accept(cx),
            "w" if keys.secondary(cx) => self.close(cx),
            "n" if keys.secondary(cx) && some => self.deed(Deed::Note(words), cx),
            "t" if keys.secondary(cx) && some => self.deed(Deed::Task(words), cx),
            "tab" => {
                // The words become the name they lead to.
                let name = self.chosen().map(|f| f.name.clone());
                if let Some(name) = name.filter(|_| some) {
                    self.input
                        .update(cx, |input, cx| input.set_value(name, window, cx));
                }
            }
            "down" | "up" | "left" | "right" | "home" | "end" => {
                if !self.walk(key, some) {
                    return false;
                }
            }
            digit if keys.secondary(cx) && digit.len() == 1 => {
                let Some(i) = digit.parse::<usize>().ok().and_then(|n| n.checked_sub(1)) else {
                    return !in_words(digit);
                };
                let found = if some { self.row(i) } else { self.tiles.get(i) };
                let Some(found) = found.cloned() else {
                    return true;
                };
                self.pick(found, cx);
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    /// The arrows. Among words they belong to the words, but for up and down.
    fn walk(&mut self, key: &str, some: bool) -> bool {
        self.by_keys = true;
        if some {
            let many = self.many();
            let At::Row(at) = self.at else { return false };
            if many == 0 {
                return false;
            }
            self.at = At::Row(match key {
                "down" => (at + 1) % many,
                "up" => (at + many - 1) % many,
                _ => return false,
            });
            self.scroll_to_chosen();
            return true;
        }
        let answers = self.waits.first().map_or(0, |q| q.answers.len());
        let sections = [
            (answers, At::Answer as fn(usize) -> At),
            (self.tiles.len(), At::Tile),
            (self.places.len(), At::Place),
            (self.dues_shown(), At::Due),
        ];
        let (mut section, mut i) = match self.at {
            At::Answer(i) => (0, i),
            At::Tile(i) => (1, i),
            At::Place(i) => (2, i),
            At::Due(i) => (3, i),
            At::Row(_) => (1, 0),
        };
        let many = sections[section].0;
        match key {
            "down" if section == 3 && i + 1 < many => i += 1,
            "up" if section == 3 && i > 0 => i -= 1,
            "right" if many > 0 => i = (i + 1) % many,
            "left" if many > 0 => i = (i + many - 1) % many,
            "down" | "up" => {
                let next = if key == "down" {
                    (section + 1..sections.len()).find(|s| sections[*s].0 > 0)
                } else {
                    (0..section).rev().find(|s| sections[*s].0 > 0)
                };
                let Some(next) = next else { return true };
                // The one that lies closest below or above.
                let wide = |s: usize| match s {
                    1 => Tiles::MANY,
                    3 => 1,
                    _ => 4,
                };
                i = (i * wide(next) / wide(section)).min(sections[next].0 - 1);
                section = next;
            }
            _ => return false,
        }
        self.at = sections[section].1(i);
        true
    }
}

/// The address a row opens, for opening it behind.
fn address(what: &What) -> Option<String> {
    match what {
        What::Page(url) | What::Site(url) | What::Search { url, .. } => Some(url.clone()),
        _ => None,
    }
}

/// Letters that do something with the words one types.
fn in_words(key: &str) -> bool {
    matches!(key, "a" | "c" | "v" | "x" | "z")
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
        let thing = Thing::new(What::App(app.id.clone()), app.name.clone(), 84. + lately);
        app.also.iter().fold(thing, |thing, name| thing.also(name))
    };
    Named(apps.all().iter().map(thing).collect())
}

fn file(file: zephium_system::File) -> Thing {
    let lately = match file.used {
        Some(0..=2) => 20.,
        Some(3..=14) => 12.,
        Some(15..=90) => 4.,
        _ => -6.,
    };
    let folder = zephium_find::list::folder(&file.path);
    Thing::new(What::File(file.path), file.name, lately).detail(folder)
}
