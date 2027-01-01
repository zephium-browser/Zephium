//! Coding agents that work in this workspace: what each does, what it asks,
//! what it changed and what it serves.

mod apart;
mod asks;
mod coders;
#[cfg(test)]
mod cost;
pub(super) mod diff;
mod field;
mod files;
mod foot;
mod given;
mod hand;
pub(super) mod layer;
mod live;
mod made;
mod menu;
mod mind;
pub(super) mod model;
mod near;
mod parts;
mod point;
mod programs;
mod section;
mod sign_in;
mod start;
mod turns;
mod visits;
mod whole;

#[cfg(all(debug_assertions, feature = "check-app"))]
pub(super) use asks::Pick;
pub(super) use hand::Handed;
pub use layer::SessionIntent;
pub(super) use layer::SessionLayer;
#[cfg(test)]
pub(super) use model::Copy;
pub(super) use model::{known, maker_of, spoken, Work};
pub(super) use point::called;
pub(super) use section::{room, SIDE};
pub(super) use sign_in::SignsIn;
pub(super) use start::Given;
use start::{New, Starting};

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use gpui::{
    div, px, AnyElement, Context, Entity, EventEmitter, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _, Task,
    Window,
};
use zephium_canvas::model::{Camera, Point, Rect};
use zephium_canvas::Canvas;
use zephium_host::cards::outside::kept::{Set, Ways};
use zephium_host::cards::outside::{careful, protocol};
use zephium_ui::tokens::ActiveLook as _;

use super::conversation::{pace, page, rows};
use super::{Place, Shell};
use crate::model::{CanvasBounds as _, CardId};

/// One that was just started and is about to be told of.
struct Come {
    card: CardId,
    /// What stood there for it until now.
    before: CardId,
    /// The person is still at it, and has not gone elsewhere meanwhile.
    follows: bool,
    /// Nobody chose a model for it.
    plain: bool,
    words: String,
    given: Vec<Given>,
}

/// What the window knows of the coding agents of its workspace.
#[derive(Default)]
pub(super) struct Working {
    pub(super) live: HashMap<CardId, live::Live>,
    /// The programs that came in by themselves.
    pub(super) visits: HashMap<CardId, visits::Visit>,
    /// Parts that were read from what is kept.
    told_parts: HashSet<CardId>,
    /// Those of them that were put away.
    left: Vec<menu::Earlier>,
    /// They just let one of those read a page. It is read from the screen.
    let_read: bool,
    /// The one that is spoken to.
    pub(super) chosen: Option<CardId>,
    /// The one that is about to be started.
    pub(super) new: Option<New>,
    field: Option<field::Field>,
    #[cfg(all(debug_assertions, feature = "check-app"))]
    pub(super) check_modes: usize,
    drafts: HashMap<CardId, (String, Vec<Given>)>,
    pointing: Option<point::Pointing>,
    /// What pages say that the person just let an agent read.
    read: HashMap<CardId, std::sync::Arc<str>>,
    /// Words that did not reach the one they were for.
    returned: Option<CardId>,
    unsent: Option<(String, Vec<Given>)>,
    /// What was said before one went on, until it is there.
    before: HashMap<CardId, live::Before>,
    come: Option<Come>,
    /// The ones on this computer.
    pub(super) installed: Vec<protocol::Provider>,
    /// How each stands in the sidebar.
    pub(super) rows: HashMap<CardId, Told>,
    folder: Option<std::path::PathBuf>,
    /// Others that somebody worked in, the last one first.
    folders: Vec<std::path::PathBuf>,
    /// What stands in the field was sent from elsewhere.
    sent: bool,
    /// What connected programs ask about their work.
    pub(super) programs: programs::Programs,
    /// Those that wait until another is done in their folder.
    held: Vec<turns::Held>,
    real: turns::Real,
    /// How the last one of each maker was set, for the next.
    set: Vec<(protocol::Provider, Set)>,
    /// What each maker's program said of itself when one began.
    ways: Vec<(protocol::Provider, Ways)>,
    /// Those that are asked what they can do, and those that were.
    able: Vec<(protocol::Provider, coders::Asked)>,
    /// The one they sign in for, until that is done.
    signing: Option<(CardId, Task<()>)>,
    /// Those that say they were signed in to just now, and have not worked
    /// since.
    signed: Vec<protocol::Provider>,
    /// Those that began with the model their program takes by itself.
    plain: HashSet<zephium_core::product::ResourceId>,
    names: files::Names,
    choice: mind::Choice,
    earlier: Vec<menu::Earlier>,
    /// Those that were put away, or gone on from.
    pub(super) away: std::collections::HashSet<CardId>,
    /// Who does each of them, in every workspace.
    pub(super) who: HashMap<zephium_core::product::ResourceId, SharedString>,
    /// One that comes back and is shown once it is there.
    pub(super) shows: Option<zephium_core::product::ResourceId>,
    starting: bool,
    again: bool,
    finding: Option<Task<()>>,
    /// Hears of the copies that are made and changed.
    copies: Option<Task<()>>,
    reading: Option<Task<()>>,
}

/// One of them in the sidebar.
#[derive(Clone, PartialEq)]
pub(super) struct Told {
    pub name: SharedString,
    pub maker: zephium_ui::maker::Maker,
    pub run: Option<zephium_ui::parts::RunState>,
    pub end: Option<SharedString>,
    /// What it asks, where that is read and answered in one line.
    pub plainly: Option<asks::Plainly>,
}

impl Working {
    fn set(&self, provider: &protocol::Provider) -> Set {
        let known = self.set.iter().find(|(p, _)| p == provider);
        known.map(|(_, set)| set.clone()).unwrap_or_default()
    }

    /// The same for one that begins: what the model it takes cannot do is not
    /// asked of it.
    fn set_for(&self, provider: &protocol::Provider) -> Set {
        let mut set = self.set(provider);
        let mut ways = self.ways(provider);
        let model = set.model.as_ref().or(ways.model.as_ref());
        model::fits(&mut ways.can, model);
        let efforts = &ways.can.efforts;
        if !efforts.is_empty() {
            set.effort = set.effort.filter(|e| efforts.contains(e));
        }
        set
    }

    fn ways(&self, provider: &protocol::Provider) -> Ways {
        let known = self.ways.iter().find(|(p, _)| p == provider);
        known.map(|(_, ways)| ways.clone()).unwrap_or_default()
    }

    /// One began and said what it can do.
    fn learn(
        &mut self,
        card: CardId,
        model: Option<&String>,
        can: Option<&protocol::Capabilities>,
    ) {
        let Some(live) = self.live.get_mut(&card) else {
            return;
        };
        if let Some(model) = model {
            live.model = Some(model.clone());
        }
        let provider = live.provider.clone();
        let own = live
            .model
            .clone()
            .filter(|_| self.plain.contains(&live.key.run));
        let mut ways = self.ways(&provider);
        if let Some(can) = can {
            ways.can = can.clone();
        }
        ways.model = own.or(ways.model);
        self.ways.retain(|(p, _)| *p != provider);
        self.ways.push((provider, ways));
    }

    /// As if one of this maker had begun and said so.
    #[cfg(test)]
    pub(super) fn has_told(
        &mut self,
        provider: protocol::Provider,
        can: protocol::Capabilities,
        model: &str,
    ) {
        let model = Some(model.into());
        self.ways.push((
            provider,
            Ways {
                can,
                model,
                said: None,
            },
        ));
    }

    fn keep_set(&mut self, provider: &protocol::Provider, change: &protocol::ConfigChange) {
        let mut set = self.set(provider);
        match change {
            protocol::ConfigChange::Model(id) => set.model = Some(id.clone()),
            protocol::ConfigChange::Effort(effort) => set.effort = Some(effort.clone()),
            protocol::ConfigChange::Mode(mode) => {
                // More than asking is allowed to one session, never to the next.
                set.mode = Some(mode.clone()).filter(careful);
            }
        }
        self.set.retain(|(p, _)| p != provider);
        self.set.push((provider.clone(), set));
    }
}

impl Shell {
    /// Follows the work with what the sidebar says of it. True where that
    /// changed.
    pub(super) fn tell_sessions(&mut self, cx: &mut Context<Self>) -> bool {
        let layer = self.session_layer.read(cx);
        let rows = layer.works.iter().map(|w| (w.card, w.told())).collect();
        // What it put on the canvas says whose it is.
        let mut makers: HashMap<_, _> = layer
            .works
            .iter()
            .filter_map(|w| Some((w.page?, w.maker)))
            .collect();
        makers.extend(self.cards().iter().filter_map(|c| match c.origin {
            crate::model::Origin::Agent(by) => Some((c.id, layer.work(by)?.maker)),
            _ => None,
        }));
        self.board.borrow_mut().makers = makers;
        if self.working.rows == rows {
            return false;
        }
        self.working.rows = rows;
        self.start_held(cx);
        self.make_room(cx);
        gpui::App::notify(cx, self.side.layer.entity_id());
        true
    }

    pub(super) fn session_intent(
        &mut self,
        intent: &SessionIntent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match intent {
            SessionIntent::Choose(card) => {
                self.focus_canvas(window, cx);
                self.choose_session(Some(*card), window, cx);
            }
            SessionIntent::Speak(card) => {
                self.choose_session(Some(*card), window, cx);
                self.open_words(window, cx);
            }
            SessionIntent::Stop(card) => self.halt_session(*card, cx),
            SessionIntent::Anew(card, turn) => self.say_anew(*card, turn.clone(), window, cx),
            SessionIntent::Menu(card, at) => {
                let key = super::side::card_key(*card);
                self.open_menu(super::menu::Subject::Row(key), *at, window, cx);
            }
            SessionIntent::Open(card) => self.open_whole(*card, None, window, cx),
            SessionIntent::Look(card) => {
                self.open_whole(*card, None, window, cx);
                self.session_layer.update(cx, |l, _| {
                    if let Some(whole) = &mut l.whole {
                        whole.brief = true;
                    }
                });
            }
            SessionIntent::Answer(card, n) => self.answer_session(*card, *n, window, cx),
            SessionIntent::File(card, n) => self.open_whole(*card, Some(*n), window, cx),
            SessionIntent::Link(url) => {
                self.session_layer.update(cx, |l, cx| l.open(None, cx));
                self.open_page(url.clone(), crate::model::Origin::Field);
            }
            SessionIntent::Serve(card) => self.open_served(*card, window, cx),
            SessionIntent::Copy(words) => self.copy_words(words.clone(), cx),
            SessionIntent::Moved(card, was, at) => self.session_moved(*card, *was, *at, window, cx),
            SessionIntent::Over(card, by) => self.second_look(*card, by.clone(), cx),
            SessionIntent::Point(at) => self.point_words(at, window, cx),
            SessionIntent::Undo(card) => self.undo_turn(*card, cx),
            SessionIntent::LetRead(card, page) => self.let_read(*card, *page, cx),
            SessionIntent::Join(card) => self.bring_in(*card, cx),
            SessionIntent::Part(card) => self.take_out(*card, cx),
            SessionIntent::Staged => {
                self.canvas.update(cx, |_, cx| cx.notify());
                cx.notify();
            }
            SessionIntent::Reload(page) => {
                let loading = self.page_state(*page).is_some_and(|p| p.loading);
                self.board.borrow_mut().crashed.remove(page);
                match loading {
                    true => self.pages.borrow_mut().stop(*page),
                    false => self.pages.borrow_mut().reload(*page),
                }
                self.canvas.update(cx, |_, cx| cx.notify());
                cx.notify();
            }
            SessionIntent::Find(page) => {
                self.close_whole(window, cx);
                self.go_to(*page, cx);
            }
            SessionIntent::GoOn(card) => {
                self.choose_session(Some(*card), window, cx);
                let work = self.session_layer.read(cx).work(*card);
                match work.is_some_and(|w| w.outlasted) {
                    true => {
                        let words = "I was away and did not answer in time. Go on from there, \
                                     and ask me again if you still need to know.";
                        self.tell_session(*card, words.into(), vec![], false, cx);
                    }
                    false => self.open_words(window, cx),
                }
            }
            SessionIntent::Again(card) => {
                self.sign_in_no_more(*card, cx);
                self.choose_session(Some(*card), window, cx);
                if !self.say_again(*card, cx) {
                    self.open_words(window, cx);
                }
            }
            SessionIntent::SignIn(card, true) => self.sign_in_to(*card, cx),
            SessionIntent::SignIn(card, false) => self.sign_in_no_more(*card, cx),
            SessionIntent::Next(card, n, begins) => self.settle_held(*card, *n, *begins, cx),
        }
    }

    pub(super) fn open_whole(
        &mut self,
        card: CardId,
        file: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Something else may have gone on from it meanwhile.
        let Some(page) = self.session_layer.read(cx).work(card).map(|w| w.page) else {
            return;
        };
        self.choose_session(Some(card), window, cx);
        let picture = page.and_then(|p| self.board.borrow().media.picture(p));
        self.session_layer.update(cx, |l, cx| {
            l.picture = picture;
            l.open(Some(card), cx);
            if let Some(n) = file {
                l.show_file(n, cx);
            }
        });
        self.open_words(window, cx);
        cx.notify();
    }

    /// Tells the bar over the page beside a session where that page is.
    pub(super) fn tell_stage(&self, page: CardId, cx: &mut Context<Self>) {
        let state = self.page_state(page);
        let address = layer::Address {
            words: self
                .store
                .address(page)
                .map(|url| url.split_once("://").map_or(url, |(_, rest)| rest))
                .map(|url| url.trim_end_matches('/').to_owned().into())
                .unwrap_or_default(),
            loading: state.as_ref().is_some_and(|p| p.loading),
            failed: state.is_some_and(|p| p.failed),
            there: self.pages.borrow().presented(page),
        };
        let layer = self.session_layer.clone();
        cx.defer(move |cx| layer.update(cx, |l, cx| l.stands_at(address, cx)));
    }

    pub(super) fn close_whole(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.session_layer.update(cx, |l, cx| l.open(None, cx));
        self.focus_canvas(window, cx);
        cx.notify();
    }

    /// A run of a coding agent. It has no place at the right side, which is
    /// for our own.
    pub(super) fn works_outside(&self, run: zephium_core::product::ResourceId) -> bool {
        let tasks = &self.store.state.attention.tasks;
        tasks.get(&run).is_some_and(|(task, _)| {
            task.context.owner == zephium_core::product::Owner::OutsideAgent(run)
        })
    }

    /// The room its words have while one is open in full.
    pub(super) fn whole_talk(&self, wide: gpui::Pixels, cx: &gpui::App) -> Option<gpui::Pixels> {
        let open = self.session_layer.read(cx).whole.is_some() && self.place == Place::Canvas;
        open.then(|| px(whole::talk(f32::from(wide))))
    }

    /// A press where nothing lies leaves the one that was spoken to. One on
    /// another card does not: it may be given to it.
    pub(super) fn press_beside(
        &mut self,
        e: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if e.button != gpui::MouseButton::Left
            || self.place != Place::Canvas
            || self.places.open.is_some()
            || self.session_layer.read(cx).whole.is_some()
        {
            return;
        }
        let on = |bounds: gpui::Bounds<gpui::Pixels>| bounds.contains(&e.position);
        if self.island_bounds.is_some_and(on)
            || self.capsule.bounds.is_some_and(on)
            || on(self.field_bounds)
        {
            return;
        }
        let at = self.drop_world(e.position, cx);
        let card = self
            .cards()
            .iter()
            .any(|c| layer::holds(c.bounds.rect(), at));
        let layer = self.session_layer.read(cx);
        let begins = layer
            .begins
            .as_ref()
            .is_some_and(|b| layer::holds(b.at, at));
        if card || begins || layer.under(at).is_some() {
            return;
        }
        // Whoever began to say something goes on where they left it.
        if self.working.new.is_some() && !self.typed_words(cx).trim().is_empty() {
            return;
        }
        self.keep_draft(cx);
        self.working.new = None;
        self.choose_session(None, window, cx);
    }

    /// Whether one is spoken to, or about to begin.
    pub(super) fn speaks_to_session(&self) -> bool {
        self.working.chosen.is_some() || self.working.new.is_some()
    }
}
