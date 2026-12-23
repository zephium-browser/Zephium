//! What can be done with a task, and with its list: the same menus from a
//! row, from an open task and from the keyboard.
use super::*;
use crate::shell::menu::Subject;
use gpui::{IntoElement as _, SharedString};
use zephium_core::tasks::{Repeat, RepeatFrom, RepeatUnit};
use zephium_ui::{
    parts::{Menu, MenuItem, Month, MonthDay, StandMark, Weight},
    sign::Sign,
    tokens::{size, space},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::shell) enum TaskMenu {
    /// Everything about one task, or about those that are chosen.
    Task(ResourceId),
    State(ResourceId),
    Day(ResourceId),
    Deadline(ResourceId),
    Length(ResourceId),
    Project(ResourceId),
    Priority(ResourceId),
    Labels(ResourceId),
    /// Whose it is.
    Who(ResourceId),
    /// What is not said about it yet.
    Add(ResourceId),
    /// The lists there are.
    Lists,
    /// What can be done with the list itself.
    List,
}

/// The six weeks a month is drawn in.
pub(in crate::shell::places) fn planner_month(of: Date) -> Vec<Date> {
    let first = of.add_days(1 - i32::from(of.day())).unwrap_or(of);
    let before = (7 + first.weekday() - week_start()) % 7;
    let days = (0..42).filter_map(|n| first.add_days(n - i32::from(before)));
    days.collect()
}

pub(in crate::shell::places) fn week_letters() -> [SharedString; 7] {
    std::array::from_fn(|n| words::weekday_letter((week_start() + n as u8) % 7).into())
}

impl TaskMenu {
    /// Where it comes from in an open task or a list's head.
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Task(_) => "task-more",
            Self::State(_) => "task-state",
            Self::Day(_) => "task-day",
            Self::Deadline(_) => "task-deadline",
            Self::Length(_) => "task-length",
            Self::Project(_) => "task-project",
            Self::Priority(_) => "task-priority",
            Self::Labels(_) => "task-labels",
            Self::Who(_) => "task-who",
            Self::Add(_) => "task-add",
            Self::Lists => "task-lists",
            Self::List => "list-more",
        }
    }
    fn task(self) -> Option<ResourceId> {
        match self {
            Self::Task(id)
            | Self::State(id)
            | Self::Day(id)
            | Self::Deadline(id)
            | Self::Length(id)
            | Self::Project(id)
            | Self::Priority(id)
            | Self::Add(id)
            | Self::Who(id)
            | Self::Labels(id) => Some(id),
            Self::Lists | Self::List => None,
        }
    }
}

pub(super) fn level(priority: Priority) -> u8 {
    match priority {
        Priority::None => 0,
        Priority::Low => 1,
        Priority::Medium => 2,
        Priority::High => 3,
        Priority::Urgent => 4,
    }
}

pub(super) fn say_priority(priority: Priority) -> &'static str {
    match priority {
        Priority::None => "No priority",
        Priority::Low => "Low",
        Priority::Medium => "Medium",
        Priority::High => "High",
        Priority::Urgent => "Urgent",
    }
}

pub(super) fn say_minutes(m: u32) -> String {
    match (m / 60, m % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m}"),
    }
}

/// What a menu says about the task it is for.
#[derive(Default)]
pub(super) struct About {
    state: p::TaskState,
    pub due: Option<Date>,
    pub time: Option<String>,
    deadline: Option<Date>,
    repeat: Option<Repeat>,
    someday: bool,
    project: Option<ResourceId>,
    priority: Priority,
    labels: Vec<String>,
    minutes: Option<u32>,
    /// An agent can take it.
    free: bool,
}

impl About {
    /// It can be given to somebody.
    pub(super) fn free(&self) -> bool {
        self.free && self.repeat.is_none()
    }
}

impl Shell {
    /// Opens a menu under what it is about.
    pub(in crate::shell) fn task_menu(
        &mut self,
        menu: TaskMenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let plan = &mut self.places.planner;
        plan.month = None;
        self.find_coders(cx);
        let plan = &mut self.places.planner;
        let spots = plan.spots.borrow();
        let add = menu.task().map(TaskMenu::Add);
        let under = spots.get(menu.key());
        let under = under.or_else(|| spots.get(add?.key())).filter(|_| {
            menu.task().is_none()
                || plan
                    .editor
                    .as_ref()
                    .is_some_and(|e| Some(e.task.id) == menu.task())
        });
        let at = match (under, spots.get("row")) {
            (Some(spot), _) => spot.bottom_left() + gpui::point(gpui::px(0.), space::s4()),
            (None, Some(row)) => {
                gpui::point(row.left() + size::mark() + space::s12() * 2., row.bottom())
            }
            (None, None) => window.mouse_position(),
        };
        drop(spots);
        self.open_menu(Subject::Task(menu), at, window, cx);
    }

    fn close_task_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(menu) = &self.menu {
            let flyout = menu.flyout.clone();
            flyout.update(cx, |flyout, cx| flyout.close(window, cx));
        }
    }

    pub(super) fn about(&self, id: ResourceId) -> Option<About> {
        let plan = &self.places.planner;
        let row = plan.rows().iter().find(|r| r.id == id);
        if let Some(e) = plan.editor.as_ref().filter(|e| e.task.id == id) {
            let t = &e.task;
            return Some(About {
                state: t.state,
                due: t.due,
                time: t.due_time.clone(),
                deadline: t.deadline,
                repeat: t.repeat,
                someday: t.plan.someday,
                project: t.project,
                priority: t.plan.priority,
                labels: t.plan.labels.clone(),
                minutes: t.plan.duration,
                free: row.is_some_and(|r| r.run.is_none()) && t.state == p::TaskState::Ready,
            });
        }
        let t = row?;
        Some(About {
            state: t.state,
            due: t.due,
            time: t.time.clone(),
            deadline: t.deadline,
            repeat: None,
            someday: t.someday,
            project: t.project,
            priority: t.priority,
            labels: t.labels.clone(),
            minutes: t.duration,
            free: t.run.is_none() && t.state == p::TaskState::Ready,
        })
    }

    pub(in crate::shell) fn render_task_menu(
        &self,
        menu: TaskMenu,
        cx: &Context<Self>,
    ) -> Option<Menu> {
        match menu {
            TaskMenu::Lists => return Some(self.lists_menu(cx)),
            TaskMenu::List => return Some(self.list_menu(cx)),
            _ => {}
        }
        let id = menu.task()?;
        let t = self.about(id)?;
        Some(match menu {
            TaskMenu::State(_) => self.state_menu(id, &t, cx),
            TaskMenu::Day(_) => self.day_menu(id, &t, false, cx),
            TaskMenu::Deadline(_) => self.day_menu(id, &t, true, cx),
            TaskMenu::Length(_) => self.length_menu(id, &t, cx),
            TaskMenu::Project(_) => self.project_menu(id, &t, cx),
            TaskMenu::Priority(_) => self.priority_menu(id, &t, cx),
            TaskMenu::Labels(_) => self.label_menu(id, &t, cx),
            TaskMenu::Who(_) => self.who_menu(super::who::Whose::Task(id), cx),
            TaskMenu::Add(_) => self.add_menu(id, &t, cx),
            _ => self.whole_task_menu(id, &t, cx),
        })
    }

    /// A line that changes the task.
    fn change_item(
        &self,
        key: impl Into<SharedString>,
        name: impl Into<SharedString>,
        id: ResourceId,
        change: Change,
        on: bool,
        cx: &Context<Self>,
    ) -> MenuItem {
        let item = self.item(key.into(), name, cx, move |s, _, cx| {
            s.change_tasks(id, change.clone(), cx)
        });
        if on {
            item.ticked()
        } else {
            item
        }
    }

    fn state_menu(&self, id: ResourceId, t: &About, cx: &Context<Self>) -> Menu {
        use p::TaskState::*;
        let item = |state: p::TaskState| {
            let on = t.state == state;
            let change = Change::MoveTo(state);
            self.change_item(
                draw::say_state(state),
                draw::say_state(state),
                id,
                change,
                on,
                cx,
            )
            .lead(StandMark::new(draw::stand(state, false)).size(size::icon_s()))
        };
        Menu::new("state-menu", size::menu_choices())
            .group(vec![item(Ready), item(Running), item(Waiting)])
            .group(vec![item(Done), item(Cancelled)])
    }

    fn day_menu(&self, id: ResourceId, t: &About, deadline: bool, cx: &Context<Self>) -> Menu {
        let today = self.today();
        let chosen = if deadline { t.deadline } else { t.due };
        let to = move |day: Option<Date>| {
            if deadline {
                Change::Deadline(day)
            } else {
                Change::Day(day)
            }
        };
        let ahead = |days: i32| today.add_days(days);
        // Saturday, and the Monday after this week.
        let weekday = i32::from(today.weekday());
        let mut days = vec![
            ("Today", ahead(0), Sign::Today),
            ("Tomorrow", ahead(1), Sign::Sunrise),
        ];
        if weekday < 4 {
            days.push(("This weekend", ahead(5 - weekday), Sign::Cup));
        }
        days.push(("Next week", ahead(7 - weekday), Sign::Calendar));
        let mut near: Vec<_> = days
            .into_iter()
            .map(|(name, day, sign)| {
                self.change_item(name, name, id, to(day), day.is_some() && day == chosen, cx)
                    .sign(sign)
                    .end(day.map(|d| draw::weekday(d, today)).unwrap_or_default())
            })
            .collect();
        if !deadline {
            near.push(
                self.change_item("someday", "Someday", id, Change::Someday, t.someday, cx)
                    .sign(Sign::Moon),
            );
        }
        if chosen.is_some() {
            let name = if deadline { "No deadline" } else { "No day" };
            near.push(
                self.change_item("no-day", name, id, to(None), false, cx)
                    .sign(Sign::Close),
            );
        }
        let mut menu = Menu::new("day-menu", Month::width() + size::menu_pad() * 2.).group(near);
        if !deadline {
            let time = t.time.clone();
            let at = time.clone().unwrap_or_else(|| "Any time".into());
            let hours = self
                .item("at", "At", cx, |_, _, _| {})
                .sign(Sign::Clock)
                .end(at)
                .opens(self.time_menu(id, time.as_deref(), cx));
            let again = t
                .repeat
                .as_ref()
                .map_or_else(|| "Never".into(), words::say_repeat);
            let again = self
                .item("again", "Repeat", cx, |_, _, _| {})
                .sign(Sign::Reload)
                .end(again)
                .opens(self.repeat_menu(id, t, cx));
            menu = menu.group(vec![hours, again]);
        }
        menu.foot(Month::height(), self.month(id, chosen, deadline, cx))
    }

    fn month(
        &self,
        id: ResourceId,
        chosen: Option<Date>,
        deadline: bool,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        let today = self.today();
        let shown = self.places.planner.month.or(chosen).unwrap_or(today);
        let first = shown.add_days(1 - i32::from(shown.day())).unwrap_or(shown);
        let taken: std::collections::HashSet<_> = self
            .places
            .planner
            .rows()
            .iter()
            .filter(|t| !t.state.closed())
            .filter_map(lines::day)
            .collect();
        let days = planner_month(shown)
            .into_iter()
            .map(|day| MonthDay {
                key: day.epoch_days(),
                number: day.day(),
                inside: day.month() == first.month(),
                past: day < today,
                today: day == today,
                chosen: Some(day) == chosen,
                taken: taken.contains(&day),
            })
            .collect();
        let (turn, pick) = (cx.weak_entity(), cx.weak_entity());
        Month::new(
            "month",
            words::say_month(first),
            week_letters(),
            days,
            move |by, _, cx| {
                let _ = turn.update(cx, |s, cx| {
                    s.places.planner.month = first.add_months(by, 1);
                    cx.notify();
                });
            },
            move |key, window, cx| {
                let _ = pick.update(cx, |s, cx| {
                    let day = today.add_days(key - today.epoch_days());
                    let change = if deadline {
                        Change::Deadline(day)
                    } else {
                        Change::Day(day)
                    };
                    s.close_task_menu(window, cx);
                    s.change_tasks(id, change, cx);
                });
            },
        )
        .into_any_element()
    }

    fn time_menu(&self, id: ResourceId, now: Option<&str>, cx: &Context<Self>) -> Menu {
        let hour = |h: u16| {
            let at = words::clock(h * 60);
            let on = now == Some(at.as_str());
            self.change_item(at.clone(), at.clone(), id, Change::Time(Some(at)), on, cx)
        };
        let never = self.change_item(
            "any-time",
            "Any time",
            id,
            Change::Time(None),
            now.is_none(),
            cx,
        );
        Menu::new("time-menu", size::menu_choices() * 0.7)
            .group(vec![never])
            .group((7..=22).map(hour).collect())
    }

    fn repeat_menu(&self, id: ResourceId, t: &About, cx: &Context<Self>) -> Menu {
        let day = t.due.unwrap_or(self.today());
        let every = |unit, weekdays, month_day| Repeat {
            every: 1,
            unit,
            weekdays,
            month_day,
            from: RepeatFrom::Due,
            until: None,
        };
        let item = |repeat: Repeat| {
            let name = words::say_repeat(&repeat);
            let on = t.repeat == Some(repeat);
            self.change_item(name.clone(), name, id, Change::Repeat(Some(repeat)), on, cx)
        };
        let never = self.change_item(
            "never",
            "Never",
            id,
            Change::Repeat(None),
            t.repeat.is_none(),
            cx,
        );
        Menu::new("repeat-menu", size::menu_choices())
            .group(vec![never])
            .group(vec![
                item(every(RepeatUnit::Day, 0, None)),
                item(every(RepeatUnit::Week, words::WORKDAYS, None)),
                item(every(RepeatUnit::Week, 1 << day.weekday(), None)),
                item(every(RepeatUnit::Month, 0, Some(day.day()))),
                item(every(RepeatUnit::Year, 0, None)),
            ])
    }

    fn length_menu(&self, id: ResourceId, t: &About, cx: &Context<Self>) -> Menu {
        let item = |m: u32| {
            let name = say_minutes(m);
            let on = t.minutes == Some(m);
            self.change_item(name.clone(), name, id, Change::Duration(Some(m)), on, cx)
        };
        let menu = Menu::new("length-menu", size::menu_choices() * 0.7).group(
            [5, 15, 30, 45, 60, 90, 120, 180, 240]
                .into_iter()
                .map(item)
                .collect(),
        );
        if t.minutes.is_none() {
            return menu;
        }
        menu.group(vec![self.change_item(
            "no-length",
            "Not known",
            id,
            Change::Duration(None),
            false,
            cx,
        )])
    }

    fn priority_menu(&self, id: ResourceId, t: &About, cx: &Context<Self>) -> Menu {
        let item = |(priority, key): (Priority, &'static str)| {
            let name = say_priority(priority);
            let on = t.priority == priority;
            self.change_item(name, name, id, Change::Priority(priority), on, cx)
                .lead(Weight::new(level(priority)))
                .keys(key)
        };
        Menu::new("priority-menu", size::menu_choices()).group(
            [
                (Priority::Urgent, "4"),
                (Priority::High, "3"),
                (Priority::Medium, "2"),
                (Priority::Low, "1"),
                (Priority::None, "0"),
            ]
            .map(item)
            .into(),
        )
    }

    fn project_menu(&self, id: ResourceId, t: &About, cx: &Context<Self>) -> Menu {
        let projects = &self.places.planner.projects;
        let mut menu = Menu::new("project-menu", size::menu_wide());
        let mut items = Vec::new();
        for project in projects {
            let on = t.project == Some(project.id);
            let change = Change::Project(Some(project.id), None);
            let key = format!("to-{}", project.id);
            let mut item = self
                .change_item(key.clone(), project.title.clone(), id, change, on, cx)
                .sign(Sign::Folder);
            if !project.headings.is_empty() {
                let mut inside = vec![self.change_item(
                    format!("{key}-top"),
                    "Under no heading",
                    id,
                    Change::Project(Some(project.id), None),
                    false,
                    cx,
                )];
                inside.extend(project.headings.iter().map(|h| {
                    let change = Change::Project(Some(project.id), Some(h.clone()));
                    self.change_item(format!("{key}-{h}"), h.clone(), id, change, false, cx)
                }));
                item = item.opens(Menu::new("heading-menu", size::menu_choices()).group(inside));
            }
            items.push(item);
        }
        if !items.is_empty() {
            menu = menu.group(items);
        }
        let mut more = vec![self
            .item("new-project", "New project", cx, |s, w, cx| {
                s.run_command("project", w, cx)
            })
            .sign(Sign::Add)];
        if t.project.is_some() {
            let change = Change::Project(None, None);
            more.push(
                self.change_item("no-project", "No project", id, change, false, cx)
                    .sign(Sign::Close),
            );
        }
        menu.group(more)
    }

    fn label_menu(&self, id: ResourceId, t: &About, cx: &Context<Self>) -> Menu {
        let mut known: Vec<String> = self
            .places
            .planner
            .rows()
            .iter()
            .flat_map(|t| t.labels.iter().cloned())
            .chain(t.labels.iter().cloned())
            .collect();
        known.sort();
        known.dedup();
        let mut menu = Menu::new("label-menu", size::menu_choices());
        if !known.is_empty() {
            menu = menu.group(
                known
                    .into_iter()
                    .map(|label| {
                        let on = t.labels.contains(&label);
                        let change = Change::Label(label.clone(), !on);
                        self.change_item(label.clone(), format!("#{label}"), id, change, on, cx)
                    })
                    .collect(),
            );
        }
        // A label is written into the name, as it is on the line for new tasks.
        let new = self.item("new-label", "New label", cx, move |s, w, cx| {
            let Some(e) = &s.places.planner.editor else {
                return s.unfold(id, false, w, cx);
            };
            e.title.update(cx, |title, cx| {
                let words = format!("{} #", title.value().trim_end());
                title.set_value(words, w, cx);
                title.focus(w, cx);
            });
        });
        menu.group(vec![new.sign(Sign::Add)])
    }

    /// What could be said about it, by name, where it says nothing yet.
    fn add_menu(&self, id: ResourceId, t: &About, cx: &Context<Self>) -> Menu {
        let opens = |key: &'static str, name: &'static str, sign, menu: Menu| {
            self.item(key, name, cx, |_, _, _| {})
                .sign(sign)
                .opens(menu)
        };
        let mut items = Vec::new();
        if t.due.is_none() && !t.someday {
            let menu = self.day_menu(id, t, false, cx);
            items.push(opens("day", "Day", Sign::Calendar, menu));
        }
        if t.deadline.is_none() {
            let menu = self.day_menu(id, t, true, cx);
            items.push(opens("deadline", "Deadline", Sign::Bell, menu));
        }
        if t.minutes.is_none() {
            let menu = self.length_menu(id, t, cx);
            items.push(opens("length", "How long it takes", Sign::Clock, menu));
        }
        if t.project.is_none() {
            let menu = self.project_menu(id, t, cx);
            items.push(opens("project", "Project", Sign::Folder, menu));
        }
        if t.priority == Priority::None {
            let menu = self.priority_menu(id, t, cx);
            items.push(opens("priority", "Priority", Sign::Bars, menu));
        }
        if t.labels.is_empty() {
            let menu = self.label_menu(id, t, cx);
            items.push(opens("label", "Label", Sign::Bookmark, menu));
        }
        let menu = Menu::new("add-menu", size::menu_choices()).group(items);
        if !(t.free() && self.work.item(id).is_none()) {
            return menu;
        }
        menu.group(vec![opens(
            "who",
            "Give it to…",
            Sign::Person,
            self.who_menu(super::who::Whose::Task(id), cx),
        )])
    }

    fn whole_task_menu(&self, id: ResourceId, t: &About, cx: &Context<Self>) -> Menu {
        let plan = &self.places.planner;
        let many = plan.ids(id).len();
        let done = t.state.closed();
        if plan.list == List::Trash {
            let back = self.change_item("restore", "Put back", id, Change::Restore, false, cx);
            return Menu::new("task-menu", size::menu_choices())
                .group(vec![back.sign(Sign::Return)]);
        }
        let opens = |key: &'static str, name: &'static str, sign, end: String, menu: Menu| {
            self.item(key, name, cx, |_, _, _| {})
                .sign(sign)
                .end(end)
                .opens(menu)
        };
        let state = self
            .item("state", "State", cx, |_, _, _| {})
            .lead(StandMark::new(draw::stand(t.state, false)).size(size::icon_s()))
            .end(draw::say_state(t.state))
            .opens(self.state_menu(id, t, cx));
        let priority = opens(
            "priority",
            "Priority",
            Sign::Bars,
            if t.priority == Priority::None {
                String::new()
            } else {
                say_priority(t.priority).into()
            },
            self.priority_menu(id, t, cx),
        );
        let project = opens(
            "project",
            "Project",
            Sign::Folder,
            String::new(),
            self.project_menu(id, t, cx),
        );
        let label = opens(
            "label",
            "Labels",
            Sign::Bookmark,
            String::new(),
            self.label_menu(id, t, cx),
        );
        let length = opens(
            "length",
            "Takes",
            Sign::Clock,
            t.minutes.map(say_minutes).unwrap_or_default(),
            self.length_menu(id, t, cx),
        );
        let today = self.today();
        let said = |day: Option<Date>| day.map(|d| words::say_day(d, today)).unwrap_or_default();
        let day = self.day_menu(id, t, false, cx);
        let deadline = self.day_menu(id, t, true, cx);
        let day = opens("day", "Day", Sign::Calendar, said(t.due), day);
        let deadline = opens(
            "deadline",
            "Deadline",
            Sign::Bell,
            said(t.deadline),
            deadline,
        );
        let mut first = Vec::new();
        if many == 1 {
            first.push(
                self.item("open", "Open", cx, move |s, w, cx| {
                    s.unfold(id, false, w, cx)
                })
                .sign(Sign::Open)
                .keys(if cfg!(windows) { "Enter" } else { "↩" }),
            );
        }
        first.push(
            self.item(
                "done",
                if done { "Not done yet" } else { "Done" },
                cx,
                move |s, _, cx| s.tick_task(id, done, cx),
            )
            .sign(Sign::Tick)
            .keys("E"),
        );
        let mut work = Vec::new();
        if many == 1 && t.free() {
            work.push(
                self.item("who", "Give it to…", cx, |_, _, _| {})
                    .sign(Sign::Person)
                    .opens(self.who_menu(super::who::Whose::Task(id), cx)),
            );
        }
        if many == 1 && !done {
            work.push(
                self.item("focus", "Focus on it", cx, move |s, _, cx| {
                    s.start_focus(25, Some(id), cx)
                })
                .sign(Sign::Play)
                .keys("G"),
            );
            if let Some(card) = self.watched_card(id) {
                work.push(
                    self.item("finish-when", "Finish when…", cx, move |s, w, cx| {
                        s.watch_card(card, "this is merged", Some(id), w, cx)
                    })
                    .sign(Sign::Show),
                );
            }
        }
        let remove = self
            .change_item("remove", "Remove", id, Change::Remove, false, cx)
            .sign(Sign::Delete)
            .keys(if cfg!(windows) { "Delete" } else { "⌫" })
            .danger();
        let mut menu = Menu::new("task-menu", size::menu_wide());
        if many > 1 {
            menu = menu.titled(format!("{many} tasks"), first);
        } else {
            menu = menu.group(first);
        }
        if !work.is_empty() {
            menu = menu.group(work);
        }
        menu.group(vec![state, day, deadline, length, project, priority, label])
            .group(vec![remove])
    }

    /// A page of the task that can say by itself when the task is done.
    fn watched_card(&self, id: ResourceId) -> Option<p::CardId> {
        let e = self.places.planner.editor.as_ref()?;
        let t = &e.task;
        let plain = t.id == id
            && t.context.owner == p::Owner::Person
            && t.repeat.is_none()
            && t.context.watch.is_none();
        let mut cards = t.context.cards.iter().copied().filter(|_| plain);
        cards.find(|card| self.watchable(*card).is_some())
    }

    fn lists_menu(&self, cx: &Context<Self>) -> Menu {
        let plan = &self.places.planner;
        let item = |list: List, name: SharedString, sign: Sign| {
            let key = SharedString::from(format!("list-{list:?}"));
            let item = self
                .item(key, name, cx, move |s, w, cx| s.show_list(list, 0, w, cx))
                .sign(sign);
            let item = match self.task_count().filter(|_| list == List::Today) {
                Some(count) => item.end(count),
                None => item,
            };
            if plan.list == list {
                item.ticked()
            } else {
                item
            }
        };
        let lists = draw::LISTS.map(|(list, name, sign)| item(list, name.into(), sign));
        let mut projects: Vec<_> = plan
            .projects
            .iter()
            .map(|p| item(List::Project(p.id), p.title.clone().into(), Sign::Folder))
            .collect();
        projects.push(
            self.item("new-project", "New project", cx, |s, w, cx| {
                s.run_command("project", w, cx)
            })
            .sign(Sign::Add),
        );
        let (done, name, sign) = draw::DONE;
        let last = vec![
            self.item("agent-work", "Agent’s work", cx, |s, w, cx| {
                s.show_runs(w, cx)
            })
            .sign(Sign::Agent),
            item(done, name.into(), sign),
        ];
        Menu::new("lists-menu", size::menu_wide())
            .group(lists.into())
            .titled("Projects", projects)
            .group(last)
    }

    fn list_menu(&self, cx: &Context<Self>) -> Menu {
        let run = |key: &'static str, name: &'static str, sign, hint: &'static str| {
            let item = self
                .item(key, name, cx, move |s, w, cx| s.run_command(key, w, cx))
                .sign(sign);
            if hint.is_empty() {
                item
            } else {
                item.keys(hint)
            }
        };
        let undo = if cfg!(windows) { "Ctrl Z" } else { "⌘Z" };
        let mut menu = Menu::new("list-menu", size::menu_wide());
        if let List::Project(id) = self.places.planner.list {
            let remove = self
                .item("remove-project", "Remove project", cx, move |s, w, cx| {
                    s.commit_plan(Edit::RemoveProject(id), cx);
                    s.show_list(List::Today, 0, w, cx);
                    s.say_once("Project removed, its tasks stay".into(), Sign::Folder, cx);
                })
                .sign(Sign::Delete)
                .danger();
            menu = menu.group(vec![
                run("rename", "Rename", Sign::Rename, ""),
                run("notes", "What it is about", Sign::Answer, ""),
                run("heading", "Add a heading", Sign::Add, ""),
                remove,
            ]);
        }
        menu.group(vec![
            run("/", "Find a task", Sign::Search, "/"),
            run("?", "What could I do now?", Sign::Today, "?"),
            run("f", "What fits my free time?", Sign::Clock, "F"),
        ])
        .group(vec![run("undo", "Undo", Sign::Back, undo)])
        .group(
            draw::RARE
                .map(|(list, name, sign)| {
                    let item = self
                        .item(name, name, cx, move |s, w, cx| s.show_list(list, 0, w, cx))
                        .sign(sign);
                    if self.places.planner.list == list {
                        item.ticked()
                    } else {
                        item
                    }
                })
                .into(),
        )
    }
}
