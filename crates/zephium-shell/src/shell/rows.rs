//! Where everything of a canvas stands: one row for each subject, and in it
//! what leads deeper, further to the right. The places follow from the order
//! alone, so nothing here decides about a corner of its own.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use gpui::{Context, Entity, Task, Window};
use zephium_canvas::model::rows::{gives_way, lay, Distance, Laid, Row, Thing, Wants};
use zephium_canvas::model::{Camera, Id, Point, Rect};
use zephium_core::product::{DOCUMENT, NOTE_WIDEST};

use super::aged::Aged;
use super::answer::AnswerLayer;
use super::board::{PAGE, READ_WIDE};
use super::{canvas_id, sessions, Shell};
use crate::model::{self as m, Bounds, CanvasBounds as _, CardId, CardKind, GroupId, PlacedBy};

/// Whether a search had pictures to keep when it was looked at.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Looked {
    Kept,
    /// Not yet, so many times.
    Bare(u8),
}

/// The rows of the canvas that is open.
#[derive(Default)]
pub(super) struct Rows {
    pub laid: Laid,
    /// The same as it was told: what stands in each, in its order.
    pub order: Vec<Row>,
    /// They have just become a workspace, and are seen one by one.
    pub together: Option<super::whole::Days>,
    /// How large what draws itself came out here. It is asked for again where
    /// that is away.
    pub sizes: HashMap<CardId, Point>,
    /// From how far the canvas was looked at last.
    pub distance: Distance,
    /// The part of it the searches were made ready for.
    pub near: Option<(Rect, Distance)>,
    /// What was seen of the pages of older searches is on its way, or was
    /// looked for.
    pub seen: HashMap<CardId, Task<()>>,
    /// Of these searches the first pictures are kept, or there were none yet.
    /// Soon the others that are here are looked at too.
    pub kept: HashMap<CardId, Looked>,
    pub keeps: Option<Task<()>>,
    /// How large the canvas was seen last, and from where one began to go
    /// away from it.
    pub zoom: f32,
    pub began: Option<Camera>,
    returns: Returns,
    /// What nobody was at for a while.
    pub aged: Aged,
    /// This one of those is opened now.
    pub opens: Option<Id>,
}

type Searches = Arc<BTreeMap<CardId, Arc<zephium_search::Subject>>>;

/// Subjects that came back later, and the row they began in.
#[derive(Default)]
struct Returns {
    of: Option<Searches>,
    rows: HashMap<GroupId, GroupId>,
}

/// What is there and has no card yet stands at the end.
const COMES: Id = Id::MAX;
/// The answer that is worked on, before it has its card.
const ANSWER: Id = Id::MAX - 1;
/// A question with its answer that was not read yet.
const ASKED: Wants = Wants::new(960., 420.);
/// A coding agent nothing was said to yet.
const BEGINS: Id = 0;
/// One the store has no card of yet.
const SESSION: Wants = Wants::new(sessions::SIDE.0, sessions::SIDE.1);
/// A search nobody measured yet.
const SEARCH: Wants = Wants::new(1028., 640.);
/// A note stands beside pages, and is read from as far as they are.
const NOTE: (f32, f32) = (480., 320.);
/// A long one goes on inside.
const LONG: f32 = 760.;

fn row_id(group: GroupId) -> Id {
    Id::from_be_bytes(group.bytes())
}

/// Where a person put each thing, and the row it stands in.
fn puts(order: &[Row]) -> HashMap<Id, (Option<Point>, Option<Point>)> {
    let things = |row: &Row| {
        let all = row.things.iter();
        all.map(|thing| (thing.id, (row.put, thing.put)))
            .collect::<Vec<_>>()
    };
    order.iter().flat_map(things).collect()
}

impl Shell {
    /// Where everything stands now. What draws itself is told, and the cards
    /// have their places from here.
    pub(super) fn settle_rows(&mut self, cx: &mut Context<Self>) {
        self.know_returns();
        let mut order = self.rows_now(cx);
        self.cover_aged(&mut order, cx);
        let laid = lay(&order);
        let by = self.rearrange(&laid, &order, cx);
        self.place_layers(&laid, by, cx);
        let layers: Vec<_> = self.answer_layers().cloned().collect();
        let mut read = Vec::new();
        for layer in &layers {
            read.extend_from_slice(layer.read(cx).seats());
            layer.update(cx, |l, cx| l.have_seats(cx));
        }
        let mut seats: HashMap<CardId, Bounds> = (laid.things.iter())
            .filter(|(id, _)| self.card(CardId::from(**id)).is_some())
            .map(|(id, rect)| (CardId::from(*id), Bounds::from_rect(*rect)))
            .collect();
        seats.extend((read.iter()).map(|(card, rect)| (*card, Bounds::from_rect(*rect))));
        // What rests is where its cover is.
        for card in self.cards().iter().filter(|c| self.rows.aged.holds(c.id)) {
            if let Some(row) = laid.row(self.row_it_joins(card.group)) {
                seats.insert(card.id, Bounds::from_rect(row.rect));
            }
        }
        (self.rows.laid, self.rows.order) = (laid, order);
        self.show_aged(cx);
        self.show_offered(cx);
        self.read_came(cx);
        self.read_namesake(cx);
        self.show_ground(cx);
        self.keep_reach(cx);
        if seats != self.store.seats {
            self.store.seats = seats;
            self.store.show_placing();
            // A line leads to where a page lies now.
            let laid = self.cards_laid();
            for layer in &layers {
                layer.update(cx, |l, cx| l.set_cards(laid.clone(), cx));
            }
        }
        self.show_laid(cx);
        self.follow_coming(cx);
        self.follow_covers(cx);
    }

    /// Every card that has a place, and where that is.
    pub(super) fn cards_laid(&self) -> HashMap<CardId, Rect> {
        let laid = self.cards().iter().filter(|card| self.laid(card));
        laid.map(|card| (card.id, card.bounds.rect())).collect()
    }

    /// What has no place any more is not drawn where it was, and what has one
    /// again is. A run says so without a word from the store.
    fn show_laid(&mut self, cx: &mut Context<Self>) {
        let unlaid = self.cards().iter().filter(|card| !self.laid(card));
        let unlaid: HashSet<CardId> = unlaid.map(|card| card.id).collect();
        if unlaid == self.unlaid {
            return;
        }
        let canvas = self.canvas.read(cx);
        let gone = unlaid.iter().map(|id| canvas_id(*id));
        let gone: Vec<Id> = gone.filter(|id| canvas.lies(*id).is_some()).collect();
        let back = self.unlaid.iter().filter(|id| !unlaid.contains(id));
        let back = back.filter_map(|id| Some((canvas_id(*id), self.card(*id)?.bounds.rect())));
        let back: Vec<_> = back.collect();
        self.unlaid = unlaid;
        self.update_shapes(&back, &gone, cx);
    }

    /// The same where something may be seen now that was not before.
    pub(super) fn stand_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let old = self.store.state.canvas.clone();
        self.sync(Some(&old), window, cx);
    }

    /// The cards that are there go to their new places. What is looked at
    /// stays where it is seen, whatever became larger over it. What a hand has
    /// just moved went away on purpose, so the view does not follow it.
    fn rearrange(&mut self, laid: &Laid, order: &[Row], cx: &mut Context<Self>) -> Point {
        let opens = std::mem::take(&mut self.rows.opens);
        let canvas = self.canvas.read(cx);
        let changed: Vec<(Id, Rect)> = (laid.things.iter())
            .filter(|(id, to)| canvas.lies(**id).is_some_and(|at| at != **to))
            .map(|(id, to)| (*id, *to))
            .collect();
        if changed.is_empty() {
            return Point::default();
        }
        let seen = canvas.heading().visible(canvas.viewport());
        let middle = seen.center();
        let before = self.rows.laid.things.iter();
        let (was, is) = (puts(&self.rows.order), puts(order));
        let before = before.filter(|(id, at)| {
            at.overlaps(seen) && laid.things.contains_key(id) && was.get(id) == is.get(id)
        });
        let off = |at: &Rect| {
            let (x, y) = (
                middle.x.clamp(at.origin.x, at.end().x) - middle.x,
                middle.y.clamp(at.origin.y, at.end().y) - middle.y,
            );
            x.hypot(y)
        };
        let anchor = before.min_by(|a, b| off(a.1).total_cmp(&off(b.1)));
        let stays = self.coming.stays_at();
        let stays = stays.and_then(|id| self.rows.laid.things.get_key_value(&id));
        let stays = stays.filter(|(id, _)| laid.things.contains_key(id));
        let anchor = stays.or(anchor);
        // A row that is opened stays under the hand that opened it.
        let opens = opens.and_then(|id| Some((laid.row(id)?.rect, self.rows.laid.row(id)?.rect)));
        let by = match opens {
            Some((to, at)) => Some(to.origin - at.origin),
            None => anchor.map(|(id, at)| laid.things[id].origin - at.origin),
        };
        let by = by.filter(|_| !canvas.manipulating());
        let by = by.unwrap_or_default();
        self.coming.go_along(by);
        self.canvas
            .update(cx, |canvas, cx| canvas.rearrange(&changed, by, cx));
        by
    }

    /// Whoever searches for the same again goes on in its row, also where the
    /// workspace has the two apart.
    fn know_returns(&mut self) {
        let canvas = &self.store.state.canvas;
        let known = self.rows.returns.of.as_ref();
        if known.is_some_and(|known| Arc::ptr_eq(known, &canvas.searches)) {
            return;
        }
        let mut first: HashMap<(zephium_search::Mode, String), GroupId> = HashMap::new();
        let mut rows = HashMap::new();
        let searches = canvas.searches.iter();
        // The oldest is first in this list.
        for (card, subject) in searches.filter_map(|(id, s)| Some((self.card(*id)?, s))) {
            let request = subject.request();
            let about = zephium_search::about(&request.query);
            let is_plain = !about.is_empty() && self.put_by_hand(card).is_none();
            if !is_plain || canvas.run_cards.contains_key(&card.id) {
                continue;
            }
            let row = *first.entry((request.mode, about)).or_insert(card.group);
            if row != card.group {
                rows.insert(card.group, row);
            }
        }
        self.rows.returns = Returns {
            of: Some(canvas.searches.clone()),
            rows,
        };
    }

    pub(super) fn row_it_joins(&self, group: GroupId) -> Id {
        row_id(*self.rows.returns.rows.get(&group).unwrap_or(&group))
    }

    /// The rows in their order, with everything that stands in them.
    pub(super) fn rows_now(&self, cx: &gpui::App) -> Vec<Row> {
        let canvas = &self.store.state.canvas;
        let mut rows: BTreeMap<Id, Vec<Thing>> = BTreeMap::new();
        let mut alone: Vec<Row> = Vec::new();
        let mut stand = |row: Id, id: Id, wants: Wants| {
            let thing = Thing {
                id,
                wants,
                put: None,
            };
            rows.entry(row).or_default().push(thing);
        };
        let taken: HashSet<CardId> = (self.answer_layers())
            .flat_map(|layer| layer.read(cx).seats().iter().map(|(card, _)| *card))
            .collect();
        for card in self.cards() {
            let id = card.id;
            let is_gone = self.navigation.closing.contains(&id) || taken.contains(&id);
            if is_gone || self.read_for_answer(card) || self.is_of_run_only(card, cx) {
                continue;
            }
            if let Some(at) = self.put_by_hand(card) {
                let wants = self.wants_of(card, Some(at), cx);
                alone.push(apart(canvas_id(id), at.rect().origin, wants));
                continue;
            }
            stand(
                self.row_it_joins(self.row_of_card(card, cx)),
                canvas_id(id),
                self.wants_of(card, None, cx),
            );
        }
        // Searches the workspace has no card of yet.
        for stander in &self.searches {
            let layer = stander.layer.read(cx);
            let Some(all) = layer.bounds() else { continue };
            if layer.card().is_some_and(|id| self.card(id).is_some()) {
                continue;
            }
            let of_run = layer.card().and_then(|id| canvas.run_cards.get(&id));
            let row = stander.row.or(of_run.map(|card| card.group));
            let id = Id::from(stander.layer.entity_id().as_u64());
            stand(
                row.map_or(COMES, |group| self.row_it_joins(group)),
                id,
                size(all.size),
            );
        }
        if let Some((id, row, all)) = self.answer_stands(cx) {
            stand(row, id, size(all.size));
        } else if let Some(card) = self.at_hand_unread(cx) {
            // It keeps its place until it is drawn there again.
            let known = self.rows.sizes.get(&card.id).copied();
            let row = self.row_it_joins(card.group);
            stand(row, canvas_id(card.id), known.map_or(ASKED, size));
        }
        for asked in self.asked_here().iter().filter(|asked| !asked.unsure) {
            let there = self
                .stood_run(asked.run)
                .and_then(|layer| layer.read(cx).span(cx));
            let known = there.map(|all| all.size);
            let known = known.or_else(|| self.rows.sizes.get(&asked.card).copied());
            stand(
                self.row_it_joins(asked.group),
                canvas_id(asked.card),
                known.map_or(ASKED, size),
            );
        }
        let sessions = self.session_layer.read(cx);
        // One that goes on has a new card, and stands where it began.
        let mut began: HashMap<CardId, Id> = HashMap::new();
        for work in &sessions.works {
            let id = canvas_id(work.card);
            let known = canvas.run_cards.get(&work.card);
            let put = known.and_then(|card| self.put_by_hand(card));
            let wants = known.map_or(SESSION, |card| self.wants_of(card, put, cx));
            if let Some(at) = put {
                alone.push(apart(id, at.rect().origin, wants));
                continue;
            }
            let row = known.map(|card| card.group).or(work.row);
            stand(
                row.map_or(COMES, |group| self.row_it_joins(group)),
                id,
                wants,
            );
            let first = work.first.unwrap_or(work.card);
            let whose = [Some(work.card), Some(first), work.page];
            began.extend(whose.into_iter().flatten().map(|of| (of, canvas_id(first))));
        }
        for parts in sessions.parts.values() {
            let known = canvas.run_cards.get(&parts.card);
            let row = known.map_or(COMES, |card| self.row_it_joins(card.group));
            stand(row, canvas_id(parts.card), parts.wants(cx));
        }
        if let Some(begins) = &sessions.begins {
            let row = begins.row.map_or(COMES, |group| self.row_it_joins(group));
            stand(row, BEGINS, SESSION);
        }
        if let Some((card, rect)) = self.connected.workflow.board_at() {
            let group = canvas.run_cards.get(&card).map(|card| card.group);
            stand(
                group.map_or(COMES, |group| self.row_it_joins(group)),
                canvas_id(card),
                size(rect.size),
            );
        }
        let rows = rows.into_iter().map(|(id, mut things)| {
            // What came of a piece of work stands right behind it.
            let place = |thing: &Thing| match thing.id {
                // Only what has no card has so small a number.
                id if id <= Id::from(u64::MAX) => (COMES, 0),
                id => {
                    let card = CardId::from(id);
                    let by = self.card(card).or_else(|| canvas.run_cards.get(&card));
                    let by = by.map(|card| card.origin);
                    let by = by.and_then(|by| match by {
                        m::Origin::Agent(by) => began.get(&by),
                        _ => None,
                    });
                    match began.get(&card).or(by) {
                        Some(first) if sessions.work(card).is_none() => (*first, id),
                        Some(first) => (*first, 0),
                        None => (id, 0),
                    }
                }
            };
            things.sort_by_cached_key(place);
            Row {
                id,
                put: None,
                cover: None,
                things,
            }
        });
        rows.chain(alone).collect()
    }

    /// A search a run made stands with what came of it, and alone only where
    /// the person looks at it.
    fn is_of_run_only(&self, card: &m::Card, cx: &gpui::App) -> bool {
        matches!(card.kind, CardKind::Search(_))
            && self.run_cards().contains_key(&card.id)
            && self.search_of(card.id, cx).is_none()
    }

    /// How far what is let go at `at` moves to lie clear of everything else
    /// that stands here. `own` are on the way themselves.
    pub(super) fn gives_way(&self, at: &[Rect], own: &[Id]) -> Point {
        let laid = &self.rows.laid;
        let others = laid.things.iter().filter(|(id, _)| !own.contains(id));
        let others = others.map(|(_, at)| *at);
        let rests = laid.rows.iter().filter(|row| row.rests).map(|row| row.rect);
        let all: Vec<_> = others.chain(rests).collect();
        gives_way(at, &all)
    }

    /// The same for cards that were carried together.
    pub(super) fn clear_of_others(&self, moves: Vec<(CardId, Bounds)>) -> Vec<(CardId, Bounds)> {
        let own: Vec<_> = moves.iter().map(|(id, _)| canvas_id(*id)).collect();
        let at: Vec<_> = moves.iter().map(|(_, at)| at.rect()).collect();
        let by = self.gives_way(&at, &own);
        let moved = own.iter().zip(at).map(|(id, at)| (*id, at.translated(by)));
        moved
            .map(|(id, at)| (id.into(), Bounds::from_rect(at)))
            .collect()
    }

    /// The clear place nearest to `center`, and as much of a move of the view
    /// as it takes to see it.
    pub(super) fn clear_place(
        &mut self,
        center: Point,
        size: (f32, f32),
        own: &[Id],
        cx: &mut Context<Self>,
    ) -> Rect {
        let size = Point::new(size.0, size.1);
        let at = center - size.scaled(0.5);
        let at = Rect::new(at.x, at.y, size.x, size.y);
        let by = self.gives_way(&[at], own);
        let at = at.translated(by);
        if by != Point::default() {
            self.see_all_of(at, cx);
        }
        at
    }

    /// Where a person put this card, if they did.
    pub(super) fn put_by_hand(&self, card: &m::Card) -> Option<Bounds> {
        let canvas = &self.store.state.canvas;
        let moved = self.store.placing.get(&(canvas.workspace.id, card.id));
        // One that only grew stays in its row.
        let grew = self.store.grows.get(&card.id);
        if let Some((_, bounds)) = moved.filter(|(ticket, _)| Some(ticket) != grew) {
            return Some(*bounds);
        }
        let stored = &self.store.link.current().canvas;
        let kept = stored
            .card(card.id)
            .filter(|_| stored.scope == canvas.scope);
        let kept = kept.unwrap_or(card);
        (kept.placed_by == PlacedBy::Person).then_some(kept.bounds)
    }

    pub(super) fn row_of_card(&self, card: &m::Card, cx: &gpui::App) -> GroupId {
        let search = matches!(card.kind, CardKind::Search(_));
        let layer = search.then(|| self.search_of(card.id, cx)).flatten();
        let joins = layer.and_then(|layer| self.stander(layer)?.row);
        joins.unwrap_or(card.group)
    }

    /// How large a card is in its row.
    fn wants_of(&self, card: &m::Card, put: Option<Bounds>, cx: &gpui::App) -> Wants {
        let kept = || {
            let canvas = &self.store.state.canvas;
            let grows = self.store.placing.get(&(canvas.workspace.id, card.id));
            let stored = &self.store.link.current().canvas;
            let own = stored.card(card.id).map_or(card.bounds, |c| c.bounds);
            put.or(grows.map(|(_, to)| *to)).unwrap_or(own)
        };
        match card.kind {
            CardKind::Search(_) => {
                let there = self.search_of(card.id, cx);
                let there = there.and_then(|layer| layer.read(cx).bounds());
                let known = there.map(|all| all.size);
                let known = known.or_else(|| self.rows.sizes.get(&card.id).copied());
                known.map_or(SEARCH, size)
            }
            CardKind::Note(_) if put.is_none() => {
                let own = kept().rect().size;
                let view = self.notes.get(&card.id).map(|(view, _)| view.read(cx));
                // A table and a document are as large as they say.
                let is_note = view.map_or(own.x <= f32::from(NOTE_WIDEST), |view| {
                    !view.is_table() && own.x != f32::from(DOCUMENT.0)
                });
                match is_note {
                    true => Wants::new(own.x.max(NOTE.0), own.y.clamp(NOTE.1, LONG)),
                    false => size(own),
                }
            }
            CardKind::Page(_) => put.map_or(PAGE, |put| size(put.rect().size)),
            CardKind::AgentSession(_) => size(sessions::room(kept().rect()).size),
            _ => size(kept().rect().size),
        }
    }

    /// The answer with its question and all that was asked before it: what it
    /// goes by, its row, and the room it takes.
    pub(super) fn answer_stands(&self, cx: &gpui::App) -> Option<(Id, Id, Rect)> {
        let layer = self.answer_layer.read(cx);
        let all = layer.span(cx)?;
        let place = layer.place().map(|(card, _)| card);
        let asked = self.answer_at_hand().and_then(|run| self.run_card(run));
        let of = asked.or_else(|| {
            let id = place?;
            self.run_cards().get(&id).or_else(|| self.card(id))
        });
        let row = self.connected.agent.row.or(of.map(|card| card.group));
        let id = of.map(|card| card.id).or(place).map_or(ANSWER, canvas_id);
        Some((id, row.map_or(COMES, |group| self.row_it_joins(group)), all))
    }

    /// It came out larger than its row was told, and the ones under it make
    /// room.
    pub(super) fn answer_grew(&mut self, layer: &Entity<AnswerLayer>, cx: &mut Context<Self>) {
        let of = match *layer == self.answer_layer {
            true => self.answer_stands(cx).map(|(id, _, all)| (id, all)),
            false => (self.stands_under(layer)).zip(layer.read(cx).span(cx)),
        };
        let Some((id, all)) = of else {
            return;
        };
        let known = self.rows.laid.things.get(&id);
        let off = known.map(|known| known.size - all.size);
        if off.is_some_and(|off| off.x.abs().max(off.y.abs()) > 1.) {
            self.settle_rows(cx);
        }
    }

    /// What draws itself goes to its place.
    fn place_layers(&mut self, laid: &Laid, by: Point, cx: &mut Context<Self>) {
        for stander in &self.searches {
            let layer = &stander.layer;
            let own = Id::from(layer.entity_id().as_u64());
            let card = layer.read(cx).card();
            let at = card.and_then(|id| laid.things.get(&canvas_id(id)));
            let Some(at) = at.or_else(|| laid.things.get(&own)) else {
                continue;
            };
            if let (Some(card), Some(all)) = (card, layer.read(cx).bounds()) {
                self.rows.sizes.insert(card, all.size);
            }
            let at = self.on_its_way(card, at.origin, cx);
            layer.update(cx, |layer, cx| layer.stand_at(at, cx));
        }
        if let Some((id, _, all)) = self.answer_stands(cx)
            && let Some(at) = laid.things.get(&id)
        {
            self.rows.sizes.insert(CardId::from(id), all.size);
            let by = at.origin - all.origin;
            self.answer_layer
                .update(cx, |layer, cx| layer.shift(by, cx));
        }
        let others: Vec<_> = self.answer_layers().skip(1).cloned().collect();
        for layer in others {
            let Some(id) = self.stands_under(&layer) else {
                continue;
            };
            let (at, all) = (laid.things.get(&id), layer.read(cx).span(cx));
            let Some((at, all)) = at.zip(all) else {
                continue;
            };
            self.rows.sizes.insert(CardId::from(id), all.size);
            let by = at.origin - all.origin;
            layer.update(cx, |layer, cx| layer.shift(by, cx));
        }
        let sessions = self.session_layer.read(cx);
        let works = sessions.works.iter().map(|w| w.card);
        let works = works.chain(sessions.parts.values().map(|parts| parts.card));
        let works = works.filter_map(|card| Some((card, laid.things.get(&canvas_id(card))?)));
        let works: Vec<_> = works.map(|(card, at)| (card, *at)).collect();
        let begins = laid.things.get(&BEGINS).copied();
        self.session_layer.update(cx, |l, cx| {
            l.place(&works, by, cx);
            if let Some((begins, at)) = l.begins.as_mut().zip(begins) {
                begins.at = at;
            }
        });
        if let Some((card, _)) = self.connected.workflow.board_at()
            && let Some(at) = laid.things.get(&canvas_id(card)).copied()
        {
            self.connected.workflow.rect = Some(at);
            self.flow_layer.update(cx, |l, cx| l.move_board(at, cx));
        }
    }

    /// A search goes to a new place as the cards do.
    fn on_its_way(&self, card: Option<CardId>, to: Point, cx: &gpui::App) -> Point {
        let shown = card.and_then(|id| self.canvas.read(cx).shown(canvas_id(id)));
        shown.map_or(to, |at| at.origin)
    }

    /// The searches go along with their cards while those move, in the hand
    /// or to another place.
    pub(super) fn follow_cards(&mut self, cx: &mut Context<Self>) {
        let onto = self.follow_carried(cx);
        for stander in &self.searches {
            let card = stander.layer.read(cx).card();
            let Some(at) = card.and_then(|id| self.canvas.read(cx).shown(canvas_id(id))) else {
                continue;
            };
            let layer = stander.layer.clone();
            layer.update(cx, |layer, cx| {
                layer.stand_at(at.origin, cx);
                layer.may_take(onto.is_some() && onto == card, cx);
            });
        }
    }

    /// Where letters stand on the canvas itself its ground is plain, and how
    /// wide the pages that lie there are laid out.
    fn show_ground(&mut self, cx: &mut Context<Self>) {
        let searches = self.searches.iter();
        let clear = searches.filter_map(|s| s.layer.read(cx).clearing());
        let answers = || self.answer_layers().map(|layer| layer.read(cx));
        let clear: Vec<Rect> = clear
            .chain(answers().filter_map(AnswerLayer::clearing))
            .collect();
        let read: HashSet<CardId> = answers().flat_map(AnswerLayer::seated_pages).collect();
        let unread: HashSet<CardId> = answers().flat_map(AnswerLayer::unread).copied().collect();
        let pages = self.cards().iter();
        let pages = pages.filter(|card| matches!(card.kind, CardKind::Page(_)));
        let wide = |card: &m::Card| {
            let stands = self.rows.laid.things.get(&canvas_id(card.id));
            let stands = stands.filter(|_| !read.contains(&card.id));
            stands.map_or(READ_WIDE, |at| at.size.x.max(READ_WIDE))
        };
        let seated = pages.map(|card| (card.id, wide(card))).collect();
        let mut board = self.board.borrow_mut();
        let is_new = board.clear != clear || board.unread != unread;
        (board.clear, board.unread) = (clear, unread);
        (board.seated, board.read) = (seated, read);
        drop(board);
        if is_new {
            self.canvas.update(cx, |_, cx| cx.notify());
        }
    }
}

/// Something a person put somewhere is a row of its own there.
fn apart(id: Id, at: Point, wants: Wants) -> Row {
    let thing = Thing {
        id,
        wants,
        put: None,
    };
    Row {
        id,
        put: Some(at),
        cover: None,
        things: vec![thing],
    }
}

fn size(of: Point) -> Wants {
    Wants::new(of.x, of.y)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::model::{Ask, Intent, Open, Origin};
    use crate::shell::bench::{run, Bench};
    use crate::shell::search::tests::{found, KETTLES};

    pub(in crate::shell) fn draw(b: &mut Bench) -> anyhow::Result<()> {
        b.cx.update_window(b.window, |_, w, cx| w.draw(cx).clear(cx))
    }

    pub(in crate::shell) fn asks(b: &mut Bench, words: &str) -> anyhow::Result<CardId> {
        let subject = found(words, KETTLES)?;
        let show = crate::shell::pictures::search::show;
        let (card, _) = show(b, words, (*subject).clone(), None, false)?;
        b.settle(|_| true, |s| s.connected.map.current == Some(card))?;
        draw(b)?;
        Ok(card)
    }

    fn opens(b: &mut Bench, origin: Origin) -> anyhow::Result<CardId> {
        let there = b.read(|s| s.cards().len());
        let page = Open::Page {
            url: "https://one.example/a".into(),
            title: "One".into(),
        };
        b.update(|s, _, _| {
            s.enqueue(Ask::Edit(Intent::Open {
                content: Open::Batch(vec![(page, None)]),
                origin,
            }));
        })?;
        b.settle(|_| true, |s| s.cards().len() > there)?;
        draw(b)?;
        let last = b.read(|s| s.cards().iter().map(|c| c.id).max_by_key(|id| id.bytes()));
        last.ok_or_else(|| anyhow::anyhow!("no page"))
    }

    fn stands(b: &mut Bench, card: CardId) -> Rect {
        b.read(|s| s.rows.laid.things[&canvas_id(card)])
    }

    #[test]
    fn the_next_subject_stands_under_and_what_leads_deeper_beside() -> anyhow::Result<()> {
        run(|b| {
            let film = asks(b, "inception movie")?;
            let kettle = asks(b, "descale a kettle")?;
            let (first, second) = (stands(b, film), stands(b, kettle));
            assert_eq!(first.origin.x, second.origin.x);
            assert!(second.origin.y > first.end().y);
            // One about the same goes on in its row, and so does a page.
            let cast = asks(b, "inception cast")?;
            b.settle(
                |_| true,
                |s| s.card(cast).map(|c| c.group) == s.card(film).map(|c| c.group),
            )?;
            draw(b)?;
            let page = opens(b, Origin::Result(film, 1))?;
            let (third, page) = (stands(b, cast), stands(b, page));
            assert_eq!(third.origin.y, first.origin.y);
            assert!(third.origin.x > first.end().x && page.origin.x > third.end().x);
            assert_eq!(stands(b, film), first);
            assert_eq!(stands(b, kettle).origin.x, second.origin.x);
            assert!(stands(b, kettle).origin.y > page.end().y);
            assert_eq!(b.read(|s| s.rows.laid.rows.len()), 2);
            Ok(())
        })
    }

    #[test]
    fn what_a_person_put_somewhere_stays_there() -> anyhow::Result<()> {
        run(|b| {
            let kettle = asks(b, "descale a kettle")?;
            let page = opens(b, Origin::Result(kettle, 1))?;
            let to = Rect::new(-2000., 300., PAGE.wide, PAGE.high);
            b.update(|s, w, cx| {
                let edit = vec![(canvas_id(page), to)];
                let canvas = s.canvas.clone();
                s.canvas_intent(&canvas, &zephium_canvas::Intent::Place(edit), w, cx);
            })?;
            assert_eq!(stands(b, page), to);
            asks(b, "eiffel tower")?;
            opens(b, Origin::Result(kettle, 2))?;
            assert_eq!(stands(b, page), to);
            assert_eq!(b.read(|s| s.card(page).map(|c| c.bounds.rect())), Some(to));
            Ok(())
        })
    }

    /// Two that are carried onto a third give way to it, and the view stays
    /// where it was, also when the step is taken back.
    #[test]
    fn the_view_does_not_follow_what_a_hand_moves() -> anyhow::Result<()> {
        run(|b| {
            let kettle = asks(b, "descale a kettle")?;
            let pages = [1, 2, 3].map(|n| opens(b, Origin::Result(kettle, n)));
            let pages = pages.into_iter().collect::<Result<Vec<_>, _>>()?;
            let (wide, high) = (PAGE.wide, PAGE.high);
            let place = |b: &mut Bench, moves: Vec<(Id, Rect)>| {
                b.update(|s, w, cx| {
                    let canvas = s.canvas.clone();
                    s.canvas_intent(&canvas, &zephium_canvas::Intent::Place(moves), w, cx);
                })
            };
            let apart = pages.iter().zip([0., 2., 4.]);
            let apart = apart.map(|(page, n)| {
                let at = Rect::new(-9000. + n * wide, 300., wide, high);
                (canvas_id(*page), at)
            });
            place(b, apart.collect())?;
            b.settle(|_| true, |s| s.waiting_edits.borrow().is_empty())?;
            let middle = stands(b, pages[0]).center();
            let view = |b: &mut Bench| {
                let mut at = None;
                b.update(|s, _, cx| at = Some(s.canvas.read(cx).heading()))?;
                draw(b)?;
                Ok::<_, anyhow::Error>(at.map(|at| (at.center, at.zoom())))
            };
            b.update(|s, _, cx| {
                let to = Camera::new(middle, 0.2);
                s.canvas.update(cx, |c, cx| c.set_camera(to, cx));
            })?;
            draw(b)?;
            let before = view(b)?;
            let onto = pages[..2].iter().map(|page| {
                let at = stands(b, *page);
                (canvas_id(*page), at.translated(Point::new(2. * wide, 40.)))
            });
            let onto: Vec<_> = onto.collect();
            place(b, onto.clone())?;
            b.settle(|_| true, |s| s.waiting_edits.borrow().is_empty())?;
            assert_ne!(
                stands(b, pages[1]),
                onto[1].1,
                "it did not have to give way"
            );
            assert_eq!(view(b)?, before);
            b.update(|s, w, cx| s.undo(w, cx))?;
            b.settle(|_| true, |s| s.waiting_edits.borrow().is_empty())?;
            assert_eq!(view(b)?, before);
            Ok(())
        })
    }

    /// Only what is near the view costs anything, and what is far is there
    /// again as it was.
    #[test]
    fn a_search_far_away_is_let_go_and_comes_back_whole() -> anyhow::Result<()> {
        run(|b| {
            let words = [
                "obsidian",
                "inception",
                "tesla",
                "lisbon",
                "granite",
                "tides",
            ];
            let cards = words.map(|words| asks(b, words)).into_iter();
            let cards = cards.collect::<Result<Vec<_>, _>>()?;
            let there = |s: &Shell, card, cx: &gpui::App| s.search_of(card, cx).is_some();
            let look = |b: &mut Bench, at: Rect| -> anyhow::Result<()> {
                b.update(|s, _, cx| {
                    let to = Camera::new(at.center(), 1.);
                    s.canvas.update(cx, |c, cx| c.set_camera(to, cx));
                })?;
                draw(b)?;
                draw(b)
            };
            let places: Vec<_> = cards.iter().map(|card| stands(b, *card)).collect();
            let far = places[5].translated(Point::new(0., 9_000.));
            look(b, far)?;
            b.update(|s, _, cx| {
                assert!(!cards[..5].iter().any(|card| there(s, *card, cx)));
            })?;
            look(b, places[0])?;
            b.update(|s, _, cx| {
                assert!(there(s, cards[0], cx));
                let front = s.search.read(cx);
                assert!(front.has(cards[0]) && s.current_search(cards[0]));
                assert!(front.subject().is_some());
            })?;
            let again: Vec<_> = cards.iter().map(|card| stands(b, *card)).collect();
            assert_eq!(again, places);
            Ok(())
        })
    }
    /// A coding agent stands behind what it was given, its page right behind
    /// it, and it stays there when it was made larger and when it goes on on
    /// another card.
    #[test]
    fn a_coding_agent_keeps_its_place_in_the_row() -> anyhow::Result<()> {
        use crate::shell::sessions::model::Work;
        use zephium_host::cards::outside::protocol::Provider;
        let page = |url: &str| Open::Page {
            url: url.into(),
            title: "A page".into(),
        };
        run(|b| {
            let given = b.opens(page("https://example.com/issue"), Origin::Field)?;
            let first = b.works("Mend it", &[given], None)?;
            let made = b.opens(page("https://example.com/made"), Origin::Agent(first))?;
            let next = b.works("Look it over", &[], Some(first))?;
            let work = |card, first, page| {
                let mut work = Work::new(card, &Provider::Claude, "Mend it", "slugs");
                (work.first, work.page) = (first, page);
                work
            };
            let tell = |b: &mut Bench, works: Vec<Work>| {
                b.update(|s, _, cx| {
                    s.session_layer.update(cx, |l, cx| {
                        l.clear(cx);
                        works.into_iter().for_each(|work| l.add(work, cx));
                    });
                    s.place_sessions(cx);
                })
            };
            let order = |b: &mut Bench, cards: &[CardId]| {
                b.read(|s| {
                    let at = |card: &CardId| s.rows.laid.things.get(&canvas_id(*card)).copied();
                    let all: Option<Vec<Rect>> = cards.iter().map(at).collect();
                    let all = all.unwrap_or_default();
                    all.windows(2).all(|two| {
                        two[0].origin.y == two[1].origin.y && two[0].end().x < two[1].origin.x
                    }) && all.len() == cards.len()
                })
            };
            tell(
                b,
                vec![work(first, None, Some(made)), work(next, None, None)],
            )?;
            assert!(order(b, &[given, first, made, next]));

            let was = b.read(|s| s.rows.laid.things[&canvas_id(first)]);
            let larger = Rect::new(was.origin.x, was.origin.y, 800., 900.);
            b.update(|s, w, cx| s.session_moved(first, was, larger, w, cx))?;
            b.settle(|_| true, |s| s.waiting_edits.borrow().is_empty())?;
            let (size, put) = b.read(|s| {
                let card = &s.run_cards()[&first];
                (
                    s.rows.laid.things[&canvas_id(first)].size,
                    s.put_by_hand(card),
                )
            });
            assert_eq!((size, put), (larger.size, None));
            assert!(order(b, &[given, first, made, next]));

            let on = b.works("Mend it", &[], Some(first))?;
            tell(
                b,
                vec![work(on, Some(first), Some(made)), work(next, None, None)],
            )?;
            assert!(order(b, &[given, on, made, next]));
            Ok(())
        })
    }
}
