//! From an extension's page in the store to having it: Zephium's own button
//! stands there, and one question says what the extension may do.
use super::Shell;
use crate::model::CardId;
use gpui::{
    div, AnyElement, Context, InteractiveElement as _, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled, Window,
};
use std::{path::Path, rc::Rc, sync::Arc};
use zephium_core::{
    ids::ExtensionInstallId,
    ports::engine::{Engine as _, StoreButton, StoreButtonState},
};
use zephium_host::extensions::{blocks_ads, listing, Extension, ExtensionAsk, Review};
use zephium_ui::{
    parts::{Ask, Button, ButtonKind, Typed as _},
    sign::Sign,
    tokens::{size, space, text, ActiveLook as _},
};

#[derive(Default)]
pub(super) struct StorePage {
    offered: Option<(CardId, StoreButton)>,
    /// What was pressed, until it is there or let go.
    pressed: Option<Pressed>,
    /// The answer the keyboard would give.
    yes: bool,
    picture: Option<(String, Option<Arc<gpui::RenderImage>>)>,
}

struct Pressed {
    /// Its page in the store, or none where it was asked for in the place of
    /// all extensions.
    card: Option<CardId>,
    id: String,
    step: Step,
    /// It takes the place of one that is here.
    renews: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Step {
    Reading,
    Asking,
    Adding,
    /// Of exactly this copy: one added again meanwhile is another.
    Removing(ExtensionInstallId),
}

pub(super) enum StoreAsks<'a> {
    Add(&'a Review),
    Remove(&'a Extension),
}

/// What it can't do here, as a sentence about this browser.
fn in_zephium(limit: &str) -> String {
    let mut rest = limit.chars();
    let first = rest.next().map(|c| c.to_ascii_lowercase());
    let it = if limit.starts_with("Can") { " it" } else { "," };
    let rest = rest.as_str();
    format!("In Zephium{it} {}{rest}.", first.unwrap_or_default())
}

impl Shell {
    /// The button follows the page in front and what is installed.
    pub(super) fn offer_in_store(&mut self, page: Option<CardId>) {
        let offer = page.and_then(|card| {
            let id = listing(&self.page_state(card)?.url)?;
            let view = &self.everyday.view.as_ref()?.extensions.value;
            let here = view.installed.iter().any(|e| e.id == id);
            let pressed = self.services.store.pressed.as_ref();
            let (state, label) = match pressed.filter(|p| p.id == id).map(|p| p.step) {
                Some(Step::Reading) => (StoreButtonState::Adding, "Looking at it…"),
                Some(Step::Adding) => (StoreButtonState::Adding, "Adding…"),
                _ if here => (StoreButtonState::Remove, "Remove from Zephium"),
                _ => (StoreButtonState::Add, "Add to Zephium"),
            };
            let button = StoreButton {
                extension: id,
                state,
                label: label.into(),
            };
            Some((card, button))
        });
        if self.services.store.offered == offer {
            return;
        }
        if let Some((card, button)) = &offer {
            let Some(main) = self.pages.borrow().main.clone() else {
                return;
            };
            let main = main.borrow();
            let Some(item) = main.resident(*card).map(|p| p.item) else {
                return;
            };
            main.engine.show_store_button(item, button.clone());
        }
        self.services.store.offered = offer;
    }

    /// The package of this one is being read for its question.
    pub(super) fn store_reads(&self, id: &str) -> bool {
        let pressed = self.services.store.pressed.as_ref();
        pressed.is_some_and(|p| p.id == id && matches!(p.step, Step::Reading | Step::Adding))
    }

    /// Reads a package and asks, from the place of all extensions. `id` is
    /// empty where only the package knows it.
    pub(super) fn review_extension(
        &mut self,
        id: String,
        ask: ExtensionAsk,
        cx: &mut Context<Self>,
    ) {
        if self.services.store.pressed.is_some() {
            return;
        }
        self.services.store.yes = true;
        self.services.store.pressed = Some(Pressed {
            card: None,
            id,
            step: Step::Reading,
            renews: false,
        });
        self.store_ask(ask, Step::Reading, cx);
        cx.notify();
    }

    pub(super) fn ask_remove(
        &mut self,
        id: String,
        install: ExtensionInstallId,
        cx: &mut Context<Self>,
    ) {
        if self.services.store.pressed.is_none() {
            self.services.store.yes = false;
            self.services.store.pressed = Some(Pressed {
                card: None,
                id,
                step: Step::Removing(install),
                renews: false,
            });
            cx.notify();
        }
    }

    pub(super) fn store_pressed(
        &mut self,
        card: CardId,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = &self.everyday.view else {
            return;
        };
        if self.services.store.pressed.is_some() || !self.on_listing(card, &id) {
            return;
        }
        let mut installed = view.extensions.value.installed.iter();
        let here = installed.find(|e| e.id == id).map(|e| e.install);
        self.services.store.yes = here.is_none();
        self.services.store.pressed = Some(Pressed {
            card: Some(card),
            id: id.clone(),
            step: here.map_or(Step::Reading, Step::Removing),
            renews: false,
        });
        // The answer is given here, so the keyboard comes here too.
        self.pages.borrow_mut().blur(card, &self.focus, window, cx);
        if here.is_none() {
            let listing = format!("https://chromewebstore.google.com/detail/{id}");
            self.store_ask(ExtensionAsk::ReviewListing(listing), Step::Reading, cx);
        }
        cx.notify();
    }

    /// The question as it stands once the package was read.
    #[cfg(test)]
    pub(super) fn store_picture_of(&mut self, card: Option<CardId>, id: &str) {
        self.services.store = StorePage {
            pressed: Some(Pressed {
                card,
                id: id.into(),
                step: Step::Asking,
                renews: false,
            }),
            yes: true,
            ..Default::default()
        };
    }

    fn on_listing(&self, card: CardId, id: &str) -> bool {
        self.open_page_id() == Some(card)
            && self
                .page_state(card)
                .and_then(|p| listing(&p.url))
                .is_some_and(|on| on == id)
    }

    fn store_ask(&mut self, ask: ExtensionAsk, during: Step, cx: &mut Context<Self>) {
        self.browse_then(
            zephium_host::contract::Ask::Extension(ask),
            move |this, done, cx| {
                let view = this
                    .everyday
                    .view
                    .as_ref()
                    .map(|v| v.extensions.value.clone());
                let failed = done.err().or(view.as_ref().and_then(|v| v.dispatch_error));
                let store = &mut this.services.store;
                let Some(pressed) = store.pressed.take_if(|p| p.step == during) else {
                    return;
                };
                if let Some(words) = failed {
                    this.notice(words, cx);
                    return;
                }
                if during == Step::Reading {
                    let review = view.as_ref().and_then(|v| v.review.as_ref());
                    store.pressed = Some(Pressed {
                        step: Step::Asking,
                        renews: review.is_some_and(|r| r.replaces),
                        id: review.map_or(pressed.id, |r| r.id.clone()),
                        card: pressed.card,
                    });
                    return;
                }
                let mut installed = view.iter().flat_map(|v| &v.installed);
                let Some(one) = installed.find(|e| e.id == pressed.id) else {
                    return;
                };
                let install = one.install;
                let pin = Rc::new(
                    move |s: &mut Shell, _: &mut Window, cx: &mut Context<Shell>| {
                        s.extend(ExtensionAsk::Pin(install, true), cx)
                    },
                );
                this.say(
                    Sign::Extensions,
                    if pressed.renews {
                        format!("{} is up to date.", one.name)
                    } else {
                        format!("{} is added.", one.name)
                    },
                    (!one.pinned).then_some(("Pin to the page bar", pin as _)),
                    cx,
                );
            },
            cx,
        );
    }

    pub(super) fn store_answer(&mut self, yes: bool, cx: &mut Context<Self>) {
        let view = self
            .everyday
            .view
            .as_ref()
            .map(|v| v.extensions.value.clone());
        let store = &mut self.services.store;
        let Some(pressed) = store.pressed.take() else {
            return;
        };
        let review = view
            .iter()
            .filter_map(|v| v.review.as_ref())
            .find(|r| r.id == pressed.id)
            .map(|r| r.ticket);
        match (pressed.step, review) {
            (Step::Asking, Some(ticket)) if yes => {
                store.pressed = Some(Pressed {
                    step: Step::Adding,
                    ..pressed
                });
                self.store_ask(ExtensionAsk::Confirm(ticket), Step::Adding, cx);
            }
            (Step::Asking, Some(ticket)) => self.extend(ExtensionAsk::Cancel(ticket), cx),
            (Step::Removing(install), _) if yes => {
                self.extend(ExtensionAsk::Uninstall(install), cx)
            }
            // Work already asked for goes on, and says how it ended.
            (Step::Reading | Step::Adding, _) => store.pressed = Some(pressed),
            _ => {}
        }
        cx.notify();
    }

    pub(super) fn store_asks(&self) -> bool {
        let asks = |p: &Pressed| matches!(p.step, Step::Asking | Step::Removing(_));
        self.services.store.pressed.as_ref().is_some_and(asks)
    }

    pub(super) fn store_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        if !self.store_asks() {
            return false;
        }
        match key {
            "tab" | "left" | "right" => self.services.store.yes = !self.services.store.yes,
            "escape" => self.store_answer(false, cx),
            "enter" | "space" => self.store_answer(self.services.store.yes, cx),
            _ => return false,
        }
        cx.notify();
        true
    }

    pub(super) fn store_sheet(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let pressed = self.services.store.pressed.as_ref()?;
        let (card, step, id) = (pressed.card, pressed.step, pressed.id.clone());
        if matches!(step, Step::Reading | Step::Adding) {
            return None;
        }
        let view = self.everyday.view.as_ref()?.extensions.value.clone();
        let asks = match step {
            Step::Removing(install) => {
                let mut installed = view.installed.iter();
                installed
                    .find(|e| e.install == install)
                    .map(StoreAsks::Remove)
            }
            _ => {
                let review = view.review.as_ref().filter(|r| r.id == id);
                review.map(StoreAsks::Add)
            }
        };
        // Leaving the page is an answer, and so is one given elsewhere.
        let here = match card {
            Some(card) => self.on_listing(card, &id),
            None => self.places.open == Some(super::places::Panel::Extensions),
        };
        let Some(asks) = asks.filter(|_| here) else {
            self.store_answer(false, cx);
            return None;
        };
        let picture = self.store_picture(
            &id,
            match &asks {
                StoreAsks::Add(r) => r.icon.as_deref(),
                StoreAsks::Remove(e) => e.icon.as_deref(),
            },
        );
        let viewport = window.viewport_size();
        let width = size::ask().min(viewport.width - space::s24());
        let sheet = self
            .store_question(&asks, picture, viewport.height / 3., cx)
            .width(width);
        let top = f32::from(super::head::bar());
        Some(self.hang(sheet, width, self.well().center().x, top).0)
    }

    fn blocks_ads(&self) -> bool {
        let view = self.everyday.view.as_ref();
        view.is_some_and(|v| v.sites.value.enabled)
    }

    fn store_picture(&mut self, id: &str, path: Option<&Path>) -> Option<Arc<gpui::RenderImage>> {
        let kept = &mut self.services.store.picture;
        if kept.as_ref().is_none_or(|(of, _)| of != id) {
            let image = path
                .and_then(|path| std::fs::read(path).ok())
                .and_then(|bytes| crate::media::decode(&bytes, 96))
                .map(Arc::new);
            *kept = Some((id.to_owned(), image));
        }
        kept.as_ref()?.1.clone()
    }

    pub(super) fn store_question(
        &self,
        asks: &StoreAsks,
        picture: Option<Arc<gpui::RenderImage>>,
        tallest: gpui::Pixels,
        cx: &Context<Self>,
    ) -> Ask {
        let look = cx.look();
        let yes = self.services.store.yes;
        let button = |id: &'static str, label: &'static str, answer: bool| {
            Button::new(id, label)
                .kind(if answer == yes {
                    ButtonKind::Main
                } else {
                    ButtonKind::Usual
                })
                .on_press(self.on_shell(cx, move |s, _, cx| s.store_answer(answer, cx)))
        };
        let title = match asks {
            StoreAsks::Add(r) if r.replaces => format!("Update {} to {}?", r.name, r.version),
            StoreAsks::Add(r) => format!("Add {}?", r.name),
            StoreAsks::Remove(e) => format!("Remove {}?", e.name),
        };
        let mut sheet = Ask::new("store-question", Sign::Extensions, title);
        if let Some(picture) = picture {
            sheet = sheet.picture(picture);
        }
        let StoreAsks::Add(review) = asks else {
            return sheet
                .means("What it kept in Zephium goes with it.")
                .answer(button("store-yes", "Remove", true))
                .answer(button("store-no", "Keep it", false));
        };
        let lines = |words: &[String]| {
            let words = words.iter().map(|w| SharedString::from(w.clone()));
            div()
                .flex()
                .flex_col()
                .gap(space::s4())
                .children(words.map(|w| div().child(w)))
        };
        // Of an update, what is new; all of it where the words stay the same.
        let (says, may) = if review.replaces && !review.added.is_empty() {
            ("It would now also be able to:", &review.added)
        } else {
            ("It would be able to:", &review.warnings)
        };
        sheet = if may.is_empty() {
            sheet.means("It asks for nothing of yours.")
        } else {
            sheet.means(says).inside(
                div()
                    .id("store-may")
                    .max_h(tallest)
                    .overflow_y_scroll()
                    .step(text::body())
                    .text_color(look.ink.primary)
                    .child(lines(may)),
            )
        };
        let mut here: Vec<_> = review.limitations.iter().map(|w| in_zephium(w)).collect();
        if review.replaces {
            here.clear();
        } else if blocks_ads(&review.id, &review.name) && self.blocks_ads() {
            here.push(
                "Zephium already blocks ads and trackers. A second blocker costs memory and speed."
                    .into(),
            );
        }
        if !review.signed {
            here.push("Nobody signed this file. Add it only if you trust where it is from.".into());
        }
        if !here.is_empty() {
            sheet = sheet.inside(
                div()
                    .step(text::small())
                    .text_color(look.ink.secondary)
                    .child(lines(&here)),
            );
        }
        let (yes, no) = if review.replaces {
            ("Update", "Keep the old one")
        } else {
            ("Add", "Not now")
        };
        sheet
            .answer(button("store-yes", yes, true))
            .answer(button("store-no", no, false))
    }
}
