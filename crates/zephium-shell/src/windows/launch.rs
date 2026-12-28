//! The launcher's way to Zephium. It asks the last window for what only a
//! window knows, and the profile itself for the rest, so it finds as much
//! when every window is closed.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use gpui::{App, RenderImage, Task};
use zephium_core::product::{CardId, WorkspaceId};
use zephium_find::words::Reader;
use zephium_find::{Found, Named, What};
use zephium_host::launch::Request;
use zephium_host::memory::{MemoryAsk, Mind};
use zephium_host::product::Scope;
use zephium_search::Quick;
use zephium_shell::launcher::{commands, reader, Around, Computer, Deed, Panel, Question};

use super::{front, CardHost, Desktop, Link, State};

#[cfg(feature = "measure")]
mod walk;

/// Site icons held for the next time.
const ICONS: usize = 200;

pub(super) struct Launch {
    desktop: Weak<RefCell<State>>,
    commands: Arc<Named>,
    /// What reads the words, and the settings it was made from.
    reader: RefCell<Option<(u64, zephium_core::ids::ProfileId, Rc<Reader>)>>,
    /// Where the last window was, for when none is open.
    scope: Cell<Option<Scope>>,
    sites: Rc<RefCell<std::collections::HashMap<String, Arc<RenderImage>>>>,
}

impl Launch {
    pub fn new(desktop: &Desktop) -> Self {
        Self {
            desktop: Rc::downgrade(&desktop.0),
            commands: Arc::new(commands()),
            reader: RefCell::new(None),
            scope: Cell::new(None),
            sites: Rc::default(),
        }
    }

    /// The last window that isn't private. A private one never tells the
    /// launcher anything.
    fn window(&self) -> Option<Link> {
        let state = self.desktop.upgrade()?;
        let state = state.borrow();
        let mut windows = state.session.as_ref()?.windows.iter().rev();
        windows.find(|w| !w.private).cloned()
    }

    fn core(&self) -> Option<Rc<CardHost>> {
        let state = self.desktop.upgrade()?;
        let state = state.borrow();
        let session = state.session.as_ref()?;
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

impl Around for Launch {
    fn mind(&self) -> Arc<Mind> {
        let mind = self.core().map(|core| core.profile().memory.latest());
        mind.map(|state| state.value.clone()).unwrap_or_default()
    }

    fn refresh(&self, cx: &App) {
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

    fn commands(&self) -> Arc<Named> {
        self.commands.clone()
    }

    fn picture(&self, card: CardId, cx: &App) -> Option<Arc<RenderImage>> {
        self.shell(cx, |shell| shell.over_picture(card)).flatten()
    }

    fn places(&self, cx: &App) -> Vec<Found> {
        self.shell(cx, |shell| shell.over_places())
            .unwrap_or_default()
    }

    fn site_icon(&self, site: &str, cx: &App) -> Option<Arc<RenderImage>> {
        self.shell(cx, |shell| shell.over_icon(site))
            .flatten()
            .or_else(|| self.sites.borrow().get(site).cloned())
    }

    fn find_site_icon(&self, url: &str, cx: &mut App) -> Task<bool> {
        let (Some(core), Some(site)) = (self.core(), zephium_shell::media::site(url)) else {
            return Task::ready(false);
        };
        let (icon, sites) = (core.stored_icon(url.to_owned()), self.sites.clone());
        cx.spawn(async move |_| {
            let mark = icon.await.and_then(zephium_shell::media::site_mark);
            let Some(mark) = mark else { return false };
            let mut sites = sites.borrow_mut();
            if sites.len() == ICONS {
                sites.clear();
            }
            sites.insert(site, Arc::new(mark));
            true
        })
    }

    fn waits(&self, cx: &App) -> Vec<Question> {
        self.shell(cx, |shell| shell.over_waits())
            .unwrap_or_default()
    }

    fn due(&self, cx: &App) -> Vec<Found> {
        self.shell(cx, |shell| shell.over_due()).unwrap_or_default()
    }

    fn exchanged(&self, words: &str, cx: &mut App) -> Option<Task<Option<Quick>>> {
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
        let (search, words) = (self.core()?.search(), words.to_owned());
        Some(cx.spawn(async move |_| search.phrases(&words).await))
    }

    fn learn(&self, typed: &str, key: String) {
        if let Some(core) = self.core() {
            let typed = typed.to_owned();
            let _ = core.profile().memory.ask(MemoryAsk::Picked { typed, key });
        }
    }

    fn act(&self, deed: Deed, cx: &mut App) -> Option<Task<bool>> {
        let desktop = Desktop(self.desktop.upgrade()?);
        if let Some(link) = self.window() {
            return desktop.launched(&link, deed, cx);
        }
        desktop.0.borrow_mut().deeds.push(deed);
        cx.spawn(async move |cx| desktop.request(Request::NewWindow, None, cx).await)
            .detach();
        None
    }
}

/// The launcher hears when the person's things were read again.
fn follow(panel: &Panel, core: &CardHost, cx: &mut App) {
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

impl Desktop {
    pub(super) fn install_launcher(&self, core: &CardHost, cx: &mut App) {
        let panel = Panel::new(Rc::new(Launch::new(self)), Computer::default());
        follow(&panel, core, cx);
        zephium_shell::launcher::install(cx, move |cx| panel.toggle(cx));
    }

    /// Does it in this window, and brings the window if that is where the
    /// person goes.
    pub(super) fn launched(&self, link: &Link, deed: Deed, cx: &mut App) -> Option<Task<bool>> {
        let goes = !matches!(
            deed,
            Deed::Behind(_)
                | Deed::Note(_)
                | Deed::Task(_)
                | Deed::Answer(..)
                | Deed::Go(What::NewTask(_))
        );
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
