//! What is seen when somebody comes to a canvas: the subject they worked on
//! last, large enough to go on with, and a piece of what stands over and under
//! it. Whoever was only gone for a moment finds the view they left.

use std::time::{Duration, Instant};

use gpui::Context;
use zephium_canvas::model::rows::{Stood, APART};
use zephium_canvas::model::{Camera, Id, Point, Rect};
use zephium_ui::tokens::{motion, space};

use super::rest::Asked;
use super::{camera, canvas_id, Place, Shell};
use crate::model::{self as m, WorkspaceId};

/// Whoever is back sooner finds the view just as it was.
const MOMENT: Duration = Duration::from_secs(30 * 60);
/// A row is not shown smaller to have more of it: its pages are still known
/// at a glance, and the words over them are read.
const LEAST: f32 = 0.3;
/// Where not all of it has room, this is how small it is at the most: one can
/// go on in it at once.
const ENOUGH: f32 = 0.46;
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
}

/// The view stays at one thing, whatever comes to stand around it.
struct Stays {
    since: Instant,
    at: Id,
    /// Where it was put last. Anything else that moves it has the say.
    view: Camera,
}

impl Coming {
    /// Something else is to be looked at.
    pub fn let_go(&mut self) {
        (self.stays, self.chosen) = (None, false);
    }

    /// The whole canvas moved under the view.
    pub fn go_along(&mut self, by: Point) {
        if let Some(stays) = &mut self.stays {
            stays.view.pan(by);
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
        let at = at.or_else(|| self.worked_last());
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
        let Some(stays) = &self.coming.stays else {
            return;
        };
        let canvas = self.canvas.read(cx);
        let is_over =
            stays.since.elapsed() > motion::fresh() || canvas.touched() || canvas.manipulating();
        let is_elsewhere = !is_same(canvas.heading(), stays.view);
        if is_over || is_elsewhere || self.place != Place::Canvas {
            self.coming.stays = None;
            return;
        }
        let Some(to) = self.view_at(stays.at) else {
            return;
        };
        if is_same(to, stays.view) {
            return;
        }
        if let Some(stays) = &mut self.coming.stays {
            stays.view = to;
        }
        self.canvas.update(cx, |c, cx| match c.travelling() {
            true => c.glide(to, cx),
            false => c.set_camera(to, cx),
        });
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

    fn worked_last(&self) -> Option<Id> {
        let laid = &self.rows.laid.things;
        let there = |id: &m::CardId| laid.contains_key(&canvas_id(*id));
        let recent = self.recent.iter().copied().find(there);
        let last = recent.or_else(|| {
            let runs = self
                .run_cards()
                .values()
                .map(|card| (card.changed, card.id));
            let cards = self.cards().iter().map(|card| (card.changed, card.id));
            let all = cards.chain(runs).filter(|(_, id)| there(id));
            Some(all.max()?.1)
        });
        last.map(canvas_id)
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

    fn view_at(&self, id: Id) -> Option<Camera> {
        let laid = &self.rows.laid;
        let thing = *laid.things.get(&id)?;
        let row = laid.rows.iter().find(|row| row.rect.overlaps(thing))?;
        Some(self.view_of(row, thing))
    }

    /// A row from close by: this thing of it and as much of what stands beside
    /// it as can still be read, and a piece of the rows over and under it.
    pub(super) fn view_of(&self, row: &Stood, thing: Rect) -> Camera {
        let area = self.area();
        let air = f32::from(space::s8());
        let (wide, high) = (area.free.size.x - 2. * air, area.free.size.y);
        let least = match row.rect.size.x * LEAST <= wide {
            true => LEAST,
            false => ENOUGH,
        };
        let shown = self.beside_in(row, thing, wide / least);
        // Only what stands over or under this part of it is seen with it.
        let has = |over: bool| {
            let rows = self.rows.laid.rows.iter().map(|r| r.rect);
            let near = match over {
                true => rows
                    .filter(|r| r.end().y <= row.rect.origin.y)
                    .max_by(|a, b| a.end().y.total_cmp(&b.end().y)),
                false => rows
                    .filter(|r| r.origin.y >= row.rect.end().y)
                    .min_by(|a, b| a.origin.y.total_cmp(&b.origin.y)),
            };
            near.is_some_and(|r| r.origin.x < shown.end().x && r.end().x > shown.origin.x)
        };
        // The gap is seen at the size of the view, and then the piece.
        let piece = |has: bool| if has { PIECE } else { 0. };
        let (over, under) = (piece(has(true)), piece(has(false)));
        let gaps = [over, under].iter().filter(|piece| **piece > 0.).count() as f32;
        let across = wide / shown.size.x;
        let down = (high - over - under) / (row.rect.size.y + gaps * APART);
        let zoom = across.min(down).clamp(least.min(across), 1.);
        // What is left over is shared by both.
        let taken = (row.rect.size.y + gaps * APART) * zoom + over + under;
        let left = (high - taken).max(0.);
        let top = match (over > 0., under > 0.) {
            (true, true) => over + APART * zoom + left / 2.,
            (true, false) => over + APART * zoom + left,
            (false, true) => 0.,
            (false, false) => left / 2.,
        };
        let middle = area.view.center();
        let at = Point::new(area.free.center().x, area.free.origin.y + top);
        let to = Point::new(shown.center().x, row.rect.origin.y);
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
}
