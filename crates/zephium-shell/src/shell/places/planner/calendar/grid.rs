//! The hours of the days shown, and what is drawn, moved and pulled on them.

use super::super::super::act;
use super::super::draw;
use super::*;
use crate::shell::places::hours::day_named;
use gpui::{
    canvas, div, prelude::*, AnyElement, Bounds, DragMoveEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent,
};
use zephium_ui::{
    material::{edge_layer, Edge, Reach, Relief},
    parts::{
        inline, sidebar::Carry, Body, Button, ButtonSize, DialMark, Menu, MenuItem, Name, Opens,
        Stand, StandButton, Typed as _,
    },
    tokens::{line, opacity, radius, text, ActiveLook as _, Depth, Look},
};

/// The room above the first hour, for half of its name.
fn inset() -> Pixels {
    text::caption().line
}

impl Grid {
    /// `own` is the part of the room that is the person's.
    pub(super) fn new(room: Pixels, days: i32, own: f32) -> Self {
        let gutter = text::caption().size * 3.6;
        // A name still reads in the narrowest column.
        let least = size::table_row() * 1.8;
        let column = ((room - gutter) * own / days as f32).max(least);
        Self {
            gutter,
            column,
            days,
            others: if own < 1. {
                room - gutter - column
            } else {
                Pixels::ZERO
            },
        }
    }
    pub(super) fn width(&self) -> Pixels {
        self.gutter + self.column * self.days as f32 + self.others
    }
    fn left(&self, day: i32) -> Pixels {
        self.gutter + self.column * day as f32
    }
}

impl Calendar {
    /// The day and the minute nearest to a point.
    fn near(&self, p: Point<Pixels>) -> (Date, u16) {
        let bounds = self.scroll.bounds();
        let x = p.x - bounds.left() - self.grid.gutter;
        let day = (x / self.grid.column).floor() as i32;
        let day = day.clamp(0, self.grid.days - 1);
        let m = at(p.y - bounds.top() - self.scroll.offset().y - inset());
        (self.start().add_days(day).unwrap_or(self.day), m)
    }
    /// How far to go on while something is held at an end of what is seen.
    fn drifts(&self) -> Option<Pixels> {
        let hold = self.hold.filter(|h| h.moved && !h.out)?;
        let seen = self.scroll.bounds();
        let edge = space::s24();
        let (above, below) = (hold.last.y - seen.top(), seen.bottom() - hold.last.y);
        let by = if above < edge {
            edge - above
        } else if below < edge {
            below - edge
        } else {
            return None;
        };
        let most = self.scroll.max_offset().y;
        let was = self.scroll.offset().y;
        let next = (was + by * 0.3).clamp(-most, Pixels::ZERO);
        (next != was).then_some(next)
    }
}

/// The edge of what lies over something of the same colour.
fn lies_over(look: &Look) -> impl IntoElement {
    edge_layer(radius::row(), Edge::closed(look.guide, line::edge()))
}

impl Shell {
    fn take_hold(&mut self, what: What, p: Point<Pixels>, w: &mut Window, cx: &mut Context<Self>) {
        let open = self.places.planner.opened(At::Time).is_some();
        let cal = self.calendar();
        if cal.writing.is_some() {
            return self.save_slot(false, w, cx);
        }
        // The press puts the open task away, and nothing else.
        if open && what == What::New {
            return;
        }
        let (day, m) = cal.near(p);
        let slot = match what {
            What::New => {
                let from = m.min(DAY - STEP) / STEP * STEP;
                Some(Slot::new(day, from, from + STEP))
            }
            What::Task(id) | What::Top(id) | What::Bottom(id) => cal.task(id).and_then(Slot::of),
        };
        let Some(slot) = slot else { return };
        let mut hold = Hold::new(what, slot, p);
        hold.grab = Some(m.saturating_sub(slot.from));
        cal.hold = Some(hold);
        cx.notify();
    }

    fn move_hold(&mut self, p: Point<Pixels>, w: &mut Window, cx: &mut Context<Self>) {
        let cal = self.calendar();
        let (day, m) = cal.near(p);
        let above = p.y < cal.scroll.bounds().top();
        let done = cal.hold.and_then(|h| h.task()).and_then(|id| cal.task(id));
        let done = done.is_some_and(|t| t.done);
        let Some(hold) = cal.hold.as_mut().filter(|_| !done) else {
            return;
        };
        let was = (hold.slot, hold.moved, hold.out);
        hold.follow(day, m, p);
        hold.out = hold.moved && above && matches!(hold.what, What::Task(_));
        if was != (hold.slot, hold.moved, hold.out) {
            cx.notify();
        }
        self.drift(w, cx);
    }

    /// Goes on by itself at an end of what is seen, for as long as it is held
    /// there.
    fn drift(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let cal = self.calendar();
        if cal.drifting || cal.drifts().is_none() {
            return;
        }
        cal.drifting = true;
        cx.on_next_frame(w, |s, w, cx| {
            let cal = s.calendar();
            cal.drifting = false;
            let Some(next) = cal.drifts() else { return };
            cal.scroll.set_offset(point(Pixels::ZERO, next));
            if let Some(last) = cal.hold.map(|h| h.last) {
                let (day, m) = cal.near(last);
                if let Some(hold) = &mut cal.hold {
                    hold.follow(day, m, last);
                }
            }
            cx.notify();
            s.drift(w, cx);
        });
    }

    fn let_go(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let cal = self.calendar();
        let Some(hold) = cal.hold.take() else { return };
        cx.notify();
        let Some(id) = hold.task() else {
            let mut slot = hold.slot;
            if !hold.moved {
                slot.to = (slot.from + HOUR).min(DAY);
            }
            return self.start_slot(slot, w, cx);
        };
        if !hold.moved {
            cal.selected = Some(id);
            return self.unfold(id, false, w, cx);
        }
        if hold.out {
            let change = Change::Schedule(Some(hold.was.day), None);
            return self.commit_plan(Edit::Change(vec![id], change), cx);
        }
        if hold.slot != hold.was {
            let slot = hold.slot;
            cal.put(id, slot);
            let change = Change::Span(slot.day, clock(slot.from), slot.long());
            self.commit_plan(Edit::Change(vec![id], change), cx);
        }
    }

    /// Puts something from a list on an hour, as long as it already was.
    fn drop_on_hour(&mut self, cx: &mut Context<Self>) {
        let Some((id, day, m)) = self.calendar().over.take() else {
            return;
        };
        let change = Change::Schedule(Some(day), Some(clock(m)));
        self.commit_plan(Edit::Change(vec![id], change), cx);
    }

    fn hour_lines(&self, cal: &Calendar, now: Option<u16>, cx: &Context<Self>) -> gpui::Div {
        let look = cx.look();
        let grid = cal.grid;
        let seen = -cal.scroll.offset().y;
        let screen = cal.scroll.bounds().size.height;
        let mut sheet = div().absolute().inset_0();
        for h in 0..=24u16 {
            let top = inset() + y(h * HOUR);
            // What others do lies on no lines of its own.
            sheet = sheet.child(
                div()
                    .absolute()
                    .left(grid.gutter)
                    .right(grid.others)
                    .top(top)
                    .h(line::edge())
                    .bg(look.guide),
            );
            // The hour gives way to the time it is.
            let near = now.is_some_and(|m| (y(m) - y(h * HOUR)).abs() < text::caption().line);
            if near || h == 24 {
                continue;
            }
            // An hour at an edge is seen whole or not at all.
            let half = text::caption().line / 2.;
            let near = (top - seen).min(seen + screen - top) / half - 1.;
            let whole = if screen > Pixels::ZERO {
                near.clamp(0., 1.)
            } else {
                1.
            };
            sheet = sheet.child(
                div()
                    .absolute()
                    .top(top - half)
                    .opacity(whole)
                    .left_0()
                    .step(text::caption())
                    .figures()
                    .text_color(look.ink.tertiary)
                    .child(clock(h * HOUR)),
            );
        }
        for day in 1..grid.days {
            sheet = sheet.child(
                div()
                    .absolute()
                    .left(grid.left(day))
                    .top(inset())
                    .bottom(inset())
                    .w(line::edge())
                    .bg(look.guide),
            );
        }
        sheet
    }

    /// Where the day is right now.
    fn now_line(&self, grid: Grid, day: i32, m: u16, cx: &Context<Self>) -> gpui::Div {
        let look = cx.look();
        let top = inset() + y(m);
        let dot = size::dot();
        div()
            .absolute()
            .left_0()
            .top(top - text::caption().line / 2.)
            .w(grid.left(day) + grid.column)
            .h(text::caption().line)
            .child(
                div()
                    .step(text::caption())
                    .figures()
                    .text_color(look.ink.primary)
                    .child(clock(m)),
            )
            .child(
                div()
                    .absolute()
                    .left(grid.left(day))
                    .right_0()
                    .top(text::caption().line / 2.)
                    .h(line::edge())
                    .bg(look.ink.secondary),
            )
            .child(
                div()
                    .absolute()
                    .left(grid.left(day) - dot / 2.)
                    .top((text::caption().line - dot) / 2.)
                    .size(dot)
                    .rounded_full()
                    .bg(look.ink.primary),
            )
    }

    /// How much of what begins at this hour has gone out of sight above. Its
    /// name comes down by that, as far as it has room.
    fn gone_up(&self, slot: Slot, most: Pixels) -> Pixels {
        let cal = self.places.planner.calendar.as_ref();
        let seen = cal.map_or(Pixels::ZERO, |cal| -cal.scroll.offset().y);
        (seen - y(slot.from)).clamp(Pixels::ZERO, most.max(Pixels::ZERO))
    }

    /// A task on its hours.
    fn hour_task(
        &self,
        t: &p::Planned,
        slot: Slot,
        area: gpui::Size<Pixels>,
        held: bool,
        lies: Lies,
        cx: &Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let id = t.id;
        let done = t.done != self.ticking(id, t.done);
        // Only its first line is sure to be seen under another.
        let two =
            !lies.under && area.height >= text::label().line + text::caption().line + space::s8();
        // A narrow column keeps its room for the name.
        let marks = area.width >= size::table_row() * 4. && area.height >= text::label().line;
        let tight = !two;
        // Its hour has gone by, and it was not done.
        let today = self.today();
        let gone = slot.day < today || slot.day == today && slot.to <= self.minute_now();
        let ink = if done {
            look.ink.tertiary
        } else if gone && !held {
            look.ink.secondary
        } else {
            look.ink.primary
        };
        let step = if marks { text::label() } else { text::small() };
        let gone_up = if two && !held {
            self.gone_up(slot, area.height - text::label().line - space::s8())
        } else {
            Pixels::ZERO
        };
        let lines = if two {
            let free = area.height - gone_up - text::caption().line - space::s12();
            (free / step.line).floor().max(1.) as usize
        } else {
            1
        };
        let name = div()
            .min_w_0()
            .step(step)
            .text_color(ink)
            .when(lines == 1, |el| el.one_line())
            .when(lines > 1, |el| el.line_clamp(lines).text_ellipsis())
            .child(t.title.clone());
        let when = div()
            .flex_none()
            .step(text::caption())
            .figures()
            .text_color(look.ink.tertiary)
            .child(if two && marks || held {
                slot.say()
            } else {
                clock(slot.from)
            });
        let mark = marks.then(|| {
            let was = t.done;
            let press = act(cx, move |s, w, cx| {
                s.focus_at(At::Time, w, cx);
                s.tick_task(id, was, cx);
            });
            div()
                .flex_none()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    StandButton::new(
                        SharedString::from(format!("hour-done-{id}")),
                        format!("Done: {}", t.title),
                        if done { Stand::Done } else { Stand::Todo },
                    )
                    .fresh(self.ticking(id, t.done))
                    .on_press(press),
                )
        });
        let words = div()
            .flex_1()
            .min_w_0()
            .flex()
            .when(two, |el| el.flex_col())
            .when(!two, |el| {
                el.items_center().gap(space::s8()).h(text::label().line)
            })
            .child(name.when(!two, |el| el.flex_1()))
            .when(two || marks || held, |el| el.child(when));
        let chosen = self
            .places
            .planner
            .calendar
            .as_ref()
            .is_some_and(|c| c.selected == Some(id));
        let open = self.places.planner.current_task() == Some(id);
        // The middle of the window is darker than a card.
        let whole = self
            .places
            .planner
            .calendar
            .as_ref()
            .is_some_and(|c| c.whole);
        let r = radius::row();
        let group: SharedString = format!("hour-{id}").into();
        let end = |what: What, key: &str| {
            let handle = div()
                .id(SharedString::from(format!("{key}-{id}")))
                .absolute()
                .left_0()
                .right_0()
                .h(space::s6())
                .cursor_ns_resize()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                        cx.stop_propagation();
                        s.take_hold(what, e.position, w, cx)
                    }),
                );
            if matches!(what, What::Top(_)) {
                handle.top_0()
            } else {
                handle.bottom_0()
            }
        };
        div()
            .id(group.clone())
            .group(group.clone())
            .role(gpui::Role::ListItem)
            .aria_label(SharedString::from(format!("{}, {}", t.title, slot.say())))
            .relative()
            .size_full()
            .flex()
            .gap(space::s8())
            .when(tight && !lies.under, |el| el.items_center())
            .when(lies.under, |el| el.items_start().pt(space::s2()))
            .pl(space::s12())
            .pr(space::s8())
            .when(two, |el| el.py(space::s4()).pt(space::s4() + gone_up))
            .rounded(r)
            .overflow_hidden()
            .cursor_pointer()
            .bg(if held || whole {
                look.tone.overlay
            } else {
                look.tone.raised
            })
            // The lines of the hours stay under it, so its fill lies on a ground.
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(r)
                    .when(!whole, |el| el.bg(look.fill.quiet))
                    .when(chosen || open, |el| el.bg(look.fill.quiet_on))
                    .group_hover(group.clone(), |el| el.bg(look.fill.quiet_hover)),
            )
            .child(
                // The colour of its list.
                div()
                    .absolute()
                    .left(space::s4())
                    .top(space::s4())
                    .bottom(space::s4())
                    .w(space::s2() * 1.5)
                    .rounded_full()
                    .when(done, |el| el.opacity(opacity::disabled()))
                    .bg(self
                        .places
                        .planner
                        .list_named(t.project)
                        .map_or(look.ink.faint, |(_, ink)| ink)),
            )
            .when(held, |el| {
                el.child(edge_layer(r, look.edge(Relief::Raised, Reach::Panel)))
            })
            .when(lies.over && !held, |el| el.child(lies_over(&look)))
            .children(mark.map(|el| {
                el.when(two || lies.under, |el| {
                    el.h(text::label().line).flex().items_center()
                })
            }))
            .child(words)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    s.take_hold(What::Task(id), e.position, w, cx)
                }),
            )
            .when(!t.done, |el| {
                el.child(end(What::Top(id), "from"))
                    .child(end(What::Bottom(id), "to"))
            })
            .into_any_element()
    }

    /// What was done or found at that hour. It can't be moved.
    fn hour_event(
        &self,
        e: &p::Event,
        key: usize,
        area: gpui::Size<Pixels>,
        lies: Lies,
        cx: &Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let r = radius::row();
        let cal = self.places.planner.calendar.as_ref();
        let ground = if cal.is_some_and(|c| c.whole) {
            look.tone.overlay
        } else {
            look.tone.raised
        };
        let focus = e.minutes.is_some();
        let round = e.minutes.filter(|_| area.width >= size::table_row() * 3.);
        let title = if focus && (e.title.is_empty() || day_named(&e.title).is_some()) {
            "Focus".into()
        } else {
            e.title.clone()
        };
        let tall = area.height >= size::row();
        div()
            .id(("hour-event", key))
            .size_full()
            .flex()
            .relative()
            .when(lies.under, |el| el.items_start().pt(space::s2()))
            .when(tall && !lies.under, |el| el.items_start().py(space::s6()))
            .when(!tall && !lies.under, |el| el.items_center())
            .gap(space::s8())
            .px(space::s8())
            .rounded(radius::row())
            .when(focus || lies.over, |el| {
                el.bg(ground)
                    .child(div().absolute().inset_0().rounded(r).bg(look.fill.quiet))
            })
            .when(lies.over, |el| el.child(lies_over(&look)))
            .child(if focus {
                DialMark::new(60.).side(size::icon_s()).into_any_element()
            } else {
                // On the line of the words, wherever those stand.
                div()
                    .flex_none()
                    .h(text::small().line)
                    .flex()
                    .items_center()
                    .child(div().size(size::dot()).rounded_full().bg(look.ink.tertiary))
                    .into_any_element()
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .step(text::small())
                    .text_color(look.ink.secondary)
                    .child(Name::new(title)),
            )
            .children(round.map(|m| {
                div()
                    .flex_none()
                    .step(text::caption())
                    .figures()
                    .text_color(look.ink.tertiary)
                    .child(menus::say_minutes(m))
            }))
            .into_any_element()
    }

    /// A time that is being drawn, or named.
    fn drawn_slot(&self, slot: Slot, names: bool, cx: &Context<Self>) -> AnyElement {
        let look = cx.look();
        let r = radius::row();
        let line = names
            .then_some(self.places.hands.time.line.as_ref())
            .flatten();
        div()
            .id("drawn-slot")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .px(space::s8())
            .py(space::s4())
            .rounded(r)
            .bg(look.tone.overlay)
            .shadow(look.shadow(Depth::Card))
            .child(edge_layer(r, look.edge(Relief::Raised, Reach::Panel)))
            .children(line.map(|(line, _)| inline::words(line, "What is it?", text::label())))
            .child(
                div()
                    .step(text::caption())
                    .figures()
                    .one_line()
                    .text_color(look.ink.secondary)
                    .child(format!(
                        "{} · {}",
                        slot.say(),
                        menus::say_minutes(slot.long())
                    )),
            )
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .into_any_element()
    }

    pub(super) fn render_hours_of(
        &self,
        cal: &Calendar,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let grid = cal.grid;
        let today = self.today();
        let first = cal.start();
        let current = cal.shows(today).then(|| self.minute_now());
        let findings = self.calendar_findings(first, cal.days());
        let rounds = self.places.hours.under_way(today);
        let held = cal.hold.filter(|h| h.moved);
        let place = |slot: Slot| {
            let day = slot.day.epoch_days() - first.epoch_days();
            let width = grid.column - space::s6();
            let high = y(slot.to - slot.from).max(text::label().line);
            Bounds::new(
                point(
                    grid.left(day) + space::s4(),
                    inset() + y(slot.from) + line::edge(),
                ),
                gpui::size(width - space::s2(), high - line::edge() * 2.),
            )
        };
        let stand = |at: Bounds<Pixels>, el: AnyElement| {
            div()
                .absolute()
                .left(at.left())
                .top(at.top())
                .w(at.size.width)
                .h(at.size.height)
                .child(el)
        };
        let mut blocks = Vec::new();
        let none = p::Agenda {
            revision: 0,
            tasks: vec![],
            events: vec![],
            more: false,
        };
        let agenda = cal.agenda.as_ref().unwrap_or(&none);
        for n in 0..grid.days {
            let Some(date) = first.add_days(n) else {
                continue;
            };
            let gone = held.and_then(|h| h.task());
            let tasks = agenda.tasks.iter().filter(|t| Some(t.id) != gone);
            let tasks = tasks.filter_map(|t| Some((Slot::of(t)?, Entry::Task(t))));
            let events = agenda.events.iter().chain(&findings).chain(&rounds);
            let events = events.map(|e| {
                let long = e
                    .minutes
                    .unwrap_or(STEP.into())
                    .min((DAY - e.minute).into());
                let slot = Slot::new(e.date, e.minute, e.minute + long as u16);
                (slot, Entry::Event(e))
            });
            let mut items: Vec<_> = tasks.chain(events).filter(|i| i.0.day == date).collect();
            items.sort_by_key(|(slot, _)| (slot.from, std::cmp::Reverse(slot.to)));
            let spans: Vec<_> = items
                .iter()
                .map(|(slot, _)| {
                    let at = place(*slot);
                    (at.top(), at.bottom())
                })
                .collect();
            let (laid, more) = stack(&spans, text::label().line + space::s4());
            let mut last = None;
            for ((slot, entry), lies) in items.iter().zip(laid) {
                let Some(lies) = lies else { continue };
                let mut at = place(*slot);
                if lies.inward {
                    at.origin.x += space::s12();
                    at.size.width -= space::s12();
                }
                at.origin.y = lies.top;
                at.size.height = lies.bottom - lies.top;
                let block = |lies| match entry {
                    Entry::Task(t) => self.hour_task(t, *slot, at.size, false, lies, cx),
                    Entry::Event(e) => self.hour_event(e, blocks.len(), at.size, lies, cx),
                };
                // The one that is chosen lies on top, and is seen whole.
                if matches!(entry, Entry::Task(t) if cal.selected == Some(t.id)) {
                    let lies = Lies {
                        over: lies.over || lies.under,
                        under: false,
                        ..lies
                    };
                    last = Some(stand(at, block(lies)));
                } else {
                    let el = block(lies);
                    blocks.push(stand(at, el));
                }
            }
            blocks.extend(last);
            for More { top, which } in more {
                let tasks = which.into_iter().filter_map(|i| match items[i].1 {
                    Entry::Task(t) => Some(t),
                    Entry::Event(_) => None,
                });
                let tasks: Vec<_> = tasks.collect();
                if !tasks.is_empty() {
                    let left = place(Slot::new(date, 0, STEP)).left() + space::s24();
                    let more = self.more_at_hour(&tasks, cx);
                    blocks.push(div().absolute().left(left).top(top).child(more));
                }
            }
        }
        let current_day = today.epoch_days() - first.epoch_days();
        // What others do keeps its words below the line, also at midnight.
        let after = if grid.others > Pixels::ZERO {
            height() * 2.
        } else {
            Pixels::ZERO
        };
        let high = y(DAY) + inset() * 2. + after;
        let mut layer = div()
            .id("hours-sheet")
            .relative()
            .flex_none()
            .w(grid.width())
            .h(high)
            .child(self.hour_lines(cal, current, cx))
            .children(blocks)
            .children(
                (grid.others > Pixels::ZERO)
                    .then(|| self.render_threads(cal, (grid.left(1), grid.others), inset(), cx)),
            )
            .children(current.map(|m| self.now_line(grid, current_day, m, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, w, cx| {
                    s.focus_at(At::Time, w, cx);
                    s.take_hold(What::New, e.position, w, cx)
                }),
            )
            .on_drag_move(cx.listener(|s, e: &DragMoveEvent<Carry>, _, cx| {
                let Carry::Task(id) = *e.drag(cx) else { return };
                let cal = s.calendar();
                let there = cal.scroll.bounds().contains(&e.event.position);
                let (day, m) = cal.near(e.event.position);
                let over = there.then(|| (id.into(), day, nearest(m).min(DAY - STEP)));
                if cal.over != over {
                    cal.over = over;
                    cx.notify();
                }
            }))
            .on_drop(cx.listener(|s, _: &Carry, _, cx| s.drop_on_hour(cx)));
        if let Some((id, day, m)) = cal.over.filter(|_| cx.has_active_drag()) {
            let long = cal.task(id).and_then(|t| t.minutes);
            let to = (u32::from(m) + long.unwrap_or(HOUR.into())).min(DAY.into());
            let slot = Slot::new(day, m, to as u16);
            layer = layer.child(stand(place(slot), self.drawn_slot(slot, false, cx)));
        }
        if let Some(hold) = held {
            let at = place(hold.slot);
            let task = hold.task().and_then(|id| cal.task(id));
            let el = match task {
                Some(t) => div()
                    .size_full()
                    .rounded(radius::row())
                    .shadow(look.shadow(Depth::Card))
                    .when(hold.out, |el| el.opacity(opacity::disabled()))
                    .child(self.hour_task(t, hold.slot, at.size, true, Lies::default(), cx))
                    .into_any_element(),
                None => self.drawn_slot(hold.slot, false, cx),
            };
            layer = layer.child(stand(at, el));
        }
        if let Some(slot) = cal.writing {
            let mut at = place(slot);
            let least = text::label().line + text::caption().line + space::s4() + space::s2();
            at.size.height = at.size.height.max(least);
            layer = layer.child(stand(at, self.drawn_slot(slot, true, cx)));
        }
        if cal.whole
            && !cal.beside
            && let Some(e) = self.places.planner.opened(At::Time)
        {
            layer = layer.child(self.opened_by_hour(cal, e, window, cx));
        }
        let holds = cal.hold.is_some();
        let owner = cx.weak_entity();
        // The hand is followed wherever it goes until it lets go.
        let follows = canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                if !holds {
                    return;
                }
                let moves = owner.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, w, cx| {
                    if phase == gpui::DispatchPhase::Capture {
                        let _ = moves.update(cx, |s, cx| {
                            if e.pressed_button == Some(MouseButton::Left) {
                                s.move_hold(e.position, w, cx)
                            } else {
                                s.let_go(w, cx)
                            }
                        });
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, w, cx| {
                    if phase == gpui::DispatchPhase::Capture {
                        let _ = owner.update(cx, |s, cx| s.let_go(w, cx));
                    }
                });
            },
        )
        .absolute()
        .size_0();
        let sheet = div()
            .id("hours")
            .role(gpui::Role::List)
            .aria_label("Hours")
            .flex()
            .flex_col()
            .flex_shrink(1.)
            .min_h(height() * 3.)
            .overflow_y_scroll()
            .track_scroll(&cal.scroll)
            .child(layer)
            .child(follows);
        if !cal.whole {
            return sheet.into_any_element();
        }
        // What goes on past an edge fades there, and is not cut.
        let ground = look.tone.well;
        let fade = |angle, high| {
            div()
                .absolute()
                .left_0()
                .w_full()
                .h(high)
                .bg(gpui::linear_gradient(
                    angle,
                    gpui::linear_color_stop(ground, 0.),
                    gpui::linear_color_stop(ground.opacity(0.), 1.),
                ))
        };
        let above = cal.scroll.offset().y < Pixels::ZERO;
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_shrink(1.)
            .min_h_0()
            .child(sheet)
            .when(above, |el| el.child(fade(180., space::s8()).top_0()))
            .child(fade(0., space::s24()).bottom_0())
            .into_any_element()
    }

    /// What has no room beside two others, to be picked from.
    fn more_at_hour(&self, tasks: &[&p::Planned], cx: &Context<Self>) -> AnyElement {
        let items = tasks.iter().map(|t| {
            let id = t.id;
            let when = t.time.clone().unwrap_or_default();
            MenuItem::new(SharedString::from(id.to_string()), t.title.clone())
                .end(when)
                .on_press(act(cx, move |s, w, cx| {
                    s.calendar().selected = Some(id);
                    s.unfold(id, false, w, cx);
                }))
        });
        let id = SharedString::from(format!("more-{}", tasks[0].id));
        let menu = Menu::new(id.clone(), size::menu_wide()).group(items.collect());
        let name = format!("{} more", tasks.len());
        Opens::new(
            id,
            move |open, press| {
                Button::new("more-here", name)
                    .size(ButtonSize::Small)
                    .on(open)
                    .on_press(move |w, cx| press(w, cx))
            },
            Body::Menu(menu),
        )
        .into_any_element()
    }

    /// The open task, beside its hours.
    fn opened_by_hour(
        &self,
        cal: &Calendar,
        e: &Editor,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let grid = cal.grid;
        let wide = size::menu_choices() * 1.8;
        let slot = cal.task(e.task.id).and_then(Slot::of);
        let slot = slot.filter(|s| cal.shows(s.day));
        let (left, from) = match slot {
            Some(slot) => {
                let day = slot.day.epoch_days() - cal.start().epoch_days();
                let after = grid.left(day + 1);
                let left = if after + wide <= grid.width() {
                    after
                } else if grid.days == 1 {
                    grid.width() - wide
                } else {
                    grid.left(day) - wide
                };
                (left, y(slot.from))
            }
            None => (grid.gutter, -cal.scroll.offset().y),
        };
        let seen = -cal.scroll.offset().y;
        let screen = cal.scroll.bounds().size.height;
        let high = self.places.planner.high.get().max(size::table_row() * 4.);
        let last = (seen + screen - high - space::s24()).max(seen);
        div()
            .id("opened-by-hour")
            .absolute()
            .occlude()
            .left(left)
            .top(from.clamp(seen, last))
            .w(wide)
            .px(space::s8())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(self.render_opened(e, true, window, cx))
            .into_any_element()
    }

    /// Something that has no hour: a line to press, or to carry to one.
    pub(super) fn hourless(&self, t: &p::Planned, chip: bool, cx: &Context<Self>) -> AnyElement {
        let look = cx.look();
        let id = t.id;
        let ticking = self.ticking(id, t.done);
        let cal = self.places.planner.calendar.as_ref();
        let chosen = cal.is_some_and(|c| c.selected == Some(id));
        let stand = if ticking { Stand::Done } else { Stand::Todo };
        let carried: SharedString = t.title.clone().into();
        let press = act(cx, move |s, w, cx| {
            s.focus_at(At::Time, w, cx);
            s.tick_task(id, false, cx);
        });
        let late = t.date.is_some_and(|d| d < self.today());
        div()
            .id(SharedString::from(format!("hourless-{id}")))
            .role(gpui::Role::ListItem)
            .aria_label(carried.clone())
            .flex()
            .flex_none()
            .items_center()
            .gap(if chip { space::s6() } else { space::s12() })
            .px(if chip { space::s6() } else { space::s8() })
            .h(if chip { size::control_s() } else { size::row() })
            .rounded(radius::row())
            .cursor_pointer()
            .when(chip, |el| el.bg(look.fill.quiet))
            .when(chosen, |el| el.bg(look.fill.quiet_on))
            .hover(|el| el.bg(look.fill.quiet_hover))
            .when(!chip, |el| {
                el.child(
                    StandButton::new(
                        SharedString::from(format!("hourless-done-{id}")),
                        format!("Done: {}", t.title),
                        stand,
                    )
                    .fresh(ticking)
                    .on_press(press),
                )
            })
            .child(
                div()
                    .flex_grow(1.)
                    .min_w_0()
                    .step(if chip { text::small() } else { text::label() })
                    .text_color(if ticking {
                        look.ink.tertiary
                    } else {
                        look.ink.primary
                    })
                    .map(|el| {
                        if chip {
                            el.one_line().child(t.title.clone())
                        } else {
                            el.child(Name::new(t.title.clone()))
                        }
                    }),
            )
            .when(late && !chip, |el| {
                el.child(zephium_ui::parts::Dot(zephium_ui::parts::Tone::Bad))
            })
            .on_click(cx.listener(move |s, _, w, cx| {
                cx.stop_propagation();
                s.calendar().selected = Some(id);
                s.unfold_at(At::Time, id, w, cx);
            }))
            .on_drag(
                Carry::Task(u128::from_be_bytes(id.bytes())),
                move |_, _, _, cx| {
                    cx.new(|_| draw::Drag {
                        title: carried.clone(),
                        stand,
                    })
                },
            )
            .into_any_element()
    }
}

enum Entry<'a> {
    Task(&'a p::Planned),
    Event(&'a p::Event),
}
