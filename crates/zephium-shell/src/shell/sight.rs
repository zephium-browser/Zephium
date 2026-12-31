//! Where the view of the canvas goes: to a card, to everything, along with a
//! run, and never under the field or the island.

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{Context, RenderImage, Task, Window};
use zephium_canvas::model::{Camera, Point, Rect};
use zephium_ui::parts::ground::Layout;
use zephium_ui::tokens::{motion, size, space};

use super::board::{FOLLOWED, READABLE};
use super::rest::Asked;
use super::{camera, canvas_id, join, Place, Shell};
use crate::media;
use crate::model::{self as m, CanvasBounds as _, CardId};

/// The nearest the view goes along with a run.
const CALM: f32 = 0.8;
/// The room it leaves around what a run made.
const AIR: f32 = 24.;
/// How long a press on a page's picture waits for the page.
const WAITS: Duration = Duration::from_secs(4);

/// A click on the picture of a page. It goes on to the page once that is up
/// and shows there what was pressed, and is dropped otherwise: a page read
/// anew may have something else under the same point.
pub(super) struct Pressed {
    card: CardId,
    /// Where, in shares of the page's width and height.
    at: Point,
    /// The page's height over its width.
    high: f32,
    seen: Arc<RenderImage>,
    since: Instant,
    _wait: Task<()>,
}

impl Shell {
    /// The canvas and the part of it nothing covers, as the layout is heading.
    pub(super) fn area(&self) -> camera::Area {
        self.area_over(self.island.settled())
    }

    /// The same over a bar that is this high.
    pub(super) fn area_over(&self, bar: gpui::Pixels) -> camera::Area {
        let well = self.settled_well();
        let side = |v: gpui::Pixels| f32::from(v);
        let (x, y) = (side(well.left()), side(well.top()));
        let (w, h) = (
            side(well.size.width).max(1.),
            side(well.size.height).max(1.),
        );
        // Clear of the field hanging from the top edge and of the island.
        let (air, top) = (side(space::s32()), side(size::field_bar() + space::s24()));
        let foot = air.max(side(bar + space::s16() * 2.));
        let free = Rect::new(
            x + air,
            y + top,
            (w - air * 2.).max(160.),
            (h - top - foot).max(160.),
        );
        camera::Area {
            view: Rect::new(x, y, w, h),
            free,
        }
    }

    /// Where everything in the window stands now.
    pub(super) fn layout(&self) -> Layout {
        let (w, h) = self.size;
        let corner = self.tools.corner;
        Layout {
            window: gpui::size(gpui::px(w), gpui::px(h)),
            card: self.tools.width(),
            corner: (corner > gpui::px(0.)).then_some(corner),
            out: self.tools.out.part(),
            kept: self.tools.kept.part(),
            agent: self.aside_part(),
            aside: self.tools.aside.part(),
        }
    }

    /// The canvas in the window, beside as much of the sides as is kept.
    pub(super) fn well(&self) -> gpui::Bounds<gpui::Pixels> {
        self.layout().well()
    }

    /// As much of it as the sides leave free.
    pub(super) fn seen(&self) -> gpui::Bounds<gpui::Pixels> {
        self.layout().seen()
    }

    /// From where to where that is, counted from the canvas's own corner.
    pub(super) fn seen_in_well(&self) -> (gpui::Pixels, gpui::Pixels) {
        let (well, seen) = (self.well(), self.seen());
        (seen.left() - well.left(), seen.right() - well.left())
    }

    /// The canvas once everything lies still.
    pub(super) fn settled_well(&self) -> gpui::Bounds<gpui::Pixels> {
        Layout {
            kept: self.tools.kept.goal(),
            agent: self.aside_goal(),
            card: self.tools.settled_width(),
            ..self.layout()
        }
        .well()
    }

    /// A side takes room from the canvas or gives it back. What lies on it
    /// stays where it is beside the edge it is read from, and wherever the
    /// view is on its way to is found under the new middle.
    pub(super) fn bear_sides(&mut self, before: gpui::Pixels, cx: &mut Context<Self>) {
        let by = f32::from(self.settled_well().size.width - before) / 2.;
        if by != 0. {
            let by = zephium_canvas::model::Point::new(by, 0.);
            self.stay_at_rest(|this, cx| this.canvas.update(cx, |c, _| c.bear(by)), cx);
        }
    }

    /// Where the view is or is going, and what of the canvas is seen there
    /// from one side to the other.
    pub(super) fn seen_across(&self, cx: &gpui::App) -> (Camera, Vec<Rect>) {
        let (now, area) = (self.canvas.read(cx).heading(), self.area());
        let mut all = self.lies();
        // What came before it may be out of sight.
        all.extend(self.answer_bounds(cx));
        all.retain(|world| camera::sees_across(now, *world, area));
        (now, all)
    }

    /// The agent takes a part of the canvas. What was in sight stays in sight,
    /// and the view goes back once there is room again and nobody moved it.
    pub(super) fn give_way(
        &mut self,
        open: bool,
        (from, sight): (Camera, Vec<Rect>),
        cx: &mut Context<Self>,
    ) {
        let gave = self.gave_way.take();
        // What it came to rest at finds its new place by itself.
        if self.place != Place::Canvas || self.is_at_rest(cx) {
            return;
        }
        let to = if open {
            let canvas = self.canvas.read(cx);
            let mut now = canvas.heading();
            if !canvas.travelling() {
                // It is taken along a frame at a time while the side slides.
                let rest = f32::from(self.settled_well().size.width - self.held.width) / 2.;
                now = Camera::new(now.center + Point::new(rest / now.zoom(), 0.), now.zoom());
            }
            let to = camera::make_room(now, &sight, self.area());
            if super::rest::same(now, to) {
                return;
            }
            self.gave_way = Some((to, from));
            to
        } else {
            match gave.filter(|(to, _)| super::rest::same(*to, from)) {
                Some((_, back)) => back,
                None => return,
            }
        };
        let there = self.before_sides(to);
        self.canvas.update(cx, |c, cx| {
            c.glide(to, cx);
            // One that is there at once goes along with the side.
            if !c.travelling() {
                c.set_camera(there, cx);
            }
        });
    }

    /// The same while the side slides. A window that changes its size keeps
    /// what is in its middle, and a search somebody reads its first words.
    pub(super) fn hold_sides(&mut self, resized: bool, cx: &mut Context<Self>) {
        let now = self.well().size;
        let was = std::mem::replace(&mut self.held, now);
        if was == now || was.width <= gpui::px(0.) || resized && !self.reads_search(cx) {
            return;
        }
        let half = |now: gpui::Pixels, was: gpui::Pixels| f32::from(now - was) / 2.;
        let high = if resized {
            half(now.height, was.height)
        } else {
            0.
        };
        let by = zephium_canvas::model::Point::new(half(now.width, was.width), high);
        self.stay_at_rest(
            |this, cx| this.canvas.update(cx, |c, cx| c.lean(by, cx)),
            cx,
        );
    }

    /// Whether the search that is open lies in the view from side to side.
    fn reads_search(&self, cx: &Context<Self>) -> bool {
        /// So far to the side is still the same place.
        const NEAR: f32 = 24.;
        let camera = self.canvas.read(cx).camera();
        let first = self.search.read(cx).first_view();
        self.place == Place::Canvas
            && first.is_some_and(|first| {
                (first.center().x - camera.center.x).abs() * camera.zoom() < NEAR
            })
    }

    /// `to` as it has to be now, so that it is `to` once the sides that move
    /// lie still.
    pub(super) fn before_sides(&self, to: Camera) -> Camera {
        if self.held.width <= gpui::px(0.) {
            return to;
        }
        let rest = f32::from(self.settled_well().size.width - self.held.width) / 2.;
        let off = zephium_canvas::model::Point::new(rest / to.zoom(), 0.);
        Camera::new(to.center - off, to.zoom())
    }

    /// The canvas without the sides that are on their way: as wide as it gets
    /// before everything lies still.
    pub(super) fn widest_well(&self) -> gpui::Bounds<gpui::Pixels> {
        let layout = self.layout();
        let still = |moving: bool, part: f32| if moving { 0. } else { part };
        Layout {
            kept: still(self.tools.kept.moving(), layout.kept),
            agent: still(self.tools.aside.moving(), layout.agent),
            ..layout
        }
        .well()
    }

    /// Goes along to a page an agent opened, as near as it takes to see what
    /// happens on it.
    pub(super) fn follow_card(&mut self, card: Rect, cx: &mut Context<Self>) {
        /// A little more than it takes, for the card's own frame.
        const SURE: f32 = 1.1;
        let page = self.board.borrow().doc_width;
        self.follow(card, FOLLOWED * page * SURE / card.size.x.max(1.), cx);
    }

    /// The island grows over a run, or goes back: what is followed moves
    /// clear of it, and so does what was asked last.
    pub(super) fn keep_clear(&mut self, cx: &mut Context<Self>) {
        let island = self.island.settled();
        if std::mem::replace(&mut self.cleared, island) == island {
            return;
        }
        let shell = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = shell.update(cx, |this, cx| match this.followed {
                Some((newest, least)) => this.follow(newest, least, cx),
                None => this.rest_again(false, cx),
            });
        });
    }

    /// Lets the page on this card have the pointer and the keyboard where it
    /// lies, or gives both back to the canvas. One too small to be read is
    /// brought nearer.
    pub(super) fn use_here(
        &mut self,
        card: Option<CardId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let old = std::mem::replace(&mut self.board.borrow_mut().in_use, card);
        if let Some(id) = old.filter(|_| card.is_none()) {
            self.pages.borrow_mut().blur(id, &self.focus, window, cx);
        }
        match card {
            Some(id) => {
                self.pages.borrow_mut().focus(id, window, cx);
                let at = self.card(id).map(|card| card.bounds.rect());
                let zoom = self.canvas.read(cx).camera().zoom();
                let page = self.board.borrow().width_of(id);
                if let Some(at) = at.filter(|at| at.size.x * zoom < READABLE * page) {
                    self.look_near(at, READABLE, cx);
                }
            }
            None => self.focus_canvas(window, cx),
        }
        self.canvas.update(cx, |_, cx| cx.notify());
    }

    /// A click on a page that could not take it: the page is used from here
    /// on, and gets the click if it still shows what was clicked.
    pub(super) fn press_page(
        &mut self,
        card: CardId,
        at: Point,
        high: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let seen = self.board.borrow().media.picture(card);
        self.use_here(Some(card), window, cx);
        // Where there was no picture, nothing on the page was pressed.
        self.pressed = seen.map(|seen| {
            let wait = cx.spawn(async move |this, cx| loop {
                // As long as a picture of a page that just came waits.
                cx.background_executor().timer(motion::open()).await;
                if !this
                    .update(cx, |this, cx| this.look_at_pressed(cx))
                    .unwrap_or(false)
                {
                    break;
                }
            });
            Pressed {
                card,
                at,
                high,
                seen,
                since: cx.background_executor().now(),
                _wait: wait,
            }
        });
    }

    /// The press that still waits: nothing else was pressed since, the page is
    /// still the one in use, and it has not been too long.
    fn awaits_press(&self, cx: &mut Context<Self>) -> Option<&Pressed> {
        let press = self.pressed.as_ref()?;
        let waited = cx
            .background_executor()
            .now()
            .saturating_duration_since(press.since);
        // Also one inside a page, which the canvas never hears of.
        // The press waited for is older than the wait, any newer one is not.
        let again =
            !cfg!(test) && zephium_page_surface::last_press().is_some_and(|ago| ago < waited);
        let stands = !again
            && waited < WAITS
            && self.place == Place::Canvas
            && self.board.borrow().in_use == Some(press.card);
        stands.then_some(press)
    }

    /// Takes a picture of the waiting page, once there is something to see.
    /// Returns whether to look again.
    fn look_at_pressed(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(card) = self.awaits_press(cx).map(|press| press.card) else {
            self.pressed = None;
            return false;
        };
        let up = self.pages.borrow().presented(card)
            && self.board.borrow().reveals.contains_key(&card)
            && !self.canvas.read(cx).manipulating();
        if up && !self.decoding.contains_key(&card) {
            self.pages.borrow().capture(card);
        }
        true
    }

    /// A picture was just taken of the page on `card`.
    pub(super) fn page_pictured(
        &mut self,
        card: CardId,
        now: &RenderImage,
        cx: &mut Context<Self>,
    ) {
        let Some(press) = self.awaits_press(cx).filter(|press| press.card == card) else {
            return;
        };
        let at = (press.at.x, press.at.y);
        if !media::same_spot(&press.seen, now, at, press.high) {
            return;
        }
        let tap = self.pages.borrow_mut().tap(card, at.0, at.1);
        if let Some(tap) = tap {
            self.pressed = None;
            // A page may draw the window from within the press.
            cx.defer(move |_| tap());
        }
    }

    /// Goes along with a run until the person takes the view themselves. Shows
    /// everything the run has made, calmly from a little way off, or only
    /// `newest` once the whole would be smaller than `least`.
    pub(super) fn follow(&mut self, newest: Rect, least: f32, cx: &mut Context<Self>) {
        if self.canvas.read(cx).touched() || self.place != Place::Canvas {
            return;
        }
        self.followed = Some((newest, least));
        let area = self.area();
        let air = |rect: Rect| rect.expand(Point::new(AIR, AIR));
        let mut made = self.cards().iter().filter(|card| self.is_run_card(card));
        let whole = made.by_ref().map(|card| card.bounds.rect());
        let whole = air(whole.fold(newest, join));
        let least = least.min(CALM);
        let now = self.canvas.read(cx).camera();
        let fits = camera::fit(whole, area, 0., CALM);
        let calm = (least..=CALM).contains(&now.zoom());
        let to = if fits.zoom() >= least {
            (!calm || !camera::shows(now, whole, area)).then_some(fits)
        } else {
            let near = Camera::new(now.center, now.zoom().clamp(least, CALM));
            let newest = air(newest);
            (!calm || !camera::shows(now, newest, area)).then(|| camera::reveal(near, newest, area))
        };
        if let Some(to) = to {
            self.canvas.update(cx, |canvas, cx| canvas.glide(to, cx));
            cx.notify();
        }
    }

    /// Glides the view to `world` without going below `min` zoom: what does
    /// not fit is cut at the edges rather than shrunk.
    pub fn look_near(&mut self, world: Rect, min: f32, cx: &mut Context<Self>) {
        let to = camera::fit(world.expand(Point::new(40., 40.)), self.area(), min, 1.);
        self.canvas.update(cx, |c, cx| c.glide(to, cx));
        cx.notify();
    }

    /// Shows `world` and the cards beside it when they fit at a size that can
    /// be read; else it alone from the sidebar's edge, so that nothing next
    /// to it is left half under the sidebar.
    pub(super) fn look_beside(&mut self, world: Rect, cx: &mut Context<Self>) {
        const READS: f32 = 0.8;
        let area = self.area();
        let air = Point::new(40., 40.);
        let all = self
            .cards()
            .iter()
            .filter(|c| self.laid(c))
            .map(|c| c.bounds.rect())
            .fold(world, join)
            .expand(air);
        let whole = camera::fit(all, area, 0.05, 1.);
        let to = if whole.zoom() >= READS {
            whole
        } else {
            let to = camera::fit(world.expand(air), area, READS, 1.);
            let from = to.project(world, area.view).origin.x - area.free.origin.x;
            Camera::new(to.center + Point::new(from / to.zoom(), 0.), to.zoom())
        };
        self.canvas.update(cx, |c, cx| c.glide(to, cx));
        cx.notify();
    }

    /// Shows something that was just opened beside what it was opened from:
    /// both where they can be read, and else all of the new one with as much
    /// of the other as there is room for.
    pub(super) fn show_opened(&mut self, card: CardId, cx: &mut Context<Self>) {
        const READS: f32 = 0.8;
        self.canvas.update(cx, |canvas, _| canvas.touch());
        if self.place != Place::Canvas {
            return;
        }
        let Some(own) = self.card(card).map(|c| c.bounds.rect()) else {
            return;
        };
        let from = self.found_by(self.card(card).expect("it is there"));
        let from = from.and_then(|(search, _)| self.search_of(search, cx));
        let from = from.and_then(|layer| layer.read(cx).bounds());
        let area = self.area();
        let air = Point::new(AIR, AIR);
        let both = from.map_or(own, |from| {
            // They stand level, and what is at the top is what counts.
            let left = from.origin.x.min(own.origin.x);
            Rect::new(left, own.origin.y, own.end().x - left, own.size.y)
        });
        let whole = camera::fit(both.expand(air), area, 0.05, 1.);
        let to = if whole.zoom() >= READS {
            whole
        } else {
            let near = camera::fit(own.expand(air), area, 0.5, 1.);
            // It ends where the free part does, and what came before it is
            // seen at its left.
            let end = near.project(own, area.view).end().x;
            let off = end + AIR - area.free.end().x;
            Camera::new(near.center + Point::new(off / near.zoom(), 0.), near.zoom())
        };
        self.canvas.update(cx, |c, cx| c.glide(to, cx));
        cx.notify();
    }

    /// Glides the view to show `world`, a part of the canvas.
    pub fn look_at(&mut self, world: Rect, cx: &mut Context<Self>) {
        let to = camera::fit(world.expand(Point::new(40., 40.)), self.area(), 0.25, 1.);
        self.canvas.update(cx, |c, cx| c.glide(to, cx));
        cx.notify();
    }

    /// A card and what sits around it: its group, and cards just beside it.
    pub(super) fn surroundings(&self, id: CardId) -> Option<(Rect, Rect)> {
        let card = self.card(id)?;
        let rect = card.bounds.rect();
        let reach = rect.expand(Point::new(rect.size.x * 0.7, rect.size.y * 0.5));
        let near = self
            .cards()
            .iter()
            .filter(|c| c.group == card.group || c.bounds.rect().overlaps(reach))
            .map(|c| c.bounds.rect())
            .fold(rect, crate::model::union);
        Some((rect, near))
    }

    /// Lets the next run lead the view again.
    pub(super) fn lead_view(&mut self, cx: &mut Context<Self>) {
        self.followed = None;
        self.canvas.update(cx, |canvas, _| canvas.untouch());
    }

    /// Shows every card, or the start of an empty canvas.
    pub(super) fn frame_cards(&mut self, _: &Window, cx: &mut Context<Self>) {
        // Where the person has not been yet, a run may lead.
        self.lead_view(cx);
        let c = self.store.state.canvas.workspace.camera;
        let covered =
            self.store.state.canvas.front().is_some() || self.store.restore.flatten().is_some();
        let saved = (covered || c != m::Camera::default()).then(|| {
            Camera::new(
                Point::new(c.x as f32, c.y as f32),
                c.zoom_milli as f32 / 1000.,
            )
        });
        // The day is shown from its first line, wherever the last one was left.
        let day = self
            .day_view()
            .filter(|_| self.cards().is_empty() && !covered);
        let camera = day.or(saved).unwrap_or_else(|| self.overview(0.4));
        self.canvas.update(cx, |c, cx| c.set_camera(camera, cx));
        self.unsure = true;
    }

    /// Where everything lies that the canvas shows.
    fn lies(&self) -> Vec<Rect> {
        let rows = self.rows.laid.rows.iter().map(|row| row.rect);
        rows.chain(self.day_rect()).collect()
    }

    /// All of it.
    fn all_of_it(&self) -> Option<Rect> {
        self.rows.laid.all().or_else(|| self.day_rect())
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

    /// A workspace comes in from where it stands in the list, seen from the
    /// one before: a lower one from below.
    pub(super) fn come_in(&mut self, cx: &mut Context<Self>) {
        let map = self
            .search
            .read(cx)
            .unseen()
            .then(|| self.stands(Asked::Search, cx))
            .flatten();
        let Some(from) = self.left.take().filter(|_| !self.reduce()) else {
            if let Some(to) = map {
                self.canvas.update(cx, |c, cx| c.set_camera(to, cx));
            }
            return;
        };
        let rows = &self.store.state.places.active;
        let place = |id| rows.iter().position(|row| Some(row.id) == id);
        let above = place(Some(from)).zip(place(self.workspace()));
        let way = if above.is_some_and(|(from, to)| to < from) {
            -motion::arrive()
        } else {
            motion::arrive()
        };
        // Workspace arrival replaces the current glide. Keep its destination
        // if a search has yet to reach the screen.
        self.canvas.update(cx, |canvas, cx| {
            let offset = Point::new(0., way);
            if let Some(to) = map {
                let mut from = to;
                from.pan(offset);
                canvas.set_camera(from, cx);
                canvas.frame_view(to, motion::lead(), cx);
            } else {
                canvas.arrive(canvas.camera(), offset, cx);
            }
        });
    }

    /// Everything at once if it fits above `min`, else the latest group.
    pub(super) fn overview(&self, min: f32) -> Camera {
        let area = self.area();
        let Some(all) = self.all_of_it() else {
            return camera::fit(Rect::new(-1., -1., 2., 2.), area, 1., 1.);
        };
        let whole = camera::fit(all, area, 0.05, 1.);
        if whole.zoom() >= min {
            return whole;
        }
        let laid = self.cards().iter().filter(|c| self.laid(c));
        let latest = laid.max_by_key(|c| c.changed);
        match latest.and_then(|c| self.surroundings(c.id)) {
            Some((_, near)) => camera::fit(near, area, min, 1.),
            None => whole,
        }
    }

    /// Cmd+0: the whole canvas.
    pub(super) fn show_all(&mut self, cx: &mut Context<Self>) {
        self.canvas.update(cx, |canvas, _| canvas.touch());
        if self.place != Place::Canvas {
            return;
        }
        if self.only_day(cx)
            && let Some(to) = self.day_view()
        {
            self.canvas.update(cx, |canvas, cx| canvas.glide(to, cx));
            return;
        }
        let to = match self.all_of_it() {
            Some(all) => camera::fit(all.expand(Point::new(32., 32.)), self.area(), 0.05, 1.),
            None => self.overview(0.05),
        };
        self.canvas.update(cx, |canvas, cx| canvas.glide(to, cx));
    }

    pub(super) fn zoom_by(&mut self, factor: f32, cx: &mut Context<Self>) {
        self.canvas.update(cx, |canvas, _| canvas.touch());
        if self.place != Place::Canvas {
            return;
        }
        self.canvas.update(cx, |c, cx| {
            // Pressed again on its way, it goes on from where that leads.
            let now = c.heading();
            let to = Camera::new(now.center, (now.zoom() * factor).clamp(0.1, 2.));
            c.glide(to, cx);
        });
    }

    /// Goes to one card: framed at a size you can read, centred in the free area.
    /// The view with this card in the middle.
    pub(super) fn over_card(&self, card: Rect) -> Camera {
        camera::fit(card.expand(Point::new(24., 24.)), self.area(), 0.3, 1.)
    }

    pub(super) fn go_to(&mut self, id: CardId, cx: &mut Context<Self>) {
        self.canvas.update(cx, |canvas, _| canvas.touch());
        // A search is read from its first line.
        if self.store.subject(id).is_some() {
            return self.go_to_search(id, cx);
        }
        let Some(card) = self.card(id).map(|c| c.bounds.rect()) else {
            return;
        };
        let to = self.over_card(card);
        self.canvas.update(cx, |c, cx| {
            c.selection.select(canvas_id(id), false);
            c.glide(to, cx);
        });
    }

    /// A new card came: the view moves only as far as it must to show it.
    pub(super) fn bring_into_view(&mut self, id: CardId, cx: &mut Context<Self>) {
        let Some((card, _)) = self.surroundings(id) else {
            return;
        };
        let area = self.area();
        let day = self.shows_day();
        let alone = self.cards().len() == 1;
        let beside = self.beside_day(card).filter(|_| alone);
        self.canvas.update(cx, |c, cx| {
            c.selection.select(canvas_id(id), false);
            let now = c.camera();
            if let Some(to) = beside {
                c.glide(to, cx);
            } else if alone && !day {
                c.glide(
                    camera::fit(card.expand(Point::new(40., 40.)), area, 0.4, 1.),
                    cx,
                );
            } else if !camera::shows(now, card, area) {
                let to = camera::reveal(now, card.expand(Point::new(24., 24.)), area);
                c.glide(to, cx);
            } else {
                cx.notify();
            }
        });
    }

    /// Whoever leaves the open card comes back to what they saw before it.
    /// Where nothing is there any more, this is the view of the last thing
    /// that is somewhere.
    pub(super) fn view_without(&self, open: CardId, cx: &gpui::App) -> Option<Camera> {
        let (home, area) = (self.canvas.read(cx).home()?, self.area());
        let gone = self.remove_after.filter(|id| *id == open);
        let cards = || self.cards().iter().filter(|card| Some(card.id) != gone);
        let laid = cards().filter(|card| self.laid(card));
        let mut there = laid.map(|card| card.bounds.rect()).chain(self.day_rect());
        if there.any(|world| camera::sees(home, world, area)) {
            return None;
        }
        let last = cards().max_by_key(|card| card.changed);
        let of_card = last
            .filter(|card| self.laid(card))
            .and_then(|card| self.surroundings(card.id))
            .map(|(card, near)| camera::landing(home, card, near, area));
        of_card
            .or_else(|| self.stands(Asked::Search, cx))
            .or_else(|| self.stands(Asked::Answer, cx))
            .or_else(|| self.day_view())
    }
}
