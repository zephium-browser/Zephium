use super::super::{
    act,
    words::{clock, say_whole_day},
};
use super::*;
use gpui::{div, prelude::*, AnyElement, Pixels, ScrollHandle, SharedString};
use gpui::{point, Animation, AnimationExt, DragMoveEvent};
use zephium_ui::{
    material::{edge_layer, Reach, Relief},
    parts::{
        place::{self, Compose, Empty},
        Check, Checked, Tooltip,
    },
    tokens::motion,
};
use zephium_ui::{
    parts::{Button, ButtonKind, ButtonSize, Typed as _},
    sign::Sign,
    tokens::{line, radius, size, space, text, ActiveLook as _},
};

pub(super) struct Calendar {
    day: Date,
    cursor: Option<(Date, u16)>,
    writing: Option<(Date, u16)>,
    pub(super) pulse: Option<gpui::Task<()>>,
    week: bool,
    pub(super) agenda: Option<p::Agenda>,
    selected: Option<ResourceId>,
    scroll: ScrollHandle,
    rail: ScrollHandle,
    across: ScrollHandle,
}

fn minute(time: &str) -> Option<u16> {
    let (h, m) = time.split_once(':')?;
    let (h, m) = (h.parse::<u16>().ok()?, m.parse::<u16>().ok()?);
    (h < 24 && m < 60).then(|| h * 60 + m)
}
fn column_width(available: Pixels, days: i32) -> Pixels {
    (available / days as f32).max(text::small().size * 7.)
}
fn height() -> Pixels {
    (text::small().line + text::label().line + space::s12()) * 2.
}
impl Calendar {
    fn start(&self) -> Date {
        let offset = (7 + self.day.weekday() - week_start()) % 7;
        if self.week {
            self.day.add_days(-i32::from(offset)).unwrap_or(self.day)
        } else {
            self.day
        }
    }
    fn days(&self) -> i32 {
        if self.week {
            7
        } else {
            1
        }
    }
    fn visible(&self, t: &p::Planned) -> bool {
        self.week || t.date.is_none_or(|d| d == self.day)
    }
}

#[derive(Clone)]
struct Move {
    id: ResourceId,
    revision: p::Revision,
    resize: Option<(Date, u16)>,
    title: String,
    grab: std::rc::Rc<std::cell::Cell<Pixels>>,
    timed: bool,
}
impl Render for Move {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .relative()
            .top(self.grab.get() + size::control_l())
            .bg(cx.look().tone.overlay)
            .rounded(radius::row())
            .p(space::s8())
            .max_w(size::menu_wide())
            .step(text::body())
            .one_line()
            .child(self.title.clone())
    }
}

impl Shell {
    pub(crate) fn refresh_calendar_cards(&self) {
        let mut board = self.board.borrow_mut();
        let mut cards = board
            .faces
            .values_mut()
            .filter(|f| matches!(f.kind, crate::shell::board::Kind::Calendar))
            .peekable();
        if cards.peek().is_none() {
            return;
        }
        let title: SharedString = say_whole_day(self.today()).into();
        let mut lines = String::from("# Calendar");
        for t in self.due_today().iter().filter(|t| !t.is_over()).take(6) {
            lines.push_str(&format!(
                "\n{}   {}",
                t.time.as_deref().unwrap_or("All day"),
                t.title
            ));
        }
        if !lines.contains('\n') {
            lines.push_str("\nNo tasks planned");
        }
        let lines: SharedString = lines.into();
        for card in cards {
            card.title = title.clone();
            card.body = Some((&lines).into());
        }
    }

    pub(in crate::shell::places) fn refresh_calendar(&mut self, cx: &mut Context<Self>) {
        if self.places.planner.calendar.is_some() {
            self.places.planner.key = None;
            cx.notify();
        }
    }

    pub fn open_calendar(&mut self, week: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.open_calendar_on(self.today(), week, w, cx)
    }
    pub fn open_calendar_on(
        &mut self,
        day: Date,
        week: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.places.open != Some(Panel::Tasks) {
            self.show_panel(Some(Panel::Tasks), cx);
        } else {
            self.fold_task(cx);
        }
        if self.places.planner.editing() {
            return;
        }
        if !self.places.planner.in_calendar() {
            self.switch_calendar_line(cx);
        }
        self.places.planner.pause();
        self.places.planner.runs = false;
        self.places.planner.calendar = Some(Calendar {
            cursor: None,
            writing: None,
            pulse: None,
            day,
            week,
            agenda: None,
            selected: None,
            scroll: ScrollHandle::new(),
            rail: ScrollHandle::new(),
            across: ScrollHandle::new(),
        });
        self.focus_place(w, cx);
        cx.notify();
    }

    fn switch_calendar_line(&mut self, cx: &Context<Self>) {
        std::mem::swap(&mut self.places.line, &mut self.places.planner.other_line);
        self.read_line(cx);
    }

    pub(in crate::shell::places) fn leave_calendar(&mut self, cx: &mut Context<Self>) -> bool {
        if self.places.planner.calendar.take().is_none() {
            return false;
        }
        self.places.planner.pause();
        self.switch_calendar_line(cx);
        cx.notify();
        true
    }

    fn start_calendar_clock(&mut self, cx: &mut Context<Self>) {
        let mut last = self.today();
        let pulse = cx.spawn(async move |weak, cx| loop {
            let seconds = jiff::Timestamp::now().as_second().rem_euclid(60);
            cx.background_executor()
                .timer(std::time::Duration::from_secs((60 - seconds) as u64))
                .await;
            if weak
                .update(cx, |s, cx| {
                    if let Some(cal) = &s.places.planner.calendar {
                        let today = s.today();
                        let day = today.epoch_days() - cal.start().epoch_days();
                        if today != last || (0..cal.days()).contains(&day) {
                            last = today;
                            cx.notify()
                        }
                    }
                })
                .is_err()
            {
                break;
            }
        });
        if let Some(cal) = &mut self.places.planner.calendar {
            cal.pulse = Some(pulse);
        }
    }

    fn load_calendar(&mut self, cx: &mut Context<Self>) {
        let (scope, rev) = self.store.scope();
        let plan = &mut self.places.planner;
        let Some(cal) = &mut plan.calendar else {
            return;
        };
        let start = cal.start();
        let key = (scope, rev, start);
        if plan.key == Some(key) {
            return;
        }
        if plan
            .key
            .is_some_and(|(old, _, d)| old != scope || d != start)
        {
            cal.agenda = None;
            cal.selected = None;
        }
        plan.key = Some(key);
        plan.loading = Some(cx.spawn(async move |weak, cx| {
            let result = super::super::load(&weak, cx, scope, |link| {
                link.read(p::Query::Calendar(start))
            })
            .await;
            let _ = weak.update(cx, |s, cx| {
                s.places.planner.loading = None;
                if s.store.scope() != (scope, rev) || s.places.planner.key != Some(key) {
                    s.places.planner.key = None;
                    return cx.notify();
                }
                if let Ok(p::View::Calendar(agenda)) = result {
                    s.present_calendar(agenda, cx);
                } else if let Some(cal) = &mut s.places.planner.calendar {
                    cal.agenda = None;
                    cx.notify();
                }
            });
        }));
    }

    pub fn present_calendar(&mut self, agenda: p::Agenda, cx: &mut Context<Self>) {
        let self_today = self.today();
        let (scope, rev) = self.store.scope();
        let plan = &mut self.places.planner;
        let Some(cal) = &mut plan.calendar else {
            return;
        };
        plan.key = Some((scope, rev, cal.start()));
        plan.loading = None;
        if cal.agenda.is_none() {
            let first = if cal.day == self_today {
                now().saturating_sub(60)
            } else {
                agenda
                    .tasks
                    .iter()
                    .filter(|t| cal.visible(t))
                    .filter_map(|t| minute(t.time.as_deref()?))
                    .chain(
                        agenda
                            .events
                            .iter()
                            .filter(|e| cal.week || e.date == cal.day)
                            .map(|e| e.minute),
                    )
                    .min()
                    .unwrap_or(540)
                    .saturating_sub(60)
            };
            cal.scroll
                .set_offset(point(Pixels::ZERO, -y(first.min(1200))));
        }
        cal.agenda = Some(agenda);
        cx.notify();
    }

    fn calendar_page(&mut self, delta: i32, week: Option<bool>, cx: &mut Context<Self>) {
        let today = self.today();
        if let Some(c) = &mut self.places.planner.calendar {
            c.cursor = None;
            if let Some(week) = week {
                c.week = week;
            } else if delta == 0 {
                c.day = today;
                c.scroll
                    .set_offset(point(Pixels::ZERO, -y(now().saturating_sub(60))));
            } else if let Some(day) = c.day.add_days(delta * c.days()) {
                c.day = day;
            }
            cx.notify();
        }
    }

    fn drop_hour(&mut self, m: &Move, date: Date, end: u16, cx: &mut Context<Self>) {
        let Some(a) = self
            .places
            .planner
            .calendar
            .as_ref()
            .and_then(|c| c.agenda.as_ref())
        else {
            return;
        };
        if a.revision != m.revision || !a.tasks.iter().any(|t| t.id == m.id) {
            return;
        }
        let change = if let Some((day, start)) = m.resize {
            if day != date || end <= start {
                return;
            }
            Change::Duration(u32::from(end - start))
        } else {
            Change::Schedule(Some(date), Some(clock(end.min(1425))))
        };
        self.commit_plan(Edit::Change(vec![m.id], change), cx);
    }

    fn pin_calendar(&mut self, cx: &mut Context<Self>) {
        if self.place != crate::shell::Place::Canvas {
            return;
        }
        let at = self.free_spot();
        let width = f32::from(size::peek()) as u16;
        let height = f32::from(size::table_row() * 5.) as u16;
        self.commit_plan(
            Edit::Calendar(p::Bounds {
                x: at.x.round() as i32,
                y: at.y.round() as i32,
                width,
                height,
            }),
            cx,
        );
    }

    fn cycle_slot(&mut self, back: bool, cx: &mut Context<Self>) {
        let Some(cal) = &mut self.places.planner.calendar else {
            return;
        };
        let Some(a) = &cal.agenda else { return };
        let tasks: Vec<_> = a.tasks.iter().filter(|t| cal.visible(t)).collect();
        if tasks.is_empty() {
            return;
        }
        let index = tasks.iter().position(|t| Some(t.id) == cal.selected);
        let n = tasks.len();
        let next = if back {
            (index.unwrap_or(0) + n - 1) % n
        } else {
            index.map_or(0, |i| (i + 1) % n)
        };
        let task = tasks[next];
        cal.selected = Some(task.id);
        if let Some(m) = task.time.as_deref().and_then(minute) {
            cal.reveal(m);
            if cal.week
                && let Some(date) = task.date
            {
                let day = date.epoch_days() - cal.start().epoch_days();
                let width = cal.across.bounds().size.width;
                let gutter = text::small().size * 4.;
                let column = column_width(width - gutter, 7);
                let left = column * day as f32;
                let x = cal
                    .across
                    .offset()
                    .x
                    .max(-left)
                    .min(width - left - gutter - column);
                cal.across
                    .set_offset(gpui::point(x.min(Pixels::ZERO), Pixels::ZERO));
            }
        } else {
            cal.rail
                .scroll_to_item(1 + tasks[..next].iter().filter(|t| t.time.is_none()).count());
        }
        cx.notify();
    }
    fn calendar_key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        if k.modifiers.platform || k.modifiers.control || k.modifiers.alt {
            return;
        }
        let Some(cal) = &mut self.places.planner.calendar else {
            return;
        };
        if cal.writing.is_some() {
            return;
        }
        let Some(a) = &cal.agenda else { return };
        let tasks: Vec<_> = a.tasks.iter().filter(|t| cal.visible(t)).collect();
        let index = tasks.iter().position(|t| Some(t.id) == cal.selected);
        let key = k.key.as_str();
        let delta = if matches!(key, "up" | "left" | "pageup") {
            -1
        } else {
            1
        };
        match key {
            "space" if index.is_some() => {
                let id = tasks[index.unwrap_or_default()].id;
                self.commit_plan(Edit::Change(vec![id], Change::Complete), cx);
            }
            "n" => {
                let day = cal.day;
                let start = cal.cursor.unwrap_or((day, 540));
                self.start_slot(start.0, start.1.min(1425), w, cx);
            }
            "d" | "w" => self.calendar_page(0, Some(key == "w"), cx),
            "pageup" | "pagedown" => self.calendar_page(delta, None, cx),
            "p" => self.pin_calendar(cx),
            "t" => self.calendar_page(0, None, cx),
            "enter" | "up" | "down" | "left" | "right" if index.is_some() => {
                let t = tasks[index.unwrap_or_default()];
                let id = t.id;
                let date = t.date.unwrap_or(cal.day);
                let start = t.time.as_deref().and_then(minute);
                let change = match key {
                    "enter" => return self.open_pin(id, w, cx),
                    "left" | "right" => {
                        let Some(day) = date.add_days(delta) else {
                            return;
                        };
                        cal.day = day;
                        Change::Schedule(Some(day), t.time.clone())
                    }
                    _ if k.modifiers.shift => Change::Duration(
                        (t.minutes.unwrap_or(60) as i32 + delta * 15).clamp(15, 1440) as u32,
                    ),
                    _ => {
                        let m = start
                            .map_or(540, |v| (i32::from(v) + delta * 60).clamp(0, 1439) as u16);
                        cal.reveal(m);
                        Change::Schedule(Some(date), Some(clock(m)))
                    }
                };
                self.commit_plan(Edit::Change(vec![id], change), cx);
            }
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
    }

    pub(in crate::shell) fn calendar_agenda(&self) -> Option<&p::Agenda> {
        self.places.planner.calendar.as_ref()?.agenda.as_ref()
    }

    pub(in crate::shell::places) fn cancel_slot(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self
            .places
            .planner
            .calendar
            .as_mut()
            .and_then(|c| c.writing.take())
            .is_none()
        {
            return false;
        }
        self.focus_place(w, cx);
        cx.notify();
        true
    }

    fn save_slot(&mut self, _: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some((date, m)) = self
            .places
            .planner
            .calendar
            .as_ref()
            .and_then(|c| c.writing)
        else {
            return;
        };
        let Some(mut written) = self.places.written.clone() else {
            return;
        };
        if written.title.is_empty() {
            return;
        }
        written.due = Some(date);
        written.time = Some(clock(m));
        written.later = false;
        let task = self.places.planner.capture(written, self.today());
        self.clear_line(w, cx);
        self.cancel_slot(w, cx);
        self.commit_plan(Edit::Add(vec![task], None), cx);
    }

    fn start_slot(&mut self, date: Date, m: u16, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(cal) = &mut self.places.planner.calendar {
            cal.writing = Some((date, m));
            cal.cursor = None;
            self.line("Task name", Self::save_slot, w, cx);
            self.focus_line(w, cx);
            cx.notify();
        }
    }

    fn calendar_task(
        &self,
        t: &p::Planned,
        rev: p::Revision,
        selected: bool,
        h: Pixels,
        width: Pixels,
        cx: &Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let id = t.id;
        let drag = Move {
            id,
            revision: rev,
            resize: None,
            title: t.title.clone(),
            grab: Default::default(),
            timed: t.time.is_some(),
        };
        let preview =
            |m: &Move, offset: gpui::Point<Pixels>, _: &mut Window, cx: &mut gpui::App| {
                if m.timed && m.resize.is_none() {
                    m.grab.set(offset.y);
                }
                cx.new(|_| m.clone())
            };
        let start = t.time.as_deref().and_then(minute);
        let done = act(cx, move |s, w, cx| {
            s.focus_place(w, cx);
            s.commit_plan(Edit::Change(vec![id], Change::Complete), cx)
        });
        let check = Check::new("done", format!("Complete {}", t.title), Checked::No)
            .bare()
            .in_list()
            .on_change(move |_, w, cx| {
                cx.stop_propagation();
                done(w, cx)
            });
        let compact = width < text::small().size * 9.;
        let split = width < text::small().size * 6.;
        let stack = split && h >= size::control_s() + text::small().line;

        let range = start.map(|m| {
            let end = (m + t.minutes.unwrap_or(60).min(1440) as u16).min(1440);
            format!("{} – {}", clock(m), clock(end))
        });
        let hint = range
            .as_ref()
            .map_or_else(|| t.title.clone(), |range| format!("{} · {range}", t.title));
        let mut content = div()
            .min_w_0()
            .when(stack, |el| el.w_full().text_center())
            .when(!stack, |el| el.flex_1())
            .child(
                div()
                    .step(if compact {
                        text::small()
                    } else {
                        text::label()
                    })
                    .one_line()
                    .text_color(look.ink.primary)
                    .child(t.title.clone()),
            );
        if !split
            && h >= text::label().line + text::small().line + space::s8()
            && let (Some(m), Some(range)) = (start, range)
        {
            content = content.child(
                div()
                    .step(text::small())
                    .one_line()
                    .text_color(look.ink.secondary)
                    .child(if width < text::small().size * 11. {
                        clock(m)
                    } else {
                        range
                    }),
            );
        }
        let group: SharedString = format!("slot-{id}").into();
        let r = radius::row();
        let mut row = div()
            .id(group.clone())
            .group(group.clone())
            .relative()
            .flex()
            .gap(space::s4())
            .items_center()
            .size_full()
            .rounded(r)
            .cursor_pointer()
            .px(space::s6())
            .tooltip(move |_, cx| Tooltip::new(hint.clone()).view(cx))
            .overflow_hidden()
            .when(stack, |el| el.flex_col().justify_center())
            .when(!split || stack, |el| el.child(check))
            .child(content)
            .on_click(cx.listener(move |s, e: &gpui::ClickEvent, w, cx| {
                cx.stop_propagation();
                if e.click_count() == 2 {
                    return s.open_pin(id, w, cx);
                }
                if let Some(c) = &mut s.places.planner.calendar {
                    c.selected = Some(id);
                    c.cursor = None
                }
                s.focus_place(w, cx);
                cx.notify()
            }))
            .on_drag(drag.clone(), preview)
            .when(selected, |el| {
                el.border(line::edge()).border_color(look.focus)
            })
            .hover(move |e| e.bg(look.fill.quiet_hover));
        if let (Some(date), Some(m)) = (t.date, start) {
            row = row
                .bg(look.tone.raised)
                .shadow(look.lifted(0.))
                .child(edge_layer(r, look.edge(Relief::Raised, Reach::Panel)))
                .child(
                    div()
                        .id("resize")
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .h(space::s8())
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_ns_resize()
                        .opacity(0.)
                        .group_hover(group, |e| e.opacity(1.))
                        .child(
                            div()
                                .rounded_full()
                                .w(space::s24())
                                .h(space::s2())
                                .bg(look.ink.secondary),
                        )
                        .on_drag(
                            Move {
                                resize: Some((date, m)),
                                ..drag
                            },
                            preview,
                        ),
                );
        }
        row.into_any_element()
    }

    pub(super) fn render_calendar(
        &mut self,
        room: Pixels,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self
            .places
            .planner
            .calendar
            .as_ref()
            .is_some_and(|c| c.pulse.is_none())
        {
            self.start_calendar_clock(cx);
        }
        self.load_calendar(cx);
        let focus = self
            .places
            .focus
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        let Some(cal) = &self.places.planner.calendar else {
            return div().into_any_element();
        };
        let look = cx.look();
        let first = cal.start();
        let week = cal.week;
        let pad = place::inset(room);
        let icon = |id, sign, name| Button::icon(id, sign, name).kind(ButtonKind::Bare);
        let change = act(cx, move |s, _, cx| s.calendar_page(0, Some(!week), cx));
        let picker = place::period("calendar-mode", week, change);
        let mut bar = place::toolbar()
            .flex_wrap()
            .child(self.task_views(cx))
            .child(
                place::title()
                    .flex_1()
                    .one_line()
                    .text_color(look.ink.primary)
                    .child(if week {
                        format!("Week of {}", say_whole_day(first))
                    } else {
                        say_whole_day(first)
                    }),
            )
            .child(picker)
            .child(
                icon("earlier", Sign::Back, "Earlier")
                    .help_keys("Page Up")
                    .on_press(act(cx, |s, _, cx| s.calendar_page(-1, None, cx))),
            )
            .child(
                Button::new("today", "Today")
                    .help_keys("T")
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
                    .on_press(act(cx, |s, _, cx| s.calendar_page(0, None, cx))),
            )
            .child(
                icon("later", Sign::Forward, "Later")
                    .help_keys("Page Down")
                    .on_press(act(cx, |s, _, cx| s.calendar_page(1, None, cx))),
            );
        if self.place == crate::shell::Place::Canvas {
            let pin = if place::narrow(room) {
                icon("pin-calendar", Sign::Pin, "Pin to canvas")
            } else {
                Button::new("pin-calendar", "Pin to canvas")
                    .sign(Sign::Pin)
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
            };
            bar = bar.child(
                pin.help_keys("P")
                    .on_press(act(cx, |s, _, cx| s.pin_calendar(cx))),
            );
        }
        let mut root = div()
            .id("calendar-place")
            .key_context(if cal.writing.is_none() {
                "Place Calendar"
            } else {
                "Place"
            })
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
            .track_focus(&focus)
            .on_key_down(cx.listener(Self::calendar_key))
            .on_action(cx.listener(|s, _: &crate::shell::actions::Undo, _, cx| s.undo_task(cx)))
            .flex()
            .flex_col()
            .size_full()
            .px(pad)
            .pb(space::s16())
            .gap(space::s16())
            .child(bar);
        let Some(a) = self.calendar_agenda() else {
            if self.places.planner.loading.is_some() {
                return root
                    .child(Empty::new("Loading calendar…", ""))
                    .into_any_element();
            }
            return root
                .child(Empty::new("Couldn’t load calendar", "").action(
                    Button::new("retry", "Try again").on_press(act(cx, |s, _, cx| {
                        s.places.planner.key = None;
                        cx.notify()
                    })),
                ))
                .into_any_element();
        };
        if let Some((day, m)) = cal.writing
            && let Some((line, _)) = &self.places.line
        {
            root = root.child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::s12())
                    .child(format!("{} · {}", say_whole_day(day), clock(m)))
                    .child(div().flex_1().child(Compose::new(line, "Task name"))),
            );
        }
        if a.more {
            root = root.child("Showing the first 256 entries of each kind")
        }
        let unplanned: Vec<_> = a
            .tasks
            .iter()
            .filter(|t| cal.visible(t) && t.time.is_none())
            .collect();
        let aside = !week && room > size::menu_choices() * 3. && !unplanned.is_empty();
        let mut width = room - pad * 2.;
        let mut body = div().relative().flex().flex_1().min_h_0().gap(space::s16());
        if !unplanned.is_empty() {
            let mut rail = div()
                .id("unplanned")
                .track_scroll(&cal.rail)
                .flex()
                .flex_none()
                .gap(space::s4())
                .when(aside, |e| {
                    e.flex_col().overflow_y_scroll().w(size::menu_choices())
                })
                .when(!aside, |e| e.overflow_x_scroll().items_center())
                .child(
                    div()
                        .px(space::s6())
                        .flex_none()
                        .step(text::small())
                        .text_color(look.ink.secondary)
                        .child("Unplanned"),
                );
            for task in unplanned {
                let h = size::control_l();
                rail = rail.child(div().flex_none().h(h).w(size::menu_choices()).child(
                    self.calendar_task(
                        task,
                        a.revision,
                        cal.selected == Some(task.id),
                        h,
                        size::menu_choices(),
                        cx,
                    ),
                ))
            }
            if aside {
                width -= size::menu_choices() + space::s16();
                body = body.child(rail)
            } else {
                root = root.child(rail)
            }
        }
        let days = cal.days();
        let gutter = text::small().size * 4.;
        let col = column_width(width - gutter, days);
        let mut grid = div()
            .flex()
            .flex_col()
            .w(gutter + col * days as f32)
            .h_full()
            .flex_none();
        let dates: Vec<_> = (0..days).filter_map(|i| first.add_days(i)).collect();
        if week {
            let mut header = div().flex().flex_none().pl(gutter);
            for &date in &dates {
                let name =
                    ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"][date.weekday() as usize];
                header = header.child(
                    div().w(col).child(
                        Button::new(
                            ("choose-day", date.day() as usize),
                            SharedString::from(format!("{name} {}", date.day())),
                        )
                        .kind(ButtonKind::Bare)
                        .on(date == self.today())
                        .on_press(act(cx, move |s, _, cx| {
                            if let Some(c) = &mut s.places.planner.calendar {
                                c.day = date;
                                c.week = false;
                            }
                            cx.notify()
                        })),
                    ),
                );
            }
            grid = grid.child(header)
        }
        let hours = self.timeline(cal, a, &dates, col, gutter, cx);
        let sheet = div()
            .id("week-scroll")
            .track_scroll(&cal.across)
            .relative()
            .flex()
            .flex_1()
            .min_h_0()
            .overflow_x_scroll()
            .child(grid.child(hours));
        body = body.child(sheet);
        if self.reduce() {
            root.child(body).into_any_element()
        } else {
            root.child(body.with_animation(
                ("calendar-change", usize::from(week)),
                Animation::new(motion::open()),
                move |el, t| el.left(space::s24() * (1. - t).powi(3) * if week { 1. } else { -1. }),
            ))
            .into_any_element()
        }
    }
    fn timeline(
        &self,
        cal: &Calendar,
        a: &p::Agenda,
        dates: &[Date],
        col: Pixels,
        gutter: Pixels,
        cx: &Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let today = self.today();
        let current = now();
        let inset = text::small().line;
        let width = gutter + col * dates.len() as f32;
        let start = cal.start();
        let at = move |p: gpui::Point<Pixels>, cal: &Calendar| {
            let bounds = cal.scroll.bounds();
            let x = p.x - bounds.left() - gutter;
            let m = p.y - bounds.top() - cal.scroll.offset().y - inset;
            if !bounds.contains(&p)
                || x < Pixels::ZERO
                || x >= width - gutter
                || m < Pixels::ZERO
                || m > y(1440)
            {
                return None;
            }
            Some((start.add_days((x / col) as i32)?, snap(m)))
        };
        let mut sheet = div()
            .relative()
            .flex_none()
            .w(width)
            .h(y(1440) + inset * 2.);
        let has_now = dates.contains(&today);
        for h in 0..24 {
            let top = inset + y(h * 60);
            let line_at = |pos: Pixels| {
                div()
                    .absolute()
                    .left(gutter)
                    .right_0()
                    .top(pos)
                    .h(line::edge())
            };
            sheet = sheet
                .child(line_at(top).bg(look.guide))
                .child(line_at(top + height() * 0.5).bg(look.guide.opacity(0.35)));
            if !has_now || (y(current) - y(h * 60)).abs() > inset {
                sheet = sheet.child(
                    div()
                        .absolute()
                        .top(top - inset * 0.5)
                        .step(text::small())
                        .text_color(look.ink.tertiary)
                        .child(clock(h * 60)),
                );
            }
        }
        let findings = self.calendar_findings(start, cal.days());
        let mut blocks = Vec::new();
        for (i, &date) in dates.iter().enumerate() {
            let x = gutter + col * i as f32;
            let mut items: Vec<_> = a
                .tasks
                .iter()
                .filter(|t| t.date == Some(date))
                .filter_map(|t| {
                    Some((
                        minute(t.time.as_deref()?)?,
                        t.minutes.unwrap_or(60),
                        Entry::Task(t),
                    ))
                })
                .chain(
                    a.events
                        .iter()
                        .chain(&findings)
                        .filter(|e| e.date == date)
                        .map(|e| (e.minute, e.minutes.unwrap_or_default(), Entry::Event(e))),
                )
                .collect();
            items.sort_by_key(|r| r.0);
            let spans: Vec<_> = items
                .iter()
                .map(|(m, len, _)| {
                    let top = y(*m);
                    let high = y((*len).min(1440 - u32::from(*m)) as u16).max(size::control_s());
                    (top, top + high)
                })
                .collect();
            for (((m, _, entry), (top, end)), (lane, count)) in
                items.into_iter().zip(&spans).zip(lanes(&spans))
            {
                let h = *end - *top;
                let w = col / count as f32;
                let body = match entry {
                    Entry::Task(t) => {
                        self.calendar_task(t, a.revision, cal.selected == Some(t.id), h, w, cx)
                    }
                    Entry::Event(e) => {
                        let focus = e.minutes.is_some();
                        let name = if focus && w >= text::small().size * 11. {
                            format!("{} · {} min", e.title, e.minutes.unwrap_or_default())
                        } else {
                            e.title.clone()
                        };
                        let hint = format!("{}  {name}", clock(m));
                        let words = if w < text::small().size * 10. {
                            name
                        } else {
                            hint.clone()
                        };
                        div()
                            .id(("event", blocks.len()))
                            .tooltip(move |_, cx| Tooltip::new(hint.clone()).view(cx))
                            .size_full()
                            .flex()
                            .gap(space::s4())
                            .items_center()
                            .px(space::s6())
                            .when(focus, |el| el.rounded(radius::row()).bg(look.fill.quiet_on))
                            .when(!focus, |el| {
                                el.child(
                                    div()
                                        .flex_none()
                                        .size(space::s6())
                                        .rounded_full()
                                        .bg(look.ink.secondary),
                                )
                            })
                            .child(
                                div()
                                    .step(text::small())
                                    .one_line()
                                    .text_color(look.ink.secondary)
                                    .child(words),
                            )
                            .into_any_element()
                    }
                };
                blocks.push(
                    div()
                        .absolute()
                        .top(inset + *top)
                        .left(x + lane as f32 * w + space::s2())
                        .w((w - space::s4()).max(line::edge()))
                        .h(h)
                        .child(body),
                );
            }
            if date == today {
                let pos = inset + y(current);
                sheet = sheet
                    .child(
                        div()
                            .absolute()
                            .top(pos - inset * 0.5)
                            .step(text::label())
                            .text_color(look.focus)
                            .child(clock(current)),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(x)
                            .top(pos)
                            .w(col)
                            .h(line::edge())
                            .bg(look.focus),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(x)
                            .top(pos - space::s2())
                            .size(space::s4())
                            .rounded_full()
                            .bg(look.focus),
                    );
            }
        }
        let mut layer = div()
            .id("slots")
            .relative()
            .flex_none()
            .w(width)
            .h(y(1440) + inset * 2.)
            .child(sheet)
            .on_mouse_move(cx.listener(move |s, e: &gpui::MouseMoveEvent, _, cx| {
                if let Some(c) = &mut s.places.planner.calendar {
                    if cx.has_active_drag() {
                        return;
                    }
                    let pos = at(e.position, c).map(|(day, m)| (day, m.min(1425)));
                    if c.cursor != pos {
                        c.cursor = pos;
                        cx.notify()
                    }
                }
            }))
            .on_hover(cx.listener(|s, over: &bool, _, cx| {
                if !over
                    && let Some(c) = &mut s.places.planner.calendar
                    && c.cursor.take().is_some()
                {
                    cx.notify()
                }
            }))
            .on_drag_move(cx.listener(move |s, e: &DragMoveEvent<Move>, _, cx| {
                if let Some(c) = &mut s.places.planner.calendar {
                    let pos = at(
                        e.event.position - gpui::point(Pixels::ZERO, e.drag(cx).grab.get()),
                        c,
                    )
                    .and_then(|(day, m)| match e.drag(cx).resize {
                        Some((date, start)) => (date == day && m > start).then_some((day, m)),
                        None => Some((day, m.min(1425))),
                    });
                    if c.cursor != pos {
                        c.cursor = pos;
                        cx.notify()
                    }
                }
            }))
            .on_drop(cx.listener(move |s, m: &Move, w, cx| {
                if let Some(c) = &mut s.places.planner.calendar
                    && let Some((date, min)) = at(
                        w.mouse_position() - gpui::point(Pixels::ZERO, m.grab.get()),
                        c,
                    )
                {
                    c.cursor = None;
                    s.drop_hour(m, date, min, cx)
                }
            }))
            .on_click(cx.listener(move |s, _, w, cx| {
                if let Some(c) = &s.places.planner.calendar
                    && let Some((date, min)) = at(w.mouse_position(), c)
                {
                    s.start_slot(date, min.min(1425), w, cx)
                }
            }));
        if cx.has_active_drag() {
            layer = layer.children(std::mem::take(&mut blocks));
        }
        if let Some((date, m)) = cal.cursor
            && let Some(i) = dates.iter().position(|d| *d == date)
        {
            layer = layer.child(
                div()
                    .absolute()
                    .left(gutter + col * i as f32)
                    .top(inset + y(m))
                    .w(col)
                    .h(height() * 0.25)
                    .rounded(radius::row())
                    .bg(look.fill.quiet_on)
                    .px(space::s6())
                    .step(text::small())
                    .text_color(look.ink.primary)
                    .child(clock(m)),
            );
        }
        div()
            .id("hours")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&cal.scroll)
            .child(layer.children(blocks))
            .into_any_element()
    }
}

enum Entry<'a> {
    Task(&'a p::Planned),
    Event(&'a p::Event),
}
fn now() -> u16 {
    let t = jiff::Zoned::now();
    t.hour() as u16 * 60 + t.minute() as u16
}
fn y(m: u16) -> Pixels {
    height() * (f32::from(m) / 60.)
}
fn snap(pos: Pixels) -> u16 {
    ((pos / height() * 4.).round() as u16).min(96) * 15
}

impl Calendar {
    fn reveal(&self, m: u16) {
        let top = -self.scroll.offset().y;
        let screen = self.scroll.bounds().size.height;
        if y(m) < top || y(m) + height() > top + screen {
            self.scroll
                .set_offset(point(Pixels::ZERO, -y(m.saturating_sub(60))));
        }
    }
}

// Colour the interval graph in start order. All members of a connected
// group share the same lane width, including chains of partial overlaps.
fn lanes(spans: &[(Pixels, Pixels)]) -> Vec<(usize, usize)> {
    let mut result = Vec::with_capacity(spans.len());
    let mut ends = Vec::new();
    let mut first = 0;
    for &(start, end) in spans {
        if ends.iter().all(|&e| e <= start) {
            for (_, n) in &mut result[first..] {
                *n = ends.len()
            }
            first = result.len();
            ends.clear()
        }
        let lane = ends.iter().position(|&e| e <= start).unwrap_or(ends.len());
        if lane == ends.len() {
            ends.push(end)
        } else {
            ends[lane] = end
        }
        result.push((lane, 0));
    }
    for (_, n) in &mut result[first..] {
        *n = ends.len()
    }
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn touching_edges_reuse_a_lane_but_overlapping_chains_keep_their_width() {
        let intervals = [(505, 530), (510, 570), (530, 555), (570, 600)].map(|(a, b)| (y(a), y(b)));
        assert_eq!(lanes(&intervals), [(0, 2), (1, 2), (0, 2), (0, 1)]);
        assert_eq!(snap(y(517)), 510);
        assert_eq!(snap(y(518)), 525);
    }
}
