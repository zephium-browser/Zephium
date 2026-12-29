//! The person's tasks: the chosen one large, the others below it by day, one
//! more in ordinary words, ticked where it stands. They are the app's own,
//! changed where it keeps them.

use std::collections::HashMap;
use std::ops::Range;

use gpui::{
    div, uniform_list, AnyElement, Context, IntoElement as _, Keystroke, ParentElement as _,
    ScrollStrategy, SharedString, Styled as _, UniformListScrollHandle, Window,
};
use zephium_core::product::{
    ResourceId, Task as Todo, TaskChange, TaskState as State, TaskSummary,
};
use zephium_core::tasks::Date;
use zephium_find::{Found, Named, Sources, Thing, What};
use zephium_ui::parts::launcher::{Do, Row, Stage};
use zephium_ui::parts::{ButtonKind, StandButton};
use zephium_ui::tokens::{space, ActiveLook as _};

use super::draw::keys;
use super::{today, At, Deed, Launcher, Was};
use crate::shell::places::books::Desk as _;
use crate::shell::places::planner::{day, stand, understood, Days};
use crate::shell::places::{words, TaskState};

struct Level {
    /// What led there.
    was: Option<Was>,
    /// All that is open, and what was ticked while the list is here.
    all: Vec<TaskSummary>,
    /// Words are only a new one.
    new: bool,
}

/// Something ticked here, or put back.
struct Tick {
    done: bool,
    /// How it is kept, as far as that is known.
    kept: bool,
    going: bool,
}

#[derive(Default)]
pub(super) struct Tasks {
    level: Option<Level>,
    ticks: HashMap<ResourceId, Tick>,
    pub list: UniformListScrollHandle,
    /// The one that was just written. It stands large, and no key means it.
    fresh: Option<ResourceId>,
    /// The day that was pressed for the one that is still written.
    pub day: Option<Date>,
}

impl Tasks {
    pub fn is_open(&self) -> bool {
        self.level.is_some()
    }

    pub fn is_new(&self) -> bool {
        self.level.as_ref().is_some_and(|level| level.new)
    }

    /// The keys go on, so what was just written is one of the others.
    pub fn let_go(&mut self) {
        self.fresh = None;
    }

    pub fn end(&mut self) -> Option<Was> {
        self.fresh = None;
        self.level.take()?.was
    }
}

/// How a task that was just written stands in the list.
pub fn summary(task: &Todo) -> TaskSummary {
    TaskSummary {
        project: task.project,
        id: task.id,
        title: task.title.clone(),
        due: task.due,
        time: task.due_time.clone(),
        deadline: task.deadline,
        priority: task.plan.priority,
        duration: task.plan.duration,
        labels: task.plan.labels.clone(),
        heading: None,
        someday: task.plan.someday,
        state: task.state,
        steps: (0, 0),
        agent: false,
        run: None,
        workspace: task.context.workspace,
        page: None,
    }
}

fn row(task: &TaskSummary) -> Found {
    Found::from(&Thing::new(What::Task(task.id), task.title.clone(), 0.))
}

impl Launcher {
    /// The list is about the tasks now.
    pub(super) fn open_tasks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.turn_to_tasks(false, window, cx);
    }

    /// The same to write a new one. The others are only there to be seen.
    pub(super) fn begin_task(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.turn_to_tasks(true, window, cx);
    }

    fn turn_to_tasks(&mut self, new: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.may_keep(cx) {
            return;
        }
        let was = self.up_from_here(cx);
        self.tasks.level = Some(Level {
            was: Some(was),
            all: self.around.mind().now.tasks.clone(),
            new,
        });
        self.write("", window, cx);
        self.answer(cx);
    }

    pub(super) fn leave_tasks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.know_again(cx);
        // What was said is about the list that is left.
        self.said = None;
        if let Some(was) = self.tasks.end() {
            self.be_again(was, window, cx);
        }
    }

    /// They were read again. What was ticked here stays where it is.
    pub(super) fn tasks_came(&mut self, cx: &mut Context<Self>) {
        let mind = self.around.mind();
        let there = |id| mind.now.tasks.iter().any(|task| task.id == id);
        // One that was put back is open again, and known as that. What is
        // done may still be in what was read before it was.
        self.tasks
            .ticks
            .retain(|id, tick| tick.going || tick.done || !there(*id));
        let ticks = &self.tasks.ticks;
        let Some(level) = &mut self.tasks.level else {
            return;
        };
        let mut all = mind.now.tasks.clone();
        for (at, task) in level.all.iter().enumerate() {
            if !there(task.id) && ticks.contains_key(&task.id) {
                all.insert(at.min(all.len()), task.clone());
            }
        }
        if all == level.all {
            return;
        }
        level.all = all;
        if self.with.is_some() {
            return;
        }
        let (at, chosen) = (self.at, self.chosen().map(|row| row.what.clone()));
        self.list_tasks();
        let same = |row: &Found| Some(&row.what) == chosen.as_ref();
        self.at = match (at, self.rows.iter().position(same)) {
            (_, Some(at)) => At::Row(at),
            (At::Row(at), None) if at < self.rows.len() => At::Row(at),
            _ => At::Nowhere,
        };
        cx.notify();
    }

    /// The rows for the words as they are.
    pub(super) fn find_tasks(&mut self) {
        self.late.clear();
        self.web = None;
        self.tasks.fresh = None;
        self.list_tasks();
        let writes = self.tasks.is_new() && self.typed.trim().is_empty();
        self.at = if self.rows.is_empty() || writes {
            At::Nowhere
        } else {
            At::Row(0)
        };
        self.by_keys = true;
        self.tasks.list.scroll_to_item(0, ScrollStrategy::Top);
    }

    fn list_tasks(&mut self) {
        let words = self.typed.trim().to_owned();
        let today = today();
        let Some(level) = &self.tasks.level else {
            return;
        };
        let mut all: Vec<(Days, &TaskSummary)> = level
            .all
            .iter()
            .map(|task| (Days::by_day(task, today), task))
            .collect();
        let mut rows = Vec::with_capacity(all.len());
        if words.is_empty() {
            all.sort_by_key(|(group, _)| group.rank(None));
            rows.extend(all.into_iter().map(|(_, task)| row(task)));
        } else {
            let written = words::read(&words, today);
            if !written.title.is_empty() {
                let new = Thing::new(What::NewTask(words.clone()), written.title.clone(), 0.);
                rows.push(Found::from(
                    &new.detail(understood(&written, "Today", today)),
                ));
            }
            let named = all
                .iter()
                .map(|(_, task)| Thing::new(What::Task(task.id), task.title.clone(), 0.));
            let named = Named(if level.new {
                Vec::new()
            } else {
                named.collect()
            });
            rows.extend(self.sources(|s| {
                let tasks = Sources {
                    memory: None,
                    named: &[&named],
                    ..*s
                };
                tasks.own(&words, named.0.len())
            }));
        }
        self.rows = rows;
        self.under.clear();
    }

    /// How it stands. What isn't open any more is done.
    pub(super) fn state_of(&self, id: ResourceId) -> TaskState {
        if let Some(tick) = self.tasks.ticks.get(&id) {
            return if tick.done {
                TaskState::Done
            } else {
                TaskState::Ready
            };
        }
        let mind = self.around.mind();
        match mind.now.tasks.iter().find(|task| task.id == id) {
            Some(task) if task.run.is_some() => TaskState::Running,
            Some(_) => TaskState::Ready,
            None => TaskState::Done,
        }
    }

    pub(super) fn is_ticked(&self, id: ResourceId) -> bool {
        self.tasks.ticks.get(&id).is_some_and(|tick| tick.done)
    }

    /// Ticks it, or puts it back. It stays where it is until the list is gone.
    pub(super) fn tick_task(&mut self, id: ResourceId, done: bool, cx: &mut Context<Self>) {
        if !self.may_keep(cx) {
            return;
        }
        let new = Tick {
            done,
            kept: !done,
            going: false,
        };
        let tick = self.tasks.ticks.entry(id).or_insert(new);
        tick.done = done;
        self.keep_tick(id, cx);
        cx.notify();
    }

    fn keep_tick(&mut self, id: ResourceId, cx: &mut Context<Self>) {
        let Some(tick) = self.tasks.ticks.get_mut(&id) else {
            return;
        };
        let done = tick.done;
        if tick.going || tick.kept == done {
            return;
        }
        tick.going = true;
        let change = if done {
            TaskChange::Complete
        } else {
            TaskChange::Reopen
        };
        let kept = self.around.change_task(id, change, cx);
        self.stale = true;
        cx.spawn(async move |this, cx| {
            let kept = kept.await;
            let _ = this.update(cx, |this, cx| {
                let Some(tick) = this.tasks.ticks.get_mut(&id) else {
                    return;
                };
                tick.going = false;
                if kept {
                    tick.kept = done;
                    // They may have thought again meanwhile.
                    this.keep_tick(id, cx);
                } else {
                    tick.done = tick.kept;
                    this.tell_failed(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// What the words come to, on the day that was pressed.
    pub(super) fn new_task(&self, words: &str) -> Option<Todo> {
        let mut task = super::task_of(words, today(), None)?;
        if let Some(day) = self.tasks.day {
            task.due = Some(day);
            task.plan.someday = false;
        }
        Some(task)
    }

    /// As it is known, and in the list as it was changed there.
    pub(super) fn task_known(&self, id: ResourceId) -> Option<TaskSummary> {
        let level = self.tasks.level.as_ref();
        let here = level.and_then(|level| level.all.iter().find(|task| task.id == id));
        let there = || {
            let mind = self.around.mind();
            mind.now.tasks.iter().find(|task| task.id == id).cloned()
        };
        here.cloned().or_else(there)
    }

    /// The list, with this one chosen.
    pub(super) fn open_tasks_at(
        &mut self,
        id: ResourceId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_tasks(window, cx);
        if let Some(at) = self.rows.iter().position(|row| row.what == What::Task(id)) {
            self.at = At::Row(at);
            self.scroll_to_chosen();
        }
    }

    /// Adds what is written in the line, and is ready for the next one.
    pub(super) fn add_written(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let words = self.typed.trim().to_owned();
        let Some(task) = self.new_task(&words) else {
            return;
        };
        let new = summary(&task);
        let kept = self.around.add_task(task, cx);
        self.tasks.day = None;
        self.write("", window, cx);
        self.answer(cx);
        self.at = At::Nowhere;
        cx.spawn_in(window, async move |this, cx| {
            let kept = kept.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if kept {
                    this.stale = true;
                    this.added(new, cx);
                } else {
                    // The words are there again to try once more.
                    if this.typed.is_empty() && this.tasks.is_open() {
                        this.write(&words, window, cx);
                        this.answer(cx);
                    }
                    this.say("The task couldn’t be kept", cx);
                }
            });
        })
        .detach();
    }

    /// It stands large at once. No key means it: Return pressed twice never
    /// ticks what was only just written.
    fn added(&mut self, new: TaskSummary, cx: &mut Context<Self>) {
        let what = What::Task(new.id);
        let Some(level) = &mut self.tasks.level else {
            return;
        };
        level.all.push(new);
        if self.with.is_some() || !self.typed.trim().is_empty() {
            return;
        }
        self.list_tasks();
        if let Some(row) = self.rows.iter().find(|row| row.what == what) {
            let said = format!("Added: {}, {}", row.name, row.detail);
            self.announcer.say(&said);
        }
        if let Some(at) = self.rows.iter().position(|row| row.what == what) {
            let list = &self.tasks.list;
            list.scroll_to_item(at, ScrollStrategy::Nearest);
        }
        if let What::Task(id) = what {
            self.tasks.fresh = Some(id);
        }
        self.at = At::Nowhere;
        cx.notify();
    }

    /// Puts the chosen one off by a day, or on this one.
    pub(super) fn move_task(&mut self, id: ResourceId, to: Date, cx: &mut Context<Self>) {
        let kept = self.around.change_task(id, TaskChange::Day(Some(to)), cx);
        self.stale = true;
        cx.spawn(async move |this, cx| {
            let kept = kept.await;
            let _ = this.update(cx, |this, cx| {
                if !kept {
                    return this.tell_failed(cx);
                }
                this.moved(id, to);
                let day = super::in_words(&words::say_day(to, today()));
                this.tell(format!("Moved to {day}"), cx);
            });
        })
        .detach();
    }

    /// It stands under its new day, and the keys stay where they were.
    fn moved(&mut self, id: ResourceId, to: Date) {
        let Some(level) = &mut self.tasks.level else {
            return;
        };
        if let Some(task) = level.all.iter_mut().find(|task| task.id == id) {
            (task.due, task.someday) = (Some(to), false);
        }
        if self.with.is_some() {
            return;
        }
        let was = self.chosen().map(|row| row.what.clone());
        self.list_tasks();
        if let At::Row(at) = self.at {
            // Who moves it by a press goes on looking at it.
            let same = |row: &Found| Some(&row.what) == was.as_ref();
            let there = self.rows.iter().position(same);
            self.at = At::Row(there.unwrap_or(at.min(self.rows.len().saturating_sub(1))));
        }
        self.scroll_to_chosen();
    }

    /// Keys while the list is about tasks. Whether it was one of them.
    pub(super) fn key_task(
        &mut self,
        key: &str,
        stroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let keys = &stroke.modifiers;
        let empty = self.typed.is_empty();
        let chosen = self.chosen().map(|found| found.what.clone());
        match (key, chosen) {
            ("escape" | "backspace", _) if empty => self.leave_tasks(window, cx),
            ("enter", Some(What::NewTask(_))) => self.add_written(window, cx),
            ("enter", Some(What::Task(id))) if keys.shift => self.put_off(id, cx),
            ("t", _) if keys.secondary(cx) => {}
            _ => return false,
        }
        true
    }

    pub(super) fn put_off(&mut self, id: ResourceId, cx: &mut Context<Self>) {
        if let Some(tomorrow) = today().add_days(1) {
            self.move_task(id, tomorrow, cx);
        }
    }

    /// Its box, ticked where it stands.
    pub(super) fn task_mark(&self, id: ResourceId, name: &str, cx: &Context<Self>) -> AnyElement {
        let ticked = self.is_ticked(id);
        let mind = self.around.mind();
        let mut state = mind.now.tasks.iter().find(|task| task.id == id);
        let state = state.take().map_or(State::Ready, |task| match task.run {
            Some(_) if task.state == State::Ready => State::Running,
            _ => task.state,
        });
        let press = self.press(cx, move |this, _, cx| this.tick_task(id, !ticked, cx));
        StandButton::new(
            SharedString::from(format!("tick-{id}")),
            format!("Done: {name}"),
            stand(state, ticked),
        )
        .fresh(ticked)
        .on_press(move |window, cx| {
            cx.stop_propagation();
            press(window, cx);
        })
        .into_any_element()
    }

    fn task_row(&mut self, i: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let found = self.rows.get(i)?.clone();
        let today = today();
        let mut late = false;
        let end = match &found.what {
            What::Task(id) => {
                let task = self.task_known(*id)?;
                let of = day(&task);
                late = of.is_some_and(|day| day < today) && !self.is_ticked(*id);
                let said = of.map(|day| words::say_day(day, today));
                [said, task.time].into_iter().flatten().collect::<Vec<_>>()
            }
            _ => vec![found.detail.clone()],
        }
        .join(", ");
        let look = cx.look();
        let end = (!end.is_empty()).then(|| {
            let ink = if late {
                look.status.bad.text
            } else {
                look.ink.tertiary
            };
            div().text_color(ink).child(end).into_any_element()
        });
        let press = cx.weak_entity();
        let more = self.press(cx, move |this, window, cx| {
            this.at = At::Row(i);
            this.more(window, cx);
        });
        let ticked = matches!(found.what, What::Task(id) if self.is_ticked(id));
        let row = Row::new(("task", i), found.name.clone())
            .lead(self.mark(&found, cx))
            .end(end)
            .keys(self.nth(i + 1))
            .over(ticked)
            .chosen(self.at == At::Row(i))
            .on_more(more)
            .on_press(move |click, window, cx| {
                let twice = click.click_count() > 1;
                let _ = press.update(cx, |this, cx| {
                    this.at = At::Row(i);
                    this.tasks.let_go();
                    if twice || matches!(found.what, What::NewTask(_)) {
                        this.pick(found.clone(), window, cx);
                    }
                    cx.notify();
                });
            });
        Some(row.into_any_element())
    }

    /// What stands large among them.
    fn chosen_task(&mut self, cx: &mut Context<Self>) -> Stage {
        if let Some(found) = self.chosen().cloned() {
            let mut stage = self.large(&found, cx);
            (stage.does, stage.more) = self.does_for(&found, cx);
            if let What::Task(id) = found.what {
                // Half of what is due is only put off, so that is a key too.
                let later = self.deed_for(
                    "do-later",
                    "Tomorrow",
                    keys("⇧↩", "Shift ↩"),
                    cx,
                    move |this, _, cx| this.put_off(id, cx),
                );
                stage.does.insert(1, later);
            }
            return stage;
        }
        let fresh = self.tasks.fresh;
        let fresh = fresh.and_then(|id| self.rows.iter().find(|row| row.what == What::Task(id)));
        if let Some(found) = fresh.cloned() {
            let mut stage = self.large(&found, cx);
            (stage.does, stage.more) = self.does_for(&found, cx);
            // Return is for the next one, so none of them is filled.
            for does in &mut stage.does {
                *does = Do {
                    kind: ButtonKind::Soft,
                    keys: SharedString::default(),
                    ..std::mem::replace(does, self.deed_for("", "", "", cx, |_, _, _| {}))
                };
            }
            return stage;
        }
        let mut stage = self.large(
            &Found::from(&Thing::new(What::NewTask(String::new()), "", 0.)),
            cx,
        );
        stage.title = "New task".into();
        stage
    }

    /// All of them, or why there is none.
    pub(super) fn tasks_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if let Some(none) = self.none_fits(cx).filter(|_| !self.tasks.is_new()) {
            return self.nothing(none);
        }
        let stage = self.chosen_task(cx);
        let list = uniform_list(
            "launcher-tasks",
            self.rows.len(),
            cx.processor(|this, range: Range<usize>, _, cx| {
                range
                    .filter_map(|i| this.task_row(i, cx))
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.tasks.list)
        .size_full();
        let list = div().flex_1().min_h_0().pb(space::s8()).child(list);
        self.page(stage, list.into_any_element())
    }

    /// Opens a note or a task large, in the window.
    pub(super) fn open_there(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let what = self.chosen().map(|found| found.what.clone());
        if let Some(what @ (What::Note(_) | What::Task(_))) = what {
            self.deed(Deed::Go(what), window, cx);
        }
    }
}
