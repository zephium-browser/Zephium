//! A list of tasks with nothing in it: the days after it look over the edge
//! like leaves of a calendar, with what they hold.

use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, Context, DragMoveEvent, InteractiveElement as _,
    IntoElement, ParentElement, Pixels, Styled,
};
use zephium_ui::{
    parts::{sidebar::Carry, Sheet, Sheets, Typed as _},
    sign::{Glyph, Sign},
    tokens::{size, space, text, ActiveLook as _},
};

use super::super::{
    act,
    words::{say_day, say_whole_day},
};
use super::*;

/// How many tasks a leaf names.
const NAMED: usize = 3;

/// So many tasks leave room for the days after them.
pub(super) const SHORT: usize = 4;

/// The next days, read while the list is short.
#[derive(Default)]
pub(super) struct Ahead {
    pub rows: Vec<p::TaskSummary>,
    /// Tasks without a day.
    pub loose: Vec<p::TaskSummary>,
}

impl Shell {
    /// The leaves for the days after today, and one for what has no day.
    pub(super) fn days_ahead(
        &self,
        words: &'static str,
        room: Pixels,
        cx: &Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let today = self.today();
        let ahead = &self.places.planner.ahead;
        // The number says the day while nothing stands below it. Then what is
        // written there matters more, and it goes into the corner.
        let number = |holds: bool| {
            if holds {
                text::small()
            } else {
                text::display()
            }
        };
        let leaf = |n: usize, name: String, mark: AnyElement, rows: Vec<&p::TaskSummary>| {
            let more = rows.len().saturating_sub(NAMED);
            let named = if more > 0 { NAMED - 1 } else { NAMED };
            let holds = !rows.is_empty();
            let name = div()
                .step(text::small())
                .text_color(look.ink.tertiary)
                .one_line()
                .child(name);
            let head = div().flex().when(!holds, |el| el.flex_col());
            let head = head.when(holds, |el| el.justify_between().pb(space::s6()));
            let body = div()
                .flex()
                .flex_col()
                .child(head.child(name).child(mark))
                .children(rows.iter().take(named).map(|task| {
                    div()
                        .flex()
                        .items_center()
                        .gap(space::s8())
                        .step(text::body())
                        .text_color(look.ink.primary)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .one_line()
                                .child(task.title.clone()),
                        )
                        .children(task.time.clone().map(|time| {
                            div()
                                .flex_none()
                                .step(text::small())
                                .figures()
                                .text_color(look.ink.tertiary)
                                .child(time)
                        }))
                }));
            let named = rows.len().min(NAMED) as f32;
            let body = body.children((more > 0).then(|| {
                div()
                    .step(text::body())
                    .text_color(look.ink.tertiary)
                    .child(format!("{} more", more + 1))
            }));
            // Leaves that hold nothing don't lie on one line.
            let loose = [space::s16(), -space::s4(), space::s24(), space::s2()][n % 4];
            let head = if holds {
                space::s6()
            } else {
                number(false).line
            };
            let base = space::s16() + text::small().line + head;
            #[cfg(all(debug_assertions, feature = "check-app"))]
            let body = crate::shell::check::locate(body, self.places.papers[n].clone());
            let looks = base + space::s24() + (text::body().line * named).max(loose);
            (body, looks)
        };
        let mut sheets = Vec::new();
        for n in 1..=3 {
            let Some(day) = today.add_days(n) else {
                continue;
            };
            let name = say_day(day, today);
            let whole = say_whole_day(day);
            let word = whole.split(',').next().unwrap_or(&name).to_owned();
            let mut rows: Vec<_> = ahead
                .rows
                .iter()
                .filter(|t| super::lines::day(t) == Some(day))
                .collect();
            // First what has an hour.
            rows.sort_by_key(|t| (t.time.is_none(), t.time.clone()));
            let said = if n == 1 { name } else { word };
            let holds = !rows.is_empty();
            let mark = div()
                .step(number(holds))
                .figures()
                .text_color(if holds {
                    look.ink.tertiary
                } else {
                    look.ink.primary
                })
                .child(day.day().to_string());
            let label = format!(
                "{said}, {} {}",
                rows.len(),
                if rows.len() == 1 { "task" } else { "tasks" }
            );
            let (body, looks) = leaf(n as usize - 1, said.clone(), mark.into_any_element(), rows);
            let sheet = Sheet::new(
                ("day-ahead", n as usize),
                label,
                looks,
                body,
                act(cx, move |s, w, cx| {
                    if holds {
                        s.show_list(List::Upcoming, 0, w, cx);
                    } else {
                        s.begin_line(&format!("{said} "), w, cx);
                    }
                }),
            );
            sheets.push(self.leaf_takes(sheet, n as usize, Change::Day(Some(day)), cx));
        }
        let holds = !ahead.loose.is_empty();
        let mark = div().h(number(holds).line).flex().items_center().child(
            Glyph::new(Sign::Inbox)
                .size(if holds {
                    size::icon_s()
                } else {
                    size::icon_l()
                })
                .color(if holds {
                    look.ink.tertiary
                } else {
                    look.ink.primary
                }),
        );
        let (body, looks) = leaf(
            3,
            "Anytime".into(),
            mark.into_any_element(),
            ahead.loose.iter().collect(),
        );
        let sheet = Sheet::new(
            "day-any",
            "Anytime",
            looks,
            body,
            act(cx, |s, w, cx| s.show_list(List::Anytime, 0, w, cx)),
        );
        sheets.push(self.leaf_takes(sheet, 0, Change::Schedule(None, None), cx));
        Sheets::new(words, room, sheets).into_any_element()
    }

    /// A task let go on a leaf goes to its day.
    fn leaf_takes(&self, sheet: Sheet, n: usize, change: Change, cx: &Context<Self>) -> Sheet {
        let held = self.places.planner.leaf == Some(n);
        let near = cx.listener(move |s, e: &DragMoveEvent<Carry>, _, cx| {
            let plan = &mut s.places.planner;
            let here = e.bounds.contains(&e.event.position);
            if here != (plan.leaf == Some(n)) {
                plan.leaf = here.then_some(n);
                cx.notify();
            }
        });
        let drop = cx.listener(move |s, d: &Carry, _, cx| {
            s.places.planner.leaf = None;
            if let Carry::Task(task) = *d {
                s.drop_task(task.into(), change.clone(), cx);
            }
        });
        sheet.takes(held, |el| el.on_drag_move(near).on_drop(drop))
    }

    /// The line for a new task, already with these words.
    fn begin_line(&mut self, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((line, _)) = &self.places.hands.tasks.line else {
            return;
        };
        let line = line.clone();
        line.update(cx, |line, cx| {
            line.set_value(words.to_owned(), window, cx);
            line.focus(window, cx);
        });
    }
}
