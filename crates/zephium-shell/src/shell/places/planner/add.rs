//! Writing a task: its words, and what is known of it under them. What is
//! pressed there holds against what the words say, until they say it anew.
use super::super::{act, act_at};
use super::*;
use crate::shell::menu::Subject;
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, Pixels, SharedString, StatefulInteractiveElement, Styled,
};
use zephium_core::tasks::Repeat;
use zephium_ui::{
    parts::{
        adding::{Adding, Fact, Field},
        beside::{dot, Day, Days, Find},
        inline, Button, ButtonKind, ButtonSize, StandMark, Typed as _, Weight,
    },
    sign::{Glyph, Sign},
    tokens::{radius, size, space, text, ActiveLook as _, People},
};

/// The task that is being written, for the menus that change a task.
pub(super) fn new() -> ResourceId {
    ResourceId::from(0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    Day,
    List,
    Priority,
}

/// What was pressed for it. The outer is whether anything was, the inner what.
#[derive(Clone, Debug, Default)]
pub(super) struct Chosen {
    day: Option<Option<Date>>,
    someday: bool,
    time: Option<Option<String>>,
    repeat: Option<Option<Repeat>>,
    list: Option<Option<ResourceId>>,
    priority: Option<Priority>,
    deadline: Option<Option<Date>>,
    minutes: Option<Option<u32>>,
    /// The part of its list, and the column of the board.
    pub(super) heading: Option<String>,
    pub(super) state: Option<p::TaskState>,
    /// What unfolded last, so that it is still there while it folds.
    last: Option<Part>,
}

impl Chosen {
    /// It was added, and nothing is chosen for the next.
    pub(super) fn over(&self) -> Self {
        Self {
            last: self.last,
            ..Self::default()
        }
    }
}

/// More lists than these are scrolled.
const LISTS: usize = 6;

fn line() -> Pixels {
    size::menu_row()
}

impl Planner {
    /// What is written, with what was pressed, and where it goes by itself.
    pub(super) fn meant(&self, w: Option<&Written>, today: Date) -> Written {
        let mut w = w.cloned().unwrap_or_default();
        let c = &self.chosen;
        if let Some(day) = c.day {
            (w.due, w.later) = (day, false);
        }
        if let Some(time) = &c.time {
            w.time.clone_from(time);
        }
        if let Some(repeat) = c.repeat {
            w.repeat = repeat;
        }
        if c.someday {
            w = Written {
                later: true,
                due: None,
                time: None,
                repeat: None,
                ..w
            };
        }
        w.priority = c.priority.unwrap_or(w.priority);
        w.deadline = c.deadline.unwrap_or(w.deadline);
        w.duration = c.minutes.unwrap_or(w.duration);
        if w.due.is_none() && !w.later && c.day.is_none() {
            (w.due, w.later) = match self.list {
                _ if w.time.is_some() || w.repeat.is_some() => (Some(today), false),
                List::Today => (Some(today), false),
                List::Upcoming => (today.add_days(1), false),
                List::Someday => (None, true),
                _ => (None, false),
            };
        }
        w.list = c.list.unwrap_or(w.list.or(match self.list {
            List::Project(id) => Some(id),
            _ => None,
        }));
        w
    }

    /// Words that say something anew are newer than what was pressed.
    fn words_win(&mut self, old: Option<&Written>, new: Option<&Written>) {
        let Some(new) = new else { return };
        let empty = Written::default();
        let old = old.unwrap_or(&empty);
        let c = &mut self.chosen;
        if new.due.is_some() && new.due != old.due || new.later && !old.later {
            (c.day, c.someday) = (None, false);
        }
        if new.time.is_some() && new.time != old.time {
            c.time = None;
        }
        if new.repeat.is_some() && new.repeat != old.repeat {
            c.repeat = None;
        }
        if new.list.is_some() && new.list != old.list {
            c.list = None;
        }
        if new.priority != Priority::None && new.priority != old.priority {
            c.priority = None;
        }
    }

    /// The name of a list and the colour it is told by.
    pub(super) fn list_named(&self, id: Option<ResourceId>) -> Option<(SharedString, gpui::Hsla)> {
        let list = self.projects.iter().find(|p| Some(p.id) == id)?;
        Some((list.title.clone().into(), People::of(list.ink)))
    }
}

impl Shell {
    /// Where a task is written, made when it is first needed.
    pub(in crate::shell::places) fn start_words(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.places.planner.words.is_some() {
            return;
        }
        let words = cx.new(|cx| {
            TextareaState::new(w, cx)
                .placeholder("Add a task")
                .auto_grow(1, 5)
                .submit_on_enter(true)
        });
        let sub = cx.subscribe_in(&words, w, |s, words, event: &InputEvent, w, cx| {
            let plan = &s.places.planner;
            if plan.words.as_ref().is_none_or(|(ours, _)| ours != words) {
                return;
            }
            match event {
                InputEvent::Change => {
                    let old = s.places.hands.tasks.written.clone();
                    s.read_line(At::Tasks, cx);
                    let new = s.places.hands.tasks.written.clone();
                    s.places.planner.words_win(old.as_ref(), new.as_ref());
                    cx.notify();
                }
                InputEvent::PressEnter { secondary, .. } => s.write_task(*secondary, w, cx),
                InputEvent::Focus => {
                    s.places.hands.tasks.cursor = None;
                    cx.notify();
                }
                InputEvent::Blur => cx.notify(),
            }
        });
        self.places.planner.words = Some((words, sub));
    }

    /// Takes what a menu or an unfolded part says about the task being
    /// written.
    pub(super) fn choose_part(&mut self, change: Change, cx: &mut Context<Self>) {
        let today = self.today();
        let c = &mut self.places.planner.chosen;
        let mut folds = false;
        match change {
            Change::Day(day) | Change::Schedule(day, _) => {
                (c.day, c.someday) = (Some(day), false);
                if day.is_none() {
                    (c.time, c.repeat) = (Some(None), Some(None));
                }
            }
            Change::Someday => {
                (c.someday, c.day) = (true, Some(None));
                folds = true;
            }
            Change::Time(time) => {
                if time.is_some() && (c.someday || c.day == Some(None)) {
                    (c.day, c.someday) = (Some(Some(today)), false);
                }
                c.time = Some(time);
            }
            Change::Repeat(repeat) => {
                if repeat.is_some() && (c.someday || c.day == Some(None)) {
                    (c.day, c.someday) = (Some(Some(today)), false);
                }
                c.repeat = Some(repeat);
            }
            Change::Project(list, heading) => {
                (c.list, c.heading) = (Some(list), heading);
                folds = true;
            }
            Change::Priority(priority) => {
                c.priority = Some(priority);
                folds = true;
            }
            Change::MoveTo(state) => {
                c.state = Some(state).filter(|s| *s != p::TaskState::Ready);
            }
            Change::Deadline(day) => c.deadline = Some(day),
            Change::Duration(minutes) => c.minutes = Some(minutes),
            _ => {}
        }
        if folds {
            self.places.planner.unfolded = None;
        }
        cx.notify();
    }

    fn turn_part(&mut self, part: Part, w: &mut Window, cx: &mut Context<Self>) {
        let plan = &mut self.places.planner;
        let open = plan.unfolded != Some(part);
        plan.unfolded = open.then_some(part);
        plan.chosen.last = Some(part);
        self.focus_line(At::Tasks, w, cx);
        cx.notify();
    }

    /// Nothing is chosen any more. Whether something was.
    pub(in crate::shell::places) fn pick_none(&mut self, cx: &mut Context<Self>) -> bool {
        let some = !std::mem::take(&mut self.places.planner.selected).is_empty();
        if some {
            cx.notify();
        }
        some
    }

    #[cfg(test)]
    pub(in crate::shell) fn write_a_task(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.focus_line(At::Tasks, w, cx)
    }

    #[cfg(test)]
    pub(in crate::shell) fn press_part(
        &mut self,
        part: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let part = match part {
            "day" => Part::Day,
            "list" => Part::List,
            _ => Part::Priority,
        };
        self.turn_part(part, w, cx)
    }

    /// Folds what was unfolded under the words.
    pub(in crate::shell::places) fn fold_part(&mut self, cx: &mut Context<Self>) -> bool {
        let folded = self.places.planner.unfolded.take().is_some();
        if folded {
            cx.notify();
        }
        folded
    }

    /// The piece a task is written in. A search and the name of a list are
    /// written in its place.
    pub(super) fn render_add(
        &mut self,
        short: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.places.planner.command.is_some() {
            return self.asked_line(window, cx);
        }
        self.start_words(window, cx);
        let Some(words) = self.places.planner.words().cloned() else {
            return div().into_any_element();
        };
        let look = cx.look();
        let raw = words.read(cx).value();
        let writes = gpui::Focusable::focus_handle(words.read(cx), cx).is_focused(window);
        let hand = &self.places.hands.tasks;
        let marks = hand.written.as_ref().map(|w| w.marks.clone());
        let plan = &self.places.planner;
        let many = plan.paste.len();
        let step = if short {
            text::about()
        } else {
            text::reading()
        };
        let field = div()
            .relative()
            // From the end of the words one goes on to the list.
            .capture_action(cx.listener(|s, _: &inline::MoveDown, w, cx| {
                let end = s.places.planner.words().is_some_and(|words| {
                    let words = words.read(cx);
                    words.cursor() == words.value().len()
                });
                if end {
                    s.focus_at(At::Tasks, w, cx);
                    s.plan_move(1, false, cx);
                    cx.stop_propagation();
                }
            }))
            .capture_key_down(cx.listener(|s, e, w, cx| s.compose_key(e, w, cx)))
            .child(inline::written(&words, "Add a task", step))
            .child(inline::understood(&words, marks.unwrap_or_default()));
        let end = if raw.trim().is_empty() && many == 0 {
            let hears = self.hears();
            let name = if hears { "Stop dictating" } else { "Dictate" };
            Button::icon("dictate-task", Sign::Speak, name)
                .kind(ButtonKind::Bare)
                .size(ButtonSize::Small)
                .on(hears)
                .on_press(act(cx, |s, w, cx| {
                    s.focus_line(At::Tasks, w, cx);
                    s.toggle_voice(w, cx);
                }))
        } else if many > 0 {
            Button::new("add-lines", format!("Add {many} tasks"))
                .kind(ButtonKind::Main)
                .size(ButtonSize::Small)
                .on_press(act(cx, |s, w, cx| s.submit_plan(w, cx)))
        } else {
            Button::icon("add", Sign::Return, "Add it")
                .kind(ButtonKind::Main)
                .size(ButtonSize::Small)
                .help_keys(if cfg!(windows) { "Enter" } else { "↩" })
                .on_press(act(cx, |s, w, cx| {
                    s.write_task(false, w, cx);
                    s.focus_line(At::Tasks, w, cx);
                }))
        };
        let part = plan.unfolded.or(plan.chosen.last);
        let open = plan.unfolded.is_some();
        let meant = plan.meant(hand.written.as_ref(), self.today());
        let more = self.said_besides(&meant);
        let mut piece = Adding::new("adding", field)
            .writes(writes)
            .fields(self.fields(&meant, short, cx))
            .end(end)
            .on_focus(act(cx, |s, w, cx| s.focus_line(At::Tasks, w, cx)));
        if !more.is_empty() {
            piece = piece.below(
                div()
                    .px(space::s12())
                    .pb(space::s8())
                    .step(text::small())
                    .figures()
                    .text_color(look.ink.secondary)
                    .child(more),
            );
        }
        // It is there while nothing is unfolded, or it could not grow.
        {
            let (height, content) = match part {
                Some(Part::Day) => self.part_day(&meant, cx),
                Some(Part::List) => self.part_list(&meant, cx),
                Some(Part::Priority) => self.part_priority(&meant, cx),
                None => (gpui::px(0.), div().into_any_element()),
            };
            let content = div()
                .id("add-part")
                .flex_none()
                .h(height)
                .px(space::s6())
                .occlude()
                .child(content);
            piece = piece.unfolds(open, height, content);
        }
        piece.into_any_element()
    }

    /// The line a search or a name is written on.
    fn asked_line(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let line = self.line(At::Tasks, "", Self::write_task, window, cx);
        let finds = self.places.planner.command == Some("/");
        let sign = if finds { Sign::Search } else { Sign::Rename };
        div()
            .capture_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                if e.keystroke.key == "down" && !e.keystroke.modifiers.modified() {
                    s.focus_at(At::Tasks, w, cx);
                    s.plan_move(1, false, cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                Find::new(&line, if finds { "Find a task" } else { "Name" })
                    .sign(sign)
                    .end(
                        Button::icon("end-command", Sign::Close, "Cancel")
                            .kind(ButtonKind::Bare)
                            .size(ButtonSize::Small)
                            .help_keys("Esc")
                            .on_press(act(cx, |s, w, cx| {
                                s.cancel_command(cx);
                                s.focus_at(At::Tasks, w, cx);
                                cx.notify();
                            })),
                    ),
            )
            .into_any_element()
    }

    /// What was understood and has no field of its own.
    fn said_besides(&self, w: &Written) -> String {
        let today = self.today();
        let mut said = Vec::new();
        said.extend(
            w.deadline
                .map(|d| format!("By {}", words::say_day(d, today))),
        );
        said.extend(w.duration.map(menus::say_minutes));
        said.extend(w.labels.iter().map(|l| format!("#{l}")));
        if self.places.hands.tasks.to_agent {
            said.push("An agent does it".into());
        }
        said.join("  ·  ")
    }

    /// Always in the same order: a field never moves while one writes.
    fn fields(&self, w: &Written, short: bool, cx: &Context<Self>) -> Vec<AnyElement> {
        let today = self.today();
        let plan = &self.places.planner;
        let bare = plan.meant(None, today);
        let c = &plan.chosen;
        let on = |part: Part| plan.unfolded == Some(part);
        let turn = |part: Part| act(cx, move |s, w, cx| s.turn_part(part, w, cx));
        let said = self.places.hands.tasks.written.as_ref();

        let day = match (&w.repeat, w.due) {
            (Some(repeat), _) => words::say_repeat(repeat),
            (_, Some(day)) => words::say_day(day, today),
            _ if w.later => "Someday".into(),
            _ => "No day".into(),
        };
        let day = match &w.time {
            Some(time) => format!("{day} {time}"),
            None => day,
        };
        let known = c.day.is_some()
            || said.is_some_and(|s| s.due.is_some() || s.later)
            || (w.due, &w.time, &w.repeat) != (bare.due, &bare.time, &bare.repeat);
        let sign = if w.repeat.is_some() {
            Sign::Reload
        } else {
            Sign::Calendar
        };
        let mut fields = vec![Field::new("add-day", sign, "Day", day)
            .known(known)
            .on(on(Part::Day))
            .on_press(turn(Part::Day))
            .into_any_element()];

        let list = plan.list_named(w.list);
        let lead = list.as_ref().map(|(_, ink)| {
            let side = size::icon_s();
            let middle = div().flex().size(side).items_center().justify_center();
            middle.child(dot(*ink)).into_any_element()
        });
        let name = list.map_or_else(|| "Inbox".into(), |(name, _)| name);
        fields.push(
            Field::new("add-list", Sign::Inbox, "List", name)
                .lead(lead)
                .known(w.list.is_some())
                .gives()
                .on(on(Part::List))
                .on_press(turn(Part::List))
                .into_any_element(),
        );

        let level = menus::level(w.priority);
        let name = match level {
            0 => "Priority",
            _ => menus::say_priority(w.priority),
        };
        fields.push(
            Field::new("add-priority", Sign::Bars, "Priority", name)
                .lead((level > 0).then(|| Weight::new(level).into_any_element()))
                .known(level > 0)
                .short(short)
                .on(on(Part::Priority))
                .on_press(turn(Part::Priority))
                .into_any_element(),
        );

        let state = lines::STATES
            .iter()
            .find(|(state, _)| Some(*state) == c.state);
        fields.extend(state.map(|(state, name)| {
            let mark = StandMark::new(draw::stand(*state, false));
            Field::new("add-state", Sign::Task, "Status", *name)
                .lead(Some(mark.into_any_element()))
                .known(true)
                .on_press(act(cx, |s, _, cx| {
                    s.places.planner.chosen.state = None;
                    cx.notify();
                }))
                .into_any_element()
        }));

        if let Some(card) = plan.card.or(self.front_page()) {
            let with = plan.card.is_some();
            let mark = with.then(|| self.mark_of(card, size::icon_s(), cx));
            let name = if plan.quote.is_empty() {
                "This page"
            } else {
                "This page and its words"
            };
            fields.push(
                Field::new("add-page", Sign::Page, "Keep this page with it", name)
                    .lead(mark)
                    .known(with)
                    .short(short)
                    .on_press(act(cx, move |s, w, cx| {
                        let plan = &mut s.places.planner;
                        plan.selection = None;
                        plan.quote.clear();
                        plan.card = plan.card.is_none().then_some(card);
                        s.focus_line(At::Tasks, w, cx);
                    }))
                    .into_any_element(),
            );
        }
        let agent = self.places.hands.tasks.to_agent;
        if said.is_some() && (agent || self.others_help()) {
            fields.push(
                Field::new(
                    "to-agent",
                    Sign::Agent,
                    "Give to an agent",
                    "Give to an agent",
                )
                .known(agent)
                .short(short)
                .on_press(act(cx, |s, w, cx| {
                    s.places.hands.tasks.to_agent = !s.places.hands.tasks.to_agent;
                    s.focus_line(At::Tasks, w, cx);
                }))
                .into_any_element(),
            );
        }
        fields
    }

    /// The seven days from `first` on, and how full each is.
    pub(super) fn days_from(&self, first: Date) -> Vec<Day> {
        let today = self.today();
        let counts = &self.places.planner.counts.days;
        let days = (0..7).filter_map(|n| first.add_days(n));
        days.map(|day| {
            let count = counts.iter().find(|(d, _)| *d == day).map_or(0, |d| d.1);
            let tasks = match count {
                0 => String::new(),
                1 => ", 1 task".into(),
                n => format!(", {n} tasks"),
            };
            Day {
                key: day.epoch_days(),
                letter: words::weekday_letter(day.weekday()).into(),
                number: day.day(),
                spoken: format!("{}{tasks}", words::say_whole_day(day)).into(),
                full: count.div_ceil(2).min(3) as u8,
                today: day == today,
            }
        })
        .collect()
    }

    fn part_day(&self, w: &Written, cx: &Context<Self>) -> (Pixels, AnyElement) {
        let today = self.today();
        let id = new();
        let pick = cx.weak_entity();
        let days = Days::new(
            "add-days",
            self.days_from(today),
            w.due.map(|d| d.epoch_days()),
            move |key, _, cx| {
                let _ = pick.update(cx, |s, cx| {
                    let day = today.add_days(key - today.epoch_days());
                    s.choose_part(Change::Day(day), cx)
                });
            },
        );
        let fact = |menu: TaskMenu, name: &'static str, said: String, quiet: bool, sign: Sign| {
            let open = act_at(cx, move |s, _, w, cx| s.task_menu(menu, w, cx));
            let fact = Fact::new(menu.key(), name, said, open)
                .sign(sign, cx)
                .quiet(quiet)
                .on(self.menu_subject(cx) == Some(Subject::Task(menu)));
            self.spot(menu.key(), fact.into_any_element())
        };
        let at = w.time.clone().unwrap_or_else(|| "Any time".into());
        let again = w.repeat.as_ref();
        let again = again.map_or_else(|| "Never".into(), words::say_repeat);
        let other = TaskMenu::Day(id);
        let open = act_at(cx, move |s, _, w, cx| s.task_menu(other, w, cx));
        let other = self.spot(
            other.key(),
            Field::new("add-other-day", Sign::Calendar, "Pick a day", "Another day")
                .on_open(open)
                .into_any_element(),
        );
        let someday = Field::new(
            "add-someday",
            Sign::Moon,
            "No day, and never late",
            "Someday",
        )
        .known(w.later)
        .on_press(act(cx, |s, w, cx| {
            s.choose_part(Change::Someday, cx);
            s.focus_line(At::Tasks, w, cx);
        }));
        let content = div()
            .flex()
            .flex_col()
            .pt(space::s2())
            .child(days)
            .child(div().h(space::s4()))
            .child(fact(
                TaskMenu::Time(id),
                "At",
                at,
                w.time.is_none(),
                Sign::Clock,
            ))
            .child(fact(
                TaskMenu::Repeat(id),
                "Repeat",
                again,
                w.repeat.is_none(),
                Sign::Reload,
            ))
            .child(
                div()
                    .flex()
                    .gap(space::s4())
                    .pt(space::s4())
                    .child(other)
                    .child(someday),
            );
        let height = Days::height() + Fact::height() * 2. + size::control_s() + space::s16();
        (height, content.into_any_element())
    }

    /// One of a few to choose from.
    fn add_choice(
        &self,
        id: impl Into<gpui::ElementId>,
        lead: AnyElement,
        name: SharedString,
        on: bool,
        change: Change,
        cx: &Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        div()
            .id(id.into())
            .role(gpui::Role::Button)
            .aria_label(name.clone())
            .aria_selected(on)
            .tab_index(0)
            .focus_visible(|el| el.shadow(look.focus_shadow()))
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8())
            .h(line())
            .px(space::s8())
            .rounded(radius::row())
            .cursor_pointer()
            .hover(|el| el.bg(look.fill.quiet_on))
            .step(text::body())
            .child(
                div()
                    .flex()
                    .flex_none()
                    .w(size::icon_s())
                    .justify_center()
                    .child(lead),
            )
            .child(div().flex_1().min_w_0().one_line().child(name))
            .when(on, |el| {
                el.child(
                    Glyph::new(Sign::Tick)
                        .size(size::icon_s())
                        .color(look.ink.secondary),
                )
            })
            .on_click(cx.listener(move |s, _, w, cx| {
                s.choose_part(change.clone(), cx);
                s.focus_line(At::Tasks, w, cx);
            }))
            .into_any_element()
    }

    fn part_list(&self, w: &Written, cx: &Context<Self>) -> (Pixels, AnyElement) {
        let look = cx.look();
        let lists = &self.places.planner.projects;
        let glyph = |sign: Sign| {
            let glyph = Glyph::new(sign).size(size::icon_s());
            glyph.color(look.ink.secondary).into_any_element()
        };
        let inbox = self.add_choice(
            "add-to-inbox",
            glyph(Sign::Inbox),
            "Inbox".into(),
            w.list.is_none(),
            Change::Project(None, None),
            cx,
        );
        let rows = lists.iter().enumerate().map(|(i, list)| {
            self.add_choice(
                ("add-to", i),
                dot(People::of(list.ink)).into_any_element(),
                list.title.clone().into(),
                w.list == Some(list.id),
                Change::Project(Some(list.id), None),
                cx,
            )
        });
        let rows: Vec<_> = rows.collect();
        let seen = (rows.len() + 1).min(LISTS);
        let height = line() * seen as f32;
        let content = div()
            .id("add-lists")
            .flex()
            .flex_col()
            .h(height)
            .overflow_y_scroll()
            .child(inbox)
            .children(rows);
        (height + space::s6(), content.into_any_element())
    }

    fn part_priority(&self, w: &Written, cx: &Context<Self>) -> (Pixels, AnyElement) {
        let rows = [
            (Priority::Urgent, "4"),
            (Priority::High, "3"),
            (Priority::Medium, "2"),
            (Priority::Low, "1"),
            (Priority::None, "0"),
        ]
        .map(|(priority, _)| {
            let level = menus::level(priority);
            self.add_choice(
                ("add-level", usize::from(level)),
                Weight::new(level).into_any_element(),
                menus::say_priority(priority).into(),
                w.priority == priority,
                Change::Priority(priority),
                cx,
            )
        });
        let height = line() * rows.len() as f32 + space::s6();
        let content = div().flex().flex_col().children(rows);
        (height, content.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_pressed_holds_until_the_words_say_it_anew() {
        let today: Date = "2026-12-22".parse().unwrap();
        let mut plan = Planner::default();
        let read = |plan: &mut Planner, old: Option<&Written>, text: &str| {
            let new = plan.read(text, today);
            plan.words_win(old, Some(&new));
            new
        };
        assert_eq!(plan.meant(None, today).due, Some(today));
        let first = read(&mut plan, None, "Call Ada tomorrow, high");
        assert_eq!(plan.meant(Some(&first), today).due, today.add_days(1));

        plan.chosen.day = Some(today.add_days(4));
        plan.chosen.priority = Some(Priority::None);
        // A letter more in the name takes nothing back.
        let next = read(&mut plan, Some(&first), "Call Adam tomorrow, high");
        let meant = plan.meant(Some(&next), today);
        assert_eq!(meant.due, today.add_days(4));
        assert_eq!(meant.priority, Priority::None);
        let last = read(&mut plan, Some(&next), "Call Adam in 2 days, high");
        assert_eq!(plan.meant(Some(&last), today).due, today.add_days(2));

        // No day is a choice too, and a list gives itself.
        plan.chosen.day = Some(None);
        assert_eq!(plan.meant(Some(&last), today).due, None);
        plan.chosen = Default::default();
        plan.list = List::Project(7.into());
        let meant = plan.meant(None, today);
        assert_eq!((meant.due, meant.list), (None, Some(7.into())));
        plan.list = List::Someday;
        assert!(plan.meant(None, today).later);
    }
}
