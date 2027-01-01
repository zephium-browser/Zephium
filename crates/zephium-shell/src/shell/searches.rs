//! The searches of a canvas. Each stands in the row of what it is about, and
//! is there only while the view is near it. The one the person used last is in
//! front: what they ask or say next is about that one.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use gpui::{AppContext as _, Context, Entity, Subscription, Task, Window};
use zephium_canvas::model::rows::Distance;
use zephium_canvas::model::{Point, Rect};

use super::connect::maps;
use super::rest::Asked;
use super::rows::Looked;
use super::search::{self, Row, Search, SearchLayer};
use super::{camera, Place, SearchAsked, Shell};
use crate::model::{self as m, CanvasBounds as _, CardId, CardKind, GroupId, Origin};

/// One search that is there.
pub(super) struct Stander {
    pub layer: Entity<SearchLayer>,
    /// The row it goes into, until the workspace has it there. Without one it
    /// begins its own.
    pub row: Option<GroupId>,
    /// The person waits for it, and the view goes there once it is found.
    pub leads: bool,
    /// The workspace was asked to put it there.
    pub joins: bool,
    /// Looks for it.
    pub looks: Option<Task<()>>,
    /// Reads all the pictures or videos of what was found.
    pub spreads: Option<Task<()>>,
    /// A card the search itself told of. The workspace tells of it a moment
    /// later, and until then it is not gone.
    pub coming: Option<CardId>,
    _told: Vec<Subscription>,
}

/// What the view is near to comes, and what is beyond the other goes.
pub(super) fn around(seen: Rect) -> (Rect, Rect) {
    let around = |by: f32| seen.expand(Point::new(seen.size.x * by, seen.size.y * by));
    (around(COMES), around(GOES))
}

/// What a search may offer in this window.
#[derive(Clone, Copy, Default)]
pub(super) struct Offers {
    pub deeper: bool,
    pub agent: bool,
}

/// So many windows away from the view a search is made ready, and let go of.
const COMES: f32 = 0.6;
const GOES: f32 = 1.6;
/// So many results of an older search are looked for among the pages seen.
const PAGES: usize = 12;
/// They stand small beside their names.
const SEEN_WIDE: u32 = 480;
/// By then the pictures of a new search are there.
const SETTLES: Duration = Duration::from_secs(5);
/// How often one without any is looked at.
const LOOKS: u8 = 3;
/// How far the view goes before it is looked at again, in its own size.
const STEP: f32 = 0.1;

impl Shell {
    /// A place for one more search. It comes to the front.
    fn new_search(&mut self, cx: &mut Context<Self>) -> Entity<SearchLayer> {
        let canvas = self.canvas.clone();
        let (offers, reader) = (self.offers, self.pages.borrow().search_pictures());
        let layer = cx.new(|cx| {
            let mut layer = SearchLayer::new(canvas, cx);
            layer.offers_agent = offers.agent;
            layer.offers_deeper = offers.deeper;
            layer.set_reader(reader);
            layer
        });
        let told = self.listen_to_search(&layer, cx);
        self.searches.push(Stander {
            layer: layer.clone(),
            row: None,
            leads: false,
            joins: false,
            looks: None,
            spreads: None,
            coming: None,
            _told: told,
        });
        layer
    }

    /// The first of them has nothing to show. It is there so that there is
    /// always one in front.
    pub(super) fn first_search(&mut self, cx: &mut Context<Self>) {
        self.search = self.new_search(cx);
    }

    /// Tells every search here what it may offer.
    pub(super) fn offer_searches(&mut self, offers: Offers, cx: &mut Context<Self>) {
        self.offers = offers;
        for stander in &self.searches {
            stander.layer.update(cx, |layer, _| {
                layer.offers_agent = offers.agent;
                layer.offers_deeper = offers.deeper;
            });
        }
    }

    /// Does `work` with the window, once this one has its say.
    pub(super) fn with_window(
        &self,
        cx: &mut Context<Self>,
        work: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let (window, shell) = (self.window, cx.weak_entity());
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                shell.update(cx, |this, cx| work(this, window, cx))
            });
        });
    }

    fn listen_to_search(
        &mut self,
        layer: &Entity<SearchLayer>,
        cx: &mut Context<Self>,
    ) -> Vec<Subscription> {
        type Of = Entity<SearchLayer>;
        vec![
            cx.subscribe(layer, |this: &mut Self, of: Of, _: &search::Used, cx| {
                this.search_in_front(&of, cx);
            }),
            cx.subscribe(layer, |this: &mut Self, of: Of, e: &search::Chosen, cx| {
                this.search_in_front(&of, cx);
                let chosen = e.clone();
                this.with_window(cx, move |this, window, cx| {
                    this.choose_result(&of, &chosen, window, cx);
                });
            }),
            cx.subscribe(layer, |this: &mut Self, _, e: &search::Complete, cx| {
                let words = e.0.clone();
                this.with_window(cx, move |this, window, cx| {
                    this.new_field(window, cx);
                    this.write_in_field(&words, window, cx);
                });
            }),
            cx.subscribe(layer, |this: &mut Self, of: Of, e: &search::Learn, cx| {
                this.search_in_front(&of, cx);
                this.learn_steps(e, cx);
            }),
            cx.subscribe(layer, |this: &mut Self, of: Of, e: &search::Wonder, cx| {
                this.search_in_front(&of, cx);
                this.know_more(e, cx);
            }),
            cx.subscribe(layer, |this: &mut Self, of: Of, e: &search::Brief, cx| {
                this.search_in_front(&of, cx);
                this.tell_in_short(e, cx);
            }),
            cx.subscribe(layer, |this: &mut Self, of: Of, _: &search::Alone, cx| {
                this.search_in_front(&of, cx);
                this.with_window(cx, |this, window, cx| this.follow_alone(window, cx));
            }),
            cx.subscribe(layer, |this: &mut Self, of: Of, e: &search::Handed, cx| {
                this.search_in_front(&of, cx);
                let (card, words) = (e.0, e.1.clone());
                this.with_window(cx, move |this, window, cx| {
                    this.ask_about(card, &words, window, cx);
                });
            }),
            cx.subscribe(layer, |this: &mut Self, of: Of, e: &search::Compare, cx| {
                this.search_in_front(&of, cx);
                let card = e.0;
                this.with_window(cx, move |this, window, cx| {
                    this.compare_in_field(card, window, cx);
                });
            }),
            cx.subscribe(layer, |this: &mut Self, _, e: &search::Paired, _| {
                this.tie(e.0, e.1);
            }),
            cx.subscribe(layer, |this: &mut Self, _, _: &search::Unlike, cx| {
                this.notice("Too little is known of this to compare it", cx);
            }),
            cx.subscribe(
                layer,
                |this: &mut Self, of: Of, e: &search::Together, cx| {
                    this.search_in_front(&of, cx);
                    let pages = e.0.clone();
                    this.with_window(cx, move |this, window, cx| {
                        this.open_together(&of, &pages, window, cx);
                    });
                },
            ),
            cx.subscribe(layer, |this: &mut Self, of: Of, e: &search::Noted, cx| {
                this.search_in_front(&of, cx);
                let noted = e.clone();
                this.with_window(cx, move |this, window, cx| {
                    this.note_found(&noted, window, cx);
                });
            }),
            cx.subscribe(layer, |this: &mut Self, _, e: &search::Marked, cx| {
                this.bookmark_found(&e.0, cx);
            }),
            cx.subscribe(layer, |this: &mut Self, _, _: &search::TooMany, cx| {
                this.notice("Four pages fit beside each other", cx);
            }),
            cx.subscribe(layer, |this: &mut Self, of: Of, _: &search::LaidOut, cx| {
                this.with_window(cx, move |this, window, cx| {
                    this.search_laid_out(&of, window, cx);
                });
            }),
            cx.subscribe(layer, |this: &mut Self, _, e: &search::Toward, cx| {
                this.go_to(e.0, cx);
            }),
            cx.subscribe(layer, |this: &mut Self, of: Of, e: &search::Again, cx| {
                let search = e.0.clone();
                this.search_on(&of, search.clone(), cx);
                cx.emit(SearchAsked {
                    query: search.query.to_string(),
                    mode: search.mode,
                    depth: e.1,
                });
            }),
            cx.subscribe(layer, |this: &mut Self, of: Of, e: &search::Spread, cx| {
                this.read_spread(&of, e, cx)
            }),
            cx.subscribe(layer, |this: &mut Self, of: Of, e: &search::Reveal, cx| {
                let Some(part) = e.0 else {
                    this.search_in_front(&of, cx);
                    return this.come_to(Asked::Search, None, cx);
                };
                let to = camera::reveal(this.canvas.read(cx).camera(), part, this.area());
                this.canvas.update(cx, |c, cx| c.glide(to, cx));
            }),
        ]
    }

    /// Something of it came or changed its size.
    fn search_laid_out(
        &mut self,
        of: &Entity<SearchLayer>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.stand_again(window, cx);
        if *of != self.search {
            return;
        }
        let layer = of.read(cx);
        if self.stander(of).is_some_and(|stander| stander.leads)
            && layer.unseen()
            && layer.subject().is_some()
            && matches!(self.place, Place::Canvas | Place::Closing(_))
            && !self.canvas.read(cx).touched()
        {
            self.frame_map(cx);
        } else {
            self.rest_again(false, cx);
        }
    }

    pub(super) fn stander(&self, layer: &Entity<SearchLayer>) -> Option<&Stander> {
        self.searches.iter().find(|s| s.layer == *layer)
    }

    pub(super) fn stander_mut(&mut self, layer: &Entity<SearchLayer>) -> Option<&mut Stander> {
        self.searches.iter_mut().find(|s| s.layer == *layer)
    }

    /// The search of this card, where it is there.
    pub(super) fn search_of(&self, card: CardId, cx: &gpui::App) -> Option<&Entity<SearchLayer>> {
        let mut all = self.searches.iter().map(|s| &s.layer);
        all.find(|layer| layer.read(cx).has(card))
    }

    /// What the person asks or says next is about this one.
    pub(super) fn search_in_front(&mut self, of: &Entity<SearchLayer>, cx: &mut Context<Self>) {
        self.connected.map.current = of.read(cx).card();
        if self.search == *of {
            return;
        }
        #[cfg(windows)]
        {
            self.connected.map.session = None;
        }
        self.search = of.clone();
        cx.notify();
    }

    /// Starts drawing `search` on the canvas and moves the view to it once.
    /// It stands under everything that was there before, or in the row of what
    /// it is about. Results that are added later never move the view.
    pub fn begin_search(&mut self, s: Search, cx: &mut Context<Self>) {
        let source = self.pages.borrow().search();
        if source.is_some_and(|source| source.shortcut(&s.query).is_some()) {
            return;
        }
        let row = self.row_about(&s, cx);
        self.begin_map(s, None, row, cx);
    }

    /// One that came out of another goes on in its row.
    fn search_on(&mut self, of: &Entity<SearchLayer>, s: Search, cx: &mut Context<Self>) {
        let source = self.pages.borrow().search();
        if source.is_some_and(|source| source.shortcut(&s.query).is_some()) {
            return;
        }
        let row = self
            .row_of_search(of, cx)
            .or_else(|| self.row_about(&s, cx));
        self.begin_map(s, None, row, cx);
    }

    /// The row a search stands in or is about to.
    pub(super) fn row_of_search(
        &self,
        of: &Entity<SearchLayer>,
        cx: &gpui::App,
    ) -> Option<GroupId> {
        let waits = self.stander(of).and_then(|s| s.row);
        waits.or_else(|| Some(self.card(of.read(cx).card()?)?.group))
    }

    /// The row of an earlier search for the same thing on this canvas.
    fn row_about(&self, s: &Search, cx: &gpui::App) -> Option<GroupId> {
        let canvas = &self.store.state.canvas;
        let same = |card: &&Arc<m::Card>| {
            let there = self.search_of(card.id, cx);
            let there = there.and_then(|layer| layer.read(cx).asked().cloned());
            let kept = || Some(maps::asked(canvas.searches.get(&card.id)?));
            !canvas.run_cards.contains_key(&card.id)
                && there.or_else(kept).is_some_and(|asked| {
                    asked.mode == s.mode && zephium_search::alike(&asked.query, &s.query)
                })
        };
        let of = |card: &&Arc<m::Card>| matches!(card.kind, CardKind::Search(_));
        let mut all = canvas.cards.iter().filter(of).filter(same);
        all.next().map(|card| card.group)
    }

    pub(super) fn begin_map(
        &mut self,
        s: Search,
        card: Option<CardId>,
        row: Option<GroupId>,
        cx: &mut Context<Self>,
    ) {
        self.coming.let_go();
        let rate = self.field.rate.as_ref();
        let rate = rate.filter(|(words, _)| words.trim() == s.query.trim());
        let said = rate.map(|(words, answer)| zephium_search::Said::of(answer, words));
        let room = self.room();
        // The next to compare stands beside the one it is for.
        let first = self.connected.map.next_to.take();
        let lent = first.and_then(|card| self.lent(card, cx));
        let row = first.and_then(|card| Some(self.card(card)?.group)).or(row);
        // The same words again, with nothing left of the first time: this is
        // that search, in its place.
        let again = self.searches.iter().find(|stander| {
            let layer = stander.layer.read(cx);
            layer.asked() == Some(&s) && layer.is_empty()
        });
        let layer = match again.map(|s| s.layer.clone()) {
            Some(layer) => layer,
            None if !self.search.read(cx).is_shown() => self.search.clone(),
            None => self.new_search(cx),
        };
        if let Some(stander) = self.stander_mut(&layer) {
            (stander.row, stander.joins, stander.leads) = (row, false, true);
        }
        self.let_empty_go(&layer, cx);
        self.search_in_front(&layer, cx);
        layer.update(cx, |l, cx| {
            l.begin(s, said, card, room, cx);
            if let Some(lent) = lent {
                l.hold_against(lent, cx);
            }
        });
        self.connected.map.current = card;
        self.settle_rows(cx);
        if layer.read(cx).unseen() {
            self.lead_view(cx);
            self.frame_map(cx);
        }
    }

    /// Those that found nothing go once another one begins.
    fn let_empty_go(&mut self, but: &Entity<SearchLayer>, cx: &mut Context<Self>) {
        let gone: Vec<_> = (self.searches.iter())
            .map(|s| s.layer.clone())
            .filter(|layer| layer != but && layer.read(cx).is_empty())
            .collect();
        for layer in gone {
            let card = layer.read(cx).card();
            self.drop_search(&layer, cx);
            if let Some(card) = card.filter(|id| self.card(*id).is_some()) {
                self.enqueue(m::Ask::Remove(vec![card]));
            }
        }
    }

    /// Keeps what it shows, small, for when it is looked at again.
    fn keep_found(&mut self, layer: &Entity<SearchLayer>, cx: &mut Context<Self>) {
        let there = layer.read(cx);
        let Some((card, lent)) = there.card().zip(there.lend()) else {
            return;
        };
        if there.subject().is_none() {
            return;
        }
        self.keep_first(layer, cx);
        let pictures = self.found.keep(card, lent);
        let packs = tokio::task::spawn_blocking(move || search::pack(pictures));
        cx.spawn(async move |this, cx| {
            let Ok(packed) = packs.await else { return };
            let _ = this.update(cx, |this, _| this.found.packed(card, packed));
        })
        .detach();
    }

    /// Keeps the first pictures of what was searched for lately once they are
    /// there: the app may be closed before one goes away from it.
    pub(super) fn keep_soon(&mut self, cx: &mut Context<Self>) {
        let is_new = |id: CardId| {
            let looked = self.rows.kept.get(&id);
            let wants = looked.is_none_or(|l| matches!(l, Looked::Bare(n) if *n < LOOKS));
            wants && self.card(id).is_some()
        };
        let mut cards = self.searches.iter().filter_map(|s| s.layer.read(cx).card());
        if self.store.link.private || self.rows.keeps.is_some() || !cards.any(is_new) {
            return;
        }
        self.rows.keeps = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLES).await;
            let _ = this.update(cx, |this, cx| {
                this.rows.keeps = None;
                for layer in this.all_searches() {
                    this.keep_first(&layer, cx);
                }
                this.keep_soon(cx);
            });
        }));
    }

    fn keep_first(&mut self, layer: &Entity<SearchLayer>, cx: &mut Context<Self>) {
        let there = layer.read(cx);
        let card = there.card().filter(|id| self.card(*id).is_some());
        let Some((card, lent)) = card.zip(there.lend()) else {
            return;
        };
        let Some(subject) = there.subject().filter(|_| !self.store.link.private) else {
            return;
        };
        let looks = match self.rows.kept.get(&card) {
            Some(Looked::Kept) => return,
            Some(Looked::Bare(n)) => n.saturating_add(1),
            None => 1,
        };
        let pictures = search::to_keep(subject, lent.pictures());
        let bare = pictures.is_none();
        let looked = if bare {
            Looked::Bare(looks)
        } else {
            Looked::Kept
        };
        self.rows.kept.insert(card, looked);
        if let Some(pictures) = pictures {
            let keeps = self.store.link.keep_found(card, pictures);
            cx.spawn(async move |_, _| keeps.await).detach();
        }
    }

    /// Nothing of it is held any more. One that is in front stays, empty.
    pub(super) fn drop_search(&mut self, layer: &Entity<SearchLayer>, cx: &mut Context<Self>) {
        layer.update(cx, |layer, cx| layer.clear(cx));
        if *layer == self.search {
            self.connected.map.current = None;
            if let Some(stander) = self.stander_mut(layer) {
                (stander.looks, stander.spreads) = (None, None);
                (stander.row, stander.coming, stander.leads) = (None, None, false);
            }
        } else {
            self.searches.retain(|s| s.layer != *layer);
        }
        cx.notify();
    }

    /// The person goes to another canvas.
    pub(super) fn leave_searches(&mut self, cx: &mut Context<Self>) {
        for layer in self.all_searches() {
            self.keep_found(&layer, cx);
            self.drop_search(&layer, cx);
        }
    }

    fn all_searches(&self) -> Vec<Entity<SearchLayer>> {
        self.searches.iter().map(|s| s.layer.clone()).collect()
    }

    /// Whether any search is there.
    pub(super) fn shows_searches(&self, cx: &gpui::App) -> bool {
        self.searches.iter().any(|s| s.layer.read(cx).is_shown())
    }

    pub(super) fn frame_map(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.place, Place::Canvas | Place::Closing(_)) {
            return cx.notify();
        }
        // The first engine results and their camera appear together.
        let subject = self.search.read(cx).subject();
        let is_there = subject.is_some_and(|s| s.engine().is_some() && !s.hits().is_empty());
        let within = match is_there {
            true => Duration::ZERO,
            false => zephium_ui::tokens::motion::lead(),
        };
        self.come_to(Asked::Search, Some(within), cx);
    }

    /// Shows the search that is in front.
    pub fn show_search(&mut self, cx: &mut Context<Self>) {
        self.canvas.update(cx, |canvas, _| canvas.touch());
        if self.place != Place::Canvas {
            return;
        }
        self.come_to(Asked::Search, None, cx);
    }

    /// Goes to a search, wherever it stands on this canvas.
    pub(super) fn go_to_search(&mut self, id: CardId, cx: &mut Context<Self>) {
        self.wake(id, cx);
        let Some(layer) = self.ready_search(id, cx) else {
            return;
        };
        self.search_in_front(&layer, cx);
        self.come_to(Asked::Search, None, cx);
    }

    /// The search of this card, made ready where it is not there.
    fn ready_search(&mut self, id: CardId, cx: &mut Context<Self>) -> Option<Entity<SearchLayer>> {
        if let Some(layer) = self.search_of(id, cx) {
            return Some(layer.clone());
        }
        let back = self.found.back(id);
        let back = back.or_else(|| Some(search::Back::stored(self.stored_search(id)?)))?;
        let is_of_run = self.run_cards().contains_key(&id);
        let layer = match self.search.read(cx).is_shown() {
            true => self.new_search(cx),
            false => self.search.clone(),
        };
        let room = self.room();
        layer.update(cx, |l, cx| l.show_again(back, is_of_run, room, cx));
        if layer == self.search {
            self.connected.map.current = Some(id);
        }
        self.tell_search(&layer, cx);
        self.settle_rows(cx);
        Some(layer)
    }

    /// Looks for what was seen of the pages of an older search: the workspace
    /// has only their names. True once nothing more comes.
    fn look_for_seen(&mut self, id: CardId, cx: &mut Context<Self>) -> bool {
        if let Some(reads) = self.rows.seen.get(&id) {
            return reads.is_ready();
        }
        let subject = self
            .found
            .back(id)
            .is_none()
            .then(|| self.store.subject(id));
        let Some(subject) = subject.flatten().cloned() else {
            return true;
        };
        let pages = subject.hits().iter().map(|hit| hit.first.item.url.clone());
        let link = &self.store.link;
        let reads = pages.take(PAGES).map(|page| {
            let read = link.page_picture(page.to_string(), SEEN_WIDE);
            async move { Some((page, read.await?)) }
        });
        let reads = futures_util::future::join_all(reads);
        let reads = futures_util::future::join(reads, link.found_pictures(id));
        let task = cx.spawn(async move |this, cx| {
            let (pictures, first) = reads.await;
            let pictures = pictures.into_iter().flatten().collect();
            let draws =
                tokio::task::spawn_blocking(move || search::seen(&subject, pictures, first));
            let drawn = draws.await.ok().flatten();
            let _ = this.update(cx, |this, cx| {
                this.rows.seen.insert(id, Task::ready(()));
                if let Some((subject, pictures)) = drawn {
                    this.show_seen(id, subject, pictures, cx);
                }
                this.near_searches_anew(cx);
            });
        });
        self.rows.seen.insert(id, task);
        false
    }

    fn show_seen(
        &mut self,
        id: CardId,
        subject: Arc<zephium_search::Subject>,
        pictures: search::Seen,
        cx: &mut Context<Self>,
    ) {
        // Asked again meanwhile, it has more than that.
        if self.card(id).is_none() || self.found.back(id).is_some() {
            return;
        }
        let row = Row::stored(id, maps::asked(&subject), subject);
        self.found.keep(id, search::Lent::seen(row, pictures));
        let Some(layer) = self.search_of(id, cx).cloned() else {
            return;
        };
        if layer.read(cx).is_bare()
            && let Some(back) = self.found.back(id)
        {
            let (of_run, room) = (self.run_cards().contains_key(&id), self.room());
            layer.update(cx, |l, cx| l.show_again(back, of_run, room, cx));
            self.settle_rows(cx);
        }
    }

    /// A search as it was found, or else as the workspace has it.
    fn stored_search(&self, id: CardId) -> Option<Row> {
        if let Some(row) = self.found.row(id) {
            return Some(row);
        }
        let subject = self.store.state.canvas.searches.get(&id)?.clone();
        Some(Row::stored(id, maps::asked(&subject), subject))
    }

    /// The same to stand beside another one, with its pictures where it is
    /// there.
    fn lent(&self, id: CardId, cx: &gpui::App) -> Option<search::Lent> {
        let there = self.search_of(id, cx).and_then(|l| l.read(cx).lend());
        there.or_else(|| Some(search::Lent::stored(self.stored_search(id)?)))
    }

    /// The same where something else changed than the view.
    pub(super) fn near_searches_anew(&mut self, cx: &mut Context<Self>) {
        self.rows.near = None;
        self.near_searches(cx);
    }

    /// Makes those ready that the view comes near to, and lets go of those it
    /// has left. Called whenever the canvas moved.
    pub(super) fn near_searches(&mut self, cx: &mut Context<Self>) {
        let canvas = self.canvas.read(cx);
        let (camera, size) = (canvas.camera(), canvas.viewport().size);
        if size.x < 1. || canvas.manipulating() {
            return;
        }
        let distance = Distance::at(camera.zoom(), self.rows.distance);
        self.rows.distance = distance;
        let seen = camera.visible(canvas.viewport());
        let (comes, goes) = around(seen);
        // A few points further nothing else comes near.
        let is_there = |(last, from): (Rect, Distance)| {
            let (by, size) = (last.center() - seen.center(), seen.size);
            let as_large = (last.size.x / size.x - 1.).abs() < STEP;
            let as_far = by.x.abs() < size.x * STEP && by.y.abs() < size.y * STEP;
            from == distance && as_large && as_far
        };
        if self.rows.near.is_some_and(is_there) {
            return;
        }
        self.rows.near = Some((seen, distance));
        let place = |card: &m::Card| card.bounds.rect();
        let far: Vec<_> = (self.searches.iter())
            .filter(|s| s.looks.is_none() && s.layer != self.search)
            .filter(|s| {
                let layer = s.layer.read(cx);
                let card = layer.card().and_then(|id| self.card(id));
                let there = card.map(place).or_else(|| layer.bounds());
                let rests = layer.card().is_some_and(|id| self.rows.aged.holds(id));
                let far = there.is_none_or(|there| !there.overlaps(goes));
                far || rests || distance == Distance::Cover
            })
            .map(|s| s.layer.clone())
            .collect();
        for layer in far {
            self.keep_found(&layer, cx);
            self.drop_search(&layer, cx);
        }
        self.follow_stands(cx);
        if distance == Distance::Cover {
            return;
        }
        let near: Vec<CardId> = (self.cards().iter())
            .filter(|card| matches!(card.kind, CardKind::Search(_)))
            .filter(|card| !self.navigation.closing.contains(&card.id))
            .filter(|card| !self.rows.aged.holds(card.id))
            .filter(|card| self.store.subject(card.id).is_some() && place(card).overlaps(comes))
            .filter(|card| self.search_of(card.id, cx).is_none())
            .filter(|card| !self.is_coming(card.id, cx))
            .map(|card| card.id)
            .collect();
        for id in near {
            // It comes with its pictures, and a moment later than without.
            if self.look_for_seen(id, cx) {
                self.ready_search(id, cx);
            }
        }
        self.front_by_sight(seen, cx);
    }

    /// Whether a search that is there has yet to be told that this is its card.
    fn is_coming(&self, id: CardId, cx: &gpui::App) -> bool {
        let Some(subject) = self.store.subject(id) else {
            return false;
        };
        let asked = maps::asked(subject);
        self.searches.iter().any(|s| {
            let layer = s.layer.read(cx);
            layer.card().is_none() && layer.asked() == Some(&asked)
        })
    }

    /// Where the one in front is out of sight, another one that is looked at
    /// takes its place.
    fn front_by_sight(&mut self, seen: Rect, cx: &mut Context<Self>) {
        let sees =
            |layer: &Entity<SearchLayer>| layer.read(cx).bounds().is_some_and(|r| r.overlaps(seen));
        let front = self.search.read(cx);
        if front.is_shown() && (front.unseen() || sees(&self.search)) {
            return;
        }
        let middle = seen.center();
        let off = |layer: &Entity<SearchLayer>| {
            let at = layer.read(cx).bounds().map_or(middle, |r| r.center());
            (at.x - middle.x).hypot(at.y - middle.y)
        };
        let seen = self.all_searches().into_iter().filter(|layer| sees(layer));
        let next = seen.min_by(|a, b| off(a).total_cmp(&off(b)));
        if let Some(next) = next {
            self.search_in_front(&next, cx);
        }
    }

    /// Tells the searches what was opened from them, which of them are held
    /// against each other, and lets go of those that are gone.
    pub(super) fn link_search(&mut self, cx: &mut Context<Self>) {
        self.search_came(cx);
        self.tie_searches();
        let gone: Vec<_> = (self.searches.iter())
            .filter(|s| s.looks.is_none())
            .map(|s| &s.layer)
            .filter(|layer| {
                let card = layer.read(cx).card();
                card.is_some_and(|id| !self.keeps_search(id))
            })
            .cloned()
            .collect();
        for layer in gone {
            // One that went to another workspace is looked at again there.
            let went = |card: &CardId| self.store.state.canvas.went(*card);
            let card = layer.read(cx).card();
            if card.as_ref().is_some_and(went) {
                self.keep_found(&layer, cx);
            } else if let Some(card) = card {
                self.found.forget(card);
                self.rows.seen.remove(&card);
                self.rows.kept.remove(&card);
            }
            self.drop_search(&layer, cx);
        }
        for layer in self.all_searches() {
            self.tell_search(&layer, cx);
        }
        self.link_note(cx);
        self.keep_soon(cx);
    }

    fn tell_search(&mut self, layer: &Entity<SearchLayer>, cx: &mut Context<Self>) {
        let Some(id) = layer.read(cx).card() else {
            return;
        };
        let mut opened = HashMap::new();
        let mut is_noted = false;
        for card in self.cards() {
            if self.navigation.closing.contains(&card.id) {
                continue;
            }
            match self.found_by(card) {
                Some((search, key)) if search == id => {
                    opened.insert(key, self.page_url(card.id));
                }
                _ => {
                    is_noted |=
                        matches!(card.kind, CardKind::Note(_)) && card.origin == Origin::Card(id);
                }
            }
        }
        layer.update(cx, |layer, cx| layer.set_opened(opened, is_noted, cx));
        self.hold_pair(layer, id, cx);
    }

    /// The second of two that are held against each other shows both.
    fn hold_pair(&mut self, layer: &Entity<SearchLayer>, id: CardId, cx: &mut Context<Self>) {
        // What the workspace does not know yet stays as it is.
        let waits = self.connected.tied.iter().any(|tied| tied.pair[1] == id);
        if waits || self.stander(layer).is_some_and(|s| s.looks.is_some()) {
            return;
        }
        let known = &self.store.state.canvas.connections;
        let first = known.iter().rev().find_map(|(from, to)| {
            let is_search = || {
                let card = self.card(*from);
                card.is_some_and(|card| matches!(card.kind, CardKind::Search(_)))
            };
            (*to == id && is_search()).then_some(*from)
        });
        if layer.read(cx).against() == first {
            return;
        }
        match first.and_then(|first| self.lent(first, cx)) {
            Some(lent) => layer.update(cx, |layer, cx| layer.hold_against(lent, cx)),
            None if first.is_none() => layer.update(cx, |layer, cx| layer.stand_alone(cx)),
            // It is not known yet what was found there.
            None => {}
        }
    }

    /// The search a page was opened from, straight or over other pages, and
    /// what stands there for the first of them.
    pub(super) fn found_by(&self, card: &m::Card) -> Option<(CardId, u64)> {
        let mut origin = card.origin;
        for _ in 0..16 {
            match origin {
                Origin::Result(search, key) => return Some((search, key)),
                Origin::Card(parent) => origin = self.card(parent)?.origin,
                _ => return None,
            }
        }
        None
    }

    /// The searches on this canvas the one in front can stand beside, the last
    /// one first: their cards, names, and what they are.
    pub(super) fn comparable(
        &self,
        cx: &gpui::App,
    ) -> Vec<(CardId, gpui::SharedString, gpui::SharedString)> {
        let front = self.search.read(cx);
        if !front.can_compare() {
            return Vec::new();
        }
        let of = |card: &&Arc<m::Card>| {
            matches!(card.kind, CardKind::Search(_))
                && !front.has(card.id)
                && self.store.subject(card.id).is_some()
        };
        let cards = self.cards().iter().rev().filter(of);
        cards
            .filter_map(|card| {
                let row = self.stored_search(card.id)?;
                let about = row.sheet.about.clone().unwrap_or_default();
                let alike = row.sheet.compares();
                alike.then(|| (card.id, row.name(), about.into()))
            })
            .collect()
    }

    pub(super) fn layer_of(&self, card: CardId, cx: &gpui::App) -> Option<Entity<SearchLayer>> {
        let all = self.searches.iter().map(|stander| &stander.layer);
        let mut all = all.filter(|layer| layer.read(cx).card() == Some(card));
        all.next().cloned()
    }

    /// Where the picture of a search lies that says most.
    pub(super) fn picture_of_search(&self, card: CardId, cx: &gpui::App) -> Option<Rect> {
        self.layer_of(card, cx)?.read(cx).first_picture()
    }

    /// The search that is there to take the one just let go.
    pub(super) fn takes_held(&self, card: CardId, cx: &gpui::App) -> Option<CardId> {
        let all = self.searches.iter().map(|stander| stander.layer.read(cx));
        let mut takes = all.filter(|layer| layer.takes());
        takes.next()?.card().filter(|other| *other != card)
    }

    /// The search that one carried here would be held against: the one the
    /// hand is over, where both are about a thing.
    pub(super) fn compares_with(
        &self,
        card: CardId,
        hand: Point,
        cx: &gpui::App,
    ) -> Option<CardId> {
        let of = |card| {
            let all = self.searches.iter().map(|stander| stander.layer.read(cx));
            all.clone().find(|layer| layer.card() == Some(card))
        };
        of(card).filter(|layer| layer.can_compare())?;
        let all = self.searches.iter().map(|stander| stander.layer.read(cx));
        let under = all.filter(|layer| layer.card() != Some(card) && layer.can_compare());
        let on = |at: Rect| at.overlaps(Rect::new(hand.x, hand.y, 1., 1.));
        let mut under = under.filter(|layer| layer.bounds().is_some_and(on));
        under.next()?.card()
    }

    /// The next search is held against the one in front.
    pub(super) fn compare_next(&mut self, cx: &gpui::App) {
        let front = self.search.read(cx);
        self.connected.map.next_to = front.card().filter(|_| front.can_compare());
    }

    /// Holds a search of this canvas against the one in front. It comes to
    /// stand in the row of that one.
    pub(super) fn compare_with(&mut self, card: CardId, cx: &mut Context<Self>) {
        let front = self.search.clone();
        let Some(first) = front.read(cx).card().filter(|first| *first != card) else {
            return;
        };
        self.hold_beside(first, card, cx);
    }

    /// An answer stands beside one other, so it leaves the one before.
    fn tie(&mut self, pair: [CardId; 2], on: bool) {
        let canvas = &self.store.state.canvas;
        let is_known = canvas.connections.iter().any(|(a, b)| [*a, *b] == pair);
        let tied = &mut self.connected.tied;
        tied.retain(|tied| tied.pair != pair);
        if is_known != on {
            tied.push(maps::Tied {
                pair,
                on,
                asked: false,
            });
        }
        self.tie_searches();
    }

    /// Two searches become one comparison: the second shows both, in the row
    /// of the first.
    pub(super) fn hold_beside(&mut self, first: CardId, second: CardId, cx: &mut Context<Self>) {
        let row = self.card(first).map(|card| card.group);
        let Some((layer, lent)) = self.ready_search(second, cx).zip(self.lent(first, cx)) else {
            return;
        };
        layer.update(cx, |layer, cx| layer.hold_against(lent, cx));
        if let Some(stander) = self.stander_mut(&layer) {
            (stander.row, stander.joins) = (row, false);
        }
        self.tie([first, second], true);
        self.join_subjects(cx);
        self.settle_rows(cx);
        self.search_in_front(&layer, cx);
        self.come_to(Asked::Search, None, cx);
    }

    /// Puts a search into the row it goes on in, once it has its card.
    pub(super) fn join_subjects(&mut self, cx: &mut Context<Self>) {
        for i in 0..self.searches.len() {
            let stander = &self.searches[i];
            let Some(row) = stander.row.filter(|_| !stander.joins) else {
                continue;
            };
            let layer = stander.layer.clone();
            let there = layer.read(cx).card().and_then(|id| self.card(id));
            let Some(from) = there.map(|card| card.group) else {
                continue;
            };
            if from == row {
                self.searches[i].row = None;
                continue;
            }
            self.searches[i].joins = true;
            let join = m::Intent::Merge { from, into: row };
            self.then(m::Ask::Edit(join), move |this, _, _, cx| {
                if let Some(stander) = this.stander_mut(&layer) {
                    (stander.row, stander.joins) = (None, false);
                }
                this.settle_rows(cx);
            });
        }
    }
}
