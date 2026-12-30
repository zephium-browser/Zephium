//! The tasks in the card beside a page.
use super::super::{act, act_at};
use super::lines::day;
use super::*;
use crate::shell::menu::Subject;
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, InteractiveElement, IntoElement, ParentElement,
    Pixels, SharedString, StatefulInteractiveElement, Styled,
};
use zephium_ui::{
    parts::{
        beside::{self, dot, Top, Turned},
        place,
        sidebar::Carry,
        Button, ButtonKind, ButtonSize, Typed as _, Weight,
    },
    sign::{Glyph, Sign},
    tokens::{radius, size, space, text, ActiveLook as _, People},
};

/// How to write a task, by example: its words, what is understood of them,
/// and what comes of it.
const EXAMPLES: [(&str, &str, &str); 3] = [
    ("Dentist", "Friday 9:00", "Stands in your day at nine"),
    ("Water the plants", "every Sunday", "Comes back by itself"),
    ("Paint the hall", "someday", "Waits, and never gets late"),
];

fn small(id: &'static str, sign: Sign, name: &'static str) -> Button {
    Button::icon(id, sign, name)
        .kind(ButtonKind::Bare)
        .size(ButtonSize::Small)
}

impl Shell {
    pub(super) fn tasks_beside(
        &mut self,
        room: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let wide = room - beside::pad() * 2.;
        self.places.planner.wide = wide;
        let adds =
            self.places.planner.list != List::Trash || self.places.planner.command == Some("/");
        let open = self.places.planner.opened(At::Tasks).map(|e| e.task.id);
        let (top, under, at) = match open {
            Some(id) => {
                let Some(e) = self.places.planner.opened(At::Tasks) else {
                    return div().into_any_element();
                };
                let content = div()
                    .id("task-beside")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .pb(space::s16())
                    .child(self.opened_task(e, None, window, cx));
                let at = u128::from_be_bytes(id.bytes()) as u64 | 1;
                let top = self.opened_top(id, cx);
                (top, content.into_any_element(), (at, 1))
            }
            None => {
                let head = if self.places.planner.selected.is_empty() {
                    self.task_pills(cx)
                } else {
                    self.picked_line(cx)
                };
                let adding = adds.then(|| {
                    let adding = self.render_add(true, window, cx);
                    let days = self.days_over(cx);
                    div().relative().flex_none().child(adding).children(days)
                });
                let body = if self.places.planner.rows().is_empty() {
                    self.no_tasks(cx)
                } else {
                    let scroll = self.places.planner.scroll();
                    gpui::list(
                        scroll,
                        cx.processor(move |s, i, window, cx| {
                            div()
                                .w(wide)
                                .child(s.line_at(i, true, window, cx))
                                .into_any_element()
                        }),
                    )
                    .size_full()
                    .into_any_element()
                };
                let list = div()
                    .flex()
                    .flex_col()
                    .size_full()
                    .child(head)
                    .children(adding)
                    .child(
                        div()
                            .id("task-list")
                            .role(gpui::Role::List)
                            .aria_label("Tasks")
                            .flex_1()
                            .min_h_0()
                            .child(body),
                    )
                    .children(self.list_foot(cx));
                (self.tasks_top(cx), list.into_any_element(), (0, 0))
            }
        };
        let landing = self.landing(window, cx);
        self.tasks_frame(cx)
            .children(landing)
            .gap(gpui::px(0.))
            .px(beside::pad())
            .size_full()
            .child(top)
            .child(Turned::new("tasks-under", at, under))
            .into_any_element()
    }

    fn tasks_top(&self, cx: &Context<Self>) -> Top {
        let more = self.spot(
            TaskMenu::List.key(),
            Button::icon("list-more", Sign::More, "More")
                .kind(ButtonKind::Bare)
                .on(self.menu_subject(cx) == Some(Subject::Task(TaskMenu::List)))
                .on_open(act_at(cx, |s, _, w, cx| s.task_menu(TaskMenu::List, w, cx)))
                .into_any_element(),
        );
        Top::new("Tasks", self.side_inset()).end(more).end(
            place::split_button("split-tasks", true)
                .help_keys("B")
                .on_press(act(cx, |s, _, cx| s.split_panel(Panel::Tasks, cx))),
        )
    }

    /// The way back to the list, and to the tasks above and below.
    fn opened_top(&self, id: ResourceId, cx: &Context<Self>) -> Top {
        let ids = self.places.planner.visible();
        let at = ids.iter().position(|other| *other == id);
        let beside = |step: isize| {
            let to = at?.checked_add_signed(step)?;
            ids.get(to).copied()
        };
        let go = |key: &'static str, sign: Sign, name: &'static str, hint, step: isize| {
            let to = beside(step);
            Button::icon(key, sign, name)
                .kind(ButtonKind::Bare)
                .disabled(to.is_none())
                .help_keys(hint)
                .on_press(act(cx, move |s, w, cx| {
                    if let Some(to) = to {
                        s.unfold(to, false, w, cx)
                    }
                }))
        };
        let menu = TaskMenu::Task(id);
        let more = Button::icon("opened-more", Sign::More, "More")
            .kind(ButtonKind::Bare)
            .on(self.menu_subject(cx) == Some(Subject::Task(menu)))
            .help_keys(".")
            .on_open(act_at(cx, move |s, _, w, cx| s.task_menu(menu, w, cx)));
        Top::new(self.list_name(), self.side_inset())
            .back(act(cx, |s, w, cx| {
                s.fold_task(cx);
                s.focus_at(At::Tasks, w, cx);
            }))
            .end(go("task-before", Sign::Up, "The one above", "K", -1))
            .end(go("task-after", Sign::Down, "The next one", "J", 1))
            .end(self.spot(menu.key(), more.into_any_element()))
    }

    /// One of the lists that are gone between most. A task let go on it goes
    /// there.
    fn pill(
        &self,
        list: List,
        name: SharedString,
        count: usize,
        cx: &Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let look = cx.look();
        let on = self.places.planner.list == list;
        let change = self.list_change(list);
        div()
            .id(SharedString::from(format!("pill-{name}")))
            .role(gpui::Role::Tab)
            .aria_label(name.clone())
            .aria_selected(on)
            .tab_index(0)
            .focus_visible(|el| el.shadow(look.focus_shadow()))
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s4())
            .h(size::control_s() + space::s2())
            .px(space::s8())
            .rounded(size::control_s())
            .cursor_pointer()
            .step(text::small())
            .text_color(if on {
                look.ink.primary
            } else {
                look.ink.secondary
            })
            .when(on, |el| el.bg(look.fill.quiet_hover))
            .when(!on, |el| el.hover(|el| el.bg(look.fill.quiet)))
            .drag_over::<Carry>(move |el, _, _, _| el.bg(look.fill.quiet_on))
            .on_drop(cx.listener(move |s, d: &Carry, _, cx| {
                if let Carry::Task(task) = *d {
                    s.drop_task(task.into(), change.clone(), cx)
                }
            }))
            .child(name)
            .when(count > 0, |el| {
                el.child(
                    div()
                        .step(text::caption())
                        .figures()
                        .text_color(look.ink.tertiary)
                        .child(count.to_string()),
                )
            })
            .on_click(cx.listener(move |s, _, w, cx| s.show_list(list, 0, w, cx)))
    }

    fn task_pills(&self, cx: &Context<Self>) -> AnyElement {
        let look = cx.look();
        let plan = &self.places.planner;
        let counts = &plan.counts;
        let near = [
            (List::Today, "Today", counts.today),
            (List::Inbox, "Inbox", counts.inbox),
            (List::Upcoming, "Upcoming", 0),
        ];
        let other = !near.iter().any(|(list, ..)| *list == plan.list);
        let menu = TaskMenu::Lists;
        let open = act_at(cx, move |s, _, w, cx| s.task_menu(menu, w, cx));
        let on = self.menu_subject(cx) == Some(Subject::Task(menu));
        // A list that is none of these says its name where it was chosen.
        let lists = if other {
            let ink = plan.project().map(|p| People::of(p.ink));
            let ink = ink.map(|ink| dot(ink).into_any_element());
            zephium_ui::parts::adding::Field::new(
                "lists",
                draw::sign_of_list(plan.list),
                "All lists",
                self.list_name(),
            )
            .lead(ink)
            .known(true)
            .gives()
            .on_open(open)
            .into_any_element()
        } else {
            small("lists", Sign::Down, "All lists")
                .on(on)
                .on_open(open)
                .into_any_element()
        };
        let lists = self.spot(menu.key(), lists).min_w_0();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s2())
            .pt(space::s4())
            .pb(space::s8())
            .text_color(look.ink.secondary)
            .children(near.map(|(list, name, count)| self.pill(list, name.into(), count, cx)))
            .child(div().flex_1())
            .child(lists)
            .into_any_element()
    }

    /// What can be done with those that are chosen, in place of the lists.
    pub(super) fn picked_line(&self, cx: &Context<Self>) -> AnyElement {
        let look = cx.look();
        let chosen = &self.places.planner.selected;
        let Some(&id) = chosen.first() else {
            return div().into_any_element();
        };
        let count = chosen.len();
        let does = |key: &'static str, sign, name: &'static str, hint, run: &'static str| {
            small(key, sign, name)
                .help_keys(hint)
                .on_press(act(cx, move |s, w, cx| {
                    s.places.hands.tasks.cursor = Some(id);
                    s.run_command(run, w, cx)
                }))
        };
        let delete = if cfg!(windows) { "Delete" } else { "⌫" };
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(size::control_s() + space::s2())
            .mt(space::s4())
            .mb(space::s8())
            .pl(space::s8())
            .gap(space::s2())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .one_line()
                    .step(text::small())
                    .figures()
                    .text_color(look.ink.primary)
                    .child(format!("{count} selected")),
            )
            .child(does("chosen-done", Sign::Tick, "Done", "E", "e"))
            .child(does("chosen-day", Sign::Calendar, "Day", "D", "d"))
            .child(does("chosen-list", Sign::Inbox, "List", "L", "l"))
            .child(does("chosen-level", Sign::Bars, "Priority", "P", "p"))
            .child(does(
                "chosen-remove",
                Sign::Delete,
                "Remove",
                delete,
                "delete",
            ))
            .child(
                small("clear-selected", Sign::Close, "Select none").on_press(act(
                    cx,
                    |s, _, cx| {
                        s.places.planner.selected.clear();
                        cx.notify();
                    },
                )),
            )
            .into_any_element()
    }

    /// The head of some tasks, and what can be done with all of them.
    pub(super) fn group_head(
        &self,
        i: usize,
        group: &Group,
        count: usize,
        open: bool,
        whole: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let today = self.today();
        let list = self.places.planner.list;
        let name = match group {
            Group::Done if list == List::Today => SharedString::from("Done today"),
            _ => group.name(today).into(),
        };
        let arrow = || {
            let sign = if open { Sign::Down } else { Sign::Next };
            Glyph::new(sign)
                .size(size::icon_s())
                .color(look.ink.tertiary)
                .into_any_element()
        };
        let late = *group == Group::Overdue;
        let end = match group {
            Group::Overdue => Some(
                Button::new("late-to-today", "Move to today")
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
                    .on_press(act(cx, |s, _, cx| s.late_to_today(cx)))
                    .into_any_element(),
            ),
            _ if group.folds() => Some(arrow()),
            _ if !whole => None,
            _ => group.takes(list, today).map(|change| {
                Button::icon(("add-here", i), Sign::Add, "Add one here")
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
                    .on_press(act(cx, move |s, w, cx| s.add_into(change.clone(), w, cx)))
                    .into_any_element()
            }),
        };
        let head = if whole {
            let end = end.map(|end| div().px(space::s4()).child(end).into_any_element());
            self.group_band(name.clone(), count, end, cx)
        } else {
            beside::part(name.clone(), count, end, &look)
        };
        if !group.folds() || late {
            return head.into_any_element();
        }
        let turned = group.clone();
        div()
            .id(("group", i))
            .role(gpui::Role::Button)
            .aria_label(name)
            .aria_expanded(open)
            .tab_index(0)
            .focus_visible(|el| el.shadow(look.focus_shadow()))
            .cursor_pointer()
            .rounded(radius::row())
            .hover(|el| el.text_color(look.ink.primary))
            .child(head)
            .on_click(cx.listener(move |s, _, _, cx| s.fold_group(turned.clone(), cx)))
            .into_any_element()
    }

    fn late_to_today(&mut self, cx: &mut Context<Self>) {
        let today = self.today();
        let plan = &self.places.planner;
        let late = |t: &&p::TaskSummary| !t.state.closed() && day(t).is_some_and(|d| d < today);
        let ids: Vec<_> = plan.rows().iter().filter(late).map(|t| t.id).collect();
        if !ids.is_empty() {
            self.commit_plan(Edit::Change(ids, Change::Day(Some(today))), cx);
        }
    }

    /// A task in the width of the card: its name to itself, and a quiet line
    /// with what is known of it, where anything is.
    pub(super) fn words_beside(
        &self,
        t: &p::TaskSummary,
        over: bool,
        doing: Option<AnyElement>,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let look = cx.look();
        let plan = &self.places.planner;
        let quiet = look.ink.tertiary;
        let (when, late) = self.say_when(t);
        let own = |id: ResourceId| plan.list == List::Project(id);
        let list = plan.list_named(t.project.filter(|id| !own(*id)));
        let site = t.page.map(|card| {
            let (_, site, _) = self.page_words(card);
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(space::s4())
                .child(self.mark_of(card, size::ring_m(), cx))
                // With a list there is only room for its mark.
                .when(list.is_none(), |el| el.child(site))
        });
        let label = t
            .labels
            .first()
            .filter(|_| list.is_none() && site.is_none());
        let known = doing.is_some()
            || !when.is_empty()
            || list.is_some()
            || t.steps.1 > 0
            || site.is_some()
            || label.is_some();
        let below = known.then(|| {
            div()
                .flex()
                .items_center()
                .gap(space::s8())
                .step(text::small())
                .figures()
                .text_color(quiet)
                .map(|el| match doing {
                    Some(doing) => el.child(div().flex_1().min_w_0().child(doing)),
                    None => el
                        .when(!when.is_empty(), |el| {
                            let ink = if late {
                                look.status.bad.text
                            } else {
                                look.ink.secondary
                            };
                            el.child(div().flex_none().text_color(ink).child(when))
                        })
                        .children(list.map(|(name, ink)| {
                            div()
                                .flex()
                                .min_w_0()
                                .items_center()
                                .gap(space::s6())
                                .child(dot(ink))
                                .child(div().min_w_0().one_line().child(name))
                        }))
                        .when(t.steps.1 > 0, |el| {
                            let steps = format!("{}/{}", t.steps.0, t.steps.1);
                            el.child(div().flex_none().child(steps))
                        })
                        .children(site)
                        .children(label.map(|l| div().min_w_0().one_line().child(format!("#{l}")))),
                })
        });
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .step(text::body())
                    .line_clamp(2)
                    .text_ellipsis()
                    .text_color(if over { quiet } else { look.ink.primary })
                    .child(t.title.clone()),
            )
            .children(below)
    }

    /// The one place at the end of a row: how much it matters, and under the
    /// pointer all that can be done with it.
    pub(super) fn row_end(
        &self,
        t: &p::TaskSummary,
        over: bool,
        key: SharedString,
        cx: &Context<Self>,
    ) -> AnyElement {
        let id = t.id;
        let level = if over { 0 } else { menus::level(t.priority) };
        let late = self.say_when(t).1;
        let more = act_at(cx, move |s, at, w, cx| {
            s.places.hands.tasks.cursor = Some(id);
            s.places.planner.month = None;
            s.open_menu(Subject::Task(TaskMenu::Task(id)), at, w, cx);
        });
        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(text::body().line)
            .when(level > 0, |el| {
                el.child(
                    div()
                        .group_hover(key.clone(), |el| el.invisible())
                        .child(Weight::new(level).quiet(late)),
                )
            })
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .invisible()
                    .group_hover(key.clone(), |el| el.visible())
                    .child(
                        Button::icon(
                            SharedString::from(format!("{key}-more")),
                            Sign::More,
                            "More",
                        )
                        .kind(ButtonKind::Bare)
                        .size(ButtonSize::Small)
                        .help_keys(".")
                        .on_open(more),
                    ),
            )
            .into_any_element()
    }

    /// Nothing was ever written: how to, by example, where the first will
    /// stand.
    pub(super) fn first_tasks(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let plan = &self.places.planner;
        let counts = &plan.counts;
        let any = counts.today + counts.inbox + counts.upcoming + counts.someday > 0
            || counts.projects.iter().any(|(_, count)| *count > 0);
        if any || !matches!(plan.list, List::Today | List::Inbox) {
            return None;
        }
        let look = cx.look();
        let example = |(i, (name, known, means)): (usize, &(&'static str, &'static str, &str))| {
            let words = format!("{name} {known}");
            div()
                .id(("example", i))
                .role(gpui::Role::Button)
                .aria_label(format!("Write “{words}”"))
                .tab_index(0)
                .focus_visible(|el| el.shadow(look.focus_shadow()))
                .cursor_pointer()
                .flex()
                .flex_col()
                .gap(space::s2())
                .px(space::s8())
                .py(space::s6())
                .rounded(radius::row())
                .hover(|el| el.bg(look.fill.quiet_hover))
                .child(
                    div()
                        .flex()
                        .gap(space::s4())
                        .step(text::body())
                        .text_color(look.ink.secondary)
                        .child(*name)
                        .child(
                            div()
                                .px(space::s4())
                                .rounded(radius::mark())
                                .bg(look.fill.quiet)
                                .child(*known),
                        ),
                )
                .child(
                    div()
                        .step(text::small())
                        .text_color(look.ink.tertiary)
                        .child(means.to_string()),
                )
                .on_click(cx.listener(move |s, _, w, cx| {
                    s.focus_line(At::Tasks, w, cx);
                    s.write_at(At::Tasks, &words, w, cx);
                }))
        };
        Some(
            div()
                .flex()
                .flex_col()
                .pt(space::s16())
                .child(
                    div()
                        .px(space::s8())
                        .pb(space::s4())
                        .step(text::label())
                        .text_color(look.ink.secondary)
                        .child("Write it the way you say it"),
                )
                .children(EXAMPLES.iter().enumerate().map(example))
                .into_any_element(),
        )
    }
}
