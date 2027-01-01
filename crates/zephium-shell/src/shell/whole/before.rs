//! The days before this one, under what stands on Today: each with the few
//! things that took most of it. An empty Today begins with them, so that one
//! goes on where one was.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _,
};
use zephium_canvas::model::covers;
use zephium_canvas::model::{Point, Rect};
use zephium_core::product::Date;
use zephium_ui::parts::cover::shape;
use zephium_ui::parts::Typed as _;
use zephium_ui::tokens::{space, text, ActiveLook as _};

use super::gather::{Goes, Subject};
use super::WholeLayer;
use crate::model::WorkspaceId;
use crate::shell::places::words;
use crate::shell::{Place, Shell};

/// So many days are there. What is older stands in the sidebar by its month.
const DAYS: usize = 62;
/// How high what took a day is, at the least and at the most. The day an
/// empty one begins with has more room.
const HIGH: (f32, f32) = (150., 210.);
const FIRST: f32 = 300.;
/// With days under them, the covers of today leave so much of the view, and
/// one sees that it goes on.
pub(super) const SHARE: f32 = 0.84;

/// One of them.
pub(super) struct Before {
    /// The canvas it has, where it is one of its own.
    pub day: Option<WorkspaceId>,
    pub name: SharedString,
    pub date: SharedString,
    pub things: Vec<Subject>,
}

/// The same where it lies on the page.
pub(super) struct Laid {
    day: Option<WorkspaceId>,
    name: SharedString,
    date: SharedString,
    head: Rect,
}

fn head_high() -> f32 {
    f32::from(text::title().line + space::s12())
}

impl WholeLayer {
    /// Lays them under what is there, one line for each.
    pub(super) fn lay_days(&mut self, days: Vec<Before>, subjects: &mut Vec<Subject>) {
        self.days.clear();
        let apart = f32::from(space::s32());
        let mut top = match self.laid.is_empty() {
            true => f32::from(space::s16()),
            false => covers::height(&self.laid, self.page) + apart,
        };
        // A few days with nothing over them are all seen at once.
        let each = (self.page.high - top) / days.len().max(1) as f32;
        let each = each - head_high() - self.page.words - apart;
        let each = each.clamp(HIGH.0, FIRST);
        let alone = self.laid.is_empty() && !self.stands;
        for (n, before) in days.into_iter().enumerate() {
            let shapes: Vec<f32> = before.things.iter().map(|s| shape(s.things)).collect();
            let most = match n == 0 && self.stands {
                true => FIRST,
                false if alone => each,
                false => HIGH.1,
            };
            let line = covers::line(&shapes, self.page, (HIGH.0, most));
            self.days.push(Laid {
                day: before.day,
                name: before.name,
                date: before.date,
                head: Rect::new(0., top, self.page.wide, head_high()),
            });
            top += head_high();
            let high = line.first().map_or(0., |at| at.size.y + self.page.words);
            subjects.extend(before.things.into_iter().take(line.len()));
            let down = Point::new(0., top);
            self.laid.extend(line.iter().map(|at| at.translated(down)));
            top += high + apart;
        }
    }

    /// The names of the days that are seen, each leading to its own canvas.
    pub(super) fn day_names(
        &self,
        place: &dyn Fn(&Rect) -> Rect,
        (seen, clear): (Rect, f32),
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let look = cx.look();
        let there = self.days.iter().map(|day| (day, place(&day.head)));
        let there = there.filter(|(_, at)| at.overlaps(seen));
        there
            .map(|(day, at)| {
                let id = day.day;
                let key = SharedString::from(format!("day-{}", day.date));
                let spoken = format!("{}, {}", day.name, day.date);
                div()
                    .absolute()
                    .left(px(at.origin.x))
                    .top(px(at.origin.y))
                    .opacity(clear)
                    .child(
                        div()
                            .id(key)
                            .aria_label(spoken)
                            .flex()
                            .items_baseline()
                            .gap(space::s8())
                            .child(
                                div()
                                    .step(text::title())
                                    .text_color(look.ink.primary)
                                    .child(day.name.clone()),
                            )
                            .child(
                                div()
                                    .step(text::small())
                                    .text_color(look.ink.tertiary)
                                    .child(day.date.clone()),
                            )
                            .map(|el| match id {
                                None => el.role(Role::Heading),
                                Some(id) => {
                                    el.role(Role::Link).tab_index(0).cursor_pointer().on_click(
                                        cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.go_elsewhere(Goes::Workspace(id), cx);
                                        }),
                                    )
                                }
                            }),
                    )
                    .into_any_element()
            })
            .collect()
    }

    pub(super) fn go_elsewhere(&self, goes: Goes, cx: &mut Context<Self>) {
        let shell = self.shell.clone();
        cx.defer(move |cx| {
            let _ = shell.update(cx, |shell, cx| shell.go_elsewhere(goes, cx));
        });
    }
}

impl Shell {
    /// The days before today, each with what took most of it. Another day has
    /// none: it is one of them itself.
    pub(super) fn days_before(&self) -> Vec<Before> {
        if !self.is_today() {
            return Vec::new();
        }
        let days = self.store.state.places.days.iter().take(DAYS);
        let days = days.map(|past| Before {
            day: Some(past.workspace),
            name: self.weekday_called(past.day),
            date: words::say_date_only(past.day).into(),
            things: past
                .about
                .iter()
                .filter_map(|t| self.took(past, t))
                .collect(),
        });
        days.filter(|day| !day.things.is_empty()).collect()
    }

    /// What a day is called where its date stands beside it.
    pub(super) fn weekday_called(&self, day: Date) -> SharedString {
        match self.day_called(day).split_once(',') {
            Some((weekday, _)) => weekday.to_owned().into(),
            None => self.day_called(day),
        }
    }

    /// Goes to where something of another day stands.
    fn go_elsewhere(&mut self, goes: Goes, cx: &mut Context<Self>) {
        let window = self.window;
        let shell = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                shell.update(cx, |this, cx| {
                    let (day, row) = match goes {
                        Goes::Workspace(id) => (id, None),
                        Goes::Row(id, row) => (id, Some(row)),
                    };
                    this.switch_workspace(day, window, cx);
                    this.coming.wants(row);
                })
            });
        });
    }

    /// Whether the days stand on the canvas.
    pub(in crate::shell) fn has_days(&self, cx: &gpui::App) -> bool {
        self.whole.read(cx).stands
    }

    /// The arrow keys on an empty Today walk what stands there.
    pub(in crate::shell) fn walk_days(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        self.whole.update(cx, |layer, cx| layer.key(key, cx))
    }

    /// An empty Today has the days before it on its canvas, until the first
    /// thing stands there.
    pub(in crate::shell) fn begin_with_days(&mut self, cx: &mut Context<Self>) {
        let is_empty = self.place == Place::Canvas && self.only_day(cx);
        let layer = self.whole.read(cx);
        let (stands, is_open) = (layer.stands, layer.is_out());
        if stands && is_open && !is_empty {
            self.whole.update(cx, |layer, _| layer.stands = false);
            let at_once = self.reduce() || self.place != Place::Canvas;
            return self.close_covers(at_once, cx);
        }
        if !is_empty || is_open {
            return;
        }
        let days = self.days_before();
        if days.is_empty() {
            return;
        }
        let area = self.area();
        self.whole.update(cx, |layer, cx| {
            layer.let_go();
            layer.stands = true;
            layer.lay(Vec::new(), days, area);
            (layer.goes, layer.far, layer.pinched) = (None, None, 0.);
            layer.scroll = 0.;
            layer.turn(true, true, cx);
        });
    }
}
