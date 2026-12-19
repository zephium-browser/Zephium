//! Tasks: one list of what is to be done, by the person and by agents,
//! grouped by what it asks for.

use std::rc::Rc;

use gpui::{
    div, uniform_list, AnyElement, Context, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, Pixels, ScrollStrategy, SharedString, StatefulInteractiveElement as _, Styled,
    Window,
};
use gpui_component::input::Input;
use zephium_core::tasks::Date;
use zephium_ui::parts::place::{Compose, Empty, GroupHead, PlaceHead, PlaceRow};
use zephium_ui::parts::{
    Button, ButtonSize, Check, Checked, Chip, KeyHint, Notice, RunMark, RunState, Tone, Turning,
    Typed as _,
};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{size, space, text, ActiveLook as _};

use super::words::{say_day, say_repeat};
use super::{act, Panel, PlaceIntent, TaskRow, TaskState};
use crate::model::ResourceId;
use crate::shell::Shell;

/// How long a removed task can be brought back from the line that says so.
const UNDO: std::time::Duration = std::time::Duration::from_secs(8);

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
            &self.places.tasks.tasks,
            self.today(),
            self.places.done_open,
        )
    }

    pub(super) fn render_tasks(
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
            .child(PlaceHead::new("Tasks"))
            .child(compose);
        let removed = self.places.removed.as_ref().map(|(name, _)| {
            let words = SharedString::from(format!("Removed “{name}”"));
            div()
                .absolute()
                .bottom(space::s16())
                .left_0()
                .w_full()
                .flex()
                .justify_center()
                .child(
                    Notice::new("task-removed", Sign::Delete, words).action(
                        Button::new("bring-back", "Undo")
                            .size(ButtonSize::Small)
                            .on_press(act(cx, |this, window, cx| this.restore_task(window, cx))),
                    ),
                )
        });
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
            .children(removed)
            .into_any_element()
    }

    /// The line a task is written on, with what was understood at its end.
    fn render_compose(
        &mut self,
        today: Date,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let line = self.line("Write a task", Self::write_task, window, cx);
        let agent = self.places.to_agent;
        let mut compose = Compose::new(&line, "Write a task");
        if let Some(w) = &self.places.written {
            let look = cx.look();
            let said = |sign, words: String| {
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(space::s6())
                    .step(text::small())
                    .text_color(look.ink.secondary)
                    .child(
                        Glyph::new(sign)
                            .size(size::icon_s())
                            .color(look.ink.tertiary),
                    )
                    .child(words)
            };
            let when = match (w.due, &w.time) {
                (Some(due), Some(time)) => format!("{}, {time}", say_day(due, today)),
                (Some(due), None) => say_day(due, today),
                (None, _) if w.later => "Later".into(),
                (None, _) if agent => "Now".into(),
                (None, _) => "Today".into(),
            };
            compose = compose.end(said(Sign::Calendar, when));
            if let Some(repeat) = &w.repeat {
                compose = compose.end(said(Sign::Reload, say_repeat(repeat)));
            }
        }
        if self.places.written.is_some() || agent {
            compose = compose
                .end(
                    Chip::new("to-agent", "Agent does it")
                        .sign(Sign::Agent)
                        .on(agent)
                        .on_press(act(cx, |this, _, cx| {
                            this.places.to_agent = !this.places.to_agent;
                            cx.notify();
                        })),
                )
                .end(KeyHint("↩".into()));
        }
        div()
            .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                if e.keystroke.key == "down" && !e.keystroke.modifiers.modified() {
                    this.focus_place(window, cx);
                    this.move_cursor(1, cx);
                    cx.stop_propagation();
                }
            }))
            .child(compose)
            .into_any_element()
    }

    /// Return adds the task; with Cmd or Ctrl an agent does it.
    fn write_task(&mut self, secondary: bool, window: &mut Window, cx: &mut Context<Self>) {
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
        let lead: AnyElement = if task.run {
            RunMark::new(match task.state {
                TaskState::Running => RunState::Working(Turning::Going),
                TaskState::Waiting => RunState::Waiting,
                TaskState::Failed => RunState::Failed,
                TaskState::Done => RunState::Done,
                TaskState::Ready => RunState::Starting,
                TaskState::Paused | TaskState::Stopped => RunState::Stopped,
            })
            .into_any_element()
        } else {
            Check::new(
                key("done"),
                format!("Done: {}", task.title),
                if closed { Checked::Yes } else { Checked::No },
            )
            .bare()
            .in_list()
            .on_change({
                let toggle = act(cx, move |this, window, cx| this.toggle_task(id, window, cx));
                move |_, window, cx| toggle(window, cx)
            })
            .into_any_element()
        };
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
        if task.agent && !task.run {
            row = row.sign(Sign::Agent);
        }
        if closed {
            row = row.quiet();
        }
        if task.fresh {
            row = row.fresh();
        }
        if let Some((_, input, _)) = self.places.editing.as_ref().filter(|(e, ..)| *e == id) {
            row = row.editor(
                Input::new(input)
                    .appearance(false)
                    .px_0()
                    .py_0()
                    .h(text::body().line)
                    .text_size(text::body().size)
                    .aria_label("Task"),
            );
        }
        let tool = |what: &'static str, sign, name: &'static str| {
            Button::icon(key(what), sign, name).size(ButtonSize::Small)
        };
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
        if !task.run {
            if task.state == TaskState::Ready {
                if task.agent {
                    row = row.action(
                        Button::new(key("start"), "Start")
                            .size(ButtonSize::Small)
                            .on_press(act(cx, move |this, window, cx| {
                                this.place_intent(PlaceIntent::Start(id), window, cx)
                            })),
                    );
                }
                if task.workspace.is_some() {
                    row = row.action(tool("open", Sign::Canvas, "Open its workspace").on_press(
                        act(cx, move |this, window, cx| {
                            this.place_intent(PlaceIntent::OpenTask(id), window, cx)
                        }),
                    ));
                }
                row = row.action(
                    tool("later", Sign::Calendar, "Move to tomorrow").on_press(act(
                        cx,
                        move |this, window, cx| {
                            this.place_intent(PlaceIntent::Postpone(id), window, cx)
                        },
                    )),
                );
            }
            row = row.action(
                tool("remove", Sign::Delete, "Remove")
                    .on_press(act(cx, move |this, window, cx| {
                        this.remove_task(id, window, cx)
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

    /// A press or Return on a row: work opens, a task that is only words is
    /// changed where it stands, and what waits is answered.
    fn open_row(&mut self, id: ResourceId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(task) = self.places_task(id) else {
            return;
        };
        if task.state == TaskState::Waiting && self.answers_here(id) {
            return self.show_panel(Some(Panel::Needs), cx);
        }
        if task.run {
            return self.place_intent(PlaceIntent::OpenTask(id), window, cx);
        }
        self.edit_task(&task, window, cx);
    }

    fn edit_task(&mut self, task: &TaskRow, window: &mut Window, cx: &mut Context<Self>) {
        if task.run || task.state != TaskState::Ready {
            return;
        }
        self.edit_words(
            task.id,
            task.title.to_string(),
            Self::rewrite_task,
            window,
            cx,
        );
    }

    fn rewrite_task(
        &mut self,
        id: ResourceId,
        words: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if words.is_empty()
            || self
                .places_task(id)
                .is_none_or(|t| t.title == words.as_str())
        {
            return;
        }
        let task = super::words::read(&words, self.today());
        self.place_intent(PlaceIntent::Rewrite { id, task }, window, cx);
    }

    fn remove_task(&mut self, id: ResourceId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(task) = self.places_task(id).filter(|t| !t.run) else {
            return;
        };
        self.move_cursor(1, cx);
        if self.places.cursor == Some(id) {
            self.places.cursor = None;
        }
        let forget = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(UNDO).await;
            let _ = this.update(cx, |this, cx| {
                this.places.removed = None;
                cx.notify();
            });
        });
        self.places.removed = Some((task.title, forget));
        self.place_intent(PlaceIntent::Remove(id), window, cx);
    }

    fn restore_task(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.places.removed.take().is_some() {
            self.place_intent(PlaceIntent::Restore, window, cx);
        }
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
        if k.modifiers.secondary(cx) && k.key == "z" {
            self.restore_task(window, cx);
            return cx.stop_propagation();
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
            ("enter", Some(task)) => self.open_row(task.id, window, cx),
            ("space" | "x", Some(task)) => self.toggle_task(task.id, window, cx),
            ("e", Some(task)) => self.edit_task(&task, window, cx),
            ("o", Some(task)) if task.run || task.workspace.is_some() => {
                self.place_intent(PlaceIntent::OpenTask(task.id), window, cx)
            }
            ("t", Some(task)) if !task.run && task.state == TaskState::Ready => {
                self.place_intent(PlaceIntent::Postpone(task.id), window, cx)
            }
            ("backspace" | "delete", Some(task)) => self.remove_task(task.id, window, cx),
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
