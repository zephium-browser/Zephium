//! An extension's own pages. They are pages like any other; what is special
//! is whose they are, when they may come to the front, and that they need
//! their extension to run.
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{Context, SharedString, Window};
use zephium_core::{
    extensions::ExtensionBrowserRequestId, ids::ExtensionInstallId, navigation::extension_page,
};
use zephium_host::extensions::{Extension, ExtensionAsk};
use zephium_ui::{
    parts::{Button, ButtonKind, Halt, Tone},
    sign::Sign,
};

use super::{board, services::Decision, Shell};
use crate::model::{Ask, CardId};

/// An extension greets within this time of its start, asked by nobody.
const GREETS: Duration = Duration::from_secs(30);
/// What an extension opens this soon after its button was pressed was wanted.
const WANTED: Duration = Duration::from_secs(30);
/// How long a press on a page can take to become a new page.
const PRESSED: Duration = Duration::from_secs(2);
/// A start this short needs no words.
const STARTS: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(super) struct Known {
    /// Since when each one runs. One the person used no longer greets.
    started: HashMap<ExtensionInstallId, Option<Instant>>,
    asked: Option<(ExtensionInstallId, Instant)>,
    /// Pages that opened behind; their extension can't bring them up at once.
    behind: Vec<(CardId, Instant)>,
    icons: HashMap<String, Option<PathBuf>>,
    changed: Option<Instant>,
}

impl Shell {
    pub(super) fn extensions_changed(
        &mut self,
        installed: &[Extension],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = Instant::now();
        let own = &mut self.services.own;
        own.changed = Some(now);
        own.started
            .retain(|id, _| installed.iter().any(|e| e.install == *id && e.running));
        let mut woken = Vec::new();
        for e in installed.iter().filter(|e| e.running) {
            own.started.entry(e.install).or_insert_with(|| {
                woken.push(e.id.clone());
                // A press before this start asked for nothing it opens now.
                own.asked = own.asked.filter(|(id, _)| *id != e.install);
                Some(now)
            });
        }
        if !woken.is_empty() {
            self.pages
                .borrow_mut()
                .wake_own(&|id| woken.iter().any(|w| w == id));
            self.canvas.update(cx, |_, cx| cx.notify());
        }
        if installed.iter().any(|e| e.enabled && !e.running) {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(STARTS).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }

        let mut gone = Vec::new();
        let mut read = Vec::new();
        {
            let mut board = self.board.borrow_mut();
            board.extensions.retain(|id, _| {
                let stays = installed.iter().any(|e| e.id == *id);
                if !stays {
                    gone.push(id.clone());
                }
                stays
            });
            for e in installed {
                board
                    .extensions
                    .entry(e.id.clone())
                    .or_insert_with(|| board::Extension {
                        name: SharedString::default(),
                        icon: None,
                    })
                    .name = e.name.clone().into();
                if self.services.own.icons.get(&e.id) != Some(&e.icon) {
                    self.services.own.icons.insert(e.id.clone(), e.icon.clone());
                    read.push((e.id.clone(), e.icon.clone()));
                }
            }
        }
        for (id, file) in read {
            let icon = cx.background_executor().spawn(async move {
                let bytes = std::fs::read(file?).ok()?;
                crate::media::decode(&bytes, 64).map(Arc::new)
            });
            cx.spawn(async move |this, cx| {
                let icon = icon.await;
                let _ = this.update(cx, |this, cx| {
                    if let Some(e) = this.board.borrow_mut().extensions.get_mut(&id)
                        && let Some(old) = std::mem::replace(&mut e.icon, icon)
                    {
                        cx.drop_image(old, None);
                    }
                    this.canvas.update(cx, |_, cx| cx.notify());
                    cx.notify();
                });
            })
            .detach();
        }
        // Its pages go with an extension that was removed.
        let left: Vec<_> = self
            .cards()
            .iter()
            .filter(|c| {
                self.store
                    .address(c.id)
                    .and_then(extension_page)
                    .is_some_and(|id| gone.contains(&id))
            })
            .map(|c| c.id)
            .collect();
        self.services.own.icons.retain(|id, _| !gone.contains(id));
        self.remove(left, window, cx);
        cx.notify();
    }

    /// The person used this extension: what it opens now is wanted.
    pub(super) fn asked_extension(&mut self, install: ExtensionInstallId) {
        let own = &mut self.services.own;
        own.asked = Some((install, Instant::now()));
        if let Some(greets) = own.started.get_mut(&install) {
            *greets = None;
        }
    }

    /// The extension whose own page is in front.
    pub(super) fn own_page(&self) -> Option<String> {
        let id = self.open_page_id()?;
        extension_page(&self.page_address(id)?)
    }

    /// Whether what this extension opens belongs in front of the person.
    fn wanted(&self, by: &str) -> bool {
        let own = &self.services.own;
        let view = self.store.link.latest();
        let Some(e) = view.extensions.value.installed.iter().find(|e| e.id == by) else {
            return false;
        };
        // One that opens a page before its start was heard of only just started.
        let started = own.started.get(&e.install);
        let asked = own.asked.filter(|(id, _)| *id == e.install);
        if started.is_some() && asked.is_some_and(|(_, at)| at.elapsed() < WANTED) {
            return true;
        }
        let greets = match started {
            Some(at) => at.is_some_and(|at| at.elapsed() < GREETS),
            None => true,
        };
        // In a page of its own the person is with it, unless it only greets.
        let with = self.own_page().as_deref() == Some(by);
        let pressed = zephium_page_surface::last_press().is_some_and(|ago| ago < PRESSED);
        if greets {
            with && pressed
        } else {
            with || pressed
        }
    }

    pub(super) fn stays_behind(&self, id: CardId) -> bool {
        let behind = &self.services.own.behind;
        behind
            .iter()
            .any(|(card, at)| *card == id && at.elapsed() < GREETS)
    }

    /// An extension opens pages freely, as the person agreed when they added
    /// it. Each is a page of this workspace they can close or undo, and only
    /// one they asked for takes the front.
    pub(super) fn extension_open(
        &mut self,
        request: ExtensionBrowserRequestId,
        by: Option<Arc<str>>,
        opener: Option<CardId>,
        address: Arc<str>,
        active: bool,
        cx: &mut Context<Self>,
    ) {
        use zephium_core::product::{Intent, Open, Origin};
        let Some(main) = self.pages.borrow().main.clone() else {
            return;
        };
        let front = active && by.as_ref().is_none_or(|by| self.wanted(by));
        let owner = main.clone();
        let reply = Decision(Some(Box::new(move |card| {
            owner.borrow().answer_extension_open(request, card)
        })));
        let url = address.to_string();
        let (content, origin) = if extension_page(&url).is_some() {
            let title = String::new();
            (Open::Extension { url, title }, Origin::Field)
        } else {
            let title = String::new();
            // As one opened beside a page, it has the person's session. From
            // outside it would load without, and the extension not see it.
            let origin = opener.map_or(Origin::Field, Origin::Card);
            (Open::Page { url, title }, origin)
        };
        self.then_page(
            Ask::Edit(Intent::Open { content, origin }),
            front,
            move |this, done, w, cx| {
                let card = done
                    .and_then(|d| d.card)
                    .filter(|id| this.card(*id).is_some());
                if let Some(id) = card {
                    this.store
                        .link
                        .prepare_page(&mut main.borrow_mut(), id, None);
                    if front {
                        this.show_page(id, w, cx)
                    } else if active && let Some(by) = &by {
                        this.opened_behind(id, by, cx)
                    }
                }
                reply.answer(card);
            },
        );
        cx.notify();
    }

    fn opened_behind(&mut self, id: CardId, by: &str, cx: &mut Context<Self>) {
        let behind = &mut self.services.own.behind;
        behind.retain(|(_, at)| at.elapsed() < GREETS);
        behind.push((id, Instant::now()));
        let name = self.board.borrow().site_words(by);
        let show = move |s: &mut Self, w: &mut Window, cx: &mut Context<Self>| {
            s.services.own.behind.retain(|(card, _)| *card != id);
            s.show_page(id, w, cx);
        };
        self.say(
            Sign::Extensions,
            format!("{name} opened a page."),
            Some(("Show", std::rc::Rc::new(show))),
            cx,
        );
    }

    /// Its options, on the card that already shows them if there is one.
    pub(super) fn open_options(
        &mut self,
        install: ExtensionInstallId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use zephium_core::product::{Intent, Open, Origin};
        let view = self.store.link.latest();
        let mut installed = view.extensions.value.installed.iter();
        let Some(e) = installed.find(|e| e.install == install && e.running) else {
            return;
        };
        let Some(url) = e.options.clone() else { return };
        self.asked_extension(install);
        let whole = |url: &str| url.split(['#', '?']).next().map(str::to_owned);
        let shown = self.cards().iter().map(|c| c.id).find(|id| {
            let now = self.page_state(*id).map(|p| p.url.as_str());
            let now = now.filter(|u| !u.is_empty());
            now.or_else(|| self.store.address(*id)).map(whole) == Some(whole(&url))
        });
        if let Some(id) = shown {
            return self.show_page(id, window, cx);
        }
        let content = Open::Extension {
            url,
            title: e.name.clone(),
        };
        let origin = Origin::Field;
        self.then(
            Ask::Edit(Intent::Open { content, origin }),
            move |this, done, w, cx| match done.and_then(|d| d.card) {
                Some(id) => this.show_page(id, w, cx),
                None => this.notice("Couldn’t open its options. Try again.", cx),
            },
        );
        cx.notify();
    }

    /// Says why an extension's page has nothing to show while its extension
    /// doesn't run, and offers the way out.
    pub(super) fn own_page_waits(
        &self,
        card: CardId,
        address: &str,
        cx: &Context<Self>,
    ) -> Option<Halt> {
        let id = extension_page(address)?;
        let view = &self.everyday.view.as_ref()?.extensions.value;
        let close = |kind| {
            Button::new("halt-close", "Close page")
                .kind(kind)
                .on_press(self.on_shell(cx, move |s, w, cx| s.remove(vec![card], w, cx)))
        };
        let ask = |name: &'static str, ask: ExtensionAsk| {
            let ask = std::cell::Cell::new(Some(ask));
            Button::new("halt-first", name)
                .kind(ButtonKind::Main)
                .on_press(self.on_shell(cx, move |s, _, cx| {
                    if let Some(ask) = ask.take() {
                        s.extend(ask, cx)
                    }
                }))
        };
        let Some(e) = view.installed.iter().find(|e| e.id == id) else {
            return Some(
                Halt::new(
                    "halt",
                    Sign::Extensions,
                    "This page’s extension is gone",
                    "It was removed from Zephium, and its page can’t open without it.",
                )
                .action(close(ButtonKind::Main)),
            );
        };
        if e.running {
            return None;
        }
        Some(if !e.enabled {
            Halt::new(
                "halt",
                Sign::Extensions,
                format!("{} is turned off", e.name),
                "Turn it on to use its page again.",
            )
            .action(ask("Turn on", ExtensionAsk::Enable(e.install, true)))
            .aside(close(ButtonKind::Bare))
        } else if e.failure.is_some() {
            Halt::new(
                "halt",
                Sign::Wrong,
                format!("{} couldn’t start", e.name),
                "Its page needs it to run. Try again, or turn it off and look for an update.",
            )
            .tone(Tone::Bad)
            .action(ask("Try again", ExtensionAsk::Retry(e.install)))
            .aside(close(ButtonKind::Bare))
        } else {
            let since = self.services.own.changed?;
            if since.elapsed() < STARTS {
                return None;
            }
            Halt::new(
                "halt",
                Sign::Extensions,
                format!("{} is starting", e.name),
                "Its page opens as soon as it is ready.",
            )
        })
    }
}
