use super::super::{act, words::say_whole_day};
use super::*;
use gpui::{div, prelude::*, AnyElement, Pixels, ScrollHandle, SharedString};
use zephium_ui::{
    parts::{Button, ButtonKind, ButtonSize, Typed as _},
    sign::Sign,
    tokens::{line, radius, size, space, text, ActiveLook as _},
};

pub(super) struct Calendar {
    day: Date,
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
fn clock(m: u16) -> String {
    format!("{:02}:{:02}", m / 60, m % 60)
}
fn height() -> Pixels {
    text::small().line + text::label().line + space::s24()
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
}
impl Render for Move {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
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
        self.show_panel(Some(Panel::Tasks), cx);
        if self.places.planner.editing() {
            return;
        }
        self.places.planner.calendar = Some(Calendar {
            day: self.today(),
            week,
            agenda: None,
            selected: None,
            scroll: ScrollHandle::new(),
            rail: ScrollHandle::new(),
            across: ScrollHandle::new(),
        });
        self.focus_place(w, cx);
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
        let recv = self.store.link.read(p::Query::Calendar(start));
        plan.loading = Some(cx.spawn(async move |weak, cx| {
            let result = recv.await;
            let _ = weak.update(cx, |s, cx| {
                if s.store.scope().0 != scope || s.places.planner.key != Some(key) {
                    return;
                }
                s.places.planner.loading = None;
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
        let (scope, rev) = self.store.scope();
        let plan = &mut self.places.planner;
        let Some(cal) = &mut plan.calendar else {
            return;
        };
        plan.key = Some((scope, rev, cal.start()));
        plan.loading = None;
        if cal.agenda.is_none() {
            let first = agenda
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
                .unwrap_or(540);
            cal.scroll
                .scroll_to_top_of_item(usize::from((first / 60).saturating_sub(1).min(8)));
        }
        cal.agenda = Some(agenda);
        cx.notify();
    }

    fn calendar_page(&mut self, delta: i32, week: Option<bool>, cx: &mut Context<Self>) {
        let today = self.today();
        if let Some(c) = &mut self.places.planner.calendar {
            if let Some(week) = week {
                c.week = week;
            } else if delta == 0 {
                c.day = today;
            } else if let Some(day) = c.day.add_days(delta * c.days()) {
                c.day = day;
            }
            cx.notify();
        }
    }

    fn drop_hour(&mut self, m: &Move, date: Date, h: u16, cx: &mut Context<Self>) {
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
            if day != date || (h + 1) * 60 <= start {
                return;
            }
            Change::Duration(u32::from((h + 1) * 60 - start))
        } else {
            Change::Schedule(Some(date), Some(clock(h * 60)))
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

    fn calendar_key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        if k.modifiers.platform || k.modifiers.control || k.modifiers.alt {
            return;
        }
        let Some(cal) = &mut self.places.planner.calendar else {
            return;
        };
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
            "d" | "w" => self.calendar_page(0, Some(key == "w"), cx),
            "pageup" | "pagedown" => self.calendar_page(delta, None, cx),
            "p" => self.pin_calendar(cx),
            "t" => self.calendar_page(0, None, cx),
            "tab" if !tasks.is_empty() => {
                let n = tasks.len();
                let next = if k.modifiers.shift {
                    (index.unwrap_or(0) + n - 1) % n
                } else {
                    index.map_or(0, |i| (i + 1) % n)
                };
                let task = tasks[next];
                cal.selected = Some(task.id);
                if let Some(m) = task.time.as_deref().and_then(minute) {
                    cal.scroll.scroll_to_item(usize::from(m / 60));
                    if cal.week
                        && let Some(date) = task.date
                    {
                        let day = date.epoch_days() - cal.start().epoch_days();
                        let width = cal.across.bounds().size.width;
                        let gutter = text::small().size * 4.;
                        let column = ((width - gutter) / 7.).max(text::small().size * 10.);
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
                        .scroll_to_item(tasks[..next].iter().filter(|t| t.time.is_none()).count());
                }
                cx.notify();
            }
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
                        cal.scroll.scroll_to_item(usize::from(m / 60));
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

    fn calendar_task(
        &self,
        t: &p::Planned,
        rev: p::Revision,
        selected: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let id = t.id;
        let drag = Move {
            id,
            revision: rev,
            resize: None,
            title: t.title.clone(),
        };
        let preview = |m: &Move, _: gpui::Point<Pixels>, _: &mut Window, cx: &mut gpui::App| {
            cx.new(|_| m.clone())
        };
        let start = t.time.as_deref().and_then(minute);
        let label = match (t.date, start) {
            (Some(_), Some(m)) => format!("{} · {} min", clock(m), t.minutes.unwrap_or(60)),
            (Some(d), _) => words::say_day(d, self.today()),
            _ => "Anytime".into(),
        };
        let mut row = div()
            .id(SharedString::from(format!("slot-{id}")))
            .flex()
            .flex_col()
            .rounded(radius::row())
            .cursor_pointer()
            .bg(if selected {
                look.fill.quiet_on
            } else {
                look.fill.quiet
            })
            .hover(move |e| e.bg(look.fill.quiet_hover))
            .border_l_2()
            .border_color(if selected {
                look.focus
            } else {
                look.ink.tertiary
            })
            .on_click(cx.listener(move |s, _, w, cx| {
                if let Some(c) = &mut s.places.planner.calendar {
                    c.selected = Some(id);
                }
                s.focus_place(w, cx);
                cx.notify();
            }))
            .on_drag(drag.clone(), preview)
            .child(
                div()
                    .pt(space::s4())
                    .px(space::s6())
                    .step(text::label())
                    .one_line()
                    .text_color(look.ink.primary)
                    .child(t.title.clone()),
            )
            .child(
                div()
                    .px(space::s6())
                    .step(text::small())
                    .one_line()
                    .text_color(look.ink.secondary)
                    .child(label),
            );
        if let (Some(date), Some(m)) = (t.date, start) {
            row = row.child(
                div()
                    .id(SharedString::from(format!("length-{id}")))
                    .h(space::s8())
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_ns_resize()
                    .child(
                        div()
                            .rounded_full()
                            .w(space::s24())
                            .h(space::s2())
                            .bg(look.ink.tertiary),
                    )
                    .on_drag(
                        Move {
                            resize: Some((date, m)),
                            ..drag
                        },
                        preview,
                    ),
            );
        } else {
            row = row.pb(space::s8()).w(size::menu_choices()).flex_none();
        }
        row.into_any_element()
    }

    pub(super) fn render_calendar(&mut self, room: Pixels, cx: &mut Context<Self>) -> AnyElement {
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
        let today = self.today();
        let first = cal.start();
        let button = |id: &'static str, name: &'static str| {
            Button::new(id, name)
                .size(ButtonSize::Small)
                .kind(ButtonKind::Bare)
        };
        let icon = |id, sign, name| Button::icon(id, sign, name).kind(ButtonKind::Bare);
        let mut bar = div()
            .relative()
            .flex_none()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(space::s4())
            .child(
                icon("calendar-list", Sign::Back, "Task list")
                    .on_press(act(cx, |s, _, cx| s.show_panel(Some(Panel::Tasks), cx))),
            )
            .child(
                button("calendar-day", "Day")
                    .on(!cal.week)
                    .on_press(act(cx, |s, _, cx| s.calendar_page(0, Some(false), cx))),
            )
            .child(
                button("calendar-week", "Week")
                    .on(cal.week)
                    .on_press(act(cx, |s, _, cx| s.calendar_page(0, Some(true), cx))),
            )
            .child(div().flex_1())
            .child(
                icon("earlier", Sign::Back, "Earlier")
                    .on_press(act(cx, |s, _, cx| s.calendar_page(-1, None, cx))),
            )
            .child(
                button("today", "Today").on_press(act(cx, |s, _, cx| s.calendar_page(0, None, cx))),
            )
            .child(
                icon("later", Sign::Forward, "Later")
                    .on_press(act(cx, |s, _, cx| s.calendar_page(1, None, cx))),
            );
        if self.place == crate::shell::Place::Canvas {
            bar = bar.child(
                icon("pin-calendar", Sign::Pin, "Put calendar on canvas (P)")
                    .on_press(act(cx, |s, _, cx| s.pin_calendar(cx))),
            );
        }
        let pad = if room < size::place() {
            space::s12()
        } else {
            space::s32()
        };
        let mut root = div()
            .id("calendar-place")
            .key_context("Place")
            .track_focus(&focus)
            .capture_key_down(cx.listener(Self::calendar_key))
            .on_action(cx.listener(|s, _: &crate::shell::actions::Undo, _, cx| s.undo_task(cx)))
            .relative()
            .flex()
            .flex_col()
            .w(room)
            .h_full()
            .px(pad)
            .py(space::s16())
            .gap(space::s12())
            .child(bar)
            .child(
                div()
                    .flex_none()
                    .step(text::heading())
                    .text_color(look.ink.primary)
                    .child(if cal.week {
                        format!("Week of {}", say_whole_day(first))
                    } else {
                        say_whole_day(first)
                    }),
            );
        let Some(a) = &cal.agenda else {
            if self.places.planner.loading.is_some() {
                return root.child("Loading calendar…").into_any_element();
            }
            return root
                .child(
                    button("retry-calendar", "Try again").on_press(act(cx, |s, _, cx| {
                        s.places.planner.key = None;
                        cx.notify();
                    })),
                )
                .into_any_element();
        };
        let mut rail = div()
            .id("unplanned")
            .track_scroll(&cal.rail)
            .overflow_x_scroll()
            .flex()
            .flex_none()
            .gap(space::s8());
        for t in a
            .tasks
            .iter()
            .filter(|t| cal.visible(t) && t.time.is_none())
        {
            rail = rail.child(self.calendar_task(t, a.revision, cal.selected == Some(t.id), cx));
        }
        let hint = if a.more {
            "Showing the first 256 entries of each kind"
        } else if cal.selected.is_some() {
            "↑ ↓ hour   ·   ← → day   ·   Shift ↑ ↓ length   ·   Enter to edit"
        } else {
            "Drag a task to an hour or press Tab to select one."
        };
        root = root
            .child(
                div()
                    .step(text::small())
                    .text_color(look.ink.secondary)
                    .child(hint),
            )
            .child(rail);
        let days = cal.days();
        let dates: Vec<_> = (0..days).filter_map(|i| first.add_days(i)).collect();
        let gutter = text::small().size * 4.;
        let col = ((room - pad * 2. - gutter) / days as f32).max(text::small().size * 10.);
        let width = gutter + col * days as f32;
        let mut grid = div().flex().flex_col().w(width).h_full().flex_none();
        if cal.week {
            let mut days = div().flex().pl(gutter).pb(space::s8());
            for &date in &dates {
                let name =
                    ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"][date.weekday() as usize];
                days = days.child(
                    div().w(col).child(
                        Button::new(
                            ("choose-day", date.day() as usize),
                            SharedString::from(format!("{name} {}", date.day())),
                        )
                        .kind(ButtonKind::Bare)
                        .on(date == today)
                        .on_press(act(cx, move |s, _, cx| {
                            if let Some(c) = &mut s.places.planner.calendar {
                                c.day = date;
                                c.week = false;
                            }
                            cx.notify();
                        })),
                    ),
                );
            }
            grid = grid.child(days);
        }
        let mut hours = div()
            .id("hours")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&cal.scroll);
        let mut cells = std::collections::BTreeMap::<_, Vec<(u16, AnyElement)>>::new();
        for t in &a.tasks {
            if let (Some(d), Some(m)) = (t.date, t.time.as_deref().and_then(minute))
                && dates.contains(&d)
            {
                cells.entry((d, m / 60)).or_default().push((
                    m,
                    self.calendar_task(t, a.revision, cal.selected == Some(t.id), cx),
                ));
            }
        }
        let findings = self.calendar_findings(first, days);
        for e in a
            .events
            .iter()
            .chain(&findings)
            .filter(|e| dates.contains(&e.date))
        {
            let detail = match e.minutes {
                Some(n) => format!("{} · {n} min", clock(e.minute)),
                None => format!("{} · Found", clock(e.minute)),
            };
            let el = div()
                .px(space::s8())
                .py(space::s4())
                .border_l_2()
                .border_color(look.ink.faint)
                .child(
                    div()
                        .step(text::label())
                        .one_line()
                        .text_color(look.ink.primary)
                        .child(e.title.clone()),
                )
                .child(
                    div()
                        .step(text::small())
                        .text_color(look.ink.secondary)
                        .one_line()
                        .child(detail),
                );
            cells
                .entry((e.date, e.minute / 60))
                .or_default()
                .push((e.minute, el.into_any_element()));
        }
        for h in 0..24 {
            let mut row = div().flex().flex_none().min_h(height()).child(
                div()
                    .w(gutter)
                    .pt(space::s4())
                    .step(text::small())
                    .text_color(look.ink.tertiary)
                    .child(clock(h * 60)),
            );
            for &date in &dates {
                let mut cell = div()
                    .id(("hour", date.day() as usize * 24 + h as usize))
                    .w(col)
                    .flex()
                    .flex_col()
                    .gap(space::s4())
                    .p(space::s4())
                    .border_t(line::edge())
                    .border_color(look.ink.faint)
                    .drag_over::<Move>(move |el, _, _, _| el.bg(look.fill.quiet_on))
                    .on_drop(cx.listener(move |s, m: &Move, _, cx| s.drop_hour(m, date, h, cx)));
                if let Some(mut entries) = cells.remove(&(date, h)) {
                    entries.sort_by_key(|e| e.0);
                    cell = cell.children(entries.into_iter().map(|(_, el)| el));
                }
                row = row.child(cell);
            }
            hours = hours.child(row);
        }
        root.child(
            div()
                .id("week-scroll")
                .track_scroll(&cal.across)
                .relative()
                .flex()
                .flex_1()
                .min_h_0()
                .overflow_x_scroll()
                .child(grid.child(hours)),
        )
        .into_any_element()
    }
}
