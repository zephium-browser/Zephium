//! Runs grouped by state, and the shared task composer.

use std::rc::Rc;

use gpui::{
    div, uniform_list, AnyElement, Context, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, Pixels, ScrollStrategy, SharedString, StatefulInteractiveElement as _, Styled,
    Window,
};
use zephium_core::tasks::Date;
use zephium_ui::parts::place::{Empty, GroupHead, PlaceHead, PlaceRow};
use zephium_ui::parts::{
    Button, ButtonKind, ButtonSize, Chip, RunMark, RunState, Tone, Turning, Typed as _,
};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{size, space, text, ActiveLook as _};

use super::words::{say_day, say_repeat};
use super::{act, Panel, PlaceIntent, TaskRow, TaskState};
use crate::model::ResourceId;
use crate::shell::Shell;

/// What a task asks of the person, in the order it is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::shell) enum Stage {
    NeedsYou,
    Today,
    Running,
    Later,
    Done,
}

impl Stage {
    const ALL: [Self; 5] = [
        Self::NeedsYou,
        Self::Today,
        Self::Running,
        Self::Later,
        Self::Done,
    ];

    pub(in crate::shell) fn of(task: &TaskRow, today: Date) -> Self {
        match task.state {
            TaskState::Waiting | TaskState::Failed => Self::NeedsYou,
            TaskState::Running | TaskState::Paused => Self::Running,
            TaskState::Stopped | TaskState::Done => Self::Done,
            TaskState::Ready if task.due.is_some_and(|due| due <= today) => Self::Today,
            TaskState::Ready => Self::Later,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::NeedsYou => "Needs you",
            Self::Today => "Today",
            Self::Running => "Running",
            Self::Later => "Later",
            Self::Done => "Done",
        }
    }
}

#[derive(Clone)]
enum Line {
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

impl Shell {
    fn task_lines(&self) -> Vec<Line> {
        lines(
            &self
                .places
                .tasks
                .tasks
                .iter()
                .filter(|t| t.run)
                .cloned()
                .collect::<Vec<_>>(),
            self.today(),
            self.places.done_open,
        )
    }

    pub(super) fn render_runs(
        &mut self,
        wide: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let lines = Rc::new(self.task_lines());
        let today = self.today();
        let left = self
            .places
            .tasks
            .tasks
            .iter()
            .filter(|t| t.run)
            .any(|t| !matches!(t.state, TaskState::Done | TaskState::Stopped));
        let list: AnyElement = if lines.is_empty() || !left && !self.places.done_open {
            let (name, about) = if lines.is_empty() {
                (
                    "Nothing to do yet",
                    "Write a task above and press Return. Say when in your own words: \
                     “Pay rent by Friday”, “Water the plants every Monday”. \
                     What agents do for you shows here too.",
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
                body = body.child(self.task_line(line, today, window, cx));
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
                            let row = this.task_line(line, today, window, cx);
                            div()
                                .w_full()
                                .flex()
                                .justify_center()
                                .child(div().w(wide).flex_none().child(row))
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .track_scroll(&self.places.list)
            .size_full()
            .pb(space::s32())
            .into_any_element()
        };
        let compose = self.render_compose(today, window, cx);
        let head = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(space::s16())
            .w(wide)
            .mx_auto()
            .child(
                PlaceHead::new("Runs").end(
                    Chip::new("back-to-tasks", "Tasks")
                        .on_press(act(cx, |s, _, cx| s.show_panel(Some(Panel::Tasks), cx))),
                ),
            )
            .child(compose);
        let focus = self
            .places
            .focus
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        div()
            .id("tasks-place")
            .key_context("Place")
            .track_focus(&focus)
            .on_key_down(cx.listener(Self::tasks_key))
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .gap(space::s8())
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
    pub(super) fn render_compose(
        &mut self,
        today: Date,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let line = self.line("Write a task", Self::write_task, window, cx);
        let agent = self.places.to_agent;
        let look = cx.look();
        let mut compose = div()
            .flex()
            .gap(space::s8())
            .items_center()
            .h(size::table_row())
            .px(space::s8())
            .step(text::reading())
            .child(
                Glyph::new(Sign::Add)
                    .size(size::icon_m())
                    .color(look.ink.tertiary),
            )
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .child(zephium_ui::parts::inline::line(
                        &line,
                        "Write a task",
                        gpui::FontWeight::NORMAL,
                    )),
            );
        if let Some(w) = &self.places.written
            && !self.has_plan_command()
        {
            let when = match (w.due, &w.time) {
                (Some(due), Some(time)) => format!("{}, {time}", say_day(due, today)),
                (Some(due), None) => say_day(due, today),
                (None, _) if w.later => "Later".into(),
                (None, _) if agent => "Now".into(),
                (None, _) => match self.places.planner.list {
                    zephium_core::product::TaskList::Today => "Today",
                    zephium_core::product::TaskList::Upcoming => "Tomorrow",
                    zephium_core::product::TaskList::Someday => "Someday",
                    _ => "Anytime",
                }
                .into(),
            };
            let mut read = vec![when];
            if let Some(repeat) = &w.repeat {
                read.push(say_repeat(repeat));
            }
            if let Some(m) = w.duration {
                read.push(format!("{m} min"));
            }
            if let Some(d) = w.deadline {
                read.push(format!("By {}", say_day(d, today)));
            }
            compose = compose
                .child(
                    div()
                        .max_w(size::peek())
                        .step(text::body())
                        .one_line()
                        .text_color(look.ink.tertiary)
                        .child(read.join(" · ")),
                )
                .child(
                    Button::icon("to-agent", Sign::Agent, "Agent does it")
                        .kind(ButtonKind::Bare)
                        .size(ButtonSize::Small)
                        .on(agent)
                        .on_press(act(cx, |s, _, cx| {
                            s.places.to_agent = !s.places.to_agent;
                            cx.notify();
                        })),
                );
        }
        let marks = self
            .places
            .written
            .as_ref()
            .map(|w| w.marks.clone())
            .unwrap_or_default();
        div()
            .relative()
            .flex_none()
            .border_b_1()
            .border_color(look.fill.quiet_hover)
            .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                if e.keystroke.key == "down" && !e.keystroke.modifiers.modified() {
                    this.focus_place(window, cx);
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
    fn write_task(&mut self, secondary: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.places.planner.runs {
            if secondary && !self.has_plan_command() {
                self.places.to_agent = true;
            }
            return self.submit_plan(window, cx);
        }
        let Some(mut task) = self.places.written.take() else {
            return;
        };
        let agent = self.places.to_agent || secondary;
        // What an agent does without a day is done now.
        if task.due.is_none() && !task.later && !agent {
            task.due = Some(self.today());
        }
        self.places.to_agent = false;
        self.clear_line(window, cx);
        self.place_intent(PlaceIntent::Write { task, agent }, window, cx);
    }

    fn task_line(
        &mut self,
        line: &Line,
        today: Date,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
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

    fn task_row(
        &mut self,
        task: &TaskRow,
        today: Date,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = task.id;
        let key = |what: &str| SharedString::from(format!("{what}-{id}"));
        let cursor = self.places.cursor == Some(id)
            && self
                .places
                .focus
                .as_ref()
                .is_some_and(|focus| focus.contains_focused(window, cx));
        let closed = matches!(task.state, TaskState::Done | TaskState::Stopped);
        let lead: AnyElement = RunMark::new(match task.state {
            TaskState::Running => RunState::Working(Turning::Going),
            TaskState::Waiting => RunState::Waiting,
            TaskState::Failed => RunState::Failed,
            TaskState::Done => RunState::Done,
            TaskState::Ready => RunState::Starting,
            TaskState::Paused | TaskState::Stopped => RunState::Stopped,
        })
        .into_any_element();
        let home = match (&task.by, &task.workspace) {
            (Some(by), _) => Some(by.clone()),
            (None, Some((_, name))) => Some(name.clone()),
            _ => None,
        };
        let (when, tone) = match task.due.filter(|_| !closed) {
            Some(due) => {
                let mut when = say_day(due, today);
                if due == today {
                    when = task.time.as_ref().map_or(String::new(), |t| t.to_string());
                }
                (when, if due < today { Tone::Wait } else { Tone::Plain })
            }
            None => (String::new(), Tone::Plain),
        };
        let mut spoken = vec![task.title.to_string()];
        spoken.extend(
            [
                Some(task.detail.to_string()),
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
                this.places.cursor = Some(id);
                this.open_row(id, window, cx);
            }));
        let waits = matches!(task.state, TaskState::Waiting | TaskState::Failed);
        if !waits {
            row = row.end(when, tone);
        }
        if !task.detail.is_empty() {
            row = row.detail(task.detail.clone());
        } else if let Some(repeat) = &task.repeat {
            row = row.detail(repeat.clone());
        }
        if let Some(home) = home {
            row = row.home(home);
        }
        if closed {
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

    fn open_row(&mut self, id: ResourceId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(task) = self.places_task(id) else {
            return;
        };
        if task.state == TaskState::Waiting && self.answers_here(id) {
            return self.show_panel(Some(Panel::Needs), cx);
        }
        self.place_intent(PlaceIntent::OpenTask(id), window, cx);
    }

    /// Moves along the tasks that show. Before the first is the line to write
    /// on.
    fn move_cursor(&mut self, step: isize, cx: &mut Context<Self>) -> bool {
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
            .position(|(_, id)| Some(*id) == self.places.cursor);
        let to = match at {
            Some(at) => at as isize + step,
            None if step > 0 => 0,
            None => -1,
        };
        if to < 0 {
            self.places.cursor = None;
            return false;
        }
        let to = (to as usize).min(rows.len().saturating_sub(1));
        if let Some((line, id)) = rows.get(to) {
            self.places.cursor = Some(*id);
            // The head of a group comes into sight with its first row.
            let show = if to == 0 { 0 } else { *line };
            self.places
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
            .focus
            .as_ref()
            .is_some_and(|focus| focus.is_focused(window));
        if !alone {
            return;
        }
        if k.modifiers.platform || k.modifiers.control || k.modifiers.alt {
            return;
        }
        let task = self.places.cursor.and_then(|id| self.places_task(id));
        match (k.key.as_str(), task) {
            ("down" | "j", _) => {
                self.move_cursor(1, cx);
            }
            ("up" | "k", _) => {
                if !self.move_cursor(-1, cx) {
                    self.focus_line(window, cx);
                }
            }
            ("enter" | "space" | "o", Some(task)) => self.open_row(task.id, window, cx),
            ("n" | "/", _) => self.focus_line(window, cx),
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
            "Running 2",
            "works",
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
