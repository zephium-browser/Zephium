//! The launcher's way to Zephium. It asks the last window for what only a
//! window knows, and the profile itself for the rest, so it finds as much
//! when every window is closed.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use gpui::{App, AppContext as _, RenderImage, Task};
use zephium_core::product::WorkspaceId;
use zephium_find::doing::Doing;
use zephium_find::words::Reader;
use zephium_find::{habits::Moment, Found, Sources, What};
use zephium_host::launch::Request;
use zephium_host::memory::{MemoryAsk, Mind};
use zephium_host::over::Over;
use zephium_host::product::Scope;
use zephium_search::Quick;
use zephium_shell::launcher::commands::{cleared, Change, Here, Round};
use zephium_shell::launcher::{
    due_today, reader, task_of, today, Around, Computer, Deed, Panel, Question,
};

use super::{front, CardHost, Desktop, Link, State};

#[cfg(feature = "measure")]
mod walk;

/// Site icons held for the next time, and pictures of pages.
const ICONS: usize = 200;
const PAGES: usize = 12;

pub(super) struct Launch {
    desktop: Weak<RefCell<State>>,
    private_origin: Option<super::ProfileId>,
    /// What reads the words, and the settings it was made from.
    reader: RefCell<Option<(u64, zephium_core::ids::ProfileId, Rc<Reader>)>>,
    /// Where the last window was, for when none is open.
    scope: Cell<Option<Scope>>,
    sites: Pictures,
    /// Pages as they were seen last, by their address.
    pages: Pictures,
}

type Pictures = Rc<RefCell<HashMap<String, Arc<RenderImage>>>>;

impl Launch {
    pub fn new(desktop: &Desktop) -> Self {
        Self {
            desktop: Rc::downgrade(&desktop.0),
            private_origin: None,
            reader: RefCell::new(None),
            scope: Cell::new(None),
            sites: Rc::default(),
            pages: Rc::default(),
        }
    }

    /// A private panel never falls back to another window, even after close.
    fn window(&self) -> Option<Link> {
        let state = self.desktop.upgrade()?;
        let state = state.borrow();
        let mut windows = state.session.as_ref()?.windows.iter().rev();
        windows
            .find(|w| Self::accepts(self.private_origin, w.private, w.profile))
            .cloned()
    }

    fn accepts(origin: Option<super::ProfileId>, private: bool, profile: super::ProfileId) -> bool {
        match origin {
            Some(id) => private && profile == id,
            None => !private,
        }
    }

    fn core(&self) -> Option<Rc<CardHost>> {
        let state = self.desktop.upgrade()?;
        let state = state.borrow();
        let session = state.session.as_ref()?;
        if let Some(id) = self.private_origin {
            return session
                .profiles
                .iter()
                .find(|p| p.core.private() && p.core.profile().id() == id)
                .map(|p| p.core.clone());
        }
        let last = session.windows.iter().rev().find(|w| !w.private);
        let own = last.and_then(|w| {
            let mut all = session.profiles.iter();
            all.find(|p| p.core.profile().id() == w.profile)
        });
        let own = own.or_else(|| session.profiles.first())?;
        (!own.core.private()).then(|| own.core.clone())
    }

    fn shell<R>(&self, cx: &App, ask: impl FnOnce(&zephium_shell::Shell) -> R) -> Option<R> {
        let app = self.window()?.app.upgrade()?;
        let shell = &app.read(cx).shell;
        Some(ask(shell.read(cx)))
    }
}

/// Holds one more picture, and starts anew when there are too many.
fn hold(all: &Pictures, name: String, picture: RenderImage, most: usize) {
    let mut all = all.borrow_mut();
    if all.len() >= most {
        all.clear();
    }
    all.insert(name, Arc::new(picture));
}

impl Launch {
    /// The profile's own way to keep things, and where they are kept.
    fn over(&self) -> Option<Over> {
        self.core()?.profile().over()
    }

    /// Does it where the person's things are, without a window.
    fn keep<F>(&self, cx: &App, does: impl FnOnce(Over, Scope) -> F + Send + 'static) -> Task<bool>
    where
        F: Future<Output = bool> + Send + 'static,
    {
        let (Some(over), scope) = (self.over(), self.scope.get()) else {
            return Task::ready(false);
        };
        cx.background_spawn(async move {
            let scope = match scope {
                Some(scope) => Some(scope),
                None => over.scope().await,
            };
            let Some(scope) = scope else { return false };
            does(over, scope).await
        })
    }

    /// The bookmark of this page is made or taken away.
    fn bookmark(&self, of: Found, wanted: bool, cx: &App) -> Task<bool> {
        use zephium_host::bookmarks::BookmarkAsk;
        let (Some(core), Some(url)) = (self.core(), of.url) else {
            return Task::ready(false);
        };
        let ask = move |ask| core.profile().bookmarks.ask(ask).ok();
        let first = if wanted {
            BookmarkAsk::Add {
                parent: None,
                title: of.name,
                url: url.clone(),
            }
        } else {
            BookmarkAsk::Current(url.clone())
        };
        let core = self.core();
        let Some(first) = ask(first) else {
            return Task::ready(false);
        };
        cx.spawn(async move |_| {
            let done = matches!(first.await, Ok(Ok(_)));
            let Some(core) = core.filter(|_| done && !wanted) else {
                return done;
            };
            let bookmarks = &core.profile().bookmarks;
            let current = bookmarks.latest().value.current.clone();
            let id = current.filter(|(of, _)| *of == url).and_then(|(_, id)| id);
            let Some(id) = id else { return false };
            match bookmarks.ask(BookmarkAsk::Remove(id)) {
                Ok(gone) => matches!(gone.await, Ok(Ok(_))),
                Err(_) => false,
            }
        })
    }

    /// Takes every visit of this page out of history.
    fn forget(&self, url: String, cx: &App) -> Task<bool> {
        use zephium_host::history::HistoryAsk;
        let Some(core) = self.core() else {
            return Task::ready(false);
        };
        let gone = core.profile().history.ask(HistoryAsk::RemovePage {
            url,
            start: 0,
            end: jiff::Timestamp::now().as_second() + 60,
        });
        settles(gone, cx)
    }

    /// Opens a window that does it, for what only a window can.
    fn open_for(&self, deed: Option<Deed>, request: Request, cx: &mut App) {
        let Some(state) = self.desktop.upgrade() else {
            return;
        };
        let desktop = Desktop(state);
        desktop.0.borrow_mut().deeds.extend(deed);
        cx.spawn(async move |cx| desktop.request(request, None, cx).await)
            .detach();
    }
}

fn settles(asked: Result<zephium_host::owner::Receipt, &'static str>, cx: &App) -> Task<bool> {
    match asked {
        Ok(done) => cx.background_spawn(async move { matches!(done.await, Ok(Ok(_))) }),
        Err(_) => Task::ready(false),
    }
}

impl Around for Launch {
    fn private(&self) -> bool {
        self.private_origin.is_some()
    }

    fn mind(&self) -> Arc<Mind> {
        let mind = self.core().map(|core| core.profile().memory.latest());
        mind.map(|state| state.value.clone()).unwrap_or_default()
    }

    fn refresh(&self, cx: &App) {
        if self.private() {
            return;
        }
        let here = self.shell(cx, |shell| shell.over_scope());
        if let Some(scope) = here {
            self.scope.set(Some(scope));
        }
        if let (Some(core), Some(scope)) = (self.core(), self.scope.get()) {
            let _ = core.profile().memory.ask(MemoryAsk::Read(scope));
        }
    }

    fn reader(&self) -> Option<Rc<Reader>> {
        let core = self.core()?;
        let (id, settings) = (core.profile().id(), core.profile().settings.latest());
        let mut kept = self.reader.borrow_mut();
        if let Some((revision, owner, reader)) = kept.as_ref()
            && (*revision, *owner) == (settings.revision, id)
        {
            return Some(reader.clone());
        }
        let made = Rc::new(reader(id, &settings.value));
        *kept = Some((settings.revision, id, made.clone()));
        Some(made)
    }

    fn room(&self, id: WorkspaceId) -> Option<String> {
        let mind = self.mind();
        let key = What::Workspace(id).key()?;
        mind.named.at(&key).map(|room| room.name.clone())
    }

    fn here(&self, cx: &App) -> Here {
        let core = self.core();
        let profile = core.as_ref().map(|core| core.profile());
        let sites = profile.map(|p| p.controls.latest().value.clone());
        let front = self.shell(cx, |shell| shell.over_front());
        let (page, focus) = front.unwrap_or_default();
        Here {
            settings: profile
                .map(|p| p.settings.latest().value.clone())
                .unwrap_or_default(),
            blocking: sites.as_ref().is_some_and(|s| s.enabled),
            paused: sites.map_or_else(|| Arc::new([]) as _, |s| s.exceptions.clone()),
            space: self.scope.get().map(|scope| scope.space),
            page,
            note: self.shell(cx, |shell| shell.over_note()).flatten(),
            focus,
        }
    }

    fn change(&self, change: Change, cx: &mut App) -> Option<Task<bool>> {
        if self.private() {
            return Some(Task::ready(false));
        }
        let core = self.core()?;
        let profile = core.profile();
        Some(match change {
            Change::Set(set) => {
                use zephium_host::settings::SettingChange;
                let asked: Result<Vec<_>, _> = set
                    .into_iter()
                    .map(|(what, value)| profile.settings.ask(SettingChange::Set(what, value)))
                    .collect();
                let Ok(asked) = asked else {
                    return Some(Task::ready(false));
                };
                // Without a window nobody else puts a new look on.
                let bare = self.window().is_none();
                let space = self.scope.get().map(|scope| scope.space);
                cx.spawn(async move |cx| {
                    for done in asked {
                        if !matches!(done.await, Ok(Ok(_))) {
                            return false;
                        }
                    }
                    if bare {
                        let settings = core.profile().settings.latest().value.clone();
                        cx.update(|cx| zephium_shell::launcher::wear(&settings, space, cx));
                    }
                    true
                })
            }
            Change::Site(ask) => {
                let here = !matches!(ask, zephium_host::sites::SiteAsk::Blocking(_));
                let done = settles(profile.controls.ask(ask), cx);
                let link = self.window();
                cx.spawn(async move |cx| {
                    let done = done.await;
                    if done
                        && here
                        && let Some(app) = link.and_then(|link| link.app.upgrade())
                    {
                        // It was loaded the other way.
                        cx.update(|cx| {
                            let shell = app.read(cx).shell.clone();
                            shell.update(cx, |shell, cx| shell.over_blocked(cx));
                        });
                    }
                    done
                })
            }
            Change::Clear(seconds) => settles(profile.history.ask(cleared(seconds)), cx),
            Change::Restore => settles(
                profile
                    .history
                    .ask(zephium_host::history::HistoryAsk::Restore),
                cx,
            ),
            Change::Focus(round) => {
                let Some(app) = self.window().and_then(|link| link.app.upgrade()) else {
                    // A round is kept by a window.
                    if round == Round::Start {
                        let start = Deed::Go(What::Command("focus"));
                        self.open_for(Some(start), Request::NewWindow, cx);
                    }
                    return None;
                };
                let shell = app.read(cx).shell.clone();
                shell.update(cx, |shell, cx| shell.over_focus(round, cx));
                Task::ready(true)
            }
            Change::Window(_)
            | Change::Settings(_)
            | Change::Computer(_)
            | Change::Pane(_)
            | Change::Copied
            | Change::ClearCopied => return None,
        })
    }

    fn picture(&self, page: &Found, cx: &App) -> Option<Arc<RenderImage>> {
        let open = match page.what {
            What::Card(_, card) => self.shell(cx, |shell| shell.over_picture(card)).flatten(),
            _ => None,
        };
        open.or_else(|| self.pages.borrow().get(page.url.as_ref()?).cloned())
    }

    fn find_picture(&self, url: &str, cx: &mut App) -> Task<bool> {
        let Some(over) = self.over() else {
            return Task::ready(false);
        };
        let (pages, url) = (self.pages.clone(), url.to_owned());
        cx.spawn(async move |_| {
            let Some(picture) = over.picture(url.clone()).await else {
                return false;
            };
            let picture = zephium_shell::media::glance(&picture);
            hold(&pages, url, picture, PAGES);
            true
        })
    }

    fn places(&self, cx: &App) -> Vec<Found> {
        if let Some(places) = self.shell(cx, |shell| shell.over_places()) {
            return places;
        }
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
        let places = mind.now.places.iter();
        places.filter_map(|url| sources.place(url)).collect()
    }

    fn site_icon(&self, site: &str, cx: &App) -> Option<Arc<RenderImage>> {
        self.shell(cx, |shell| shell.over_icon(site))
            .flatten()
            .or_else(|| self.sites.borrow().get(site).cloned())
    }

    fn find_site_icon(&self, url: &str, cx: &mut App) -> Task<bool> {
        if self.private() {
            return Task::ready(false);
        }
        let (Some(core), Some(site)) = (self.core(), zephium_shell::media::site(url)) else {
            return Task::ready(false);
        };
        let (icon, sites) = (core.stored_icon(url.to_owned()), self.sites.clone());
        cx.spawn(async move |_| {
            let mark = icon.await.and_then(zephium_shell::media::site_mark);
            let Some(mark) = mark else { return false };
            hold(&sites, site, mark, ICONS);
            true
        })
    }

    fn waits(&self, cx: &App) -> Vec<Question> {
        if let Some(waits) = self.shell(cx, |shell| shell.over_waits()) {
            return waits;
        }
        zephium_shell::launcher::waiting(&self.mind().now.waits)
    }

    fn due(&self, _: &App) -> Vec<Found> {
        due_today(&self.mind().now.due, today())
    }

    fn exchanged(&self, words: &str, cx: &mut App) -> Option<Task<Option<Quick>>> {
        if self.private() {
            return None;
        }
        use zephium_core::preferences::Preference;
        let core = self.core()?;
        if !(core.profile().settings.latest().value).enabled(Preference::CurrencyRates) {
            return None;
        }
        let (search, words) = (core.search(), words.to_owned());
        Some(cx.spawn(async move |_| {
            let amount = search.exchanged(&words).await?;
            Some(amount.quick(&words))
        }))
    }

    fn phrases(&self, words: &str, cx: &mut App) -> Option<Task<Vec<String>>> {
        if self.private() {
            return None;
        }
        let (search, words) = (self.core()?.search(), words.to_owned());
        Some(cx.spawn(async move |_| search.phrases(&words).await))
    }

    fn learn(&self, typed: &str, key: String) {
        if self.private() {
            return;
        }
        if let Some(core) = self.core() {
            let typed = typed.to_owned();
            let _ = core.profile().memory.ask(MemoryAsk::Picked { typed, key });
        }
    }

    fn worked_out(&self, words: String, value: String) {
        if self.private() {
            return;
        }
        if let Some(core) = self.core() {
            let ask = MemoryAsk::WorkedOut { words, value };
            let _ = core.profile().memory.ask(ask);
        }
    }

    fn give(&self, word: String, key: String, name: String) {
        if self.private() {
            return;
        }
        if let Some(core) = self.core() {
            let given = MemoryAsk::Give { word, key, name };
            let _ = core.profile().memory.ask(given);
        }
    }

    fn act(&self, deed: Deed, cx: &mut App) -> Option<Task<bool>> {
        use zephium_core::product::TaskChange;
        if self.private() {
            if !deed.allowed_in_private() {
                return Some(Task::ready(false));
            }
            let Some(link) = self.window() else {
                return Some(Task::ready(false));
            };
            return Desktop(self.desktop.upgrade()?).launched(&link, deed, cx);
        }
        let deed = match deed {
            // These are kept where the person's things are. No window is
            // opened, and none comes to the front.
            Deed::Note(words) => {
                return Some(self.keep(cx, async move |over, scope| over.note(scope, &words).await))
            }
            Deed::Task(words) => {
                let Some(task) = task_of(&words, today(), None) else {
                    return Some(Task::ready(false));
                };
                return Some(self.keep(cx, async move |over, scope| over.task(scope, task).await));
            }
            Deed::Behind(url) => {
                return Some(self.keep(cx, async move |over, scope| over.later(scope, url).await))
            }
            Deed::With(of, doing) => match (doing, &of.what) {
                (Doing::Write(words), What::Note(note)) => {
                    let note = *note;
                    return Some(self.keep(cx, async move |over, scope| {
                        over.add_to_note(scope, note, words).await
                    }));
                }
                (Doing::Write(words), What::Workspace(room)) => {
                    let room = *room;
                    let mind = self.mind();
                    let there = mind.pages.rooms.iter().find(|there| there.id == room);
                    let Some(space) = there.map(|there| there.space) else {
                        return Some(Task::ready(false));
                    };
                    return Some(self.keep(cx, async move |over, _| {
                        over.note_in(space, room, &words).await
                    }));
                }
                (Doing::Task(words), What::Workspace(room)) => {
                    let Some(task) = task_of(&words, today(), Some(*room)) else {
                        return Some(Task::ready(false));
                    };
                    return Some(
                        self.keep(cx, async move |over, scope| over.task(scope, task).await),
                    );
                }
                (doing @ (Doing::Done | Doing::Day(_)), What::Task(task)) => {
                    let task = *task;
                    let change = match doing {
                        Doing::Day(day) => TaskChange::Day(Some(day)),
                        _ => TaskChange::Complete,
                    };
                    return Some(self.keep(cx, async move |over, scope| {
                        over.change_task(scope, task, change).await
                    }));
                }
                (Doing::Bookmark(wanted), _) => return Some(self.bookmark(*of, wanted, cx)),
                (Doing::Forget, _) => {
                    let Some(url) = of.url else {
                        return Some(Task::ready(false));
                    };
                    return Some(self.forget(url, cx));
                }
                (Doing::NewWindow, what) => {
                    self.open_for(Some(Deed::Go(what.clone())), Request::NewWindow, cx);
                    return None;
                }
                (doing, _) => Deed::With(of, doing),
            },
            Deed::Go(What::Command("window.newPrivate")) if self.window().is_none() => {
                self.open_for(None, Request::Private(None), cx);
                return None;
            }
            deed => deed,
        };
        match self.window() {
            Some(link) => Desktop(self.desktop.upgrade()?).launched(&link, deed, cx),
            None => {
                self.open_for(Some(deed), Request::NewWindow, cx);
                None
            }
        }
    }
}

/// The launcher hears when the person's things were read again.
fn follow(panel: &Panel, core: &CardHost, cx: &mut App) {
    #[cfg(not(windows))]
    panel.ready(cx);
    let mut read = core.profile().memory.feed();
    let news = panel.clone();
    cx.spawn(async move |cx| {
        while read.changed().await.is_ok() {
            cx.update(|cx| news.news(cx));
        }
    })
    .detach();
}

#[cfg(windows)]
struct PendingLauncher {
    first: gpui::AnyWindowHandle,
    read: Box<dyn FnOnce(&mut App)>,
}

#[cfg(windows)]
impl gpui::Global for PendingLauncher {}

impl Desktop {
    pub(super) fn install_launcher(
        &self,
        core: &CardHost,
        first: gpui::AnyWindowHandle,
        keys: bool,
        cx: &mut App,
    ) {
        let launch = Rc::new(Launch::new(self));
        let panel = Panel::new(launch.clone(), Computer::default());
        follow(&panel, core, cx);
        #[cfg(windows)]
        {
            let warm = panel.clone();
            cx.set_global(PendingLauncher {
                first,
                read: Box::new(move |cx| warm.ready(cx)),
            });
        }
        #[cfg(not(windows))]
        let _ = first;
        if !keys {
            return;
        }
        // Keep the origin immutable through asynchronous clipboard actions and
        // a second shortcut that switches the already open panel to history.
        let private = RefCell::new(None::<Panel>);
        zephium_shell::launcher::install(cx, move |command, cx| {
            let Some(desktop) = launch.desktop.upgrade() else {
                return;
            };
            let origin = {
                let Ok(state) = desktop.try_borrow() else {
                    return;
                };
                let Some(session) = &state.session else {
                    return;
                };
                if state.requests.is_closed() {
                    return;
                }
                let active = cx.active_window();
                session
                    .windows
                    .iter()
                    .find(|w| Some(w.handle) == active)
                    .or_else(|| session.windows.last())
                    .filter(|w| w.private)
                    .map(|w| w.profile)
            };
            if !panel.is_open() && !private.borrow().as_ref().is_some_and(Panel::is_open) {
                private.replace(origin.map(|id| {
                    let mut around = Launch::new(&Desktop(desktop));
                    around.private_origin = Some(id);
                    Panel::new(Rc::new(around), Computer::default())
                }));
            }
            let panel = private.borrow().clone().unwrap_or_else(|| panel.clone());
            if command == zephium_core::commands::CLIPBOARD {
                panel.toggle_copied(cx);
            } else {
                panel.toggle(cx);
            }
        });
    }

    /// Only the first window can consume this, and only once. Frame callbacks
    /// run before draw, so the second follows the frame requested by ready.
    #[cfg(windows)]
    pub(crate) fn launcher_after_ready(window: &gpui::Window, cx: &mut App) {
        if cx
            .try_global::<PendingLauncher>()
            .is_some_and(|p| p.first == window.window_handle())
        {
            let pending = cx.remove_global::<PendingLauncher>();
            window.on_next_frame(move |w, _| {
                w.on_next_frame(move |_, cx| (pending.read)(cx));
            });
        }
    }

    /// Does it in this window, and brings the window if that is where the
    /// person goes.
    pub(super) fn launched(&self, link: &Link, deed: Deed, cx: &mut App) -> Option<Task<bool>> {
        let goes = !matches!(deed, Deed::Answer(..));
        let done = link.handle.update(cx, |_, window, cx| {
            if goes {
                front(window, cx);
            }
            let app = link.app.upgrade()?;
            let shell = app.read(cx).shell.clone();
            shell.update(cx, |shell, cx| shell.over_act(deed, window, cx))
        });
        done.ok().flatten()
    }

    /// What was asked for while no window was open.
    pub(super) fn deliver_deeds(&self, link: &Link, cx: &mut App) {
        let deeds = std::mem::take(&mut self.0.borrow_mut().deeds);
        if deeds.is_empty() {
            return;
        }
        let (desktop, link) = (self.clone(), link.clone());
        // The window that is there now may be the one being updated.
        cx.defer(move |cx| {
            for deed in deeds {
                if let Some(kept) = desktop.launched(&link, deed, cx) {
                    kept.detach();
                }
            }
        });
    }
}

#[cfg(all(test, windows))]
#[gpui::test]
fn only_the_first_protected_frame_starts_the_launcher(cx: &mut gpui::TestAppContext) {
    let window = |cx: &mut gpui::TestAppContext| {
        cx.open_window(gpui::size(gpui::px(800.), gpui::px(600.)), |_, _| {
            gpui::EmptyView
        })
    };
    let first = window(cx);
    let other = window(cx);
    let reads = Rc::new(Cell::new(0));
    let count = reads.clone();
    cx.update(|cx| {
        cx.set_global(PendingLauncher {
            first: first.into(),
            read: Box::new(move |_| count.set(count.get() + 1)),
        })
    });
    other
        .update(cx, |_, w, cx| {
            Desktop::launcher_after_ready(w, cx);
            w.simulate_next_frame(cx);
            w.simulate_next_frame(cx);
        })
        .unwrap();
    first
        .update(cx, |_, w, cx| {
            w.simulate_next_frame(cx);
            w.simulate_next_frame(cx);
            assert_eq!(reads.get(), 0);
            Desktop::launcher_after_ready(w, cx);
            Desktop::launcher_after_ready(w, cx);
            w.simulate_next_frame(cx);
            assert_eq!(reads.get(), 0);
            w.simulate_next_frame(cx);
            assert_eq!(reads.get(), 1);
        })
        .unwrap();
}

#[test]
fn private_panel_cannot_fall_back_to_a_different_window() {
    let source = super::ProfileId::generate();
    assert!(Launch::accepts(Some(source), true, source));
    assert!(!Launch::accepts(Some(source), false, source));
    assert!(!Launch::accepts(
        Some(source),
        true,
        super::ProfileId::generate()
    ));
}
