//! What happens when a key is pressed that opens something from any app.

use super::*;
use zephium_host::own_keys::OwnKey;
use zephium_shell::launcher::{commands, key_found, thing, To};
use zephium_shell::outside;
use zephium_system::Before;

/// The last thing a key opened, and where the person was before.
struct Went {
    of: String,
    /// None when that was in Zephium.
    from: Option<Before>,
}

struct Keys {
    launch: Rc<Launch>,
    panel: Panel,
    /// The launcher over a private window. It keeps whose it is through
    /// everything that takes a moment, and when a second key turns it.
    private: RefCell<Option<Panel>>,
    went: RefCell<Option<Went>>,
}

pub(super) fn install(core: &CardHost, launch: Rc<Launch>, panel: Panel, cx: &mut App) {
    if cfg!(target_os = "macos") {
        let kept = core.profile().folders();
        // For a Mac every build that no team signed is another app, and it
        // would ask for that one while somebody types: what was answered to it
        // counts until it quits.
        let lasts = zephium_system::signed();
        let answers = if lasts {
            kept.read()
        } else {
            Default::default()
        };
        let keep = move |all: &_| !lasts || kept.write(all);
        zephium_shell::launcher::remember(cx, std::env::home_dir(), answers, keep);
    }
    let kept = core.profile().own_keys();
    let keymap = core.profile().settings.latest().value.keymap.clone();
    let table = kept.read(&keymap);
    #[cfg(all(windows, debug_assertions, feature = "check-app"))]
    let table = if let Some(part) = super::super::ready::checking() {
        let fixture = vec![OwnKey {
            of: zephium_host::own_keys::LAUNCHER.to_owned(),
            keys: "Ctrl+Alt+Shift+L".to_owned(),
            name: "Launcher".to_owned(),
            url: None,
            whose: None,
            gone: false,
        }];
        if part != "ready-probe" {
            zephium_shell::launcher::check_unregistered(cx, fixture, move |all| kept.write(all));
            return;
        }
        fixture
    } else {
        table
    };
    let keys = Rc::new(Keys {
        launch,
        panel,
        private: RefCell::default(),
        went: RefCell::default(),
    });
    let there = keys.clone();
    zephium_shell::launcher::install(
        cx,
        table,
        move |all| kept.write(all),
        move |own, cx| there.there(own, cx),
        move |own, cx| keys.pressed(own, cx),
    );
}

impl Keys {
    fn desktop(&self) -> Option<Desktop> {
        let state = self.launch.desktop.upgrade()?;
        let open = state
            .try_borrow()
            .is_ok_and(|s| s.session.is_some() && !s.requests.is_closed());
        open.then_some(Desktop(state))
    }

    /// The profile of the private window that is in front.
    fn private_in_front(&self, desktop: &Desktop, cx: &App) -> Option<super::super::ProfileId> {
        let state = desktop.0.borrow();
        let session = state.session.as_ref()?;
        let active = cx.active_window();
        let mut windows = session.windows.iter();
        windows
            .find(|w| Some(w.handle) == active)
            .or_else(|| session.windows.last())
            .filter(|w| w.private)
            .map(|w| w.profile)
    }

    fn over_private(&self, desktop: &Desktop, id: super::super::ProfileId) -> Rc<Launch> {
        let mut around = Launch::new(desktop);
        around.private_origin = Some(id);
        Rc::new(around)
    }

    fn pressed(&self, own: &OwnKey, cx: &mut App) {
        let Some(desktop) = self.desktop() else {
            return;
        };
        let elsewhere = own.whose.filter(|id| self.launch.whose() != Some(*id));
        if let Some(to) = To::of(own).filter(|_| elsewhere.is_none()) {
            return self.launcher(to, &desktop, cx);
        }
        let Some(what) = thing(own) else {
            return self.gone(own, cx);
        };
        self.put_away(cx);
        match what {
            What::App(id) => self.app(own, &id, cx),
            What::File(path) => {
                if std::path::Path::new(&path).exists() {
                    outside::open_file(&path);
                } else {
                    self.gone(own, cx);
                }
            }
            What::Command(id) => self.command(id, &desktop, cx),
            what => self.ours(own, what, elsewhere, &desktop, cx),
        }
    }

    /// Opens the launcher at one of its places.
    fn launcher(&self, to: To, desktop: &Desktop, cx: &mut App) {
        let open = |panel: &Panel| panel.is_open();
        let over_private = self.private.borrow().as_ref().is_some_and(open);
        if !self.panel.is_open() && !over_private {
            // Notes, tasks and questions are the person's own: with a private
            // window in front they are still where they always are.
            let of_window = matches!(to, To::Start | To::Copied | To::Command(_));
            let origin = self.private_in_front(desktop, cx).filter(|_| of_window);
            self.private.replace(
                origin.map(|id| Panel::new(self.over_private(desktop, id), Computer::default())),
            );
        }
        let private = self.private.borrow().clone();
        private.unwrap_or_else(|| self.panel.clone()).go(to, cx);
    }

    fn put_away(&self, cx: &mut App) {
        self.panel.put_away(cx);
        if let Some(private) = self.private.take() {
            private.put_away(cx);
        }
    }

    fn gone(&self, own: &OwnKey, cx: &mut App) {
        key_found(&own.of, false, cx);
        self.panel.go(To::Gone(own.name.clone()), cx);
    }

    /// Where the person was before this key brought them here, if it did.
    fn came_from(&self, own: &OwnKey) -> Option<Option<Before>> {
        let went = self.went.take().filter(|went| went.of == own.of);
        went.map(|went| went.from)
    }

    fn app(&self, own: &OwnKey, id: &str, cx: &mut App) {
        let now = Before::now();
        if now.as_ref().is_some_and(|now| now.id() == id) {
            let went = match self.came_from(own) {
                Some(Some(from)) => outside::go_back(&from),
                Some(None) => self.to_zephium(cx),
                None => false,
            };
            if !went {
                outside::hide(id);
            }
            return;
        }
        if self.panel.open_app(id).is_some() {
            self.went.replace(Some(Went {
                of: own.of.clone(),
                from: now,
            }));
            return;
        }
        // It may be newer than what was read last.
        let looked = self.panel.look_for_app(id, cx);
        let (panel, own, id) = (self.panel.clone(), own.clone(), id.to_owned());
        cx.spawn(async move |cx| {
            let there = looked.await;
            cx.update(|cx| {
                if there != Some(false) {
                    panel.open_app(&id);
                } else {
                    key_found(&own.of, false, cx);
                    panel.go(To::Gone(own.name), cx);
                }
            });
        })
        .detach();
    }

    fn to_zephium(&self, cx: &mut App) -> bool {
        let Some(link) = self.launch.window() else {
            return false;
        };
        let brought = link.handle.update(cx, |_, window, cx| front(window, cx));
        brought.is_ok()
    }

    /// Something of Zephium's own, in a window.
    fn ours(
        &self,
        own: &OwnKey,
        what: What,
        elsewhere: Option<super::super::ProfileId>,
        desktop: &Desktop,
        cx: &mut App,
    ) {
        let now = Before::now();
        let shown = now.is_none()
            && elsewhere.is_none()
            && (self.launch.shell(cx, |shell| shell.over_shows(&what))).unwrap_or(false);
        if shown {
            let back = match self.came_from(own) {
                Some(Some(from)) => outside::go_back(&from),
                _ => false,
            };
            if !back {
                // From one thing in Zephium to the one before it.
                let places = self.launch.places(cx);
                let before = places.into_iter().find(|place| place.key != what.key());
                if let Some(place) = before {
                    self.act(Deed::Go(place.what), cx);
                }
            }
            return;
        }
        self.went.replace(Some(Went {
            of: own.of.clone(),
            from: now,
        }));
        let deed = Deed::Go(what);
        let Some(id) = elsewhere else {
            return self.act(deed, cx);
        };
        let (there, window) = {
            let state = desktop.0.borrow();
            let Some(session) = &state.session else {
                return;
            };
            let mut windows = session.windows.iter().rev();
            let window = windows.find(|w| !w.private && w.profile == id).cloned();
            let known = session.profiles.iter().find(|p| !p.core.private());
            let known = known.map(|p| p.core.profile().profiles.latest());
            let there = known.is_none_or(|all| all.value.profiles.iter().any(|p| p.id == id));
            (there, window)
        };
        match window {
            Some(link) => {
                if let Some(done) = desktop.launched(&link, deed, cx) {
                    done.detach();
                }
            }
            None if there => self
                .launch
                .open_for(Some(deed), Request::Profile(None, id), cx),
            None => self.gone(own, cx),
        }
    }

    fn act(&self, deed: Deed, cx: &mut App) {
        if let Some(done) = self.launch.act(deed, cx) {
            done.detach();
        }
    }

    /// What is done at once. The rest is done in the launcher.
    fn command(&self, id: &'static str, desktop: &Desktop, cx: &mut App) {
        let private = self.private_in_front(desktop, cx);
        let private = private.map(|id| self.over_private(desktop, id));
        let around = private.unwrap_or_else(|| self.launch.clone());
        let here = around.here(cx);
        if commands::needs_page(id) && here.page.is_none() {
            return;
        }
        let deed = match commands::change(id, None, &here) {
            Some(Change::Window(id)) => Deed::Go(What::Command(id)),
            Some(Change::Settings(group)) => Deed::Settings(group),
            Some(Change::Pane(id)) => {
                outside::open_pane(id);
                return;
            }
            Some(Change::Computer(does)) => {
                let done = cx.background_spawn(async move { does() });
                return done.detach();
            }
            Some(change) => {
                if let Some(done) = around.change(change, cx) {
                    done.detach();
                }
                return;
            }
            None => return,
        };
        if let Some(done) = around.act(deed, cx) {
            done.detach();
        }
    }

    /// Whether what a key opens is still there, as far as that is known here.
    fn there(&self, own: &OwnKey, cx: &mut App) -> Task<Option<bool>> {
        let mine = own.whose.is_none_or(|id| self.launch.whose() == Some(id));
        match thing(own) {
            None => Task::ready(Some(false)),
            Some(What::App(id)) => Task::ready(self.panel.has_app(&id)),
            Some(What::File(path)) => {
                cx.background_spawn(async move { Some(std::path::Path::new(&path).exists()) })
            }
            Some(What::Workspace(id)) if mine => {
                let mind = self.launch.mind();
                let mut rooms = mind.pages.rooms.iter();
                let known = !mind.pages.rooms.is_empty();
                Task::ready(known.then(|| rooms.any(|room| room.id == id)))
            }
            Some(What::Note(id)) if mine => {
                let (book, at) = (self.launch.over(), self.launch.at());
                cx.background_spawn(async move {
                    let (_, scope) = at.await?;
                    book?.has_note(scope, id).await
                })
            }
            _ => Task::ready(None),
        }
    }
}
