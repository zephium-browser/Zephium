//! Runs grouped by state, and the shared task composer.

use std::rc::Rc;

use gpui::{
    div, prelude::FluentBuilder as _, uniform_list, AnyElement, Context, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, Pixels, ScrollStrategy, SharedString,
    StatefulInteractiveElement as _, Styled, Window,
};
use zephium_core::tasks::Date;
use zephium_ui::parts::place::{self, Compose, Empty, GroupHead, PlaceRow};
use zephium_ui::parts::tile;
use zephium_ui::parts::{Button, ButtonKind, ButtonSize, RunState, Tone, Turning, Typed as _};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{radius, size, space, text, ActiveLook as _};

use super::hands::At;
use super::words::say_day;
use super::{act, PlaceIntent, TaskRow, TaskState};
use crate::model::ResourceId;
use crate::shell::creature::at_work;
use crate::shell::Shell;

/// What a task asks of the person, in the order it is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::shell) enum Stage {
    NeedsYou,
    Today,
    Running,
    Paused,
    Later,
    Done,
}

impl Stage {
    const ALL: [Self; 6] = [
        Self::NeedsYou,
        Self::Today,
        Self::Running,
        Self::Paused,
        Self::Later,
        Self::Done,
    ];

    pub(in crate::shell) fn of(task: &TaskRow, today: Date) -> Self {
        match task.state {
            TaskState::Waiting | TaskState::Failed => Self::NeedsYou,
            TaskState::Running => Self::Running,
            TaskState::Paused => Self::Paused,
            TaskState::Stopped | TaskState::Done => Self::Done,
            TaskState::Ready if task.due.is_some_and(|due| due <= today) => Self::Today,
            TaskState::Ready => Self::Later,
        }
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::NeedsYou => "Needs you",
            Self::Today => "Today",
            Self::Running => "At work",
            Self::Paused => "Paused",
            Self::Later => "Later",
            Self::Done => "Done",
        }
    }
}

#[derive(Clone)]
pub(super) enum Line {
    Head(Stage, usize),
    Task(Box<TaskRow>),
}

/// Every line in reading order.
fn lines(tasks: &[TaskRow], today: Date, done_open: bool) -> Vec<Line> {
    let mut lines = Vec::new();
    for stage in Stage::ALL {
        let mut rows: Vec<_> = tasks
            .iter()
            .filter(|t| Stage::of(t, today) == stage)
            .collect();
        if rows.is_empty() {
            continue;
        }
        if matches!(stage, Stage::Today | Stage::Later) {
            // By day, then by hour; what has neither comes last.
            rows.sort_by_key(|t| (t.due.is_none(), t.due, t.time.is_none(), t.time.clone()));
        }
        lines.push(Line::Head(stage, rows.len()));
        if stage != Stage::Done || done_open {
            lines.extend(rows.into_iter().cloned().map(Box::new).map(Line::Task));
        }
    }
    lines
}

pub(super) fn run_state(state: TaskState) -> RunState {
    match state {
        TaskState::Running => RunState::Working(Turning::Going),
        TaskState::Waiting => RunState::Waiting,
        TaskState::Failed => RunState::Failed,
        TaskState::Done => RunState::Done,
        TaskState::Ready => RunState::Starting,
        TaskState::Paused | TaskState::Stopped => RunState::Stopped,
    }
}

impl Shell {
    pub(super) fn task_lines(&self) -> Vec<Line> {
        let runs = self.places.tasks.tasks.iter().filter(|t| t.run);
        let mut runs: Vec<TaskRow> = runs.cloned().collect();
        // In the middle there is room for what came of it: first the things
        // that were made, then what was only said.
        let whole = self.places.runs.across > 1;
        if whole {
            runs.sort_by_key(|run| !super::runs::leaves(run));
        }
        lines(&runs, self.today(), self.places.done_open || whole)
    }

    pub(super) fn render_runs(
        &mut self,
        wide: Pixels,
        narrow: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.lay_runs(if narrow { 1 } else { tile::across(wide).0 });
        let lines = Rc::new(self.task_lines());
        let today = self.today();
        let left = self
            .places
            .tasks
            .tasks
            .iter()
            .filter(|t| t.run)
            .any(|t| !matches!(t.state, TaskState::Done | TaskState::Stopped));
        let list: AnyElement = if !narrow && !lines.is_empty() {
            self.runs_wall(wide, cx)
        } else if lines.is_empty() || !left && !self.places.done_open {
            let (name, about) = if lines.is_empty() {
                (
                    "No work given yet",
                    "Tasks you give to an agent appear here.",
                )
            } else {
                ("All done", "Nothing is left for today or later.")
            };
            let mut body = div()
                .flex()
                .flex_col()
                .w(wide)
                .mx_auto()
                .child(Empty::new(name, about));
            for line in lines.iter() {
                body = body.child(self.task_line(line, narrow, today, window, cx));
            }
            body.into_any_element()
        } else {
            let count = lines.len();
            let rows = lines.clone();
            uniform_list(
                "tasks",
                count,
                cx.processor(move |this, range: std::ops::Range<usize>, window, cx| {
                    rows.get(range)
                        .unwrap_or_default()
                        .iter()
                        .map(|line| {
                            let row = this.task_line(line, narrow, today, window, cx);
                            div()
                                .w_full()
                                .flex()
                                .justify_center()
                                .child(div().w(wide).flex_none().child(row))
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .track_scroll(&self.places.hands.tasks.list)
            .size_full()
            .pb(space::s32())
            .into_any_element()
        };
        let compose = self.compose_field(narrow, window, cx);
        let apart = self.lists_in_card(super::Panel::Tasks);
        let head = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(if narrow { gpui::px(0.) } else { space::s16() })
            .w(wide)
            .mx_auto()
            .child(
                place::toolbar()
                    .children((!apart).then(|| {
                        place::task_back("back-to-tasks").on_press(act(cx, |s, w, cx| {
                            s.leave_view(At::Tasks, cx);
                            s.focus_at(At::Tasks, w, cx);
                        }))
                    }))
                    .child(
                        place::title()
                            .when(narrow, |el| el.step(text::title()))
                            .child("Agent’s work"),
                    ),
            )
            .child(compose);
        self.place_frame(At::Tasks, "tasks-place", cx)
            .on_key_down(cx.listener(Self::tasks_key))
            .child(head)
            .child(
                div()
                    .id("task-list")
                    .role(gpui::Role::List)
                    .aria_label("All tasks")
                    .flex_1()
                    .min_h_0()
                    .child(list),
            )
            .into_any_element()
    }

    /// The line a task is written on, with what was understood at its end.
    /// The line itself, with what it understood underlined.
    pub(super) fn compose_field(
        &mut self,
        side: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let line = self.line(
            At::Tasks,
            "Add a task, or say it",
            Self::write_task,
            window,
            cx,
        );
        let mut compose = Compose::new(&line, "Add a task").quiet(side);
        match self.places.planner.command() {
            Some("/") => compose = compose.sign(Sign::Search),
            Some(_) => compose = compose.sign(Sign::Rename),
            None => {
                let hears = self.hears();
                if hears || line.read(cx).value().is_empty() {
                    let name = if hears { "Stop dictating" } else { "Dictate" };
                    let into = line.clone();
                    let hear = act(cx, move |s, w, cx| {
                        into.update(cx, |line, cx| line.focus(w, cx));
                        s.toggle_voice(w, cx);
                    });
                    compose = compose.end(
                        Button::icon("dictate-task", Sign::Speak, name)
                            .kind(ButtonKind::Bare)
                            .size(ButtonSize::Small)
                            .on(hears)
                            .on_press(hear),
                    );
                }
            }
        }
        let marks = self
            .places
            .hands
            .tasks
            .written
            .as_ref()
            .map(|w| w.marks.clone())
            .unwrap_or_default();
        div()
            .relative()
            .flex_none()
            .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                if e.keystroke.key == "down" && !e.keystroke.modifiers.modified() {
                    this.focus_at(At::Tasks, window, cx);
                    if this.places.planner.runs {
                        this.move_cursor(1, cx);
                    } else {
                        this.plan_move(1, false, cx);
                    }
                    cx.stop_propagation();
                } else {
                    this.compose_key(e, window, cx);
                }
            }))
            .child(compose)
            .child(
                gpui::canvas(
                    |_, _, _| (),
                    move |_, _, window, cx| {
                        let input = line.read(cx);
                        let clip = input.input_bounds();
                        for mark in &marks {
                            if let Some(b) = input.range_to_bounds(mark) {
                                let x = b.left().max(clip.left());
                                let end = b.right().min(clip.right());
                                if end > x {
                                    let h = zephium_ui::style::hairline(window);
                                    window.paint_quad(gpui::fill(
                                        gpui::Bounds::new(
                                            gpui::point(x, b.bottom() - h),
                                            gpui::size(end - x, h),
                                        ),
                                        cx.look().focus,
                                    ));
                                }
                            }
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
            .into_any_element()
    }

    /// Return adds the task; with Cmd or Ctrl an agent does it.
    pub(super) fn write_task(
        &mut self,
        secondary: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.places.planner.runs {
            if secondary && !self.has_plan_command() {
                self.places.hands.tasks.to_agent = true;
            }
            return self.submit_plan(window, cx);
        }
        let Some(mut task) = self.places.hands.tasks.written.take() else {
            return;
        };
        let agent = self.places.hands.tasks.to_agent || secondary;
        // What an agent does without a day is done now.
        if task.due.is_none() && !task.later && !agent {
            task.due = Some(self.today());
        }
        self.places.hands.tasks.to_agent = false;
        self.clear_line(At::Tasks, window, cx);
        self.place_intent(PlaceIntent::Write { task, agent }, window, cx);
    }

    fn task_line(
        &mut self,
        line: &Line,
        narrow: bool,
        today: Date,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Every line is as high as the next one.
        let line = match line {
            Line::Head(..) if narrow => {
                let head = self.task_line(line, false, today, window, cx);
                return div()
                    .flex()
                    .flex_col()
                    .justify_end()
                    .ml(-space::s4())
                    .h(size::table_row() + space::s4())
                    .child(head)
                    .into_any_element();
            }
            Line::Task(task) if narrow => return self.narrow_row(task, window, cx),
            line => line,
        };
        match line {
            Line::Head(stage, count) => {
                let head = GroupHead::new(stage.name(), stage.name(), *count);
                match stage {
                    Stage::Done => head
                        .folds(
                            self.places.done_open,
                            act(cx, |this, _, cx| {
                                this.places.done_open = !this.places.done_open;
                                cx.notify();
                            }),
                        )
                        .into_any_element(),
                    _ => head.into_any_element(),
                }
            }
            Line::Task(task) => self.task_row(task, today, window, cx),
        }
    }

    /// What it is, and under it what goes on or what is asked.
    fn narrow_row(
        &mut self,
        task: &TaskRow,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let id = task.id;
        let focus = self.places.hands.tasks.focus.as_ref();
        let here = focus.is_some_and(|f| f.contains_focused(window, cx));
        let cursor = here && self.places.hands.tasks.cursor == Some(id);
        let waits = task.state == TaskState::Waiting;
        let closed = matches!(task.state, TaskState::Done | TaskState::Stopped);
        let detail = self.say_row(task);
        div()
            .id(SharedString::from(format!("work-{id}")))
            .role(gpui::Role::ListItem)
            .aria_label(SharedString::from(format!("{}, {detail}", task.title)))
            .aria_selected(cursor)
            .when(cursor && window.last_input_was_keyboard(), |el| {
                el.aria_active_descendant()
            })
            .flex()
            .items_center()
            .gap(space::s12())
            .px(space::s8())
            .h(size::table_row() + space::s4())
            .rounded(radius::row())
            .cursor_pointer()
            .when(cursor, |el| el.bg(look.fill.quiet))
            .hover(|el| el.bg(look.fill.quiet_hover))
            .child(at_work(run_state(task.state)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .one_line()
                            .step(text::label())
                            .text_color(if closed {
                                look.ink.secondary
                            } else {
                                look.ink.primary
                            })
                            .child(task.title.clone()),
                    )
                    .when(!detail.is_empty(), |el| {
                        el.child(
                            div()
                                .one_line()
                                .step(text::small())
                                .text_color(if waits {
                                    look.status.wait.text
                                } else {
                                    look.ink.tertiary
                                })
                                .child(detail),
                        )
                    }),
            )
            .on_click(cx.listener(move |s, _, w, cx| {
                s.places.hands.tasks.cursor = Some(id);
                s.open_row(id, w, cx);
            }))
            .into_any_element()
    }

    /// What an agent does on it, or what it needs.
    pub(super) fn say_row(&self, task: &TaskRow) -> SharedString {
        use zephium_core::product::TaskState as At;
        match task.state {
            TaskState::Waiting if task.run => self.say_work(task.id, At::NeedsYou).1,
            TaskState::Running if task.run && task.by.is_none() => {
                self.say_work(task.id, At::Running).1
            }
            _ => task.detail.clone(),
        }
    }

    pub(super) fn task_row(
        &mut self,
        task: &TaskRow,
        today: Date,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = task.id;
        let key = |what: &str| SharedString::from(format!("{what}-{id}"));
        let cursor = self.places.hands.tasks.cursor == Some(id)
            && self
                .places
                .hands
                .tasks
                .focus
                .as_ref()
                .is_some_and(|focus| focus.contains_focused(window, cx));
        let closed = matches!(task.state, TaskState::Done | TaskState::Stopped);
        let lead = at_work(run_state(task.state));
        let mut detail = self.say_row(task);
        let came = task.outcome.as_ref().filter(|_| closed);
        if let Some(came) = came.filter(|came| detail.is_empty() && came.line != task.title) {
            detail = came.line.clone();
        }
        let home = super::runs::home_of(task);
        let (when, tone) = match task.due.filter(|_| !closed) {
            Some(due) => {
                let mut when = say_day(due, today);
                if due == today {
                    when = task.time.as_ref().map_or(String::new(), |t| t.to_string());
                }
                (when, if due < today { Tone::Bad } else { Tone::Plain })
            }
            None => {
                let when = came.and_then(|came| came.when.as_ref());
                (
                    when.map_or(String::new(), |when| when.to_string()),
                    Tone::Plain,
                )
            }
        };
        let mut spoken = vec![task.title.to_string()];
        spoken.extend(
            [
                Some(detail.to_string()),
                home.as_ref().map(|h| h.to_string()),
                task.repeat.as_ref().map(|r| r.to_string()),
                Some(when.clone()),
            ]
            .into_iter()
            .flatten()
            .filter(|s| !s.is_empty()),
        );
        let mut row = PlaceRow::new(key("task"), task.title.clone())
            .spoken(spoken.join(", "))
            .lead(lead)
            .cursor(cursor, cursor && window.last_input_was_keyboard())
            .on_press(act(cx, move |this, window, cx| {
                this.places.hands.tasks.cursor = Some(id);
                this.open_row(id, window, cx);
            }));
        let waits = matches!(task.state, TaskState::Waiting | TaskState::Failed);
        if !waits {
            row = row.end(when, tone);
        }
        if !detail.is_empty() {
            row = row.detail(detail);
        } else if let Some(repeat) = &task.repeat {
            row = row.detail(repeat.clone());
        }
        if let Some(home) = home {
            row = row.home(home);
        }
        // What came of it is read; one that left nothing steps back.
        if closed && came.is_none() {
            row = row.quiet();
        }
        if task.fresh {
            row = row.fresh();
        }
        if waits {
            return row
                .answer(
                    Button::new(
                        key("answer"),
                        if task.state == TaskState::Failed {
                            "Open"
                        } else {
                            "Answer"
                        },
                    )
                    .size(ButtonSize::Small)
                    .on_press(act(cx, move |this, window, cx| {
                        this.open_row(id, window, cx)
                    })),
                )
                .into_any_element();
        }
        if !closed
            && let Some((t, _)) = self.store.state.attention.tasks.get(&id)
            && !t.run
            && !t.review
            && t.repeat.is_none()
            && t.context.owner == zephium_host::product::Owner::Person
            && let Some(card) = t
                .context
                .cards
                .iter()
                .copied()
                .find(|c| self.watchable(*c).is_some())
        {
            row = row.answer(
                Button::new(key("watch"), "Finish when…")
                    .size(ButtonSize::Small)
                    .on_press(act(cx, move |s, w, cx| {
                        s.watch_card(card, "this is merged", Some(id), w, cx)
                    })),
            );
        }
        row.into_any_element()
    }

    pub(in crate::shell) fn toggle_task(
        &mut self,
        id: ResourceId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(task) = self.places_task(id).filter(|t| !t.run) else {
            return;
        };
        let intent = match task.state {
            TaskState::Done | TaskState::Stopped => PlaceIntent::Reopen(id),
            _ => PlaceIntent::Complete(id),
        };
        self.place_intent(intent, window, cx);
    }

    pub(super) fn open_row(&mut self, id: ResourceId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(task) = self.places_task(id) else {
            return;
        };
        if task.state == TaskState::Waiting {
            return self.open_work(id, window, cx);
        }
        self.place_intent(PlaceIntent::OpenTask(id), window, cx);
    }

    /// Moves along the tasks that show. Before the first is the line to write
    /// on.
    fn move_cursor(&mut self, step: isize, cx: &mut Context<Self>) -> bool {
        if self.places.runs.across > 1 {
            return self.move_over_wall(step, cx);
        }
        let lines = self.task_lines();
        let rows: Vec<(usize, ResourceId)> = lines
            .iter()
            .enumerate()
            .filter_map(|(i, line)| match line {
                Line::Task(task) => Some((i, task.id)),
                Line::Head(..) => None,
            })
            .collect();
        let at = rows
            .iter()
            .position(|(_, id)| Some(*id) == self.places.hands.tasks.cursor);
        let to = match at {
            Some(at) => at as isize + step,
            None if step > 0 => 0,
            None => -1,
        };
        if to < 0 {
            self.places.hands.tasks.cursor = None;
            return false;
        }
        let to = (to as usize).min(rows.len().saturating_sub(1));
        if let Some((line, id)) = rows.get(to) {
            self.places.hands.tasks.cursor = Some(*id);
            // The head of a group comes into sight with its first row.
            let show = if to == 0 { 0 } else { *line };
            self.places
                .hands
                .tasks
                .list
                .scroll_to_item(show, ScrollStrategy::Nearest);
        }
        cx.notify();
        true
    }

    fn tasks_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        let alone = self
            .places
            .hands
            .tasks
            .focus
            .as_ref()
            .is_some_and(|focus| focus.is_focused(window));
        if !alone {
            return;
        }
        if k.modifiers.platform || k.modifiers.control || k.modifiers.alt {
            return;
        }
        let task = self
            .places
            .hands
            .tasks
            .cursor
            .and_then(|id| self.places_task(id));
        match (k.key.as_str(), task) {
            (key @ ("left" | "right"), _) if self.places.runs.across > 1 => {
                self.step_run(if key == "left" { -1 } else { 1 }, cx);
            }
            ("down" | "j", _) => {
                self.move_cursor(1, cx);
            }
            ("up" | "k", _) => {
                if !self.move_cursor(-1, cx) {
                    self.focus_line(At::Tasks, window, cx);
                }
            }
            ("enter" | "space" | "o", Some(task)) => self.open_row(task.id, window, cx),
            ("n" | "/", _) => self.focus_line(At::Tasks, window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tasks_stand_under_what_they_ask_and_by_their_day() {
        let today: Date = "2026-12-19".parse().unwrap();
        let task = |title: &str, state, days: Option<i32>, time: Option<&str>| TaskRow {
            due: days.map(|n| today.add_days(n).unwrap()),
            time: time.map(|t| t.to_owned().into()),
            ..TaskRow::new(1.into(), title.to_owned(), state)
        };
        let tasks = [
            task("no day", TaskState::Ready, None, None),
            task("next week", TaskState::Ready, Some(7), None),
            task("today", TaskState::Ready, Some(0), None),
            task("at nine", TaskState::Ready, Some(0), Some("09:00")),
            task("overdue", TaskState::Ready, Some(-3), None),
            task("asks", TaskState::Waiting, None, None),
            task("failed", TaskState::Failed, None, None),
            task("works", TaskState::Running, None, None),
            task("paused", TaskState::Paused, None, None),
            task("done", TaskState::Done, Some(-9), None),
        ];
        let say = |open| -> Vec<String> {
            lines(&tasks, today, open)
                .into_iter()
                .map(|line| match line {
                    Line::Head(stage, n) => format!("{} {n}", stage.name()),
                    Line::Task(t) => t.title.to_string(),
                })
                .collect()
        };
        let mut want = vec![
            "Needs you 2",
            "asks",
            "failed",
            "Today 3",
            "overdue",
            "at nine",
            "today",
            "At work 1",
            "works",
            "Paused 1",
            "paused",
            "Later 2",
            "next week",
            "no day",
            "Done 1",
        ];
        assert_eq!(say(false), want);
        want.push("done");
        assert_eq!(say(true), want);
    }
}
