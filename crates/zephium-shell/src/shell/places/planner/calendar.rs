//! The one calendar: a day beside the page, a week where there is room. A
//! time is drawn on it, moved and pulled at its ends, and takes just what was
//! drawn.

use super::super::words::{clock, say_whole_day};
use super::*;
use gpui::{point, Pixels, Point, ScrollHandle, SharedString};
use zephium_ui::tokens::{size, space};

mod draw;
mod free;
mod grid;
mod threads;

/// How long a thing is that nobody gave a length.
const HOUR: u16 = 60;
const DAY: u16 = 1440;
/// Times fall on quarters.
const STEP: u16 = 15;

/// A part of a day, in minutes from midnight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Slot {
    day: Date,
    from: u16,
    to: u16,
}

impl Slot {
    fn new(day: Date, from: u16, to: u16) -> Self {
        Self { day, from, to }
    }
    fn of(t: &p::Planned) -> Option<Self> {
        let from = minute(t.time.as_deref()?)?;
        let long = t.minutes.unwrap_or(HOUR.into()).min((DAY - from).into());
        Some(Self::new(t.date?, from, from + long as u16))
    }
    fn long(&self) -> u32 {
        (self.to - self.from).into()
    }
    fn say(&self) -> String {
        format!("{} – {}", clock(self.from), clock(self.to))
    }
}

#[derive(Clone, Copy, PartialEq)]
enum What {
    New,
    Task(ResourceId),
    /// Its start, and its end.
    Top(ResourceId),
    Bottom(ResourceId),
}

/// What is under the finger, and where it has come to.
#[derive(Clone, Copy)]
struct Hold {
    what: What,
    slot: Slot,
    /// As it was when it was taken.
    was: Slot,
    /// Where in it it was taken.
    grab: Option<u16>,
    down: Point<Pixels>,
    last: Point<Pixels>,
    moved: bool,
    /// Pulled out of the hours, up to the things without one.
    out: bool,
}

impl Hold {
    fn new(what: What, slot: Slot, down: Point<Pixels>) -> Self {
        Self {
            what,
            slot,
            was: slot,
            grab: None,
            down,
            last: down,
            moved: false,
            out: false,
        }
    }
    fn task(&self) -> Option<ResourceId> {
        match self.what {
            What::New => None,
            What::Task(id) | What::Top(id) | What::Bottom(id) => Some(id),
        }
    }
    /// `m` is where the pointer is on that day.
    fn follow(&mut self, day: Date, m: u16, p: Point<Pixels>) {
        self.last = p;
        let far = p - self.down;
        self.moved |= far.x.abs().max(far.y.abs()) > size::drag();
        if !self.moved {
            return;
        }
        let was = self.was;
        self.slot = match self.what {
            What::New => {
                let m = nearest(m);
                Slot::new(was.day, was.from.min(m), was.to.max(m))
            }
            What::Task(_) => {
                let long = was.to - was.from;
                let grab = self.grab.unwrap_or(0);
                let from = nearest(m.saturating_sub(grab)).min(DAY - long.max(STEP));
                Slot::new(day, from, from + long)
            }
            What::Top(_) => {
                let last = was.to.saturating_sub(STEP);
                Slot::new(was.day, nearest(m).min(last), was.to)
            }
            What::Bottom(_) => {
                let first = (was.from + STEP).min(DAY);
                Slot::new(was.day, was.from, nearest(m).max(first))
            }
        };
    }
}

fn nearest(m: u16) -> u16 {
    ((m + STEP / 2) / STEP * STEP).min(DAY)
}

/// How the hours lie on the screen.
#[derive(Clone, Copy, Default)]
struct Grid {
    gutter: Pixels,
    column: Pixels,
    days: i32,
    /// Beside the person's own hours: what others do in them.
    others: Pixels,
}

pub(super) struct Calendar {
    day: Date,
    week: bool,
    /// It has the middle of the window.
    pub(super) whole: bool,
    /// The open task has a place of its own beside the hours.
    pub(super) beside: bool,
    /// The month that is shown to pick a day from.
    month: Option<Date>,
    /// What has no day yet is unfolded.
    loose: bool,
    writing: Option<Slot>,
    hold: Option<Hold>,
    /// Something carried here from a list, and where it would come to stand.
    over: Option<(ResourceId, Date, u16)>,
    pub(super) pulse: Option<gpui::Task<()>>,
    /// Goes on while something is held at an end of what is seen.
    drifting: bool,
    pub(super) agenda: Option<p::Agenda>,
    key: Option<(p::Scope, p::Revision, Date)>,
    loading: Option<gpui::Task<()>>,
    /// It has been brought to the hours that matter.
    placed: bool,
    selected: Option<ResourceId>,
    scroll: ScrollHandle,
    across: ScrollHandle,
    /// Those without an hour, over the hours of the side.
    above: ScrollHandle,
    grid: Grid,
}

fn minute(time: &str) -> Option<u16> {
    let (h, m) = time.split_once(':')?;
    let (h, m) = (h.parse::<u16>().ok()?, m.parse::<u16>().ok()?);
    (h < 24 && m < 60).then(|| h * 60 + m)
}

impl Calendar {
    fn new(day: Date) -> Self {
        Self {
            day,
            week: true,
            whole: false,
            beside: false,
            month: None,
            loose: false,
            writing: None,
            hold: None,
            over: None,
            pulse: None,
            drifting: false,
            agenda: None,
            key: None,
            loading: None,
            placed: false,
            selected: None,
            scroll: ScrollHandle::new(),
            above: ScrollHandle::new(),
            across: ScrollHandle::new(),
            grid: Grid::default(),
        }
    }
    pub(super) fn pause(&mut self) {
        self.pulse = None;
        self.loading = None;
        self.key = None;
        self.hold = None;
        // Opened again it begins at the hour it is then.
        self.placed = false;
    }
    /// Seven days stand side by side only in the middle of the window.
    fn weeks(&self) -> bool {
        self.week && self.whole
    }
    fn first_of_week(&self) -> Date {
        let offset = (7 + self.day.weekday() - week_start()) % 7;
        self.day.add_days(-i32::from(offset)).unwrap_or(self.day)
    }
    /// The first day that is shown.
    fn start(&self) -> Date {
        if self.weeks() {
            self.first_of_week()
        } else {
            self.day
        }
    }
    fn days(&self) -> i32 {
        if self.weeks() {
            7
        } else {
            1
        }
    }
    fn shows(&self, day: Date) -> bool {
        (0..self.days()).contains(&(day.epoch_days() - self.start().epoch_days()))
    }
    /// What can be gone through with the keys: what stands on the days shown,
    /// and what has none.
    fn visible(&self, t: &p::Planned) -> bool {
        let day = self.day;
        !t.done
            && t.date
                .is_none_or(|d| self.shows(d) || t.time.is_none() && d < day)
    }
    fn task(&self, id: ResourceId) -> Option<&p::Planned> {
        self.agenda.as_ref()?.tasks.iter().find(|t| t.id == id)
    }
    /// Shows at once what is about to be kept. What the store says replaces
    /// it.
    fn put(&mut self, id: ResourceId, slot: Slot) {
        let tasks = self.agenda.iter_mut().flat_map(|a| &mut a.tasks);
        for t in tasks.filter(|t| t.id == id) {
            t.date = Some(slot.day);
            t.time = Some(clock(slot.from));
            t.minutes = Some(slot.long());
        }
    }
    /// Brings what matters into the upper third, once.
    fn place(&mut self, today: Date, current: u16) {
        let Some(agenda) = self.agenda.as_ref().filter(|_| !self.placed) else {
            return;
        };
        let first = if self.shows(today) {
            Some(current)
        } else {
            let tasks = agenda.tasks.iter().filter_map(Slot::of);
            tasks.filter(|s| self.shows(s.day)).map(|s| s.from).min()
        };
        // From a whole hour on: the one before says where it stands.
        let from = first.unwrap_or(9 * HOUR).saturating_sub(HOUR / 2) / HOUR * HOUR;
        self.placed = true;
        let top = (y(from) - space::s8()).max(Pixels::ZERO);
        self.scroll.set_offset(point(Pixels::ZERO, -top));
    }
    fn reveal(&self, m: u16) {
        let top = -self.scroll.offset().y;
        let screen = self.scroll.bounds().size.height;
        if y(m) < top || y(m) + height() > top + screen {
            self.scroll
                .set_offset(point(Pixels::ZERO, -y(m.saturating_sub(HOUR))));
        }
    }
}

/// How high an hour is.
fn height() -> Pixels {
    size::table_row() + space::s12()
}
fn y(m: u16) -> Pixels {
    height() * (f32::from(m) / f32::from(HOUR))
}
/// The minute at a height.
fn at(pos: Pixels) -> u16 {
    (pos / height() * f32::from(HOUR))
        .round()
        .clamp(0., DAY.into()) as u16
}
#[cfg(test)]
fn snap(pos: Pixels) -> u16 {
    nearest(at(pos))
}
pub(in crate::shell::places) fn now() -> u16 {
    let t = jiff::Zoned::now();
    t.hour() as u16 * 60 + t.minute() as u16
}

/// An hour from now at the next five minutes, while that is still today.
pub(in crate::shell::places) fn hour_from_now() -> Option<u16> {
    let m = (now() + HOUR).next_multiple_of(5);
    (m < DAY).then_some(m)
}

#[cfg(all(debug_assertions, feature = "check-app"))]
impl Shell {
    pub(in crate::shell) fn bring_hour(&mut self, m: u16, cx: &mut Context<Self>) {
        self.calendar().reveal(m);
        cx.notify();
    }

    /// Where a minute of the first day stands in the window, and where the
    /// hours begin.
    pub(in crate::shell) fn hour_spot(&self, m: u16) -> Option<(Point<Pixels>, Pixels)> {
        let cal = self.places.planner.calendar.as_ref()?;
        let bounds = cal.scroll.bounds();
        let x = bounds.left() + cal.grid.gutter + cal.grid.column / 2.;
        let top =
            bounds.top() + cal.scroll.offset().y + zephium_ui::tokens::text::caption().line + y(m);
        Some((point(x, top), bounds.top()))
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
        if let Some(cal) = &mut self.places.planner.calendar {
            cal.key = None;
            cx.notify();
        }
    }

    /// The calendar of the open tool, made when it is first asked for.
    pub(in crate::shell::places) fn fold_month(&mut self) {
        self.calendar().month = None;
    }

    fn calendar(&mut self) -> &mut Calendar {
        let today = self.today();
        let calendar = &mut self.places.planner.calendar;
        calendar.get_or_insert_with(|| Calendar::new(today))
    }

    pub fn open_calendar(&mut self, week: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.open_calendar_on(self.today(), week, w, cx)
    }

    /// Goes to a day. A week needs the middle of the window.
    pub fn open_calendar_on(
        &mut self,
        day: Date,
        week: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let whole = self.places.open == Some(Panel::Time);
        if week && !whole {
            self.show_panel(Some(Panel::Time), cx);
        } else if !whole && !self.card_shows(Panel::Time) {
            self.bring(Panel::Time, cx);
        }
        if !self.in_sight(Panel::Time) {
            return;
        }
        self.places.hours.show_report(false);
        let calendar = self.calendar();
        calendar.day = day;
        calendar.week = week;
        self.focus_at(At::Time, w, cx);
        cx.notify();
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
                    let today = s.today();
                    let shown = s.places.planner.calendar.as_ref();
                    if shown.is_some_and(|c| today != last || c.shows(today)) {
                        last = today;
                        cx.notify()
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
        let start = cal.first_of_week();
        let key = (scope, rev, start);
        if cal.key == Some(key) || cal.hold.is_some() {
            return;
        }
        if cal
            .key
            .is_some_and(|(old, _, d)| old != scope || d != start)
        {
            cal.agenda = None;
            cal.selected = None;
        }
        cal.key = Some(key);
        self.refresh_work(cx);
        let Some(cal) = &mut self.places.planner.calendar else {
            return;
        };
        cal.loading = Some(cx.spawn(async move |weak, cx| {
            let (agenda, projects) = futures_util::future::join(
                super::super::load(&weak, cx, scope, |link| {
                    link.read(p::Query::Calendar(start))
                }),
                super::super::load(&weak, cx, scope, |link| link.read(p::Query::TaskProjects)),
            )
            .await;
            let _ = weak.update(cx, |s, cx| {
                let Some(cal) = &mut s.places.planner.calendar else {
                    return;
                };
                cal.loading = None;
                if s.store.scope() != (scope, rev) || cal.key != Some(key) {
                    cal.key = None;
                    return cx.notify();
                }
                if let Ok(p::View::TaskProjects(projects)) = projects {
                    s.places.planner.projects = projects;
                }
                if let Ok(p::View::Calendar(agenda)) = agenda {
                    s.present_calendar(agenda, cx);
                } else if let Some(cal) = &mut s.places.planner.calendar {
                    cal.agenda = None;
                    cx.notify();
                }
            });
        }));
    }

    /// The day whose hours are open.
    pub(in crate::shell) fn shown_day(&self) -> Option<Date> {
        self.places.planner.calendar.as_ref().map(|cal| cal.day)
    }

    pub fn present_calendar(&mut self, agenda: p::Agenda, cx: &mut Context<Self>) {
        let (today, (scope, rev)) = (self.today(), self.store.scope());
        let current = self.minute_now();
        let plan = &mut self.places.planner;
        let Some(cal) = &mut plan.calendar else {
            return;
        };
        cal.key = Some((scope, rev, cal.first_of_week()));
        cal.loading = None;
        let read = agenda.revision;
        cal.agenda = Some(agenda);
        cal.place(today, current);
        self.places
            .ticks
            .retain(|t| t.saved.is_none_or(|saved| saved > read));
        cx.notify();
    }

    /// The day the person picked.
    fn go_to_day(&mut self, day: Date, cx: &mut Context<Self>) {
        self.fold_task(cx);
        self.places.hours.show_report(false);
        let calendar = self.calendar();
        calendar.day = day;
        calendar.month = None;
        cx.notify();
    }

    fn turn_calendar(&mut self, by: i32, cx: &mut Context<Self>) {
        let calendar = self.calendar();
        if let Some(day) = calendar.day.add_days(by * calendar.days()) {
            self.go_to_day(day, cx);
        }
    }

    fn calendar_today(&mut self, cx: &mut Context<Self>) {
        let today = self.today();
        self.go_to_day(today, cx);
        self.calendar().reveal(now());
    }

    fn calendar_weeks(&mut self, week: bool, cx: &mut Context<Self>) {
        self.calendar().week = week;
        if week {
            self.show_panel(Some(Panel::Time), cx);
        }
        cx.notify();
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
        if let Some(slot) = Slot::of(task) {
            cal.reveal(slot.from);
            if cal.weeks() {
                let day = slot.day.epoch_days() - cal.start().epoch_days();
                let Grid { gutter, column, .. } = cal.grid;
                let width = cal.across.bounds().size.width;
                let left = column * day as f32;
                let x = cal.across.offset().x.max(-left);
                let x = x.min(width - left - gutter - column).min(Pixels::ZERO);
                cal.across.set_offset(point(x, Pixels::ZERO));
            }
        } else if task.date.is_none() {
            cal.loose = true;
        }
        cal.selected = Some(task.id);
        cx.notify();
    }

    fn calendar_key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        let focus = self.places.hands.time.focus.as_ref();
        let ours = focus.is_some_and(|f| f.is_focused(w));
        if !ours || k.modifiers.platform || k.modifiers.control || k.modifiers.alt {
            return;
        }
        let Some(cal) = &mut self.places.planner.calendar else {
            return;
        };
        let chosen = cal.selected.and_then(|id| cal.task(id));
        let chosen = chosen.filter(|t| cal.visible(t)).cloned();
        let key = k.key.as_str();
        let delta = if matches!(key, "up" | "left" | "pageup") {
            -1
        } else {
            1
        };
        match (key, chosen) {
            ("n", _) => {
                let (day, today) = (cal.day, self.today());
                let from = if day == today {
                    (now() / STEP + 1) * STEP
                } else {
                    9 * HOUR
                }
                .min(DAY - HOUR);
                self.start_slot(Slot::new(day, from, from + HOUR), w, cx);
            }
            ("d" | "w", _) => self.calendar_weeks(key == "w", cx),
            ("pageup" | "pagedown", _) => self.turn_calendar(delta, cx),
            ("p", _) => self.pin_calendar(cx),
            ("t", _) => self.calendar_today(cx),
            ("space", Some(t)) => self.tick_task(t.id, t.done, cx),
            ("enter", Some(t)) => self.unfold_at(At::Time, t.id, w, cx),
            ("backspace" | "delete", Some(t)) => {
                self.commit_plan(Edit::Change(vec![t.id], Change::Remove), cx)
            }
            ("up" | "down" | "left" | "right", Some(t)) => {
                let day = t.date.unwrap_or(cal.day);
                let slot = Slot::of(&t);
                let change = match key {
                    "left" | "right" => {
                        let Some(day) = day.add_days(delta) else {
                            return;
                        };
                        cal.day = day;
                        Change::Schedule(Some(day), t.time.clone())
                    }
                    _ if k.modifiers.shift => {
                        let long = t.minutes.unwrap_or(HOUR.into()) as i32;
                        let step = i32::from(STEP);
                        Change::Duration(Some((long + delta * step).clamp(step, DAY.into()) as u32))
                    }
                    _ => {
                        let m = slot.map_or(9 * HOUR, |s| {
                            let last = i32::from(DAY - STEP);
                            (i32::from(s.from) + delta * i32::from(STEP)).clamp(0, last) as u16
                        });
                        cal.reveal(m);
                        Change::Schedule(Some(day), Some(clock(m)))
                    }
                };
                self.commit_plan(Edit::Change(vec![t.id], change), cx);
            }
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
    }

    /// What the calendar says for this minute.
    pub(in crate::shell::places) fn planned_now(&self) -> Option<ResourceId> {
        self.block_now().map(|(t, _)| t.id)
    }

    fn block_now(&self) -> Option<(&p::Planned, Slot)> {
        let (today, now) = (self.today(), self.minute_now());
        let tasks = self.calendar_agenda()?.tasks.iter().filter(|t| !t.done);
        let mut tasks = tasks.filter_map(|t| Some((t, Slot::of(t)?)));
        tasks.find(|(_, s)| s.day == today && (s.from..s.to).contains(&now))
    }

    /// When what goes on now ends.
    pub(in crate::shell::places) fn block_ends(&self) -> Option<u16> {
        self.block_now().map(|(_, slot)| slot.to)
    }

    /// What comes next today, and when.
    pub(in crate::shell::places) fn block_next(&self) -> Option<(SharedString, u16)> {
        let (today, now) = (self.today(), self.minute_now());
        let tasks = self.calendar_agenda()?.tasks.iter().filter(|t| !t.done);
        let tasks = tasks.filter_map(|t| Some((t, Slot::of(t)?)));
        let next = tasks.filter(|(_, s)| s.day == today && s.from > now);
        let (task, slot) = next.min_by_key(|(_, s)| s.from)?;
        Some((task.title.clone().into(), slot.from))
    }

    pub(in crate::shell) fn calendar_agenda(&self) -> Option<&p::Agenda> {
        self.places.planner.calendar.as_ref()?.agenda.as_ref()
    }

    /// Lets go of what is held or written in the hours.
    pub(in crate::shell::places) fn cancel_slot(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(cal) = &mut self.places.planner.calendar else {
            return false;
        };
        if cal.hold.take().is_some() {
            cx.notify();
            return true;
        }
        if cal.writing.take().is_none() {
            return false;
        }
        self.places.hands.time.line = None;
        self.places.hands.time.written = None;
        self.focus_at(At::Time, w, cx);
        cx.notify();
        true
    }

    fn save_slot(&mut self, _: bool, w: &mut Window, cx: &mut Context<Self>) {
        let writing = self.places.planner.calendar.as_ref();
        let Some(slot) = writing.and_then(|c| c.writing) else {
            return;
        };
        let written = self.places.hands.time.written.clone();
        let Some(mut written) = written.filter(|w| !w.title.is_empty()) else {
            self.cancel_slot(w, cx);
            return;
        };
        // The hours were drawn, whatever the words say.
        written.due = Some(slot.day);
        written.time = Some(clock(slot.from));
        written.duration = Some(slot.long());
        written.later = false;
        let mut task = self.places.planner.capture(written, self.today());
        // The list that is open among the tasks has no part in it.
        task.project = None;
        self.cancel_slot(w, cx);
        if let Some(agenda) = &mut self.calendar().agenda {
            agenda.tasks.push(p::Planned {
                project: None,
                id: task.id,
                title: task.title.clone(),
                date: Some(slot.day),
                time: Some(clock(slot.from)),
                minutes: Some(slot.long()),
                done: false,
            });
        }
        self.commit_plan(Edit::Add(vec![task], None), cx);
    }

    fn start_slot(&mut self, slot: Slot, w: &mut Window, cx: &mut Context<Self>) {
        self.fold_task(cx);
        let cal = self.calendar();
        cal.hold = None;
        cal.writing = Some(slot);
        cal.reveal(slot.from);
        self.places.hands.time.line = None;
        self.line(At::Time, "What is it?", Self::save_slot, w, cx);
        self.focus_line(At::Time, w, cx);
        cx.notify();
    }
}

#[cfg(test)]
impl Shell {
    /// Draws a time as the pointer does.
    pub(in crate::shell) fn draw_slot(
        &mut self,
        [from, to]: [u16; 2],
        write: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let slot = Slot::new(self.today(), from, to);
        if write {
            return self.start_slot(slot, w, cx);
        }
        let mut hold = Hold::new(What::New, slot, Point::default());
        hold.moved = true;
        self.calendar().hold = Some(hold);
        cx.notify();
    }
    /// Enter in the line of a time that was drawn.
    pub(in crate::shell::places) fn calendar_slot_saved(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.save_slot(false, w, cx);
    }
    /// Has a task under the pointer, on its way to another time.
    pub(in crate::shell) fn hold_slot(&mut self, title: &str, from: u16, cx: &mut Context<Self>) {
        let cal = self.calendar();
        let tasks = cal.agenda.iter().flat_map(|a| &a.tasks);
        let Some((id, slot)) = tasks
            .filter(|t| t.title.starts_with(title))
            .find_map(|t| Some((t.id, Slot::of(t)?)))
        else {
            return;
        };
        let mut hold = Hold::new(What::Task(id), slot, Point::default());
        hold.moved = true;
        hold.slot = Slot::new(slot.day, from, from + slot.long() as u16);
        cal.hold = Some(hold);
        cx.notify();
    }
    pub(in crate::shell) fn planned(&self, title: &str) -> Option<ResourceId> {
        let mut tasks = self.calendar_agenda()?.tasks.iter();
        tasks.find(|t| t.title.starts_with(title)).map(|t| t.id)
    }
    pub(in crate::shell) fn time_for_all(&mut self, cx: &mut Context<Self>) {
        let today = self.today();
        let tasks = self.calendar().any_time(today).into_iter();
        let ids = tasks.map(|t| t.id).collect();
        self.find_time(ids, cx);
    }
    pub(in crate::shell) fn loose_tasks(&mut self, cx: &mut Context<Self>) {
        self.calendar().loose = true;
        cx.notify();
    }
    pub(in crate::shell) fn calendar_week(&mut self, cx: &mut Context<Self>) {
        self.calendar().month = None;
        cx.notify();
    }
    pub(in crate::shell) fn calendar_month(&mut self, cx: &mut Context<Self>) {
        let today = self.today();
        self.calendar().month = Some(today);
        cx.notify();
    }
}

/// How something lies among what has the same hour.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Lies {
    /// Moved in, so that what is under it can be seen.
    inward: bool,
    top: Pixels,
    bottom: Pixels,
    over: bool,
    under: bool,
}

/// What has no room there, and where that is said.
struct More {
    top: Pixels,
    which: Vec<usize>,
}

/// Lays what overlaps over each other, each one's first line left free. More
/// than two at once are not shown: they are said together, at the height that
/// is left for it.
fn stack(spans: &[(Pixels, Pixels)], first: Pixels) -> (Vec<Option<Lies>>, Vec<More>) {
    let mut laid: Vec<Option<Lies>> = Vec::with_capacity(spans.len());
    let mut more: Vec<More> = Vec::new();
    for (i, &(start, end)) in spans.iter().enumerate() {
        // One that was moved down is there for longer than its time.
        let live = laid
            .iter_mut()
            .zip(spans)
            .filter_map(|(l, s)| Some((l.as_mut()?, s)));
        let live = live.filter(|(l, s)| s.1 > start || l.bottom > start);
        let mut live: Vec<_> = live.map(|(l, _)| l).collect();
        let free = live.iter().map(|l| l.top + first).fold(start, Pixels::max);
        if live.len() >= 2 {
            // Under the last one where that is too short to lie on it.
            let low = live.last().map_or(free, |l| l.bottom);
            let free = if low - free < first {
                free.max(low)
            } else {
                free
            };
            match more
                .last_mut()
                .filter(|m| m.which.iter().any(|&j| spans[j].1 > start))
            {
                Some(more) => more.which.push(i),
                None => more.push(More {
                    top: free,
                    which: vec![i],
                }),
            }
            laid.push(None);
            continue;
        }
        let lies = Lies {
            inward: live.iter().any(|l| !l.inward),
            top: free,
            bottom: end.max(free + first),
            over: !live.is_empty(),
            under: false,
        };
        for l in &mut live {
            l.under = true
        }
        laid.push(Some(lies));
    }
    (laid, more)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn two_at_an_hour_can_both_be_read_and_more_are_said_together() {
        let line = y(20);
        let span = |a, b| (y(a), y(b));
        let (laid, more) = stack(&[span(540, 600), span(540, 570), span(600, 630)], line);
        let lies: Vec<_> = laid.into_iter().flatten().collect();
        assert_eq!(lies.len(), 3);
        assert!(more.is_empty());
        assert!(lies[0].under && !lies[0].inward && !lies[0].over);
        assert!(lies[1].over && lies[1].inward && lies[1].top >= lies[0].top + line);
        assert_eq!(lies[2].top, y(600));
        assert!(!lies[2].over && !lies[2].inward);

        let crowd = [
            span(540, 600),
            span(545, 600),
            span(550, 600),
            span(560, 600),
        ];
        let (laid, more) = stack(&crowd, line);
        assert_eq!(laid.iter().filter(|l| l.is_some()).count(), 2);
        assert_eq!(more.len(), 1);
        assert_eq!(more[0].which, [2, 3]);
        assert!(more[0].top >= laid[1].unwrap().top + line);
        assert_eq!(snap(y(517)), 510);
        assert_eq!(snap(y(518)), 525);
    }

    #[test]
    fn a_time_is_as_long_as_it_was_drawn_whichever_way() {
        let day = Date::new(2026, 12, 22).unwrap();
        let mut hold = Hold::new(What::New, Slot::new(day, 600, 615), point(y(0), y(0)));
        hold.follow(day, 690, point(y(0), y(60)));
        assert_eq!((hold.slot.from, hold.slot.to), (600, 690));
        hold.follow(day, 540, point(y(0), y(60)));
        assert_eq!((hold.slot.from, hold.slot.to), (540, 615));
        let mut hold = Hold::new(What::Top(1u128.into()), hold.slot, point(y(0), y(0)));
        hold.follow(day, 700, point(y(0), y(60)));
        assert_eq!((hold.slot.from, hold.slot.to), (600, 615));
    }

    /// The day puts what has no hour into its free time in one step, and one
    /// step takes it back. Shown somewhere else, it opens at what matters.
    #[test]
    fn a_day_finds_time_for_all_in_one_step() -> anyhow::Result<()> {
        use crate::shell::{bench::run, pictures, tools};
        run(|b| {
            b.update(|s, w, cx| {
                s.show_tool(tools::Tool::Tasks, w, cx);
                let day = s.today().add_days(1);
                let tasks = [("Swim", Some("12:00")), ("Frames", None), ("Paper", None)];
                let tasks = tasks.map(|(title, time)| p::Task {
                    due_time: time.map(String::from),
                    ..pictures::task(title, day)
                });
                s.commit_plan(Edit::Add(tasks.to_vec(), None), cx);
            })?;
            b.settle(|_| true, |s| s.settled_tasks())?;
            b.update(|s, w, cx| {
                let day = s.today().add_days(1).unwrap();
                s.open_calendar_on(day, false, w, cx);
            })?;
            let hours = |s: &Shell| {
                let agenda = s.places.planner.calendar.as_ref()?.agenda.as_ref()?;
                let times = agenda.tasks.iter().filter(|t| t.time.is_some());
                Some((agenda.tasks.len(), times.count()))
            };
            b.settle(|_| true, |s| hours(s) == Some((3, 1)))?;
            b.update(|s, _, cx| {
                let day = s.today().add_days(1).unwrap();
                let cal = s.places.planner.calendar.as_ref().unwrap();
                assert_eq!(cal.any_time(day).len(), 2);
                // An hour whole above noon.
                assert_eq!(cal.scroll.offset().y, space::s8() - y(11 * HOUR));
                let ids = cal.any_time(day).iter().map(|t| t.id).collect();
                s.find_time(ids, cx);
            })?;
            b.settle(|_| true, |s| s.settled_tasks() && hours(s) == Some((3, 3)))?;
            b.update(|s, _, cx| s.undo_task(cx))?;
            b.settle(|_| true, |s| s.settled_tasks() && hours(s) == Some((3, 1)))?;
            Ok(())
        })
    }
}
