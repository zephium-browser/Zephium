//! The person's tasks: what is due, one more in ordinary words, ticked where
//! it stands. They are the app's own, changed where it keeps them.

use std::collections::HashMap;
use std::ops::Range;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, uniform_list, Animation, AnimationExt as _, AnyElement, Context, InteractiveElement as _,
    IntoElement as _, Keystroke, ParentElement as _, ScrollStrategy, SharedString,
    StatefulInteractiveElement as _, Styled as _, UniformListScrollHandle, Window,
};
use zephium_core::product::{
    ResourceId, Task as Todo, TaskChange, TaskState as State, TaskSummary,
};
use zephium_core::tasks::Date;
use zephium_find::{Found, Named, Sources, Thing, What};
use zephium_ui::parts::field::under::{corner, pad};
use zephium_ui::parts::launcher::{act, foot, Deed as Do, Kept as Row, KeptDay};
use zephium_ui::parts::{StandButton, Typed as _};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{motion, space, text, ActiveLook as _};

use super::draw::keys;
use super::{today, At, Deed, Launcher, Was};
use crate::shell::places::books::Desk as _;
use crate::shell::places::planner::{day, facts, say_known, stand, understood, Days};
use crate::shell::places::{words, TaskState};

/// One line of the list.
#[derive(Clone, Debug, PartialEq)]
enum Line {
    Head(SharedString),
    /// By its place among the rows.
    Row(usize),
}

struct Level {
    /// What led there.
    was: Option<Was>,
    /// All that is open, and what was ticked while the list is here.
    all: Vec<TaskSummary>,
    lines: Vec<Line>,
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
    /// The one that was just written.
    fresh: Option<Fresh>,
}

struct Fresh {
    id: ResourceId,
    /// Its mark is on its way out.
    fades: bool,
    _until: gpui::Task<()>,
}

/// For how long a new one is marked.
const FRESH: std::time::Duration = std::time::Duration::from_millis(1800);

impl Tasks {
    pub fn is_open(&self) -> bool {
        self.level.is_some()
    }

    pub fn is_new(&self) -> bool {
        self.level.as_ref().is_some_and(|level| level.new)
    }

    pub fn end(&mut self) -> Option<Was> {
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
            lines: Vec::new(),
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
        self.phrases.clear();
        self.web = None;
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
        let (mut rows, mut lines) = (Vec::with_capacity(all.len()), Vec::new());
        if words.is_empty() {
            all.sort_by_key(|(group, _)| group.rank(None));
            let mut last = None;
            for (group, task) in all {
                if last.as_ref() != Some(&group) {
                    let name = match group {
                        // Those of the day come first, then what has none.
                        Days::Open => "Anytime".to_owned(),
                        _ => group.name(today),
                    };
                    lines.push(Line::Head(name.into()));
                    last = Some(group);
                }
                lines.push(Line::Row(rows.len()));
                rows.push(row(task));
            }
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
            lines.extend((0..rows.len()).map(Line::Row));
        }
        self.rows = rows;
        self.under.clear();
        self.under_of = None;
        if let Some(level) = &mut self.tasks.level {
            level.lines = lines;
        }
    }

    pub(super) fn scroll_in_tasks(&self) {
        let (At::Row(at), Some(level)) = (self.at, &self.tasks.level) else {
            return;
        };
        let line = level.lines.iter().position(|line| *line == Line::Row(at));
        // The first of a group shows the name of the group too.
        let line = line.map(|line| match line.checked_sub(1) {
            Some(above) if matches!(level.lines[above], Line::Head(_)) => above,
            _ => line,
        });
        if let Some(line) = line {
            self.tasks
                .list
                .scroll_to_item(line, ScrollStrategy::Nearest);
        }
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

    /// Adds what is written in the line, and is ready for the next one.
    pub(super) fn add_written(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let words = self.typed.trim().to_owned();
        let Some(task) = super::task_of(&words, today(), None) else {
            return;
        };
        let new = summary(&task);
        let kept = self.around.add_task(task, cx);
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

    /// It is there at once, in sight and marked for a moment. Nothing is
    /// chosen: Return pressed twice never ticks what was only just written.
    fn added(&mut self, new: TaskSummary, cx: &mut Context<Self>) {
        let what = What::Task(new.id);
        self.tasks.fresh = Some(Fresh {
            id: new.id,
            fades: false,
            _until: cx.spawn(async move |this, cx| {
                for (time, fades) in [(FRESH, true), (motion::close(), false)] {
                    cx.background_executor().timer(time).await;
                    let _ = this.update(cx, |this, cx| {
                        match &mut this.tasks.fresh {
                            Some(fresh) if fades => fresh.fades = true,
                            fresh => *fresh = None,
                        }
                        cx.notify();
                    });
                }
            }),
        });
        let Some(level) = &mut self.tasks.level else {
            return;
        };
        level.all.push(new);
        if self.with.is_some() || !self.typed.trim().is_empty() {
            return;
        }
        let (at, chosen) = (self.at, self.chosen().map(|row| row.what.clone()));
        self.list_tasks();
        if let Some(row) = self.rows.iter().find(|row| row.what == what) {
            let said = format!("Added: {}, {}", row.name, row.detail);
            self.announcer.say(&said);
        }
        let find = |what: &What| self.rows.iter().position(|row| row.what == *what);
        let there = find(&what);
        let still = chosen.as_ref().and_then(find).map(At::Row);
        // Where it is in sight already, nothing moves.
        let line = there.and_then(|there| {
            let lines = &self.tasks.level.as_ref()?.lines;
            lines.iter().position(|line| *line == Line::Row(there))
        });
        if let Some(line) = line {
            let list = &self.tasks.list;
            list.scroll_to_item(line, ScrollStrategy::Nearest);
        }
        self.at = still.unwrap_or(match at {
            At::Row(_) => At::Row(0),
            _ => At::Nowhere,
        });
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
        self.list_tasks();
        if let At::Row(at) = self.at {
            self.at = At::Row(at.min(self.rows.len().saturating_sub(1)));
        }
        self.scroll_in_tasks();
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

    /// When it is and how much it matters, without what the group above says.
    pub(super) fn task_end(
        &self,
        task: &TaskSummary,
        by_day: bool,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let today = today();
        let of = day(task);
        let late = of.is_some_and(|day| day < today);
        let said = of.filter(|_| late || !by_day);
        let said = said.map(|day| words::say_day(day, today));
        let when = [said, task.time.clone()].into_iter().flatten();
        let when = when.collect::<Vec<_>>().join(" ");
        let facts = facts(task, today).join("  ·  ");
        let known = say_known(task.priority, when, late, cx);
        if known.is_none() && facts.is_empty() {
            return None;
        }
        Some(
            div()
                .flex()
                .items_center()
                .gap(space::s12())
                .step(text::small())
                .figures()
                .text_color(cx.look().ink.tertiary)
                .when(!facts.is_empty(), |el| el.child(facts))
                .children(known)
                .into_any_element(),
        )
    }

    fn task_row(&mut self, i: usize, by_day: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let found = self.rows.get(i)?.clone();
        let chosen = self.at == At::Row(i);
        let verb = chosen.then(|| act(self.verb(&found.what).into(), cx));
        let (mark, end, over) = match &found.what {
            What::Task(id) => {
                let level = self.tasks.level.as_ref()?;
                let task = level.all.iter().find(|task| task.id == *id)?;
                let end = self.task_end(task, by_day, cx);
                (
                    self.task_mark(*id, &found.name, cx),
                    end,
                    self.is_ticked(*id),
                )
            }
            _ => {
                let weight = match &found.what {
                    What::NewTask(words) => words::read(words, today()).priority,
                    _ => Default::default(),
                };
                let said = say_known(weight, found.detail.clone(), false, cx);
                let mark = self.mark(&found, zephium_ui::tokens::size::control_s(), cx);
                (mark, said.map(gpui::IntoElement::into_any_element), false)
            }
        };
        let end = div()
            .flex()
            .items_center()
            .gap(space::s12())
            .children(end)
            .children(verb);
        let press = self.press(cx, move |this, window, cx| {
            this.at = At::Row(i);
            this.pick(found.clone(), window, cx);
            cx.notify();
        });
        let more = self.press(cx, move |this, window, cx| {
            this.at = At::Row(i);
            this.more(window, cx);
        });
        let over_it = cx.weak_entity();
        let name = self.rows[i].name.clone();
        let fresh = self.tasks.fresh.as_ref();
        let fresh = fresh.filter(|fresh| !chosen && self.rows[i].what == What::Task(fresh.id));
        let still = self.still;
        let fresh = fresh.map(|fresh| {
            let ground = div()
                .absolute()
                .inset_0()
                .rounded(corner())
                .bg(cx.look().fill.quiet);
            if fresh.fades && !still {
                let out = Animation::new(motion::close());
                ground
                    .with_animation("fresh-out", out, |el, t| el.opacity(1. - t))
                    .into_any_element()
            } else {
                ground.into_any_element()
            }
        });
        Some(
            div()
                .relative()
                .w_full()
                .children(fresh)
                .child(Row {
                    id: ("task", i).into(),
                    name: name.into(),
                    mark,
                    end: Some(end.into_any_element()),
                    chosen,
                    over,
                })
                .id(("task-row", i))
                .on_mouse_move(move |_, _, cx| {
                    let _ = over_it.update(cx, |this, cx| {
                        if this.at != At::Row(i) {
                            this.at = At::Row(i);
                            this.by_keys = false;
                            cx.notify();
                        }
                    });
                })
                .on_mouse_down(gpui::MouseButton::Right, move |_, w, cx| more(w, cx))
                .on_click(move |_, window, cx| press(window, cx))
                .into_any_element(),
        )
    }

    /// All of them, or why there is none.
    pub(super) fn tasks_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if let Some(none) = self.none_fits(cx) {
            return self.nothing(none, cx);
        }
        let lines = self.tasks.level.as_ref().map(|level| level.lines.clone());
        let lines = std::rc::Rc::new(lines.unwrap_or_default());
        let by_day = matches!(lines.first(), Some(Line::Head(_)));
        let list = uniform_list(
            "launcher-tasks",
            lines.len(),
            cx.processor(move |this, range: Range<usize>, _, cx| {
                let shown = lines.get(range).unwrap_or_default();
                let line = |line: &Line| match line {
                    Line::Head(name) => Some(KeptDay(name.clone()).into_any_element()),
                    Line::Row(i) => this.task_row(*i, by_day, cx),
                };
                shown.iter().filter_map(line).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.tasks.list)
        .size_full()
        .pb(pad());
        div()
            .flex_1()
            .min_h_0()
            .px(pad())
            .when(by_day, |el| el.mt(-space::s12()))
            .child(list)
            .into_any_element()
    }

    /// What can be done with the chosen one.
    pub(super) fn task_deeds(&self, cx: &mut Context<Self>) -> gpui::Div {
        let chosen = self.chosen().map(|found| found.what.clone());
        let mut left = Vec::with_capacity(3);
        let mut right = None;
        match chosen {
            Some(What::Task(id)) => {
                let done = Do {
                    id: "do-done",
                    name: self.verb(&What::Task(id)).into(),
                    sign: Sign::Tick,
                    keys: "↩".into(),
                    press: self.press(cx, move |this, _, cx| {
                        this.tick_task(id, !this.is_ticked(id), cx);
                    }),
                };
                left.push(done.into_any_element());
                let later = Do {
                    id: "do-later",
                    name: "Tomorrow".into(),
                    sign: Sign::Clock,
                    keys: keys("⇧↩", "Shift ↩"),
                    press: self.press(cx, move |this, _, cx| this.put_off(id, cx)),
                };
                left.push(later.into_any_element());
                let open = Do {
                    id: "do-open",
                    name: "Open".into(),
                    sign: Sign::Open,
                    keys: keys("⌘O", "Ctrl O"),
                    press: self.press(cx, |this, window, cx| this.open_there(window, cx)),
                };
                left.push(open.into_any_element());
                right = self.more_deed(cx);
            }
            Some(What::NewTask(_)) => {
                let add = Do {
                    id: "do-add",
                    name: "Add".into(),
                    sign: Sign::Add,
                    keys: "↩".into(),
                    press: self.press(cx, |this, window, cx| this.add_written(window, cx)),
                };
                left.push(add.into_any_element());
            }
            _ => {
                let back = Do {
                    id: "do-back",
                    name: "Back".into(),
                    sign: Sign::Back,
                    keys: "Esc".into(),
                    press: self.press(cx, |this, window, cx| this.leave_tasks(window, cx)),
                };
                left.push(back.into_any_element());
            }
        }
        foot(left, self.told(cx).or(right), cx)
    }

    /// Opens a note or a task large, in the window.
    pub(super) fn open_there(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let what = self.chosen().map(|found| found.what.clone());
        if let Some(what @ (What::Note(_) | What::Task(_))) = what {
            self.deed(Deed::Go(what), window, cx);
        }
    }
}
