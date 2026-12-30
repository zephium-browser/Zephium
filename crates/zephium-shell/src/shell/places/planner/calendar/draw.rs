//! The calendar around its hours: its head, the days to pick from, and what
//! has no hour yet. In the card these stand over the hours, in the middle of
//! the window beside them.

use super::super::super::act;
use super::super::menus::{planner_month, week_letters};
use super::*;
use crate::shell::places::words::{say_day, say_month, say_weekday};
use gpui::{div, prelude::*, AnyElement};
use zephium_ui::{
    parts::{
        beside,
        place::{self, GroupHead},
        Button, ButtonKind, ButtonSize, Fold, Month, MonthDay, Typed as _,
    },
    sign::{Glyph, Sign},
    tokens::{text, ActiveLook as _},
};

/// What shows of a list before the rest is asked for.
const FEW: usize = 4;

fn icon(id: &'static str, sign: Sign, name: &'static str) -> Button {
    Button::icon(id, sign, name).kind(ButtonKind::Bare)
}

impl Shell {
    /// `side` is the card; otherwise it has the middle.
    pub(in crate::shell::places) fn render_calendar(
        &mut self,
        room: Pixels,
        side: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.calendar().pulse.is_none() {
            self.start_calendar_clock(cx);
        }
        let carried = cx.has_active_drag();
        let (today, current) = (self.today(), self.minute_now());
        let cal = self.calendar();
        if std::mem::replace(&mut cal.whole, !side) == side {
            // It is another place, and opens there at the present hour.
            cal.placed = false;
            cal.place(today, current);
        }
        if !carried {
            cal.over = None;
        }
        self.load_calendar(cx);
        let open = self.places.planner.current_task();
        self.look_for_notes(open, cx);
        let width = if side {
            room - space::s8() * 2.
        } else {
            place::content_width(room)
        };
        let rail = Month::width();
        let apart = !side && !self.lists_in_card(Panel::Time) && !place::narrow(room);
        let wide = if apart {
            width - rail - space::s32()
        } else {
            width
        };
        let days = self.calendar().days();
        // One day leaves room for what is open of it, or waits for an hour.
        let panel = whole::panel();
        let beside = !side && days == 1 && wide - panel - space::s24() >= size::menu_wide() * 1.5;
        self.calendar().beside = beside;
        let waits = self.places.planner.calendar.as_ref().is_some_and(|cal| {
            !cal.any_time(today).is_empty() || !self.without_a_day(cal).is_empty()
        });
        let aside = waits || self.places.planner.opened(At::Time).is_some();
        let aside = self.beside_part("time-aside", beside && aside, window, cx);
        let wide = wide - (panel + space::s24()) * if beside { aside } else { 0. };
        let own = if days == 1 && !side {
            let day = self.calendar().day;
            self.own_part(day)
        } else {
            1.
        };
        self.calendar().grid = Grid::new(wide, days, own);
        let list = (apart || side).then(|| {
            let wide = if side { width } else { rail };
            let list = self.calendar_list(wide, side, window, cx);
            div()
                .flex_none()
                .when(apart, |el| el.w(rail).h_full())
                .child(list)
        });
        let head = self.calendar_head(side, cx);
        let Some(cal) = &self.places.planner.calendar else {
            return div().into_any_element();
        };
        let trouble =
            (cal.agenda.is_none() && cal.loading.is_none()).then(|| self.calendar_trouble(cx));
        let hours = self.render_hours_of(cal, window, cx);
        // In the card an open task stands over the hours, which stay.
        let open = self.places.planner.opened(At::Time).filter(|_| side);
        let open = open.map(|e| {
            div()
                .id("opened-in-calendar")
                .flex_none()
                // The room its shadow needs.
                .m(-space::s8())
                .p(space::s8())
                .max_h(gpui::relative(0.6))
                .overflow_y_scroll()
                .child(self.render_opened(e, true, window, cx))
        });
        let more = cal.agenda.as_ref().is_some_and(|a| a.more).then(|| {
            div()
                .step(text::small())
                .text_color(cx.look().ink.tertiary)
                .child("Only the first 256 are shown")
        });
        let sheet = if side {
            hours
        } else {
            div()
                .id("days-across")
                .track_scroll(&cal.across)
                .flex_1()
                .min_h_0()
                .overflow_x_scroll()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .h_full()
                        .w(cal.grid.width())
                        .child(self.day_heads(cal, cx))
                        .child(hours),
                )
                .into_any_element()
        };
        let writes = cal.writing.is_some();
        let sheet = if beside {
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .gap(space::s24())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .w(wide)
                        .h_full()
                        .child(sheet),
                )
                .child(self.beside_the_day(panel, window, cx))
                .into_any_element()
        } else {
            sheet
        };
        let main = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .gap(space::s8())
            .child(head)
            .children(trouble)
            .children(more);
        let (over, beside) = if side { (list, None) } else { (None, list) };
        let main = if side {
            // A low card gives the hours their least, and goes by itself.
            main.child(
                div()
                    .id("time-card")
                    .mx(-space::s8())
                    .px(space::s8())
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .gap(space::s8())
                    .overflow_y_scroll()
                    .children(over)
                    .children(open)
                    .child(sheet),
            )
        } else {
            main.child(sheet)
        };
        self.place_frame(At::Time, "time", cx)
            .key_context(if writes { "Place" } else { "Place Calendar" })
            .on_action(
                cx.listener(|s, _: &crate::shell::actions::NextSlot, _, cx| {
                    s.cycle_slot(false, cx)
                }),
            )
            .on_action(
                cx.listener(|s, _: &crate::shell::actions::PreviousSlot, _, cx| {
                    s.cycle_slot(true, cx)
                }),
            )
            .on_key_down(cx.listener(Self::calendar_key))
            .on_action(cx.listener(|s, _: &crate::shell::actions::Undo, w, cx| {
                let focus = s.places.hands.time.focus.as_ref();
                if focus.is_some_and(|f| f.is_focused(w)) {
                    s.undo_task(cx);
                } else {
                    cx.propagate();
                }
            }))
            .flex_row()
            .gap(space::s32())
            .w(width)
            .mx_auto()
            .children(beside)
            .child(main)
            .into_any_element()
    }

    /// The days, the focus and what has no day in the card, while the hours
    /// stand in the middle.
    pub(in crate::shell::places) fn calendar_side(
        &mut self,
        room: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.load_calendar(cx);
        let width = room - space::s8() * 2.;
        let list = self.calendar_list(width, false, window, cx);
        div()
            .flex()
            .flex_col()
            .size_full()
            .px(space::s8())
            .child(
                self.first_line(true)
                    .step(text::title())
                    .text_color(cx.look().ink.primary)
                    .child("Time"),
            )
            .child(div().flex_1().min_h_0().child(list))
            .into_any_element()
    }

    fn calendar_head(&self, side: bool, cx: &Context<Self>) -> AnyElement {
        let look = cx.look();
        let Some(cal) = &self.places.planner.calendar else {
            return div().into_any_element();
        };
        let today = self.today();
        let weeks = cal.weeks();
        let name = if side {
            // The days under it say the date.
            say_day(cal.day, today)
        } else if weeks {
            let first = cal.start();
            let last = first.add_days(6).unwrap_or(first);
            words::say_week(first, last, today)
        } else {
            say_whole_day(cal.day)
        };
        let title = div()
            .id("calendar-title")
            .flex()
            .min_w_0()
            .items_center()
            .gap(space::s6())
            .step(if side { text::title() } else { text::heading() })
            .text_color(look.ink.primary)
            .child(div().one_line().child(name));
        let open = cal.month.is_some();
        let title = if side {
            let day = cal.day;
            let turn = act(cx, move |s, _, cx| {
                let cal = s.calendar();
                cal.month = if cal.month.is_some() { None } else { Some(day) };
                s.places.hours.fold_dial();
                cx.notify();
            });
            title
                .role(gpui::Role::Button)
                .aria_label("Pick a day")
                .aria_expanded(open)
                .cursor_pointer()
                .child(
                    Glyph::new(if open { Sign::Up } else { Sign::Down })
                        .size(size::icon_s())
                        .color(look.ink.tertiary),
                )
                .on_click(move |_, w, cx| turn(w, cx))
        } else {
            title
        };
        let now = Button::new("calendar-today", "Today")
            .kind(ButtonKind::Bare)
            .size(ButtonSize::Small)
            .help_keys("T")
            .on_press(act(cx, |s, _, cx| s.calendar_today(cx)));
        let bar = self
            .first_line(side)
            .when(!side, |el| el.pl_0())
            .gap(space::s4())
            .child(title)
            .child(div().flex_1());
        // In the card the way back takes the place of what is seldom asked for.
        let away = side && !cal.shows(today);
        let bar = if side {
            bar.when(away, |el| el.child(now))
        } else {
            let change = act(cx, move |s, _, cx| s.calendar_weeks(!weeks, cx));
            bar.child(
                icon("calendar-earlier", Sign::Back, "Earlier")
                    .help_keys("Page Up")
                    .on_press(act(cx, |s, _, cx| s.turn_calendar(-1, cx))),
            )
            .child(now)
            .child(
                icon("calendar-later", Sign::Forward, "Later")
                    .help_keys("Page Down")
                    .on_press(act(cx, |s, _, cx| s.turn_calendar(1, cx))),
            )
            .child(div().w(space::s4()))
            .child(place::period("calendar-mode", weeks, change))
            .child(div().w(space::s4()))
        };
        bar.when(!away, |el| {
            el.child(
                icon("time-spent", Sign::Bars, "Time spent").on_press(act(cx, |s, w, cx| {
                    s.show_time_spent(true, cx);
                    s.focus_at(At::Time, w, cx);
                })),
            )
        })
        .child(
            place::split_button("beside-time", side)
                .on_press(act(cx, |s, _, cx| s.split_panel(Panel::Time, cx))),
        )
        .into_any_element()
    }

    fn calendar_trouble(&self, cx: &Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .px(space::s8())
            .step(text::body())
            .text_color(cx.look().ink.secondary)
            .child("Couldn’t read your calendar")
            .child(
                Button::new("retry", "Try again")
                    .size(ButtonSize::Small)
                    .on_press(act(cx, |s, _, cx| s.refresh_calendar(cx))),
            )
            .into_any_element()
    }

    /// The days to pick from: a week in the card, a month where there is room
    /// or where it was asked for.
    fn pick_days(&self, cal: &Calendar, side: bool, cx: &Context<Self>) -> AnyElement {
        let over = |days: AnyElement| div().flex().justify_center().child(days);
        if !side {
            return over(self.days_of(cal, true, cx)).into_any_element();
        }
        let open = cal.month.is_some();
        let month = over(self.days_of(cal, true, cx));
        div()
            .flex()
            .flex_col()
            .flex_none()
            .children((!open).then(|| self.days_of(cal, false, cx)))
            .child(Fold::new(
                "calendar-month",
                open,
                Month::height(),
                vec![month.into_any_element()],
            ))
            .into_any_element()
    }

    fn days_of(&self, cal: &Calendar, whole: bool, cx: &Context<Self>) -> AnyElement {
        let today = self.today();
        let shown = cal.month.unwrap_or(cal.day);
        let tasks = cal.agenda.iter().flat_map(|a| &a.tasks);
        let taken: std::collections::HashSet<_> =
            tasks.filter(|t| !t.done).filter_map(|t| t.date).collect();
        let day = |day: Date, inside: bool| MonthDay {
            key: day.epoch_days(),
            number: day.day(),
            inside,
            past: day < today,
            today: day == today,
            chosen: day == cal.day,
            taken: taken.contains(&day),
        };
        let days = if whole {
            planner_month(shown)
                .into_iter()
                .map(|d| day(d, d.month() == shown.month()))
                .collect()
        } else {
            let first = cal.first_of_week();
            let days = (0..7).filter_map(|n| first.add_days(n));
            days.map(|d| day(d, true)).collect()
        };
        let first = shown.add_days(1 - i32::from(shown.day())).unwrap_or(shown);
        let (turn, pick) = (cx.weak_entity(), cx.weak_entity());
        let month = Month::new(
            "calendar-days",
            say_month(first),
            week_letters(),
            days,
            move |by, _, cx| {
                let _ = turn.update(cx, |s, cx| {
                    s.calendar().month = first.add_months(by, 1);
                    cx.notify();
                });
            },
            move |key, _, cx| {
                let _ = pick.update(cx, |s, cx| {
                    if let Some(day) = today.add_days(key - today.epoch_days()) {
                        s.go_to_day(day, cx);
                    }
                });
            },
        );
        if whole {
            month.into_any_element()
        } else {
            month.week().into_any_element()
        }
    }

    /// The days, the focus and what has no hour yet.
    fn calendar_list(
        &mut self,
        width: Pixels,
        side: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let focus = self.render_focus(width, window, cx);
        let Some(cal) = &self.places.planner.calendar else {
            return div().into_any_element();
        };
        let list = div()
            .flex()
            .flex_col()
            .gap(if side { space::s8() } else { space::s16() })
            .when(side, |el| el.flex_none())
            .when(!side, |el| el.h_full())
            .child(self.pick_days(cal, side, cx))
            .child(focus);
        // The circle takes their room in the card, and the hours keep theirs.
        if side && self.places.hours.dial_out() {
            return list.into_any_element();
        }
        // Beside the hours of a day all of them have a place of their own.
        if cal.beside {
            return list.into_any_element();
        }
        let empty = vec![];
        let tasks = cal.agenda.as_ref().map_or(&empty, |a| &a.tasks);
        // The middle has a place of its own for them beside the hours.
        let here = if side {
            cal.any_time(self.today())
        } else {
            Vec::new()
        };
        let any = (!here.is_empty()).then(|| self.any_time_head(&here, cx));
        let here: Vec<_> = here
            .into_iter()
            .map(|t| self.hourless(t, false, cx))
            .collect();
        let loose = self.without_a_day(cal);
        let open = cal.loose || !side;
        let count = loose.len();
        let rows = loose.into_iter().filter(|_| open);
        let rows: Vec<_> = rows.map(|t| self.hourless(t, false, cx)).collect();
        let head = (count > 0).then(|| {
            let head = GroupHead::new("without-a-day", "Without a day", count);
            let head = if side {
                head.folds(
                    open,
                    act(cx, |s, _, cx| {
                        let cal = s.calendar();
                        cal.loose = !cal.loose;
                        cx.notify();
                    }),
                )
            } else {
                head
            };
            div().ml(-space::s4()).child(head)
        });
        let bare = any.is_none() && head.is_none() && cal.agenda.is_some();
        let bare = bare
            && !tasks
                .iter()
                .any(|t| t.date.is_some_and(|day| cal.shows(day)));
        let hint = bare.then(|| {
            div()
                .px(space::s8())
                .step(text::small())
                .text_color(cx.look().ink.tertiary)
                .child("Press an hour to plan something")
        });
        let most = size::row() * (FEW as f32 + 1.5)
            + if any.is_some() {
                beside::part_height()
            } else {
                Pixels::ZERO
            }
            + if count > 0 {
                place::row()
            } else {
                Pixels::ZERO
            };
        // Near an edge the list goes on past, a row is only half seen.
        let here = here.into_iter().map(|row| (size::row(), row));
        let any = any.map(|head| (beside::part_height(), head));
        let head = head.map(|head| (place::row(), head.into_any_element()));
        let rows = rows.into_iter().map(|row| (size::row(), row));
        let lines: Vec<_> = any
            .into_iter()
            .chain(here)
            .chain(head)
            .chain(rows)
            .collect();
        let full: Pixels = lines.iter().map(|(high, _)| *high).sum();
        let gone = -cal.above.offset().y;
        let mut top = -gone;
        let lines: Vec<_> = lines
            .into_iter()
            .map(|(high, line)| {
                let over = high * 1.5;
                let mut seen: f32 = 1.;
                if side && full > most {
                    if gone > Pixels::ZERO {
                        seen = seen.min((top + high) / over);
                    }
                    if gone < full - most {
                        seen = seen.min((most - top) / over);
                    }
                }
                top += high;
                div().flex_none().opacity(seen.clamp(0., 1.)).child(line)
            })
            .collect();
        let lists = div()
            .id("without-an-hour")
            .role(gpui::Role::List)
            .aria_label("Without an hour")
            .flex()
            .flex_col()
            .min_h_0()
            .overflow_y_scroll()
            .when(side, |el| {
                el.flex_none().max_h(most).track_scroll(&cal.above)
            })
            .when(!side, |el| el.flex_1())
            .children(lines);
        list.children(hint).child(lists).into_any_element()
    }

    /// What a day is still to be found for.
    fn without_a_day<'a>(&self, cal: &'a Calendar) -> Vec<&'a p::Planned> {
        let tasks = cal.agenda.iter().flat_map(|a| &a.tasks);
        tasks
            .filter(|t| t.date.is_none() && !self.work.is_away(t.id))
            .collect()
    }

    /// Over what has no hour, with the way to give it one.
    fn any_time_head(&self, tasks: &[&p::Planned], cx: &Context<Self>) -> AnyElement {
        let ids: Vec<_> = tasks.iter().map(|t| t.id).collect();
        let find = Button::new("find-time", "Find time")
            .kind(ButtonKind::Bare)
            .size(ButtonSize::Small)
            .on_press(act(cx, move |s, _, cx| s.find_time(ids.clone(), cx)));
        beside::part(
            "Any time",
            tasks.len(),
            Some(div().mr(-space::s4()).child(find).into_any_element()),
            &cx.look(),
        )
        .into_any_element()
    }

    /// At the right of one day: the task that is open, and otherwise what
    /// waits for an hour of it.
    fn beside_the_day(
        &self,
        wide: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let open = self.places.planner.opened(At::Time).is_some();
        let part = self.beside_part("time-aside-comes", open, window, cx);
        let task = self.places.planner.opened(At::Time);
        let task = task.map(|e| {
            div()
                .absolute()
                .inset_0()
                .left(space::s24() * (1. - part))
                .right(-space::s24() * (1. - part))
                .opacity(part)
                .flex()
                .flex_col()
                .child(
                    div()
                        .id("opened-by-day")
                        .flex()
                        .flex_col()
                        .min_h_0()
                        // The room its shadow needs.
                        .m(-space::s24())
                        .p(space::s24())
                        .overflow_y_scroll()
                        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(self.render_opened(e, true, window, cx)),
                )
        });
        let cal = self.places.planner.calendar.as_ref();
        let tasks = cal
            .map(|cal| cal.any_time(self.today()))
            .unwrap_or_default();
        let loose = cal.map(|cal| self.without_a_day(cal)).unwrap_or_default();
        let list = (part < 1. && !(tasks.is_empty() && loose.is_empty())).then(|| {
            div()
                .id("any-time")
                .role(gpui::Role::List)
                .aria_label("Any time")
                .flex()
                .flex_col()
                .size_full()
                .overflow_y_scroll()
                .opacity(1. - part)
                .when(!tasks.is_empty(), |el| {
                    el.child(self.any_time_head(&tasks, cx))
                        .children(tasks.iter().map(|t| self.hourless(t, false, cx)))
                })
                .when(!loose.is_empty(), |el| {
                    let head = beside::part("Without a day", loose.len(), None, &cx.look());
                    el.child(
                        div()
                            .when(!tasks.is_empty(), |el| el.pt(space::s16()))
                            .child(head),
                    )
                    .children(loose.iter().map(|t| self.hourless(t, false, cx)))
                })
        });
        div()
            .relative()
            .flex_none()
            .w(wide)
            .h_full()
            .children(list)
            .children(task)
            .into_any_element()
    }

    /// The names of the days over their hours, and under each what it holds
    /// without one.
    fn day_heads(&self, cal: &Calendar, cx: &Context<Self>) -> AnyElement {
        const MOST: usize = 2;
        let look = cx.look();
        let today = self.today();
        let first = cal.start();
        let weeks = cal.weeks();
        let mut heads = div().flex().flex_none().pl(cal.grid.gutter);
        for date in (0..cal.days()).filter_map(|n| first.add_days(n)) {
            let tasks = cal.agenda.iter().flat_map(|a| &a.tasks);
            let here: Vec<_> = tasks
                .filter(|t| t.date == Some(date) && t.time.is_none())
                .collect();
            let more = here.len().saturating_sub(MOST);
            let open = act(cx, move |s, _, cx| {
                s.calendar().week = false;
                s.go_to_day(date, cx);
            });
            let is_today = date == today;
            let name = div()
                .id(("day-head", date.day() as usize))
                .role(gpui::Role::Button)
                .aria_label(format!("{} {}", say_weekday(date), date.day()))
                .tab_index(0)
                .focus_visible(|el| el.shadow(look.focus_shadow()))
                .flex()
                .items_center()
                .justify_center()
                .gap(space::s6())
                .h(size::row())
                .rounded(zephium_ui::tokens::radius::row())
                .step(text::label())
                .figures()
                .child(
                    div()
                        .text_color(if is_today {
                            look.ink.primary
                        } else {
                            look.ink.tertiary
                        })
                        .child(say_weekday(date)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .min_w(size::control_s())
                        .h(size::control_s())
                        .rounded_full()
                        .when(is_today, |el| {
                            el.bg(look.ink.primary).text_color(look.ink.on_ink)
                        })
                        .when(!is_today, |el| el.text_color(look.ink.secondary))
                        .child(date.day().to_string()),
                )
                .cursor_pointer()
                .hover(|el| el.bg(look.fill.quiet))
                .on_click(move |_, w, cx| open(w, cx));
            if cal.beside {
                continue;
            }
            let few = if weeks { MOST } else { usize::MAX };
            let chips = here.into_iter().take(few);
            let chips: Vec<_> = chips.map(|t| self.hourless(t, weeks, cx)).collect();
            if !weeks {
                // In one day they stand beside each other, each as wide as
                // its words.
                let raised = |chip| {
                    div()
                        .flex_none()
                        .max_w(size::peek())
                        .rounded(zephium_ui::tokens::radius::row())
                        .bg(look.tone.raised)
                        .child(chip)
                };
                heads = heads.child(
                    div()
                        .flex()
                        .flex_1()
                        .flex_wrap()
                        .gap(space::s6())
                        .pl(space::s4())
                        .pb(space::s4())
                        .children(chips.into_iter().map(raised)),
                );
                continue;
            }
            let rest = (more > 0).then(|| {
                div()
                    .px(space::s6())
                    .step(text::caption())
                    .text_color(look.ink.tertiary)
                    .child(format!("{more} more"))
            });
            heads = heads.child(
                div()
                    .w(cal.grid.column)
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(space::s2())
                    .px(space::s4())
                    .pb(space::s4())
                    .child(name)
                    .children(chips)
                    .children(rest),
            );
        }
        heads.into_any_element()
    }
}
