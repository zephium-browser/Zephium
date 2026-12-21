use super::super::{
    act,
    words::{say_day, say_whole_day},
};
use super::*;
use gpui::{
    div, prelude::FluentBuilder as _, Animation, AnimationExt as _, AnyElement, InteractiveElement,
    IntoElement, ParentElement, Pixels, SharedString, StatefulInteractiveElement, Styled,
};
use zephium_ui::{
    parts::{
        place::{self, column, Empty},
        sidebar::Carry,
        Button, ButtonKind, ButtonSize, Check, Checked, ListRow, MenuItem, Segment, Segmented,
        Typed as _,
    },
    sign::{Glyph, Sign},
    tokens::{motion, radius, size, space, text, ActiveLook as _},
};

const LISTS: [(List, &str, Sign); 6] = [
    (List::Today, "Today", Sign::Today),
    (List::Upcoming, "Upcoming", Sign::Calendar),
    (List::Anytime, "Anytime", Sign::Inbox),
    (List::Someday, "Someday", Sign::Moon),
    (List::Done, "Done", Sign::Tick),
    (List::Trash, "Trash", Sign::Delete),
];

fn bare(id: impl Into<gpui::ElementId>, name: impl Into<SharedString>) -> Button {
    Button::new(id, name)
        .size(ButtonSize::Small)
        .kind(ButtonKind::Bare)
}

struct Drag {
    title: String,
    detail: String,
    done: bool,
}
impl gpui::Render for Drag {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        div()
            .flex()
            .items_center()
            .gap(space::s12())
            .rounded(radius::row())
            .bg(look.tone.overlay)
            .px(space::s12())
            .h(size::table_row())
            .max_w(size::place())
            .step(text::reading())
            .child(
                Check::new(
                    "carried",
                    self.title.clone(),
                    if self.done { Checked::Yes } else { Checked::No },
                )
                .bare()
                .in_list(),
            )
            .child(div().one_line().child(self.title.clone()))
            .child(
                div()
                    .step(text::body())
                    .text_color(look.ink.secondary)
                    .one_line()
                    .child(self.detail.clone()),
            )
    }
}

impl Shell {
    pub(in crate::shell::places) fn render_tasks(
        &mut self,
        room: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.places.planner.runs {
            return self.render_runs(column(room), window, cx);
        }
        if self.places.planner.calendar.is_some() {
            return self.render_calendar(room, window, cx);
        }
        self.load_list(cx);
        if !cx.has_active_drag() {
            self.places.planner.gap = None;
        }
        let look = cx.look();
        let today = self.today();
        let narrow = place::narrow(room);
        let rail = size::menu_choices() - space::s24();
        let width = place::content_width(room);
        let wide = if narrow {
            width
        } else {
            width - rail - space::s32()
        };
        let compact = wide < size::menu_choices() * 3.;
        let plan = &self.places.planner;
        let list = plan.list;
        let project = plan.projects.iter().find(|p| List::Project(p.id) == list);
        let title = project
            .map(|p| p.title.as_str())
            .or_else(|| {
                LISTS
                    .iter()
                    .find(|(k, _, _)| *k == list)
                    .map(|(_, n, _)| *n)
            })
            .unwrap_or(if list == List::Board {
                "Board"
            } else {
                "Project"
            });
        let mut head = place::toolbar()
            .when(!narrow, |el| el.px(space::s8()))
            .child(
                place::title()
                    .id("task-title")
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap(space::s6())
                    .text_color(look.ink.primary)
                    .child(div().one_line().child(title.to_owned()))
                    .when(narrow, |el| {
                        el.cursor_pointer()
                            .child(
                                Glyph::new(Sign::Down)
                                    .size(size::icon_s())
                                    .color(look.ink.secondary),
                            )
                            .on_click(cx.listener(|s, _, _, cx| {
                                let plan = &mut s.places.planner;
                                plan.menu = false;
                                plan.nav = !plan.nav;
                                cx.notify();
                            }))
                    }),
            )
            .when(list == List::Today && !compact, |el| {
                el.child(
                    div()
                        .pt(space::s4())
                        .step(text::body())
                        .text_color(look.ink.tertiary)
                        .child(say_whole_day(today)),
                )
            })
            .child(div().flex_1());
        if !plan.selected.is_empty() {
            head = head.child(
                bare(
                    "clear-selected",
                    format!("{} selected", plan.selected.len()),
                )
                .sign(Sign::Close)
                .on_press(act(cx, |s, _, cx| {
                    s.places.planner.selected.clear();
                    cx.notify();
                })),
            );
        }
        let icon = |id, sign, name| Button::icon(id, sign, name).kind(ButtonKind::Bare);
        head = head
            .child(self.task_views(cx))
            .child(div().w(space::s4()))
            .child(
                place::split_button("split-tasks", plan.split)
                    .help_keys("B")
                    .on_press(act(cx, |s, _, cx| s.split_tasks(cx))),
            )
            .when(list != List::Trash, |el| {
                el.child(
                    icon("task-menu", Sign::More, "Task actions")
                        .on(plan.menu)
                        .on_press(act(cx, |s, w, cx| {
                            s.focus_place(w, cx);
                            s.task_menu(cx);
                        })),
                )
            });
        let mut main = div()
            .relative()
            .flex()
            .flex_col()
            .h_full()
            .w(wide)
            .child(head);
        if let Some(project) = project {
            let notes = project.notes.clone();
            main = main.child(
                div()
                    .flex()
                    .items_center()
                    .px(space::s8())
                    .gap(space::s6())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .one_line()
                            .step(text::body())
                            .text_color(look.ink.secondary)
                            .child(notes.clone()),
                    )
                    .child(
                        bare("project-notes", "Notes").on_press(act(cx, move |s, w, cx| {
                            s.run_command("notes", w, cx);
                            s.write_in_place(&notes, w, cx);
                        })),
                    )
                    .child(
                        bare("heading", "Heading")
                            .sign(Sign::Add)
                            .on_press(act(cx, |s, w, cx| s.run_command("heading", w, cx))),
                    ),
            );
        }
        if plan.card.is_some() {
            main = main.child(
                bare(
                    "detach",
                    if plan.quote.is_empty() {
                        "Page attached"
                    } else {
                        "Page and selected text attached"
                    },
                )
                .sign(Sign::Close)
                .on_press(act(cx, |s, _, cx| {
                    let p = &mut s.places.planner;
                    p.selection = None;
                    p.card = None;
                    p.quote.clear();
                    cx.notify();
                })),
            );
        }
        if let Some(key) = plan.command {
            let prompt = match key {
                "s" => "Planned day and time, Someday, or leave empty to clear",
                "d" => "Deadline or leave empty to clear",
                "p" => "Project name / heading, or leave empty to clear",
                "m" => "Workspace name",
                "l" => "Label",
                "f" => "Minutes available",
                "/" => "Find in this list",
                "heading" => "New heading",
                "notes" => "Project notes",
                _ => "New project name",
            };
            main = main.child(div().px(space::s8()).step(text::small()).child(prompt));
        } else if !plan.paste.is_empty() {
            main = main.child(
                bare("add-lines", format!("Add {} tasks", plan.paste.len()))
                    .on_press(act(cx, |s, w, cx| s.submit_plan(w, cx))),
            );
        }
        let offset = plan.offset;
        let mut footer = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8())
            .pb(space::s12());
        if !plan.filter.is_empty() {
            footer = footer.child(
                bare("clear-find", format!("Clear “{}”", plan.filter)).on_press(act(
                    cx,
                    move |s, w, cx| {
                        s.places.planner.filter.clear();
                        s.show_list(list, 0, w, cx);
                    },
                )),
            );
        }
        if offset > 0 {
            footer = footer.child(bare("previous", "Previous").on_press(act(
                cx,
                move |s, w, cx| {
                    s.show_list(list, offset.saturating_sub(p::TASK_PAGE as u32), w, cx)
                },
            )));
        }
        if plan.page.as_ref().is_some_and(|p| p.more) {
            footer = footer.child(bare("next", "Next").on_press(act(cx, move |s, w, cx| {
                s.show_list(list, offset + p::TASK_PAGE as u32, w, cx)
            })));
        }
        let rail = (!narrow).then(|| self.task_nav(cx).w(rail).h_full());
        let popup = if plan.menu {
            Some(self.task_commands(wide, cx))
        } else if plan.nav && narrow {
            Some(
                self.task_nav(cx)
                    .absolute()
                    .top(size::table_row())
                    .left_0()
                    .occlude()
                    .bg(look.tone.overlay)
                    .rounded(radius::card())
                    .p(space::s8())
                    .w(size::menu_wide())
                    .max_h_full()
                    .on_mouse_down_out(cx.listener(|s, _, _, cx| {
                        s.places.planner.nav = false;
                        cx.notify();
                    }))
                    .into_any_element(),
            )
        } else {
            None
        };
        let outside = plan
            .editor
            .as_ref()
            .filter(|e| list == List::Board || !plan.rows().iter().any(|r| r.id == e.task.id));
        if let Some(e) = outside {
            main = main.child(self.task_note(e, None, cx));
        }
        let body = if list == List::Board && plan.page.is_some() {
            self.task_board(wide, cx)
        } else if plan.rows().is_empty() {
            let empty = if plan.loading.is_some() {
                Empty::new("Loading tasks…", "")
            } else if plan.page.is_none() {
                Empty::new("Couldn’t load tasks", "").action(
                    Button::new("retry", "Try again").on_press(act(cx, |s, _, cx| {
                        s.places.planner.key = None;
                        cx.notify();
                    })),
                )
            } else if !plan.filter.is_empty() {
                Empty::new("No matches", "Try another title or label.")
            } else if list == List::Today {
                Empty::new(
                    "Nothing planned for today",
                    "Add a task above or choose one from Anytime.",
                )
            } else {
                Empty::new("No tasks here", "")
            };
            empty.into_any_element()
        } else {
            let scroll = self.places.planner.scroll();
            gpui::list(
                scroll,
                cx.processor(move |s, i, _, cx| {
                    div()
                        .w(wide)
                        .child(s.plan_row(i, compact, cx))
                        .into_any_element()
                }),
            )
            .size_full()
            .into_any_element()
        };
        main = main
            .when(list != List::Trash, |el| {
                el.child(self.render_compose(today, window, cx))
            })
            .child(
                div()
                    .id("task-list")
                    .role(gpui::Role::List)
                    .aria_label("Tasks")
                    .flex_1()
                    .min_h_0()
                    .child(body),
            )
            .child(footer)
            .children(popup);
        self.place_frame("tasks-place", cx)
            .flex_row()
            .on_key_down(cx.listener(Self::plan_key))
            .on_action(cx.listener(|s, _: &crate::shell::actions::Undo, w, cx| {
                if s.places.focus.as_ref().is_some_and(|f| f.is_focused(w)) {
                    s.undo_task(cx);
                } else {
                    cx.propagate();
                }
            }))
            .on_drop(cx.listener(|s, card: &p::CardId, _, cx| {
                if s.store.state.canvas.pins.contains_key(card) {
                    s.enqueue(Ask::Remove(vec![*card]));
                    cx.notify();
                }
            }))
            .flex()
            .gap(space::s32())
            .w(width)
            .mx_auto()
            .h_full()
            .children(rail)
            .child(main)
            .into_any_element()
    }

    pub(super) fn task_views(&self, cx: &Context<Self>) -> impl IntoElement {
        let plan = &self.places.planner;
        let current = if plan.in_calendar() {
            1
        } else if plan.list == List::Board {
            2
        } else {
            0
        };
        let weak = cx.weak_entity();
        let views = Segmented::new(
            "task-views",
            "Task view",
            vec![
                Segment::icon("List", Sign::Task),
                Segment::icon("Calendar", Sign::Calendar),
                Segment::icon("Board", Sign::Canvas),
            ],
            current,
        )
        .on_change(move |i, w, cx| {
            if current == i {
                return;
            }
            let _ = weak.update(cx, |s, cx| {
                if i == 1 {
                    return s.open_calendar(false, w, cx);
                }
                s.leave_calendar(cx);
                let list = s.places.planner.list;
                if i == 2 || list == List::Board {
                    s.show_list(if i == 2 { List::Board } else { List::Today }, 0, w, cx);
                } else {
                    s.focus_place(w, cx);
                }
            });
        });
        #[cfg(all(debug_assertions, feature = "check-app"))]
        let views = crate::shell::check::locate_segment(
            views,
            self.places.control.clone(),
            if current == 2 { 0 } else { 2 },
        );
        views
    }

    fn task_nav(&self, cx: &Context<Self>) -> gpui::Stateful<gpui::Div> {
        let look = cx.look();
        let plan = &self.places.planner;
        let mut nav = div()
            .id("task-nav")
            .overflow_y_scroll()
            .flex_none()
            .step(text::body())
            .text_color(look.ink.secondary)
            .child(
                place::toolbar().child(place::title().text_color(look.ink.primary).child("Tasks")),
            );
        let tab = |i: usize, list: List, name: &str, sign: Sign| {
            let change = match list {
                List::Today => Change::Schedule(Some(self.today()), None),
                List::Upcoming => Change::Schedule(self.today().add_days(1), None),
                List::Anytime => Change::Schedule(None, None),
                List::Project(id) => Change::Project(Some(id), None),
                List::Done => Change::Complete,
                List::Trash => Change::Remove,
                List::Board => Change::Reopen,
                List::Someday => Change::Someday,
            };
            div()
                .id(("plan-drop", i))
                .rounded(radius::groove())
                .drag_over::<Carry>(move |el, _, _, _| el.bg(look.fill.quiet_on))
                .on_drop(cx.listener(move |s, d: &Carry, _, cx| {
                    if let Carry::Task(task) = *d {
                        s.drop_task(task.into(), change.clone(), cx)
                    }
                }))
                .child(
                    ListRow::new(("plan-tab", i), name.to_owned())
                        .on_press(act(cx, move |s, w, cx| s.show_list(list, 0, w, cx)))
                        .chosen(plan.list == list)
                        .lead(Glyph::new(sign).color(if plan.list == list {
                            look.ink.primary
                        } else {
                            look.ink.secondary
                        }))
                        .when_some(
                            self.task_count().filter(|_| list == List::Today),
                            |el, count| {
                                el.end(
                                    div()
                                        .step(text::small())
                                        .text_color(look.ink.tertiary)
                                        .child(count),
                                )
                            },
                        ),
                )
        };
        for (i, (list, name, sign)) in LISTS.into_iter().enumerate() {
            nav = nav.child(tab(i, list, name, sign));
        }
        nav = nav.child(
            div()
                .mt(space::s24())
                .pl(space::s12())
                .pr(space::s6())
                .flex()
                .items_center()
                .justify_between()
                .step(text::label())
                .child("Projects")
                .child(
                    Button::icon("new-project", Sign::Add, "New project")
                        .kind(ButtonKind::Bare)
                        .size(ButtonSize::Small)
                        .on_press(act(cx, |s, w, cx| {
                            s.places.planner.nav = false;
                            s.run_command("project", w, cx);
                        })),
                ),
        );
        for (i, p) in plan.projects.iter().enumerate() {
            nav = nav.child(tab(
                LISTS.len() + i,
                List::Project(p.id),
                &p.title,
                Sign::Folder,
            ));
        }
        nav.child(
            div().mt(space::s24()).flex().pl(space::s4()).child(
                bare("runs", "Agent runs")
                    .sign(Sign::Agent)
                    .on_press(act(cx, |s, w, cx| {
                        s.fold_task(cx);
                        if s.places.planner.editing() {
                            return;
                        }
                        s.places.planner.nav = false;
                        s.places.planner.runs = true;
                        s.focus_place(w, cx);
                        cx.notify();
                    })),
            ),
        )
    }

    fn task_commands(&self, wide: Pixels, cx: &Context<Self>) -> AnyElement {
        let look = cx.look();
        let bulk = self.places.planner.selected.len() > 1;
        let commands = COMMANDS
            .iter()
            .copied()
            .filter(|(key, _)| {
                if matches!(*key, "raise" | "lower") && self.places.planner.list == List::Board {
                    return false;
                }
                !bulk
                    || matches!(
                        *key,
                        "e" | "t"
                            | "s"
                            | "d"
                            | "p"
                            | "l"
                            | "1"
                            | "2"
                            | "3"
                            | "4"
                            | "0"
                            | "m"
                            | "backspace"
                    )
            })
            .collect::<Vec<_>>();
        let cols = if !bulk && wide >= size::menu_wide() * 2. + space::s16() {
            2
        } else {
            1
        };
        let mut menu = div()
            .id("commands")
            .absolute()
            .top(size::table_row())
            .right_0()
            .occlude()
            .rounded(radius::card())
            .bg(look.tone.overlay)
            .border_1()
            .border_color(look.ink.faint)
            .p(size::menu_pad())
            .flex()
            .overflow_y_scroll()
            .max_h(size::menu_row() * 14.)
            .on_mouse_down_out(cx.listener(|s, _, _, cx| {
                s.places.planner.menu = false;
                cx.notify();
            }));
        for group in commands.chunks(commands.len().div_ceil(cols)) {
            let mut column = div().w(size::menu_wide()).flex_none();
            for &(key, name) in group {
                let hint = match key {
                    "undo" if cfg!(windows) => "Ctrl Z",
                    "undo" => "⌘Z",
                    "enter" if cfg!(windows) => "Enter / Space",
                    "enter" => "Return / Space",
                    "up" => "↑",
                    "down" => "↓",
                    "extend" => "Shift ↑ / ↓",
                    "raise" if cfg!(windows) => "Ctrl Alt ↑",
                    "lower" if cfg!(windows) => "Ctrl Alt ↓",
                    "raise" => "⌘⌥↑",
                    "lower" => "⌘⌥↓",
                    "backspace" if cfg!(windows) => "Backspace",
                    "backspace" => "⌫",
                    _ => key,
                };
                let name = match key {
                    "e" if self.places.planner.list == List::Done => "Reopen",
                    "e" if self.places.planner.list == List::Board => "Done or reopen",
                    "e" => "Mark done",
                    "b" => place::split_label(self.places.planner.split),
                    _ => name,
                };
                column = column.child(
                    MenuItem::new(SharedString::from(format!("task-command-{key}")), name)
                        .keys(if hint.len() == 1 {
                            hint.to_uppercase()
                        } else {
                            hint.to_owned()
                        })
                        .when(key == "backspace", |item| item.danger())
                        .on_press(act(cx, move |s, w, cx| {
                            s.focus_place(w, cx);
                            s.run_command(key, w, cx)
                        })),
                );
            }
            menu = menu.child(column);
        }
        menu.into_any_element()
    }

    fn plan_row(&self, i: usize, compact: bool, cx: &Context<Self>) -> AnyElement {
        let plan = &self.places.planner;
        let Some(t) = plan.rows().get(i) else {
            return div().into_any_element();
        };
        let look = cx.look();
        let today = self.today();
        let id = t.id;
        let key = |s: &str| SharedString::from(format!("{s}-{id}"));
        let selected = plan.selected.contains(&id);
        let cursor = self.places.cursor == Some(id);
        let done = t.state.closed();
        let ticking = self
            .places
            .ticks
            .iter()
            .any(|tick| tick.scope == self.store.scope().0 && tick.ids.contains(&id));
        if plan.list == List::Trash {
            return ListRow::new(("trashed", i), t.title.clone())
                .chosen(self.places.cursor == Some(id))
                .end(
                    bare(("restore", i), "Restore").on_press(act(cx, move |s, _, cx| {
                        s.commit_plan(Edit::Change(vec![id], Change::Restore), cx)
                    })),
                )
                .on_press(act(cx, move |s, w, cx| {
                    s.places.cursor = Some(id);
                    s.focus_place(w, cx);
                    cx.notify()
                }))
                .into_any_element();
        }
        let checked = done != ticking;
        let date = |t: &p::TaskSummary| t.due.into_iter().chain(t.deadline).min();
        let due = date(t);
        let late = due.is_some_and(|d| d < today) && !done;
        let prev = i.checked_sub(1).and_then(|n| plan.rows().get(n));
        let group = match plan.list {
            List::Today if late && prev.is_none_or(|r| date(r).is_none_or(|d| d >= today)) => {
                Some("Overdue".into())
            }
            List::Today if !late && prev.is_some_and(|r| date(r).is_some_and(|d| d < today)) => {
                Some("Today".into())
            }
            List::Upcoming if prev.and_then(date) != due => due.map(|d| {
                if today.add_days(1) == Some(d) {
                    "Tomorrow".into()
                } else {
                    say_whole_day(d)
                }
            }),
            List::Project(_) if prev.and_then(|r| r.heading.as_ref()) != t.heading.as_ref() => {
                Some(t.heading.clone().unwrap_or_else(|| "Other tasks".into()))
            }
            _ => None,
        };
        let project = plan
            .projects
            .iter()
            .find(|p| Some(p.id) == t.project && plan.list != List::Project(p.id));
        let mut meta = vec![];
        if late || !matches!(plan.list, List::Today | List::Upcoming) {
            if let Some(d) = due {
                meta.push(say_day(d, today));
            }
        } else if let Some(d) = t.deadline
            && d <= today
        {
            meta.push("Due today".into());
        }
        if let Some(time) = &t.time {
            meta.push(time.clone());
        }
        if let Some(p) = project
            && (!compact || meta.is_empty() && t.run.is_none())
        {
            meta.push(p.title.clone());
        }
        if let Some(m) = t.duration
            && (!compact || meta.is_empty())
        {
            meta.push(format!("{m} min"));
        }
        let detail = meta.join("  ·  ");
        let toggle = act(cx, move |s, w, cx| {
            s.focus_place(w, cx);
            s.tick_task(id, done, cx);
        });
        let check = Check::new(
            key("done"),
            format!("Done: {}", t.title),
            if checked { Checked::Yes } else { Checked::No },
        )
        .bare()
        .in_list()
        .on_change(move |_, w, cx| toggle(w, cx));
        let check = if ticking && checked && !self.reduce() {
            let side = size::control_s() - space::s8();
            div()
                .size(side)
                .flex_none()
                .child(div().overflow_hidden().h(side).child(check).with_animation(
                    key("draw-tick"),
                    Animation::new(motion::menu_seen()),
                    move |el, t| el.w(side * t),
                ))
                .into_any_element()
        } else {
            check.into_any_element()
        };
        let editor = plan.editor.as_ref().filter(|e| e.task.id == id);
        let mut row = div()
            .id(key("task"))
            .w_full()
            .flex()
            .items_center()
            .h(size::table_row())
            .gap(space::s8())
            .px(space::s8())
            .rounded(radius::row())
            .when(selected || cursor && editor.is_none(), |el| {
                el.bg(look.fill.quiet)
            })
            .when(editor.is_none(), |el| {
                el.hover(|el| el.bg(look.fill.quiet_hover))
            })
            .child(check);
        if matches!(t.priority, Priority::High | Priority::Urgent) && !checked {
            row = row.child(
                div()
                    .step(text::title())
                    .text_color(if t.priority == Priority::Urgent {
                        look.status.bad.text
                    } else {
                        look.status.wait.text
                    })
                    .child("!"),
            );
        }
        let title = div()
            .id(key("title"))
            .flex_1()
            .min_w_0()
            .cursor_pointer()
            .one_line()
            .step(if compact {
                text::label()
            } else {
                text::reading()
            })
            .text_color(if checked {
                look.ink.tertiary
            } else {
                look.ink.primary
            })
            .on_click(cx.listener(move |s, event: &gpui::ClickEvent, w, cx| {
                if event.modifiers().shift || event.modifiers().secondary(cx) {
                    s.places.cursor = Some(id);
                    s.run_command("x", w, cx);
                } else {
                    s.unfold(id, false, w, cx);
                }
            }));
        let label = div().one_line().child(t.title.clone());
        row = row.child(if let Some(e) = editor {
            Self::task_title(e)
        } else if ticking && !self.reduce() {
            title
                .child(label.with_animation(
                    key("settle"),
                    Animation::new(motion::lift()),
                    |el, t| el.pl(space::s4() * (1. - t)),
                ))
                .into_any_element()
        } else {
            title.child(label).into_any_element()
        });
        if t.run.is_none() && t.state == p::TaskState::Ready && editor.is_none() {
            let name = t.title.clone();
            let workspace = t.workspace;
            row = row.child(
                Button::icon(key("assign"), Sign::Agent, "Give to agent")
                    .help_keys("A")
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
                    .on_press(act(cx, move |s, w, cx| {
                        s.place_intent(
                            crate::shell::places::PlaceIntent::Start(id, name.clone(), workspace),
                            w,
                            cx,
                        )
                    })),
            );
        }
        if let Some((run, state)) = t.run.filter(|_| !done) {
            let name = match state {
                p::TaskState::Done => "Ready to look at",
                p::TaskState::NeedsYou => "Needs you",
                p::TaskState::Cancelled => "Stopped",
                p::TaskState::Waiting => "Paused",
                _ => "Working",
            };
            row = row.child(
                div()
                    .id(key("run"))
                    .cursor_pointer()
                    .step(text::body())
                    .text_color(if state == p::TaskState::Done {
                        look.status.good.text
                    } else {
                        look.ink.secondary
                    })
                    .child(name)
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.place_intent(super::super::PlaceIntent::OpenTask(run), w, cx)
                    })),
            );
        } else if t.state == p::TaskState::NeedsYou {
            row = row.child(
                div()
                    .step(text::body())
                    .text_color(look.status.wait.text)
                    .child("Ready to tick off?"),
            );
        }
        if !detail.is_empty() {
            row = row.child(
                div()
                    .step(if compact { text::small() } else { text::body() })
                    .figures()
                    .one_line()
                    .max_w(if compact {
                        size::peek() / 2.
                    } else {
                        size::peek()
                    })
                    .text_color(if late {
                        look.status.wait.text
                    } else {
                        look.ink.tertiary
                    })
                    .child(if t.run.is_some() && !done {
                        format!("·  {detail}")
                    } else {
                        detail.clone()
                    }),
            );
        }
        let heading = t.heading.clone();
        let list = plan.list;
        let mut block = div()
            .w_full()
            .flex()
            .flex_col()
            .when_some(group, |el, name| {
                el.child(
                    div()
                        .id(key("section"))
                        .drag_over::<Carry>(move |el, _, _, _| el.bg(look.fill.quiet))
                        .on_drop(cx.listener(move |s, d: &Carry, _, cx| {
                            if let Carry::Task(task) = *d {
                                let change = if let List::Project(project) = list {
                                    Change::Project(Some(project), heading.clone())
                                } else {
                                    Change::Schedule(due, None)
                                };
                                s.drop_task(task.into(), change, cx);
                            }
                        }))
                        .mt(if i == 0 { space::s16() } else { space::s24() })
                        .px(space::s8())
                        .h(size::control_s())
                        .step(text::label())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(if late && list == List::Today {
                            look.status.wait.text
                        } else {
                            look.ink.primary
                        })
                        .child(name),
                )
            });
        if let Some(editor) = editor {
            return block
                .child(self.task_note(editor, Some(row.into_any_element()), cx))
                .into_any_element();
        }
        let title = t.title.clone();
        block = block.child(
            div()
                .id(key("drop"))
                .w_full()
                .when(plan.gap == Some(id), |el| el.pt(size::table_row()))
                .on_drag_move(
                    cx.listener(move |s, event: &gpui::DragMoveEvent<Carry>, _, cx| {
                        let Some(Carry::Task(task)) = event.dragged_item().downcast_ref::<Carry>()
                        else {
                            return;
                        };
                        let plan = &mut s.places.planner;
                        let here = event.bounds.contains(&event.event.position)
                            && ResourceId::from(*task) != id;
                        if here != (plan.gap == Some(id)) {
                            plan.gap = here.then_some(id);
                            cx.notify();
                        }
                    }),
                )
                .on_drag(
                    Carry::Task(u128::from_be_bytes(id.bytes())),
                    move |_, _, _, cx| {
                        cx.new(|_| Drag {
                            title: title.clone(),
                            detail: detail.clone(),
                            done,
                        })
                    },
                )
                .drag_over::<Carry>(move |el, d, _, _| {
                    if matches!(d,Carry::Task(n) if ResourceId::from(*n)!=id) {
                        el.border_t_2().border_color(look.focus)
                    } else {
                        el
                    }
                })
                .on_drop(cx.listener(move |s, d: &Carry, _, cx| {
                    if let Carry::Task(task) = *d
                        && !s.places.planner.ids(task.into()).contains(&id)
                    {
                        s.drop_task(task.into(), Change::Before(list, Some(id)), cx);
                    }
                }))
                .child(row),
        );
        if i + 1 == plan.rows().len() && !plan.page.as_ref().is_some_and(|p| p.more) {
            block = block.child(
                div()
                    .id("after-last-task")
                    .h(size::table_row())
                    .drag_over::<Carry>(move |el, _, _, _| el.border_t_2().border_color(look.focus))
                    .on_drop(cx.listener(move |s, d: &Carry, _, cx| {
                        if let Carry::Task(task) = *d {
                            s.drop_task(task.into(), Change::Before(list, None), cx);
                        }
                    })),
            );
        }
        block.into_any_element()
    }
}

pub(super) const STATES: [(p::TaskState, &str); 5] = [
    (p::TaskState::Ready, "To do"),
    (p::TaskState::Running, "In progress"),
    (p::TaskState::Waiting, "Blocked"),
    (p::TaskState::Done, "Done"),
    (p::TaskState::Cancelled, "Won’t do"),
];
pub(super) fn column_for(state: p::TaskState) -> usize {
    STATES
        .iter()
        .position(|(s, _)| *s == state)
        .unwrap_or_default()
}
impl Shell {
    fn task_board(&self, width: Pixels, cx: &Context<Self>) -> AnyElement {
        let look = cx.look();
        let plan = &self.places.planner;
        let mut board = div()
            .id("status-board")
            .track_scroll(&plan.board_scroll)
            .flex()
            .size_full()
            .pt(space::s16())
            .gap(space::s12())
            .overflow_x_scroll();
        let col = ((width - space::s12() * 4.) / 5.).max(size::menu_choices() - space::s32());
        for (i, (state, name)) in STATES.into_iter().enumerate() {
            let Some(scroll) = plan.lanes[i].clone() else {
                continue;
            };
            let count = plan.columns[i].len();
            let lane = div()
                .id(("column", i))
                .aria_label(format!("{name}, {count} tasks"))
                .h_full()
                .w(col)
                .flex_none()
                .flex()
                .flex_col()
                .gap(space::s8())
                .p(space::s8())
                .rounded(radius::card())
                .bg(look.fill.quiet)
                .border(zephium_ui::tokens::line::edge())
                .border_color(gpui::transparent_black())
                .drag_over::<Carry>(move |el, carry, _, _| {
                    if matches!(carry, Carry::Task(_)) {
                        el.bg(look.fill.quiet_on).border_color(look.focus)
                    } else {
                        el
                    }
                })
                .on_drop(cx.listener(move |s, d: &Carry, _, cx| {
                    if let Carry::Task(task) = *d
                        && let Some(row) =
                            s.places.planner.rows().iter().find(|r| r.id == task.into())
                        && column_for(row.state) != i
                    {
                        s.commit_plan(Edit::Change(vec![row.id], Change::MoveTo(state)), cx)
                    }
                }))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .p(space::s4())
                        .gap(space::s8())
                        .child(div().flex_1().step(text::label()).child(name))
                        .child(
                            div()
                                .step(text::small())
                                .text_color(look.ink.secondary)
                                .child(count.to_string()),
                        ),
                )
                .child(
                    div().flex_1().min_h_0().child(
                        gpui::list(
                            scroll,
                            cx.processor(move |s, at, _, cx| s.board_card(i, at, state, name, cx)),
                        )
                        .size_full(),
                    ),
                );
            board = board.child(lane);
        }
        board.into_any_element()
    }

    fn board_card(
        &self,
        column: usize,
        at: usize,
        state: p::TaskState,
        name: &'static str,
        cx: &Context<Self>,
    ) -> AnyElement {
        let plan = &self.places.planner;
        let Some(&j) = plan.columns[column].get(at) else {
            return div().into_any_element();
        };
        let Some(row) = plan.rows().get(j) else {
            return div().into_any_element();
        };
        let look = cx.look();
        let id = row.id;
        let title = row.title.clone();
        let date = row.due.map(|d| say_day(d, self.today()));
        div()
            .w_full()
            .pb(space::s8())
            .child(
                div()
                    .id(("board-task", j))
                    .cursor_pointer()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(space::s6())
                    .bg(look.tone.raised)
                    .rounded(radius::row())
                    .p(space::s12())
                    .border(zephium_ui::tokens::line::edge())
                    .border_color(look.ink.faint)
                    .hover(move |e| e.border_color(look.ink.tertiary))
                    .when(self.places.cursor == Some(id), |el| {
                        el.border_color(look.ink.secondary)
                    })
                    .child(div().step(text::label()).line_clamp(3).child(title.clone()))
                    .when_some(date, |e, d| {
                        e.child(
                            div()
                                .step(text::small())
                                .text_color(look.ink.secondary)
                                .child(d),
                        )
                    })
                    .on_click(cx.listener(move |s, e: &gpui::ClickEvent, w, cx| {
                        s.places.cursor = Some(id);
                        s.focus_place(w, cx);
                        if e.click_count() == 2 {
                            s.unfold(id, false, w, cx)
                        }
                        cx.notify()
                    }))
                    .on_drag(
                        Carry::Task(u128::from_be_bytes(id.bytes())),
                        move |_, _, _, cx| {
                            cx.new(|_| Drag {
                                title: title.clone(),
                                detail: name.into(),
                                done: state.closed(),
                            })
                        },
                    ),
            )
            .into_any_element()
    }
}
