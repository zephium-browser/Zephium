//! The day: what needs the person, what was finished, what is to be done and
//! where they left off. It is a sheet that lies on Today's canvas, left of
//! where the first card goes, and moves and grows with it like everything
//! else there.

mod draw;

mod gather;
mod plan;

use gpui::{Context, Entity, WeakEntity, Window};
use zephium_canvas::model::{Camera, Point, Rect};
use zephium_canvas::Canvas;
use zephium_ui::tokens::{size, space};

use self::gather::Opens;
use self::plan::{Item, Plan};
use super::places::{Panel, PlaceIntent};
use super::{camera, Place, Shell};

/// How wide the sheet is at the least and at the most.
const WIDE: (f32, f32) = (300., 800.);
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
}

impl Shell {
    pub(super) fn day_sheet(
        &self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<DayLayer>> {
        let sheet = self
            .is_today()
            .then(|| self.day())
            .filter(|day| self.is_bare() || !day.is_first())
            .map(|day| {
                std::rc::Rc::new(SheetData {
                    plan: self.day_plan(&day),
                    day,
                    corner: self.day_corner(),
                })
            });
        let shown = sheet.is_some();
        self.day_layer.update(cx, |layer, _| {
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

    /// No card and no work lies here yet. What was said in the chat is not on
    /// the canvas.
    fn is_bare(&self) -> bool {
        self.cards().iter().all(|card| self.is_of_chat(card)) && self.working.is_empty()
    }

    /// The empty introduction goes away when the first card arrives.
    pub(super) fn shows_day(&self) -> bool {
        !self.store.link.private && self.is_today() && (self.is_bare() || !self.day().is_first())
    }

    /// Whether the open canvas has nothing on it but the day.
    pub(super) fn only_day(&self, cx: &Context<Self>) -> bool {
        self.is_today()
            && self.cards().iter().all(|card| self.is_of_chat(card))
            && !self.has_answers()
            && !self.search.read(cx).is_shown()
            && self.answer_layer.read(cx).is_empty()
            && self.flow_layer.read(cx).is_empty()
    }

    /// How wide the sheet is in this window.
    fn day_width(&self) -> f32 {
        self.area().free.size.x.clamp(WIDE.0, WIDE.1)
    }

    fn day_plan(&self, day: &gather::Day) -> Plan {
        // What is free above and below the sheet at its own size.
        Plan::new(day, self.day_width(), self.area().free.size.y)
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
        let (at, plan) = (self.day_corner(), self.day_plan(&self.day()));
        Some(Rect::new(at.x, at.y, plan.size.x, plan.size.y))
    }

    /// What is kept free for the day on its canvas: it comes with the first
    /// thing there is to say, and grows downwards.
    pub(super) fn day_room(&self) -> Option<Rect> {
        const DOWN: f32 = 6000.;
        let at = self.is_today().then(|| self.day_corner())?;
        Some(Rect::new(at.x, at.y, self.day_width(), DOWN))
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
        let Some(to) = to else {
            return;
        };
        if Some(to) != before && !self.canvas.read(cx).touched() {
            self.canvas.update(cx, |canvas, cx| {
                if resized || before.is_none() {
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
        let (here, plan): (_, Plan) = (self.day_layer.read(cx).here, self.day_plan(&self.day()));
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
            Item::Need(i) => match day.needs.get(i).and_then(|need| need.opens.clone()) {
                Some(act) => self.need_act(&act, window, cx),
                None => self.show_bell(cx),
            },
            Item::MoreNeeds => self.show_bell(cx),
            Item::Offer => {
                if let Some(task) = &day.offer {
                    self.take_row(&Opens::Task(task.id), window, cx);
                }
            }
            Item::Row(part, i) => {
                if let Some(row) = day.rows(part).get(i) {
                    self.take_row(&row.opens, window, cx);
                }
            }
            Item::More(_) => self.bring(Panel::Tasks, cx),
            Item::Left(i) => {
                if let Some(left) = day.left.get(i) {
                    self.switch_workspace(left.id, window, cx);
                }
            }
        }
    }

    fn take_row(&mut self, opens: &Opens, window: &mut Window, cx: &mut Context<Self>) {
        match opens {
            Opens::Work(id) => self.open_work(*id, window, cx),
            // What is only words is changed in the list of all tasks.
            Opens::Task(id) => match self.places_task(*id).and_then(|task| task.workspace) {
                Some(_) => self.place_intent(PlaceIntent::OpenTask(*id), window, cx),
                None => self.open_pin(*id, window, cx),
            },
            Opens::Change(key) => self.open_change(key, window, cx),
        }
    }

    /// Gives the free time to something.
    fn begin(&mut self, id: crate::model::ResourceId, cx: &mut Context<Self>) {
        let minutes = self.focus_minutes();
        self.start_focus(minutes, Some(id), cx);
    }
}
