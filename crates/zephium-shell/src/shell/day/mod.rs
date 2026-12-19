//! The day: what needs the person, what was finished, what is to be done and
//! where they left off. It is a sheet that lies on Today's canvas, left of
//! where the first card goes, and moves and grows with it like everything
//! else there.

mod draw;
mod example;
mod gather;
mod plan;

use std::sync::Arc;

use gpui::{Context, Entity, WeakEntity, Window};
use zephium_canvas::model::{Camera, Point, Rect};
use zephium_canvas::Canvas;
use zephium_ui::tokens::{size, space};

use self::plan::{Item, Plan};
use super::places::{Panel, PlaceIntent};
use super::{camera, Place, Shell};

/// How wide the sheet is at the least and at the most.
const WIDE: (f32, f32) = (300., 960.);
/// How much of the free height is left over the few things of a first day.
const ABOVE: f32 = 0.22;
/// Below this the sheet can't be read, so a card beside it is shown alone.
const READS: f32 = 0.7;

/// Draws the day over the canvas, at the canvas's zoom.
pub(super) struct DayLayer {
    shell: WeakEntity<Shell>,
    frame: Entity<(Camera, Rect)>,
    sheet: Option<std::rc::Rc<SheetData>>,
    /// What the pointer is on or the arrow keys have reached.
    here: Option<Item>,
    by_keys: bool,
    /// The pictures of a first day, while there is one.
    album: Option<Arc<example::Album>>,
}

/// What the view of the day was last set to, to notice when it has to move.
pub(super) type Sight = Option<Camera>;

impl DayLayer {
    pub fn new(shell: WeakEntity<Shell>, canvas: Entity<Canvas>, cx: &mut Context<Self>) -> Self {
        Self {
            shell,
            frame: canvas.read(cx).projection.frame.clone(),
            sheet: None,
            here: None,
            by_keys: false,
            album: None,
        }
    }

    fn point_at(&mut self, item: Item, over: bool, cx: &mut Context<Self>) {
        if over {
            self.here = Some(item);
            self.by_keys = false;
        } else if self.here == Some(item) && !self.by_keys {
            self.here = None;
        }
        cx.notify();
    }
}

struct SheetData {
    day: gather::Day,
    plan: Plan,
    corner: Point,
    today: zephium_core::tasks::Date,
}

impl Shell {
    pub(super) fn day_sheet(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<DayLayer>> {
        let sheet = self
            .is_today()
            .then(|| self.day())
            .filter(|day| self.cards().is_empty() || !day.is_first())
            .map(|day| {
                std::rc::Rc::new(SheetData {
                    plan: day.plan(self.day_width()),
                    day,
                    corner: self.day_corner(),
                    today: self.today(),
                })
            });
        let shown = sheet.is_some();
        self.day_layer.update(cx, |layer, cx| {
            if !shown {
                layer.keep_album(false, window, cx);
            }
            layer.sheet = sheet;
        });
        shown.then(|| self.day_layer.clone())
    }

    /// A private window has no days: nothing in it is there tomorrow.
    pub(super) fn is_day(&self, day: bool) -> bool {
        day && !self.store.link.private
    }

    pub(super) fn is_today(&self) -> bool {
        self.is_day(self.store.state.canvas.workspace.day.is_some())
    }

    /// The canvas of today shows its sheet, the examples of a first day only
    /// until the first card has come. A private window has no day to show.
    pub(super) fn shows_day(&self) -> bool {
        !self.store.link.private
            && self.is_today()
            && (self.cards().is_empty() || !self.day().is_first())
    }

    /// Whether the open canvas has nothing on it but the day.
    pub(super) fn only_day(&self, cx: &Context<Self>) -> bool {
        self.is_today()
            && self.cards().is_empty()
            && self.run_cards().is_empty()
            && !self.search.read(cx).is_shown()
            && self.answer_layer.read(cx).is_empty()
            && self.flow_layer.read(cx).is_empty()
    }

    /// How wide the sheet is in this window.
    fn day_width(&self) -> f32 {
        self.area().free.size.x.clamp(WIDE.0, WIDE.1)
    }

    /// Where the sheet lies on the canvas.
    fn day_corner(&self) -> Point {
        Point::new(-self.day_width() - f32::from(space::s32()) * 2., 0.)
    }

    /// The part of the canvas the day takes, where it is shown.
    pub(super) fn day_rect(&self) -> Option<Rect> {
        if !self.shows_day() {
            return None;
        }
        let (at, plan) = (self.day_corner(), self.day().plan(self.day_width()));
        Some(Rect::new(at.x, at.y, plan.size.x, plan.size.y))
    }

    /// The view that shows the day from its first line, at its own size.
    pub(super) fn day_view(&self) -> Option<Camera> {
        let sheet = self.day_rect()?;
        let view = self.area().view;
        let top = f32::from(size::field_bar() + space::s32());
        let left = (view.size.y - top - sheet.size.y).max(0.);
        let above = if self.day().is_first() {
            left * ABOVE
        } else {
            f32::from(space::s16())
        };
        let middle = Point::new(
            sheet.center().x,
            sheet.origin.y - top - above + view.size.y / 2.,
        );
        Some(Camera::new(middle, 1.))
    }

    /// Keeps the day where it belongs while the window changes its size, until
    /// the person moves the view themselves.
    pub(super) fn keep_day(&mut self, resized: bool, cx: &mut Context<Self>) {
        if self.place != Place::Canvas || !self.only_day(cx) {
            self.sight = None;
            return;
        }
        let to = self.day_view();
        let before = std::mem::replace(&mut self.sight, to);
        let (Some(to), Some(before)) = (to, before) else {
            return;
        };
        if to != before && !self.canvas.read(cx).touched() {
            self.canvas.update(cx, |canvas, cx| {
                if resized {
                    canvas.set_camera(to, cx);
                } else {
                    canvas.glide(to, cx);
                }
            });
        }
    }

    /// The view for the first card on today's canvas: beside the day where both
    /// can still be read, else the card alone.
    pub(super) fn beside_day(&self, card: Rect) -> Option<Camera> {
        let both = super::join(self.day_rect()?, card);
        let area = self.area();
        let near = |shown: Rect| (area.free.size.x / shown.size.x).min(1.);
        // The day may run on below: what is at the top is what counts.
        if near(both) >= READS {
            let place = Point::new(area.view.center().x, area.free.origin.y);
            let top = Point::new(both.center().x, both.origin.y);
            let off = (place - area.view.center()).scaled(1. / near(both));
            return Some(Camera::new(top - off, near(both)));
        }
        let near = near(card);
        let off = (area.free.origin - area.view.center()).scaled(1. / near);
        Some(Camera::new(card.origin - off, near))
    }

    /// The arrow keys on an empty canvas walk the day and Return takes what
    /// they have reached. Says whether the key was for that.
    pub(super) fn walk_day(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let (here, plan): (_, Plan) = (
            self.day_layer.read(cx).here,
            self.day().plan(self.day_width()),
        );
        let next = match (key, here) {
            ("down" | "right", None) => plan.items.first().map(|(item, _)| *item),
            ("down" | "right" | "left", Some(item)) => plan.next(item, key).or(here),
            ("up", Some(item)) => plan.next(item, key),
            ("escape", Some(_)) => None,
            ("enter", Some(item)) => {
                self.take(item, window, cx);
                return true;
            }
            _ => return false,
        };
        self.day_layer.update(cx, |layer, cx| {
            layer.here = next;
            layer.by_keys = true;
            cx.notify();
        });
        if let Some(at) = next.and_then(|item| plan.place(item)) {
            let at = Rect::new(
                at.origin.x + self.day_corner().x,
                at.origin.y,
                at.size.x,
                at.size.y,
            );
            let now = self.canvas.read(cx).camera();
            let area = self.area();
            if !camera::shows(now, at, area) {
                let to = camera::reveal(now, at, area);
                self.canvas.update(cx, |canvas, cx| {
                    canvas.touch();
                    canvas.glide(to, cx);
                });
            }
        }
        true
    }

    /// Opens what was chosen on the sheet.
    fn take(&mut self, item: Item, window: &mut Window, cx: &mut Context<Self>) {
        let day = self.day();
        self.day_layer.update(cx, |layer, cx| {
            layer.here = None;
            cx.notify();
        });
        match item {
            Item::Need(i) => {
                if let Some(need) = day.needs.get(i) {
                    self.go_to_need(need, window, cx);
                }
            }
            Item::MoreNeeds => self.show_panel(Some(Panel::Needs), cx),
            // What is only words is changed in the list of all tasks.
            Item::Task(i) => match day.tasks.get(i) {
                Some(task) if task.workspace.is_some() => {
                    self.place_intent(PlaceIntent::OpenTask(task.id), window, cx)
                }
                _ => self.show_panel(Some(Panel::Tasks), cx),
            },
            Item::MoreTasks | Item::MoreDone => self.show_panel(Some(Panel::Tasks), cx),
            Item::Done(i) => {
                if let Some(done) = day.done.get(i) {
                    self.place_intent(PlaceIntent::OpenTask(done.task.id), window, cx);
                }
            }
            Item::Left(i) => {
                if let Some(left) = day.left.get(i) {
                    self.switch_workspace(left.id, window, cx);
                }
            }
            Item::Start(i) => {
                if let Some(start) = day.starts.get(i) {
                    self.type_in_field(start.words().1, window, cx);
                }
            }
        }
    }
}
