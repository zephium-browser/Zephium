//! A canvas from as far as one can go: every subject as one cover, on a page
//! as wide as the window. Each comes out of the place its row has on the
//! canvas and goes back into it. On Today the days before it follow.

mod before;
mod earlier;
mod gather;

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, size, App, AppContext as _, Context, Entity, FocusHandle, Focusable as _,
    InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, PinchEvent, Render,
    Role, ScrollEvent, SharedString, StatefulInteractiveElement as _, Styled as _, Task,
    WeakEntity, Window,
};
use zephium_canvas::model::covers::{self, Page};
use zephium_canvas::model::{Camera, Id, Point, Rect};
use zephium_canvas::Canvas;
use zephium_ui::movement::Opening;
use zephium_ui::parts::cover::{shape, words_high, Cover, Inside};
use zephium_ui::tokens::{space, ActiveLook as _};

use self::before::{Before, Laid};
use self::gather::{Read, Subject};
use super::{camera, Place, Shell};

pub(super) use self::earlier::Past;

/// The canvas is seen as it is where that can still be read, and from
/// further away where a person arranged it: they know it by its places.
const READS: f32 = 0.35;
const ARRANGED: f32 = 0.2;
/// What is so far outside of the view is not drawn.
const BEYOND: f32 = 120.;
/// So far two fingers go apart until they mean the cover under them.
const APART: f32 = 0.14;
/// So many of them are kept read.
const READ: usize = 48;
/// The one that is looked at goes the whole way. The others come in where they
/// lie once it is there, from so far away.
const FROM: f32 = 0.92;
const OTHERS: f32 = 0.45;
/// It is all there after this part of its way, where it lay on the canvas.
const SEEN: f32 = 0.2;

pub(super) struct WholeLayer {
    shell: WeakEntity<Shell>,
    frame: Entity<(Camera, Rect)>,
    focus: FocusHandle,
    subjects: Rc<Vec<Subject>>,
    /// Where each picture lies on the page.
    laid: Vec<Rect>,
    /// The days under them.
    days: Vec<Laid>,
    /// Nobody went there: it is what an empty Today has on it.
    stands: bool,
    page: Page,
    /// Where the page begins in the view, and what is left free under it.
    corner: Point,
    foot: f32,
    scroll: f32,
    read: HashMap<Id, Read>,
    reads: HashMap<Id, Task<()>>,
    way: Opening,
    /// For what stands elsewhere and says how near one is.
    pub open: Entity<bool>,
    here: Option<usize>,
    /// The one that comes out of its place on the canvas, or goes back into it.
    goes: Option<Id>,
    by_keys: bool,
    /// Where one was before.
    back: Camera,
    /// The canvas goes there once it is out of sight, and rests.
    far: Option<Camera>,
    pinched: f32,
}

impl WholeLayer {
    pub fn new(shell: WeakEntity<Shell>, canvas: &Entity<Canvas>, cx: &mut Context<Self>) -> Self {
        Self {
            shell,
            frame: canvas.read(cx).projection.frame.clone(),
            focus: cx.focus_handle(),
            subjects: Rc::default(),
            laid: Vec::new(),
            days: Vec::new(),
            stands: false,
            page: Page {
                wide: 0.,
                high: 0.,
                gap: Point::default(),
                words: 0.,
            },
            corner: Point::default(),
            foot: 0.,
            scroll: 0.,
            read: HashMap::new(),
            reads: HashMap::new(),
            way: Opening::rise(),
            open: cx.new(|_| false),
            here: None,
            goes: None,
            by_keys: false,
            back: Camera::default(),
            far: None,
            pinched: 0.,
        }
    }

    /// Somebody went there.
    pub fn is_open(&self) -> bool {
        self.is_out() && !self.stands
    }

    fn is_out(&self) -> bool {
        self.way.heads_open()
    }

    /// Some of it is seen.
    pub fn is_seen(&self) -> bool {
        self.way.part() > 0. || self.is_out()
    }

    fn turn(&mut self, open: bool, at_once: bool, cx: &mut Context<Self>) {
        self.way.turn(open, at_once);
        let open = open && !self.stands;
        if *self.open.read(cx) != open {
            self.open.update(cx, |is, cx| {
                *is = open;
                cx.notify();
            });
        }
        cx.notify();
    }

    fn lay(&mut self, own: Vec<Subject>, days: Vec<Before>, area: camera::Area) {
        let (view, free) = (area.view, area.free);
        self.corner = free.origin - view.origin;
        self.foot = view.end().y - free.end().y;
        self.page = Page {
            wide: free.size.x,
            high: free.size.y,
            gap: Point::new(f32::from(space::s16()), f32::from(space::s24())),
            words: f32::from(words_high()),
        };
        let shapes: Vec<f32> = own.iter().map(|s| shape(s.things)).collect();
        let mut subjects = own;
        if days.is_empty() {
            self.laid = covers::lay(&shapes, self.page);
            self.days.clear();
            let high = covers::height(&self.laid, self.page);
            // The few that are all seen at once stand in the middle.
            let left = (self.page.high - high).max(0.) / 2.;
            for at in &mut self.laid {
                at.origin.y += left;
            }
        } else {
            let high = self.page.high * before::SHARE;
            self.laid = covers::lay(&shapes, Page { high, ..self.page });
            self.lay_days(days, &mut subjects);
        }
        self.subjects = Rc::new(subjects);
        self.scroll = self.scroll.clamp(0., self.most());
    }

    fn most(&self) -> f32 {
        let high = covers::height(&self.laid, self.page);
        (high - self.page.high).max(0.)
    }

    /// Moves the page as little as it takes to see this one.
    fn show(&mut self, n: usize, middle: bool) {
        let Some(at) = self.laid.get(n) else { return };
        let (top, end) = (at.origin.y, at.end().y + self.page.words);
        let to = match middle {
            true => (top + end - self.page.high) / 2.,
            false => self
                .scroll
                .clamp(end - self.page.high, top.max(end - self.page.high)),
        };
        self.scroll = to.clamp(0., self.most());
    }

    fn at(&self, at: gpui::Point<gpui::Pixels>, cx: &App) -> Option<usize> {
        let view = self.frame.read(cx).1.origin;
        let at = Point::new(f32::from(at.x), f32::from(at.y)) - view - self.corner;
        let at = at + Point::new(0., self.scroll);
        self.laid.iter().position(|r| {
            let (off, high) = (at - r.origin, r.size.y + self.page.words);
            (0. ..r.size.x).contains(&off.x) && (0. ..high).contains(&off.y)
        })
    }

    fn scrolled(&mut self, e: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let by = e.delta.pixel_delta(space::s32());
        if e.modifiers.secondary(cx) {
            let part = f32::from(by.y) / 400.;
            return self.pinch(part, e.position, cx);
        }
        let to = (self.scroll - f32::from(by.y)).clamp(0., self.most());
        if to != self.scroll {
            self.scroll = to;
            cx.notify();
        }
    }

    fn pinch(&mut self, by: f32, at: gpui::Point<gpui::Pixels>, cx: &mut Context<Self>) {
        self.pinched = (self.pinched + by).max(0.);
        if self.pinched > APART && self.is_out() {
            let under = self.at(at, cx);
            self.leave(under, cx);
        }
    }

    /// Nothing under it is seen any more.
    fn rests(&mut self, cx: &mut Context<Self>) {
        let Some(far) = self.far.take() else { return };
        let shell = self.shell.clone();
        cx.defer(move |cx| {
            let _ = shell.update(cx, |shell, cx| {
                shell
                    .canvas
                    .update(cx, |canvas, cx| canvas.set_camera(far, cx));
            });
        });
    }

    fn leave(&self, to: Option<usize>, cx: &mut Context<Self>) {
        let to = to.and_then(|n| self.subjects.get(n));
        if let Some(goes) = to.and_then(|subject| subject.goes) {
            return self.go_elsewhere(goes, cx);
        }
        if self.stands {
            return;
        }
        let id = to.map(|subject| subject.id);
        let shell = self.shell.clone();
        cx.defer(move |cx| {
            let _ = shell.update(cx, |shell, cx| shell.leave_covers(id, cx));
        });
    }

    /// The arrow keys go from one to the next, and Return into it. Whether the
    /// key was for that.
    pub fn key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        // One begins with what came last: at the end of a canvas, and in the
        // day before an empty one.
        let last = self.laid.len().saturating_sub(1);
        let first = if self.stands { 0 } else { last };
        let to = |x: f32, y: f32| Point::new(x, y);
        let way = match key {
            "left" => to(-1., 0.),
            "right" => to(1., 0.),
            "up" => to(0., -1.),
            "down" => to(0., 1.),
            "home" | "end" | "enter" | "space" => Point::default(),
            _ => return false,
        };
        self.by_keys = true;
        let here = self.here.unwrap_or(first);
        let next = match key {
            "enter" | "space" => {
                self.leave(self.here, cx);
                return self.here.is_some();
            }
            "home" => Some(0),
            "end" => Some(last),
            _ if self.here.is_none() => Some(here),
            _ => covers::next(&self.laid, here, way),
        };
        if let Some(next) = next {
            self.here = Some(next);
            self.show(next, false);
        }
        cx.notify();
        true
    }

    /// Reads what is seen now and was not read yet.
    fn read_seen(&mut self, seen: &[usize], window: &Window, cx: &mut Context<Self>) {
        let scale = window.scale_factor();
        // A long way through the days leaves nothing of them behind.
        if self.read.len() > READ && !seen.is_empty() {
            let near = seen[0].saturating_sub(READ / 4)..seen[seen.len() - 1] + READ / 4;
            let near = &self.subjects[near.start..near.end.min(self.subjects.len())];
            let near: HashSet<Id> = near.iter().map(|subject| subject.id).collect();
            self.read.retain(|id, _| near.contains(id));
            self.reads.retain(|id, _| near.contains(id));
        }
        for n in seen {
            let Some(subject) = self.subjects.get(*n).cloned() else {
                continue;
            };
            let id = subject.id;
            if self.reads.contains_key(&id) {
                continue;
            }
            let side = (self.laid[*n].size.x * scale).min(960.) as u32;
            let shell = self.shell.clone();
            let reads = cx.spawn(async move |this, cx| {
                let read = shell.update(cx, |s, cx| s.read_subject(&subject, side, cx));
                let Ok(read) = read else { return };
                let read = read.await;
                let _ = this.update(cx, |this, cx| {
                    this.read.insert(id, read);
                    cx.notify();
                });
            });
            self.reads.insert(id, reads);
        }
    }

    /// Everything goes back but what the canvas itself had.
    fn let_go(&mut self) {
        self.subjects = Rc::default();
        self.laid.clear();
        self.days.clear();
        self.stands = false;
        self.reads.clear();
        self.read.clear();
        self.here = None;
    }

    /// What one sees of it, and what is said under that. A question that
    /// waits comes before everything that was said.
    fn inside(&self, subject: &Subject) -> (Inside, SharedString) {
        let read = self.read.get(&subject.id);
        let asks = read.and_then(|read| read.asks.clone());
        let words = read.and_then(|read| read.words.clone());
        let words = words.or_else(|| subject.words.clone());
        let pictures = match read {
            Some(read) => read.pictures.clone(),
            None => subject.there.clone().into_iter().collect(),
        };
        if !pictures.is_empty() {
            let first = |words: SharedString| -> SharedString {
                words.lines().next().unwrap_or_default().to_owned().into()
            };
            let said = asks.or_else(|| subject.state.clone());
            let said = said.or_else(|| words.map(first));
            return (
                Inside::Pictures(pictures),
                said.unwrap_or_else(|| subject.said.clone()),
            );
        }
        let state = subject.state.clone();
        let table = read.and_then(|read| read.table.clone());
        if let Some(table) = table.filter(|_| asks.is_none()) {
            return (
                Inside::Table(table),
                state.unwrap_or_else(|| "A table".into()),
            );
        }
        let inside = match (asks.or(words), read) {
            (Some(words), _) => Inside::Words(words),
            // What was asked says more than that nothing came of it.
            (None, _) if subject.asked => Inside::Words(subject.name.clone()),
            (None, Some(_)) if !subject.names.is_empty() => Inside::Names(subject.names.clone()),
            // Only a page nobody has seen yet goes by a sign.
            (None, Some(_)) => match subject.marks.first() {
                Some(mark) => Inside::Mark(Some(mark.clone())),
                None => Inside::Words(subject.name.clone()),
            },
            (None, None) => Inside::Waits,
        };
        (inside, state.unwrap_or_else(|| subject.said.clone()))
    }
}

impl Render for WholeLayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let root = div()
            .id("whole")
            .absolute()
            .inset_0()
            .overflow_hidden()
            .track_focus(&self.focus);
        if self.way.step(cx.background_executor().now()) {
            window.request_animation_frame();
        }
        let part = self.way.part();
        if self.is_out() && !self.way.moving() {
            self.rests(cx);
        }
        if part <= 0. && !self.is_out() {
            if !self.subjects.is_empty() {
                self.let_go();
            }
            return root;
        }
        let (camera, view) = *self.frame.read(cx);
        let seen = Rect::new(0., -BEYOND, view.size.x, view.size.y + 2. * BEYOND);
        let by = self.corner - Point::new(0., self.scroll);
        let place = move |at: &Rect| at.translated(by);
        let mut drawn: Vec<(usize, Rect)> = (self.laid.iter().map(place).enumerate())
            .filter(|(_, at)| at.overlaps(seen))
            .collect();
        let now: Vec<usize> = drawn.iter().map(|(n, _)| *n).collect();
        self.read_seen(&now, window, cx);
        // The one on its way goes over the others.
        drawn.sort_by_key(|(n, _)| self.goes == Some(self.subjects[*n].id));

        let subjects = self.subjects.clone();
        let covers = drawn.into_iter().map(|(n, to)| {
            let subject = &subjects[n];
            let from = subject.from.filter(|_| self.goes == Some(subject.id));
            let goes = from.is_some();
            let at = if let Some(from) = from {
                let from = camera.project(from, view);
                between(from.translated(Point::default() - view.origin), to, part)
            } else {
                let middle = Point::new(view.size.x, view.size.y).scaled(0.5);
                let by = FROM + (1. - FROM) * part;
                let corner = middle + (to.origin - middle).scaled(by);
                Rect::new(corner.x, corner.y, to.size.x * by, to.size.y * by)
            };
            let late = ((part - OTHERS) / (1. - OTHERS)).clamp(0., 1.);
            let seen = if goes { (part / SEEN).min(1.) } else { late };
            let (inside, said) = self.inside(subject);
            let waits = matches!(inside, Inside::Waits) && part < 1.;
            let seen = if waits { 0. } else { seen };
            let is_here = self.here == Some(n);
            let layer = cx.weak_entity();
            let cover = Cover::new(
                ("cover", n),
                size(px(at.size.x), px(at.size.y)),
                subject.name.clone(),
                inside,
            )
            .said(said)
            .when(subject.when.clone())
            .marks(subject.marks.clone())
            .coming(late, if goes { 1. - part } else { 0. })
            .cursor(is_here && self.by_keys, is_here && self.by_keys)
            .on_press(move |_, cx| {
                let _ = layer.update(cx, |this, cx| this.leave(Some(n), cx));
            });
            div()
                .absolute()
                .left(px(at.origin.x))
                .top(px(at.origin.y))
                .opacity(seen)
                .child(cover)
        });
        let covers: Vec<_> = covers.collect();
        let clear = ((part - OTHERS) / (1. - OTHERS)).clamp(0., 1.);
        let days = self.day_names(&place, (seen, clear), cx);
        root.when(self.is_open(), |el| el.occlude())
            .role(Role::List)
            .aria_label("Everything here")
            .on_scroll(cx.listener(Self::scrolled))
            .on_pinch(cx.listener(|this, e: &PinchEvent, _, cx| {
                cx.stop_propagation();
                this.pinch(e.delta, e.position, cx);
            }))
            .on_mouse_move(cx.listener(|this, _, _, cx| {
                if std::mem::take(&mut this.by_keys) {
                    cx.notify();
                }
            }))
            .on_click(cx.listener(|this, _, _, cx| this.leave(None, cx)))
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                if this.key(&e.keystroke.key, cx) {
                    cx.stop_propagation();
                }
            }))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .bg(look.tone.well)
                    .opacity((part * 1.5).min(1.)),
            )
            .children(days)
            .children(covers)
    }
}

fn between(from: Rect, to: Rect, part: f32) -> Rect {
    let at = |a: f32, b: f32| a + (b - a) * part;
    Rect::new(
        at(from.origin.x, to.origin.x),
        at(from.origin.y, to.origin.y),
        at(from.size.x, to.size.x).max(1.),
        at(from.size.y, to.size.y).max(1.),
    )
}

impl Shell {
    /// All of the canvas: as it stands there where that can still be read, and
    /// otherwise every subject as a cover. Pressed again, one is back.
    pub(super) fn show_all(&mut self, cx: &mut Context<Self>) {
        self.canvas.update(cx, |canvas, _| canvas.touch());
        if self.place != Place::Canvas {
            return;
        }
        if self.whole.read(cx).is_open() {
            return self.leave_covers(None, cx);
        }
        if self.whole.read(cx).is_out() {
            return;
        }
        let Some(all) = self.all_of_it() else {
            let to = self.overview(0.05);
            return self.canvas.update(cx, |canvas, cx| canvas.glide(to, cx));
        };
        let to = camera::fit(all.expand(Point::new(32., 32.)), self.area(), 0.05, 1.);
        if to.zoom() < self.least_read() {
            return self.show_covers(to, cx);
        }
        self.canvas.update(cx, |canvas, cx| canvas.glide(to, cx));
    }

    /// From further away than this nothing of the canvas can be read.
    pub(super) fn least_read(&self) -> f32 {
        let rows = &self.rows.order;
        let put = rows.iter().filter(|row| row.put.is_some()).count();
        match put * 2 > rows.len() {
            true => ARRANGED,
            false => READS,
        }
    }

    /// Whoever goes away from the canvas by hand comes to the covers, as soon
    /// as nothing of it can be read. Escape leads back to where they began.
    pub(super) fn follow_zoom(&mut self, cx: &mut Context<Self>) {
        let canvas = self.canvas.read(cx);
        let now = canvas.camera();
        let was = std::mem::replace(&mut self.rows.zoom, now.zoom());
        if now.zoom() >= was || self.rows.began.is_none() {
            self.rows.began = Some(now);
        }
        let by_hand = canvas.touched() && !canvas.travelling() && now.zoom() < was;
        if by_hand && now.zoom() < self.least_read() {
            self.show_far(cx);
        }
    }

    /// The covers, where there is more than one subject.
    pub(super) fn show_far(&mut self, cx: &mut Context<Self>) -> bool {
        let is_open = self.whole.read(cx).is_out();
        // On Today one goes on to the days before it.
        let few = self.rows.order.len() < 2 && self.days_before().is_empty();
        if self.place != Place::Canvas || is_open || few {
            return false;
        }
        let Some(all) = self.all_of_it() else {
            return false;
        };
        let to = camera::fit(all.expand(Point::new(32., 32.)), self.area(), 0.05, 1.);
        let back = self.rows.began.take();
        self.show_covers(to, cx);
        if let Some(back) = back {
            self.whole.update(cx, |layer, _| layer.back = back);
        }
        true
    }

    /// What is seen from far away: what is here now, or what was.
    fn covers(&self, cx: &gpui::App) -> (Vec<Subject>, Vec<Before>) {
        match self.past_covers() {
            Some(was) => (was, Vec::new()),
            None => (self.subjects(cx), self.days_before()),
        }
    }

    pub(super) fn show_covers(&mut self, far: Camera, cx: &mut Context<Self>) {
        let back = self.canvas.read(cx).heading();
        let (subjects, days) = self.covers(cx);
        let was = self.thing_seen(back).and_then(|id| self.row_with(id));
        let (area, reduce) = (self.area(), self.reduce());
        let past = self.past.is_some();
        let focus = self.whole.update(cx, |layer, cx| {
            layer.let_go();
            let here = subjects.iter().position(|s| Some(s.id) == was);
            layer.lay(subjects, days, area);
            (layer.here, layer.goes) = (here, was);
            layer.by_keys = false;
            layer.pinched = 0.;
            (layer.back, layer.far) = (back, Some(far));
            // Of another day, what came last says most of where they were.
            let last = layer.subjects.len().saturating_sub(1);
            layer.show(here.unwrap_or(if past { last } else { 0 }), true);
            layer.turn(true, reduce, cx);
            layer.focus.clone()
        });
        let window = self.window;
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| focus.focus(window, cx));
        });
        cx.notify();
    }

    /// Back onto the canvas: into this subject, or to where one was.
    pub(super) fn leave_covers(&mut self, to: Option<Id>, cx: &mut Context<Self>) {
        if !self.whole.read(cx).is_open() {
            return;
        }
        if to.is_some_and(|id| self.is_of_past_only(id, cx)) {
            return;
        }
        self.past = None;
        let row = to.and_then(|id| self.rows.laid.row(id).copied());
        let back = self.whole.read(cx).back;
        let to = row.as_ref().map_or(back, |row| self.view_of_row(row));
        let goes = row.map(|row| row.id);
        let goes = goes.or_else(|| self.row_with(self.thing_seen(back)?));
        self.whole.update(cx, |layer, _| layer.goes = goes);
        // The rows are there at once, and the covers go into them.
        self.canvas
            .update(cx, |canvas, cx| canvas.set_camera(to, cx));
        self.near_searches_anew(cx);
        self.close_covers(self.reduce(), cx);
        let window = self.window;
        let canvas = self.canvas.read(cx).focus_handle(cx);
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| canvas.focus(window, cx));
        });
    }

    pub(super) fn close_covers(&mut self, at_once: bool, cx: &mut Context<Self>) {
        self.whole
            .update(cx, |layer, cx| layer.turn(false, at_once, cx));
        cx.notify();
    }

    /// Something of the canvas changed under it, or the window did.
    pub(super) fn follow_covers(&mut self, cx: &mut Context<Self>) {
        self.begin_with_days(cx);
        if !self.whole.read(cx).is_out() {
            return;
        }
        if self.place != Place::Canvas {
            self.past = None;
            return self.close_covers(true, cx);
        }
        let (subjects, days) = self.covers(cx);
        let area = self.area();
        self.whole.update(cx, |layer, cx| {
            let here = layer.here.and_then(|n| Some(layer.subjects.get(n)?.id));
            layer.lay(subjects, days, area);
            layer.here = here.and_then(|id| layer.subjects.iter().position(|s| s.id == id));
            cx.notify();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::bench::run;
    use crate::shell::rows::tests::{asks, draw};

    #[test]
    fn whoever_goes_away_by_hand_comes_to_the_covers_and_back() -> anyhow::Result<()> {
        run(|b| {
            for words in ["obsidian", "inception", "tesla"] {
                asks(b, words)?;
            }
            let began = Camera::new(Point::new(400., 300.), 0.9);
            b.update(|s, _, cx| s.canvas.update(cx, |c, cx| c.move_camera(began, cx)))?;
            // The hand rests there.
            b.cx.advance_clock(std::time::Duration::from_secs(1));
            draw(b)?;
            let away = |b: &mut crate::shell::bench::Bench, by: f32| -> anyhow::Result<bool> {
                b.update(|s, _, cx| {
                    let at = s.area().free.center();
                    s.canvas.update(cx, |c, cx| c.zoom_at(at, by, false, cx));
                })?;
                draw(b)?;
                b.update(|s, _, cx| s.whole.read(cx).is_open())
            };
            assert!(!away(b, 0.7)?);
            assert!(!away(b, 0.7)?);
            assert!(away(b, 0.7)?);
            b.update(|s, _, cx| s.leave_covers(None, cx))?;
            draw(b)?;
            b.update(|s, _, cx| {
                let now = s.canvas.read(cx).heading();
                assert!((now.zoom() - began.zoom()).abs() < 0.001);
                assert_eq!(now.center, began.center);
            })?;
            Ok(())
        })
    }
}
