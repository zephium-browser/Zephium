//! What is seen when somebody comes to a canvas: what waits for them or came
//! and was not seen yet, for that is why they come. Else the view they left,
//! and where nothing in it could be read, the last thing they used whole. Who
//! has not been here sees the subject worked on last, and a piece of what
//! stands over and under it.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use gpui::{Context, Window};
use zephium_canvas::model::rows::{Stood, APART};
use zephium_canvas::model::{Camera, Id, Point, Rect};
use zephium_core::product as p;
use zephium_ui::tokens::space;

use super::rest::Asked;
use super::work::At;
use super::{camera, canvas_id, Place, Shell};
use crate::model::{self as m, CardId, CardKind, GroupId, ResourceId};

/// What stands here is read bit by bit. The view follows it until nothing has
/// come for so long.
const COMES: Duration = Duration::from_secs(4);
/// Nothing is shown smaller to have more of it: its pages are live, and what
/// a search found and a note says is read.
const LEAST: f32 = 0.7;
/// So much smaller it may be for the rows beside it to be seen whole too.
const WITH: f32 = 0.85;
/// So much of the ones over and under it is seen.
const PIECE: f32 = 56.;

/// How somebody came to the canvas that is open.
#[derive(Default)]
pub(super) struct Coming {
    stays: Option<Stays>,
    /// The view was chosen for what they come back to.
    pub chosen: bool,
    /// Whoever waits for them here, whose question is to be seen.
    leads: Option<Leads>,
    /// They go to the day before the one that was in front, or to one after.
    pub turns: Option<bool>,
    /// What came together there, which they see once.
    pub together: Option<super::whole::Days>,
    /// This row is what they go there for.
    row: Option<GroupId>,
    /// These questions they were led to already. Who leaves one open and comes
    /// back comes for something else.
    met: HashSet<ResourceId>,
}

/// The view stays at one thing, whatever comes to stand around it.
struct Stays {
    since: Instant,
    at: Id,
    /// It is seen just as in this view, which somebody left.
    kept: Option<m::Camera>,
    /// Where it was put last. Anything else that moves it has the say.
    view: Camera,
}

#[derive(Clone, Copy)]
struct Leads {
    run: ResourceId,
    /// Its question was there, and the view went to it.
    seen: bool,
}

/// A view as it was kept.
pub(crate) fn camera_of(kept: m::Camera) -> Camera {
    let center = Point::new(kept.x as f32, kept.y as f32);
    Camera::new(center, kept.zoom_milli as f32 / 1000.)
}

impl Coming {
    /// Whether the view goes to this one's question from here.
    pub fn leads_to(&self, run: ResourceId) -> bool {
        self.leads.is_some_and(|leads| leads.run == run)
    }

    /// Something else is to be looked at.
    pub fn let_go(&mut self) {
        (self.stays, self.leads, self.chosen) = (None, None, false);
        (self.row, self.together) = (None, None);
    }

    /// The canvas that opens next is to be seen at this row of it.
    pub fn wants(&mut self, row: Option<GroupId>) {
        self.row = row;
    }

    pub fn wanted(&self) -> Option<GroupId> {
        self.row
    }

    /// What the view stays at, wherever it comes to stand.
    pub fn stays_at(&self) -> Option<Id> {
        self.stays.as_ref().map(|stays| stays.at)
    }

    /// The whole canvas moved under the view.
    pub fn go_along(&mut self, by: Point) {
        if let Some(stays) = &mut self.stays {
            // To pan is to pull the canvas the other way.
            stays.view.pan(by.scaled(-1.));
        }
    }
}

impl Shell {
    /// The person goes to another canvas.
    pub(super) fn leaves_canvas(&mut self, cx: &mut Context<Self>) {
        self.coming.let_go();
        self.close_covers(true, cx);
    }

    /// Finds the view for the canvas that has just opened.
    pub(super) fn frame_cards(&mut self, cx: &mut Context<Self>) {
        self.let_rest(cx);
        self.came_to_day();
        // Where the person has not been yet, a run may lead.
        self.lead_view(cx);
        let kept = self.store.state.canvas.workspace.camera;
        let kept = Some(kept).filter(|kept| *kept != m::Camera::default());
        let row = self.coming.row.take();
        let row = row.and_then(|row| self.rows.laid.row(self.row_it_joins(row)));
        let row = row.and_then(|row| self.rows.order.iter().find(|r| r.id == row.id));
        let wanted = row.and_then(|row| Some(row.things.first()?.id));
        let covered =
            self.store.state.canvas.front().is_some() || self.store.restore.flatten().is_some();
        let leads = self.comes_for();
        let leads = leads.filter(|_| !covered && wanted.is_none());
        self.coming.leads = leads.map(|run| Leads { run, seen: false });
        let leads = leads.and_then(|run| self.stands_for(run, cx));
        let kept = kept.filter(|_| wanted.is_none() && leads.is_none());
        let at = match kept {
            Some(kept) => kept.at.map(|at| canvas_id(at.card)),
            None => wanted.or(leads).or_else(|| self.worked_last(cx)),
        };
        let to = match kept {
            Some(kept) => self.view_kept(kept, covered, cx),
            None => at.and_then(|id| self.view_at_thing(id, cx)),
        };
        let to = to.unwrap_or_else(|| match kept {
            Some(kept) => camera_of(kept),
            None => self.overview(0.4),
        });
        let stays = kept.is_some() || !covered;
        self.coming.stays = at.filter(|_| stays).map(|at| Stays {
            since: Instant::now(),
            at,
            kept,
            view: to,
        });
        self.coming.chosen = kept.is_some() || at.is_some();
        self.canvas.update(cx, |c, cx| c.set_camera(to, cx));
        self.unsure = true;
        self.follow_asking(cx);
        (self.rows.began, self.rows.zoom) = (None, to.zoom());
        // They left it from so far away that it was its covers they saw.
        if to.zoom() < self.least_read() {
            self.show_far(true, cx);
        }
        if let Some(of) = self.coming.together.take() {
            self.show_together(of, cx);
        }
    }

    /// Who waits for an answer here, or else the last that finished and was
    /// not looked at.
    fn comes_for(&self) -> Option<ResourceId> {
        let mut asking = self.asking_here().into_iter();
        let is_new = |run: &ResourceId| !self.coming.met.contains(run);
        let asks = asking.find(is_new);
        asks.or_else(|| {
            let jobs = self.jobs().into_iter();
            let here = self.workspace();
            let ready = jobs.filter(|job| {
                let is_here = job.place.as_ref().map(|place| place.0) == here;
                job.at == At::Ready && is_here && self.run_card(job.id).is_some()
            });
            ready.map(|job| job.id).filter(is_new).max()
        })
    }

    /// What tells this view when one comes back to it.
    pub(crate) fn landmark(&self, view: Camera) -> Option<p::Landmark> {
        let id = self.thing_seen(view)?;
        let card = CardId::from(id);
        let is_card = self.card(card).is_some() || self.run_cards().contains_key(&card);
        let at = self.rows.laid.things.get(&id).filter(|_| is_card)?.origin;
        Some(p::Landmark {
            card,
            x: at.x.round() as i32,
            y: at.y.round() as i32,
        })
    }

    /// The view somebody left, wherever what they saw in it stands by now.
    /// Where they could read something in it they left it like that, and under
    /// an open page nothing moves. It may have been between two things: then it
    /// moves as little as it takes for the last one they used to be whole.
    fn view_kept(&self, kept: m::Camera, covered: bool, cx: &gpui::App) -> Option<Camera> {
        let view = self.view_left(kept)?;
        let area = self.area();
        let things = &self.rows.laid.things;
        if covered || things.values().any(|at| camera::reads(view, *at, area)) {
            return Some(view);
        }
        let last = self.worked_last(cx).and_then(|id| things.get(&id));
        let last = last.filter(|at| camera::sees(view, **at, area));
        let seen = || things.get(&self.thing_seen(view)?);
        Some(match last.or_else(seen) {
            Some(at) => camera::whole(view, *at, area, LEAST),
            None => view,
        })
    }

    fn view_left(&self, kept: m::Camera) -> Option<Camera> {
        let at = kept.at?;
        let there = self.rows.laid.things.get(&canvas_id(at.card))?.origin;
        let mut view = camera_of(kept);
        view.center.x += there.x.round() - at.x as f32;
        view.center.y += there.y.round() - at.y as f32;
        Some(view)
    }

    /// While nobody has moved the view, it stays right for what comes to
    /// stand here a moment later.
    pub(super) fn follow_coming(&mut self, cx: &mut Context<Self>) {
        self.follow_asking(cx);
        let Some(stays) = &self.coming.stays else {
            return;
        };
        let canvas = self.canvas.read(cx);
        let is_over = stays.since.elapsed() > COMES || canvas.touched() || canvas.manipulating();
        let is_elsewhere = !is_same(canvas.heading(), stays.view);
        if is_over || is_elsewhere || self.place != Place::Canvas {
            self.coming.stays = None;
            return;
        }
        let there = self.rows.laid.things.contains_key(&stays.at);
        let at = there.then_some(stays.at);
        // It may have gone into something else, as a page into an answer.
        let or_last = || self.worked_last(cx).filter(|_| stays.kept.is_none());
        let Some(at) = at.or_else(or_last) else {
            return;
        };
        let to = match stays.kept {
            Some(kept) => self.view_kept(kept, false, cx),
            None => self.view_at_thing(at, cx),
        };
        let Some(to) = to else { return };
        if is_same(to, stays.view) {
            return;
        }
        if let Some(stays) = &mut self.coming.stays {
            (stays.at, stays.view, stays.since) = (at, to, Instant::now());
        }
        self.canvas.update(cx, |c, cx| match c.travelling() {
            true => c.glide(to, cx),
            false => c.set_camera(to, cx),
        });
    }

    /// Who waits for an answer in this workspace, the one that began first
    /// before the others.
    pub(super) fn asking_here(&self) -> Vec<ResourceId> {
        let Some(here) = self.workspace() else {
            return vec![];
        };
        let tasks = self.store.state.attention.tasks.iter();
        let asks = |t: &p::Task| t.state == p::TaskState::NeedsYou;
        let tasks = tasks
            .filter(|(_, (t, at))| asks(t) && at.as_ref().is_some_and(|(at, _)| *at == here))
            .map(|(id, _)| *id);
        let jobs = self.jobs().into_iter();
        let jobs = jobs
            .filter(|job| job.at == At::Asks && job.place.as_ref().is_some_and(|p| p.0 == here))
            .map(|job| job.id);
        let mut all: Vec<_> = tasks.chain(jobs).collect();
        all.sort_unstable();
        all.dedup();
        all
    }

    /// What this run shows on the canvas.
    fn stands_for(&self, run: ResourceId, cx: &gpui::App) -> Option<Id> {
        let agent = &self.connected.agent;
        let own = || {
            let is_own = agent.key.is_some_and(|key| key.run == run) && !agent.aside;
            self.answer_stands(cx).filter(|_| is_own).map(|at| at.0)
        };
        let card = self.working.card_of(run).map(canvas_id);
        let stood = || self.run_card(run).map(|card| canvas_id(card.id));
        let id = card.or_else(own).or_else(stood)?;
        self.rows.laid.things.contains_key(&id).then_some(id)
    }

    /// The view goes to a question once it stands there.
    fn follow_asking(&mut self, cx: &mut Context<Self>) {
        let Some(Leads { run, seen: false }) = self.coming.leads else {
            return;
        };
        let canvas = self.canvas.read(cx);
        if canvas.touched() || self.place != Place::Canvas {
            self.coming.leads = None;
            return;
        }
        let Some(at) = self.stands_for(run, cx) else {
            return;
        };
        self.coming.leads = Some(Leads { run, seen: true });
        self.coming.met.insert(run);
        // It is before them, so it is no news any more.
        if self.job_of(run).is_some_and(|job| job.at == At::Ready) {
            self.enqueue(m::Ask::Edit(p::Intent::Reviewed(run)));
        }
        let heading = self.canvas.read(cx).heading();
        let rect = self.rows.laid.things[&at];
        let near = heading.zoom() >= LEAST && camera::shows(heading, rect, self.area());
        let view = match near {
            true => heading,
            false => self.view_at_thing(at, cx).unwrap_or(heading),
        };
        // The view may have come here with the canvas. Then it stays.
        self.coming.stays.take_if(|stays| stays.at != at);
        if !near {
            self.coming.stays = Some(Stays {
                since: Instant::now(),
                at,
                kept: None,
                view: heading,
            });
            self.go_or_be(view, cx);
        }
    }

    fn go_or_be(&mut self, to: Camera, cx: &mut Context<Self>) {
        if let Some(stays) = &mut self.coming.stays {
            stays.view = to;
        }
        self.followed = None;
        self.canvas.update(cx, |c, cx| c.glide(to, cx));
        cx.notify();
    }

    /// Goes to the question that waits here, from wherever one is, and from
    /// there on to the next. Whether there was another to go to.
    pub(super) fn go_to_asking(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let all = self.asking_here();
        let is_there = |run: ResourceId| {
            let at = self.stands_for(run, cx)?;
            let (rect, area) = (self.rows.laid.things[&at], self.area());
            let sees = camera::shows(self.canvas.read(cx).heading(), rect, area);
            (sees && self.place == Place::Canvas && !self.whole.read(cx).is_open()).then_some(())
        };
        let here = all.iter().position(|run| is_there(*run).is_some());
        let next = here.map_or(0, |n| (n + 1) % all.len());
        let Some(run) = all.get(next).copied().filter(|_| here != Some(next)) else {
            return false;
        };
        self.lead_to(run, window, cx);
        true
    }

    /// Shows what this one asks, on the canvas.
    pub(super) fn lead_to(&mut self, run: ResourceId, window: &mut Window, cx: &mut Context<Self>) {
        self.close_covers(false, cx);
        if self.place != Place::Canvas {
            self.go_back(window, cx);
        }
        let agent = &self.connected.agent;
        if agent.key.is_none_or(|key| key.run != run) || agent.aside {
            self.open_task(run, window, cx);
        }
        self.coming.let_go();
        self.canvas.update(cx, |canvas, _| canvas.untouch());
        self.coming.leads = Some(Leads { run, seen: false });
        self.follow_asking(cx);
    }

    /// What lies nearest to where one reads in this view, where it shows any:
    /// a third of the way down, for a subject is read from its first line.
    pub(super) fn thing_seen(&self, last: Camera) -> Option<Id> {
        let area = self.area();
        let (free, view) = (area.free, area.view.center());
        let at = Point::new(free.center().x, free.origin.y + free.size.y / 3.);
        let middle = last.center + (at - view).scaled(1. / last.zoom());
        let off = |r: &Rect| {
            let near = middle - r.center();
            let past = |by: f32, whole: f32| (by.abs() - whole / 2.).max(0.);
            past(near.x, r.size.x).hypot(past(near.y, r.size.y))
        };
        let there = self.rows.laid.things.iter();
        let there = there.filter(|(_, r)| camera::sees(last, **r, area));
        let near = there.min_by(|a, b| off(a.1).total_cmp(&off(b.1)));
        near.map(|(id, _)| *id)
    }

    pub(super) fn worked_last(&self, cx: &gpui::App) -> Option<Id> {
        let laid = &self.rows.laid.things;
        let there = |id: Id| laid.contains_key(&id).then_some(id);
        // What a run brought stands there as one.
        let run = |card: &m::Card| match card.kind {
            CardKind::AgentSession(run) | CardKind::Answer(run) => self.stands_for(run, cx),
            _ => there(canvas_id(card.id)),
        };
        let mut recent = self.recent.iter();
        recent.find_map(|id| there(canvas_id(*id))).or_else(|| {
            let runs = self.run_cards().values();
            let runs = runs.filter_map(|card| Some((card.changed, run(card)?)));
            let cards = self.cards().iter();
            let cards = cards.filter_map(|card| Some((card.changed, there(canvas_id(card.id))?)));
            Some(cards.chain(runs).max()?.1)
        })
    }

    pub(super) fn row_with(&self, id: Id) -> Option<Id> {
        let rows = self.rows.order.iter();
        let mut with = rows.filter(|row| row.things.iter().any(|thing| thing.id == id));
        with.next().map(|row| row.id)
    }

    /// The row from close by, with what was added to it last.
    pub(super) fn view_of_row(&self, row: &Stood, cx: &gpui::App) -> Camera {
        let order = self.rows.order.iter().find(|r| r.id == row.id);
        let last = order.and_then(|r| self.view_at_thing(r.things.last()?.id, cx));
        last.unwrap_or_else(|| self.view_of(row, row.rect))
    }

    /// This thing from close by. An answer is seen as it is when it comes.
    pub(super) fn view_at_thing(&self, id: Id, cx: &gpui::App) -> Option<Camera> {
        let is_at_hand = self.answer_stands(cx).is_some_and(|at| at.0 == id);
        let mut layers = self.answer_layers();
        let answer = layers.find(|layer| match **layer == self.answer_layer {
            true => is_at_hand,
            false => self.stands_under(layer) == Some(id),
        });
        let answer = answer.and_then(|layer| self.view_of_answer(layer, cx));
        answer.or_else(|| self.view_at(id))
    }

    pub(super) fn view_at(&self, id: Id) -> Option<Camera> {
        let laid = &self.rows.laid;
        let thing = *laid.things.get(&id)?;
        let row = laid.rows.iter().find(|row| row.rect.overlaps(thing))?;
        Some(self.view_of(row, thing))
    }

    /// A row from close by: this thing of it and as much of what stands beside
    /// it as can be read. Rows over and under it are seen whole where there is
    /// room for them, and the next ones as a piece.
    pub(super) fn view_of(&self, row: &Stood, thing: Rect) -> Camera {
        let area = self.area();
        let air = f32::from(space::s8());
        let (wide, high) = (area.free.size.x - 2. * air, area.free.size.y);
        let shown = self.beside_in(row, thing, wide / LEAST);
        // Only what stands over or under this part of it is seen with it.
        let near = |at: Rect, over: bool| {
            let rows = self.rows.laid.rows.iter().map(|r| r.rect);
            let next = match over {
                true => rows
                    .filter(|r| r.end().y <= at.origin.y)
                    .max_by(|a, b| a.end().y.total_cmp(&b.end().y)),
                false => rows
                    .filter(|r| r.origin.y >= at.end().y)
                    .min_by(|a, b| a.origin.y.total_cmp(&b.origin.y)),
            };
            next.filter(|r| r.origin.x < shown.end().x && r.end().x > shown.origin.x)
        };
        // How large it all is seen, with pieces of what comes next. The gap to
        // a piece is as large as the view makes it.
        let zoom = |whole: Rect| {
            let next = [near(whole, true), near(whole, false)];
            let pieces = next.iter().flatten().count() as f32;
            (high - pieces * PIECE) / (whole.size.y + pieces * APART)
        };
        let across = wide / shown.size.x;
        let row_rect = row.rect;
        let own = across.min(zoom(row_rect)).clamp(LEAST.min(across), 1.);
        let least = (own * WITH).max(LEAST).min(own);
        let mut whole = row_rect;
        for over in [true, false, true, false, true] {
            if let Some(next) = near(whole, over) {
                let both = whole.union(next);
                if zoom(both) >= least {
                    whole = both;
                }
            }
        }
        let zoom = own.min(zoom(whole)).max(least);
        let piece = |over| near(whole, over).map_or(0., |_| PIECE + APART * zoom);
        let (over, under) = (piece(true), piece(false));
        // What is left over is shared by both.
        let left = (high - whole.size.y * zoom - over - under).max(0.);
        let top = match (over > 0., under > 0.) {
            (true, true) | (false, false) => over + left / 2.,
            (true, false) => over + left,
            (false, true) => 0.,
        };
        // The rows begin at one line, so a longer one goes on to the right.
        let from = shown.origin.x;
        let (high_over, high) = (over / zoom, (over + under) / zoom + whole.size.y);
        let seen = Rect::new(from, whole.origin.y - high_over, wide / zoom, high);
        let rows = self.rows.laid.rows.iter().map(|r| r.rect);
        let ends = rows.filter(|r| r.overlaps(seen)).map(|r| r.end().x);
        let end = ends.fold(shown.end().x, f32::max).min(seen.end().x);
        let middle = area.view.center();
        let at = Point::new(area.free.center().x, area.free.origin.y + top);
        let to = Point::new((from + end) / 2., whole.origin.y);
        Camera::new(to - (at - middle).scaled(1. / zoom), zoom)
    }

    /// This thing with those of its row beside it that have room in `wide`.
    fn beside_in(&self, row: &Stood, thing: Rect, wide: f32) -> Rect {
        let all = self.rows.laid.things.values();
        let mut near: Vec<Rect> = all.filter(|r| row.rect.overlaps(**r)).copied().collect();
        // What came before it says more than what stands after it.
        let off = |r: &Rect| match r.center().x <= thing.center().x {
            true => thing.origin.x - r.origin.x,
            false => (r.origin.x - thing.origin.x) * 2.,
        };
        near.sort_by(|a, b| off(a).total_cmp(&off(b)));
        near.into_iter().fold(thing, |shown, next| {
            let both = shown.union(next);
            match both.size.x <= wide {
                true => both,
                false => shown,
            }
        })
    }

    /// Goes to what is nearest once where the view was left turns out to be
    /// empty. Answers come after the cards, so it waits for them. One that goes
    /// on from another is put elsewhere after a restart, and is what they saw.
    pub(super) fn find_sight(&mut self, cx: &mut Context<Self>) {
        if !self.unsure || self.place != Place::Canvas {
            return;
        }
        if self.canvas.read(cx).touched() {
            self.unsure = false;
            return;
        }
        if self.looks_for_answer() {
            return;
        }
        self.unsure = false;
        let all = self.lies();
        let now = self.canvas.read(cx).camera();
        let Some(to) = camera::found(now, &all, self.area()) else {
            return;
        };
        if self.answer_bounds(cx).is_some() {
            return self.come_to(Asked::Answer, Some(Duration::ZERO), cx);
        }
        self.canvas.update(cx, |c, cx| c.set_camera(to, cx));
    }
}

fn is_same(one: Camera, other: Camera) -> bool {
    let off = (one.center - other.center).scaled(one.zoom());
    off.x.abs() < 1. && off.y.abs() < 1. && (one.zoom() / other.zoom() - 1.).abs() < 0.01
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::bench::run;
    use crate::shell::rows::tests::{asks, draw};

    #[test]
    fn who_comes_back_sees_what_they_worked_on_and_a_piece_around_it() -> anyhow::Result<()> {
        run(|b| {
            asks(b, "inception movie")?;
            let middle = asks(b, "descale a kettle")?;
            asks(b, "wireless earbuds")?;
            b.update(|s, _, cx| s.go_to(middle, cx))?;
            for _ in 0..40 {
                b.cx.advance_clock(zephium_ui::motion::LOADER_FRAME * 2);
                draw(b)?;
            }
            b.update(|s, _, cx| {
                // Nobody has been here before.
                let state = std::sync::Arc::make_mut(&mut s.store.state);
                let canvas = std::sync::Arc::make_mut(&mut state.canvas);
                canvas.workspace.camera = m::Camera::default();
                let mut cards = canvas.cards.to_vec();
                for card in cards.iter_mut().filter(|c| c.id == middle) {
                    std::sync::Arc::make_mut(card).changed = i64::MAX;
                }
                canvas.cards = cards.into();
                s.frame_cards(cx);
                let (camera, area) = (s.canvas.read(cx).camera(), s.area());
                let rows: Vec<Rect> = s.rows.laid.rows.iter().map(|r| r.rect).collect();
                assert_eq!(rows.len(), 3);
                assert!(camera::shows(camera, rows[1], area), "{camera:?} {rows:?}");
                assert!(camera::sees(camera, rows[0], area));
                assert!(camera::sees(camera, rows[2], area));
            })
        })
    }

    #[test]
    fn a_view_is_found_as_it_was_left_wherever_its_things_stand_now() -> anyhow::Result<()> {
        run(|b| {
            for words in ["inception movie", "descale a kettle", "wireless earbuds"] {
                asks(b, words)?;
            }
            // The last one is whole in both, near by and from further away.
            let last = b.read(|s| s.rows.laid.rows[2].rect);
            for zoom in [1., 0.6] {
                b.update(|s, _, cx| {
                    let left = Camera::new(last.center(), zoom);
                    s.canvas.update(cx, |c, cx| c.set_camera(left, cx));
                    let kept = m::Camera {
                        x: left.center.x as i32,
                        y: left.center.y as i32,
                        zoom_milli: (left.zoom() * 1000.) as u16,
                        at: s.landmark(left),
                    };
                    let at = kept.at.expect("something is seen");
                    let keep = |s: &mut Shell, kept| {
                        let state = std::sync::Arc::make_mut(&mut s.store.state);
                        std::sync::Arc::make_mut(&mut state.canvas).workspace.camera = kept;
                    };
                    keep(s, kept);
                    s.leaves_canvas(cx);
                    s.frame_cards(cx);
                    assert!(is_same(s.canvas.read(cx).camera(), left));
                    // What stands over it was not as high then.
                    let at = p::Landmark {
                        y: at.y - 200,
                        ..at
                    };
                    let kept = m::Camera {
                        at: Some(at),
                        ..kept
                    };
                    keep(s, kept);
                    s.frame_cards(cx);
                    let now = s.canvas.read(cx).camera();
                    assert_eq!(now.center.y, left.center.y + 200.);
                    // It is not there yet. Then it is seen where it was.
                    let at = p::Landmark {
                        card: CardId::generate(),
                        ..at
                    };
                    keep(
                        s,
                        m::Camera {
                            at: Some(at),
                            ..kept
                        },
                    );
                    s.frame_cards(cx);
                    assert!(is_same(s.canvas.read(cx).camera(), left));
                })?;
            }
            Ok(())
        })
    }

    #[test]
    fn a_view_moves_only_where_nothing_in_it_could_be_read() -> anyhow::Result<()> {
        run(|b| {
            asks(b, "inception movie")?;
            asks(b, "wireless earbuds")?;
            let leaves = |s: &mut Shell, left: Camera, cx: &mut Context<Shell>| {
                s.canvas.update(cx, |c, cx| c.set_camera(left, cx));
                let kept = m::Camera {
                    x: left.center.x as i32,
                    y: left.center.y as i32,
                    zoom_milli: (left.zoom() * 1000.) as u16,
                    at: s.landmark(left),
                };
                let state = std::sync::Arc::make_mut(&mut s.store.state);
                std::sync::Arc::make_mut(&mut state.canvas).workspace.camera = kept;
                s.leaves_canvas(cx);
                s.frame_cards(cx);
            };
            b.update(|s, _, cx| {
                let (area, last) = (s.area(), s.rows.laid.rows[1].rect);
                let id = s.worked_last(cx).expect("it was just asked");
                let thing = s.rows.laid.things[&id];
                assert!(camera::shows(Camera::new(last.center(), 1.), thing, area));
                // So much of its foot is under the upper edge.
                let over = area.view.size.y / 2. - (area.free.origin.y - area.view.origin.y);
                let foot = |seen: f32| Point::new(thing.center().x, thing.end().y - seen + over);
                // They read its end, and find it like that. So they do where
                // a page lies in front of a view in which nothing can be read.
                let reads = Camera::new(foot(thing.size.y * 0.7), 1.);
                assert!(!camera::shows(reads, thing, area));
                leaves(s, reads, cx);
                assert!(is_same(s.canvas.read(cx).camera(), reads));
                let between = foot(40.);
                let kept = m::Camera {
                    x: between.x as i32,
                    y: between.y as i32,
                    zoom_milli: 1000,
                    at: s.landmark(Camera::new(between, 1.)),
                };
                let under = s.view_kept(kept, true, cx).expect("it is there");
                assert!(is_same(under, Camera::new(between, 1.)));
                leaves(s, Camera::new(between, 1.), cx);
                let now = s.canvas.read(cx).camera();
                assert!(camera::shows(now, thing, area), "{now:?} {thing:?}");
                assert!(now.center.y < between.y && now.zoom() == 1.);
                assert!(!s.whole.read(cx).is_open());
                // From where nothing can be read it was its covers they saw.
                leaves(s, Camera::new(between, 0.2), cx);
                assert!(s.whole.read(cx).is_open());
            })
        })
    }

    #[test]
    fn what_finished_meanwhile_is_where_one_arrives_once() -> anyhow::Result<()> {
        use zephium_core::product::{Proof, WorkState};
        run(|b| {
            let run_card = b.works("Trains to Gdansk", &[], None)?;
            asks(b, "wireless earbuds")?;
            b.update(|s, _, cx| {
                let card = s.run_cards()[&run_card].clone();
                let CardKind::AgentSession(run) = card.kind else {
                    panic!("it is a run");
                };
                s.work.spans = vec![p::WorkSpan {
                    workspace: s.workspace(),
                    source: Proof::Run(run),
                    title: "Trains to Gdansk".into(),
                    line: "The 7:12 is the one".into(),
                    state: WorkState::Review,
                    all_day: false,
                    start_ms: 0,
                    end_ms: Some(1),
                    doer: p::Doer::Zephium,
                }];
                assert_eq!(s.comes_for(), Some(run));
                s.frame_cards(cx);
                let at = s.rows.laid.things[&canvas_id(run_card)];
                let now = s.canvas.read(cx).heading();
                assert!(camera::shows(now, at, s.area()), "{now:?} {at:?}");
                assert_eq!(s.comes_for(), None);
            })
        })
    }

    #[test]
    fn whoever_leaves_a_page_is_back_at_that_page() -> anyhow::Result<()> {
        run(|b| {
            for url in [
                "https://a.example/",
                "https://b.example/",
                "https://c.example/",
            ] {
                let before = b.read(|s| s.cards().len());
                b.update(|s, _, _| s.open_page(url.into(), crate::model::Origin::Field))?;
                b.settle(
                    |_| true,
                    |s| s.open_page_id().is_some() && s.cards().len() > before,
                )?;
                draw(b)?;
                let page = b.read(Shell::open_page_id);
                b.update(|s, w, cx| s.go_back(w, cx))?;
                b.settle(|_| true, |s| s.place == Place::Canvas)?;
                draw(b)?;
                b.update(|s, _, cx| {
                    let at = s.rows.laid.things[&canvas_id(page.unwrap())];
                    let seen = s.canvas.read(cx).heading();
                    assert!(camera::shows(seen, at, s.area()), "{url}: {at:?} {seen:?}");
                    // All of it in one go is one row.
                    assert_eq!(s.rows.laid.rows.len(), 1);
                })?;
            }
            Ok(())
        })
    }
}
