//! What is seen when somebody comes to a canvas: the subject they worked on
//! last, large enough to go on with, and a piece of what stands over and under
//! it. Whoever was only gone for a moment finds the view they left.

use std::time::{Duration, Instant};

use gpui::{Context, Window};
use zephium_canvas::model::rows::{Stood, APART};
use zephium_canvas::model::{Camera, Id, Point, Rect};
use zephium_core::product as p;
use zephium_ui::tokens::space;

use super::rest::Asked;
use super::work::At;
use super::{camera, canvas_id, Place, Shell};
use crate::model::{self as m, CardKind, ResourceId, WorkspaceId};

/// Whoever is back sooner finds the view just as it was.
const MOMENT: Duration = Duration::from_secs(30 * 60);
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
    /// When each canvas was left in this window.
    left: std::collections::HashMap<WorkspaceId, Instant>,
    stays: Option<Stays>,
    /// The view was chosen for what they come back to.
    pub chosen: bool,
    /// Whoever waits for them here, whose question is to be seen.
    leads: Option<Leads>,
}

/// The view stays at one thing, whatever comes to stand around it.
struct Stays {
    since: Instant,
    at: Id,
    /// Where it was put last. Anything else that moves it has the say.
    view: Camera,
}

#[derive(Clone, Copy)]
struct Leads {
    run: ResourceId,
    /// Its question was there, and the view went to it.
    seen: bool,
}

impl Coming {
    /// Whether the view goes to this one's question from here.
    pub fn leads_to(&self, run: ResourceId) -> bool {
        self.leads.is_some_and(|leads| leads.run == run)
    }

    /// Something else is to be looked at.
    pub fn let_go(&mut self) {
        (self.stays, self.leads, self.chosen) = (None, None, false);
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
        if let Some(here) = self.workspace() {
            self.coming.left.insert(here, Instant::now());
        }
        self.coming.let_go();
        self.close_covers(true, cx);
    }

    /// Finds the view for the canvas that has just opened.
    pub(super) fn frame_cards(&mut self, cx: &mut Context<Self>) {
        // Where the person has not been yet, a run may lead.
        self.lead_view(cx);
        let kept = self.store.state.canvas.workspace.camera;
        let is_kept = kept != m::Camera::default();
        let kept = Camera::new(
            Point::new(kept.x as f32, kept.y as f32),
            kept.zoom_milli as f32 / 1000.,
        );
        let here = self.workspace();
        let gone = here.and_then(|id| self.coming.left.get(&id));
        let is_back = is_kept && gone.is_some_and(|at| at.elapsed() < MOMENT);
        let covered =
            self.store.state.canvas.front().is_some() || self.store.restore.flatten().is_some();
        let day = self.day_view().filter(|_| self.cards().is_empty());
        let at = is_kept.then(|| self.thing_seen(kept)).flatten();
        // What waits for them comes before what they did last.
        let leads = self.asking_here().first().copied().filter(|_| !covered);
        self.coming.leads = leads.map(|run| Leads { run, seen: false });
        let at = at.filter(|_| leads.is_none());
        let at = at.or_else(|| self.stands_for(leads?, cx));
        let at = at.or_else(|| self.worked_last(cx));
        let view = at.and_then(|id| self.view_at(id));
        let to = match is_back || covered && is_kept {
            true => kept,
            false => day.or(view).unwrap_or_else(|| self.overview(0.4)),
        };
        let stays = !is_back && !covered && day.is_none();
        self.coming.stays = at.filter(|_| stays).map(|at| Stays {
            since: Instant::now(),
            at,
            view: to,
        });
        self.coming.chosen = is_back || at.is_some();
        self.canvas.update(cx, |c, cx| c.set_camera(to, cx));
        self.unsure = true;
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
        // It may have gone into something else, as a page into an answer.
        let there = self.rows.laid.things.contains_key(&stays.at);
        let at = there.then_some(stays.at);
        let Some(at) = at.or_else(|| self.worked_last(cx)) else {
            return;
        };
        let Some(to) = self.view_at(at) else { return };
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
        let heading = self.canvas.read(cx).heading();
        let rect = self.rows.laid.things[&at];
        let near = heading.zoom() >= LEAST && camera::shows(heading, rect, self.area());
        let view = match near {
            true => heading,
            false => self.view_at(at).unwrap_or(heading),
        };
        self.coming.stays = (!near).then(|| Stays {
            since: Instant::now(),
            at,
            view: heading,
        });
        if !near {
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

    fn worked_last(&self, cx: &gpui::App) -> Option<Id> {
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
    pub(super) fn view_of_row(&self, row: &Stood) -> Camera {
        let things = &self.rows.laid.things;
        let order = self.rows.order.iter().find(|r| r.id == row.id);
        let last = order.and_then(|r| things.get(&r.things.last()?.id));
        self.view_of(row, last.copied().unwrap_or(row.rect))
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
                let left = s.canvas.read(cx).heading();
                let kept = m::Camera {
                    x: left.center.x as i32,
                    y: left.center.y as i32,
                    zoom_milli: (left.zoom() * 1000.) as u16,
                };
                let state = std::sync::Arc::make_mut(&mut s.store.state);
                std::sync::Arc::make_mut(&mut state.canvas).workspace.camera = kept;
                // Only gone for a moment.
                s.leaves_canvas(cx);
                s.frame_cards(cx);
                assert!(is_same(s.canvas.read(cx).camera(), left));
                // The next morning.
                s.coming.left.clear();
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
