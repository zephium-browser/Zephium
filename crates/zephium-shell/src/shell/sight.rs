//! Where the view of the canvas goes: to a card, to everything, along with a
//! run, and never under the field or the island.

use gpui::{Context, Window};
use zephium_canvas::model::{Camera, Point, Rect};
use zephium_ui::tokens::{motion, size, space};

use super::board::{FOLLOWED, READABLE};
use super::{camera, canvas_id, join, Place, Shell};
use crate::model::{self as m, CanvasBounds as _, CardId};

/// The nearest the view goes along with a run.
const CALM: f32 = 0.8;
/// The room it leaves around what a run made.
const AIR: f32 = 24.;

impl Shell {
    /// The canvas and the part of it nothing covers, as the layout is heading.
    pub(super) fn area(&self) -> camera::Area {
        let well = self.well_at(self.sidebar.target());
        let side = |v: gpui::Pixels| f32::from(v);
        let (x, y) = (side(well.left()), side(well.top()));
        let (w, h) = (
            side(well.size.width).max(1.),
            side(well.size.height).max(1.),
        );
        // Clear of the field hanging from the top edge and of the island.
        let (air, top) = (side(space::s32()), side(size::field_bar() + space::s24()));
        let top = top + side(self.reply_height());
        let foot = air.max(side(self.island.settled() + space::s16() * 2.));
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

    /// The canvas in the window, beside as much of the sidebar as shows.
    pub(super) fn well(&self) -> gpui::Bounds<gpui::Pixels> {
        self.well_at(self.sidebar.value())
    }

    pub(super) fn well_at(&self, sidebar: f32) -> gpui::Bounds<gpui::Pixels> {
        let (w, h) = self.size;
        let available = (gpui::px(w) - self.right_width()).max(size::rim() * 2. + gpui::px(1.));
        // A wide sidebar can still be sliding away as its panel opens.
        // Leave the field and the live page a valid viewport at every step.
        let side = self
            .side_width()
            .min((available - size::find()).max(size::rim()));
        zephium_ui::parts::ground::well_with_width(
            gpui::size(available, gpui::px(h)),
            sidebar,
            side,
        )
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
    /// clear of it.
    pub(super) fn keep_clear(&mut self, cx: &mut Context<Self>) {
        let island = self.island.settled();
        if std::mem::replace(&mut self.cleared, island) != island
            && let Some((newest, least)) = self.followed
        {
            let shell = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = shell.update(cx, |this, cx| this.follow(newest, least, cx));
            });
        }
    }

    pub(super) fn activate_page(
        &mut self,
        id: CardId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.store.state.canvas.bindings.anonymous.contains(&id) {
            self.open_card(id, window, cx);
            return;
        }
        self.pages.borrow_mut().claim(id);
        // The activating press belongs to the canvas. Let the next
        // placement remove the guard before handing over the keyboard.
        self.change_page(Some(id), window, cx);
        self.pages.borrow_mut().focus_when_placed(id, window, cx);
        if let Some(at) = self.card(id).map(|c| self.canvas_rect(c, cx)) {
            self.canvas.update(cx, |c, _| {
                c.touch();
                c.selection.select(canvas_id(id), false);
            });
            if self.pages.borrow().presented(id)
                && camera::shows(self.canvas.read(cx).camera(), at, self.area())
            {
                self.canvas.update(cx, |_, cx| cx.notify());
            } else {
                let zoom =
                    (FOLLOWED * self.board.borrow().doc_width / at.size.x.max(1.)).clamp(0.25, 1.);
                self.look_near(at, zoom, cx);
            }
        }
    }

    fn change_page(
        &self,
        card: Option<CardId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<CardId> {
        let old = std::mem::replace(&mut self.board.borrow_mut().in_use, card);
        if let Some(old) = old.filter(|id| Some(*id) != card) {
            self.pages.borrow_mut().capture(old);
            self.pages.borrow_mut().blur(old, &self.focus, window, cx);
        }
        old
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
        let old = self.change_page(card, window, cx);
        match card {
            Some(id) => {
                self.pages.borrow_mut().focus(id, window, cx);
                let at = self.card(id).map(|card| self.canvas_rect(card, cx));
                let zoom = self.canvas.read(cx).camera().zoom();
                let page = self.board.borrow().doc_width;
                if let Some(at) = at.filter(|at| at.size.x * zoom < READABLE * page) {
                    self.look_near(at, READABLE, cx);
                }
            }
            None => {
                self.focus_canvas(window, cx);
                if old.is_some_and(|id| self.kept().any(|(_, page)| page == id)) {
                    self.frame_map(cx);
                }
            }
        }
        self.canvas.update(cx, |_, cx| cx.notify());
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
        let mut made = self.cards().iter().filter(|card| {
            self.is_run_card(card) && !self.search.read(cx).spine.hidden.contains(&card.id)
        });
        let whole = made.by_ref().map(|card| self.canvas_rect(card, cx));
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
    }

    /// A workspace comes in from where it stands in the list, seen from the
    /// one before: a lower one from below.
    pub(super) fn come_in(&mut self, cx: &mut Context<Self>) {
        let map = self
            .search
            .read(cx)
            .unseen()
            .then(|| self.map_camera(cx))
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
        let all = self
            .cards()
            .iter()
            .map(|c| c.bounds.rect())
            .chain(self.day_rect())
            .reduce(crate::model::union);
        let Some(all) = all else {
            return camera::fit(Rect::new(-1., -1., 2., 2.), area, 1., 1.);
        };
        let whole = camera::fit(all, area, 0.05, 1.);
        if whole.zoom() >= min {
            return whole;
        }
        let latest = self.cards().iter().max_by_key(|c| c.changed);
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
        let extras = self
            .answer_bounds(cx)
            .into_iter()
            .chain(self.connected.workflow.rect)
            .chain(self.search.read(cx).bounds())
            .chain(self.search.read(cx).spine.bounds())
            .chain(self.day_rect())
            .reduce(join);
        if let Some(rect) = extras {
            let all = self
                .cards()
                .iter()
                .filter(|c| {
                    !self.search.read(cx).spine.hidden.contains(&c.id)
                        && self.store.subject(c.id).is_none()
                })
                .fold(rect, |all, c| join(all, self.canvas_rect(c, cx)));
            let to = camera::fit(all.expand(Point::new(32., 32.)), self.area(), 0.05, 1.);
            self.canvas.update(cx, |canvas, cx| canvas.glide(to, cx));
        } else {
            let c = self.overview(0.05);
            self.canvas.update(cx, |canvas, cx| canvas.glide(c, cx));
        }
    }

    pub(super) fn zoom_by(&mut self, factor: f32, cx: &mut Context<Self>) {
        self.canvas.update(cx, |canvas, _| canvas.touch());
        if self.place != Place::Canvas {
            return;
        }
        self.canvas.update(cx, |c, cx| {
            let now = c.camera();
            let to = Camera::new(now.center, (now.zoom() * factor).clamp(0.1, 2.));
            c.glide(to, cx);
        });
    }

    /// Goes to one card: framed at a size you can read, centred in the free area.
    pub(super) fn go_to(&mut self, id: CardId, cx: &mut Context<Self>) {
        self.canvas.update(cx, |canvas, _| canvas.touch());
        if self.search.read(cx).spine.hidden.contains(&id) {
            self.fold_map(cx);
            self.focus_run(Some(id), cx);
        }
        // An older run may only have its title and links loaded.
        if self
            .card(id)
            .is_some_and(|card| matches!(card.kind, m::CardKind::Search(_)))
            && self.subject(id).is_none()
        {
            if !self.search.update(cx, |l, cx| l.reopen_card(id, cx)) {
                self.request_map(id);
            }
            return;
        }
        // A search is shown by its map, never by a card of its own.
        if self.store.subject(id).is_some() {
            if self.search.read(cx).card() == Some(id) {
                self.show_search(cx);
            } else {
                if !self.search.update(cx, |l, cx| l.reopen_card(id, cx))
                    && let Some(view) = self.subject(id)
                    && let Some(subject) = self.store.state.canvas.searches.get(&id).cloned()
                {
                    let saved = super::search::Folded::stored(
                        id,
                        super::connect::maps::asked(&subject),
                        subject,
                        view.places,
                    );
                    let origin = self.search.read(cx).spine.origin(id).unwrap_or_default();
                    self.search.update(cx, |l, cx| {
                        l.fold_now(cx);
                        l.open(saved, origin, cx)
                    });
                    self.map_reopened(Some(id), cx);
                }
            }
            return;
        }
        let Some(card) = self.card(id).map(|c| self.canvas_rect(c, cx)) else {
            return;
        };
        let to = camera::fit(card.expand(Point::new(24., 24.)), self.area(), 0.3, 1.);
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

    /// Whether the open page can be seen from the view it was opened from.
    pub(super) fn in_sight_at_home(&self, id: CardId, cx: &Context<Self>) -> bool {
        self.card(id).is_some_and(|card| {
            matches!(card.kind, crate::model::CardKind::Page(_))
                && self.canvas.read(cx).home().is_some_and(|home| {
                    camera::shows(home, self.canvas_rect(card, cx), self.area())
                })
        })
    }

    /// Leaves the open card for a view that shows it among its neighbours,
    /// or beside the day when it is the first one there.
    pub(super) fn land(&mut self, id: CardId, cx: &mut Context<Self>) {
        let area = self.area();
        let alone = self.cards().len() == 1;
        let target = self.surroundings(id).and_then(|(card, near)| {
            let before = self.canvas.read(cx).home()?;
            let beside = self.beside_day(card).filter(|_| alone);
            Some(beside.unwrap_or_else(|| camera::landing(before, card, near, area)))
        });
        self.canvas.update(cx, |c, cx| match target {
            Some(to) => c.back_to(to, cx),
            None => c.back(cx),
        });
    }
}
