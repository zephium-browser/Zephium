use super::super::{act, words::say_day};
use super::*;
use gpui::{
    div, AnyElement, InteractiveElement, IntoElement, ParentElement, Pixels, SharedString,
    StatefulInteractiveElement, Styled,
};
use gpui_component::input::Textarea;
use zephium_ui::parts::sidebar::Carry;
use zephium_ui::{
    parts::{
        place::{Empty, PlaceHead, PlaceRow},
        Button, ButtonSize, Check, Checked, Chip, Tone, Typed as _,
    },
    sign::Sign,
    tokens::{space, text, ActiveLook as _},
};

#[derive(Clone)]
struct Drag {
    title: String,
}
impl gpui::Render for Drag {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .bg(cx.look().tone.overlay)
            .px(space::s12())
            .py(space::s6())
            .step(text::body())
            .child(self.title.clone())
    }
}

impl Shell {
    pub(in crate::shell::places) fn render_tasks(
        &mut self,
        wide: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.places.planner.runs {
            return self.render_runs(wide, window, cx);
        }
        self.load_list(cx);
        let plan = &self.places.planner;
        let mut tabs = div().flex().flex_wrap().gap(space::s6());
        for (i, (list, name)) in [
            (List::Today, "Today"),
            (List::Upcoming, "Upcoming"),
            (List::Anytime, "Anytime"),
            (List::Someday, "Someday"),
            (List::Done, "Done"),
        ]
        .into_iter()
        .enumerate()
        {
            tabs = tabs.child(self.plan_tab(i, list, name, plan.list == list, cx));
        }
        tabs = tabs.child(Chip::new("runs", "Runs").on_press(act(cx, |s, w, cx| {
            s.fold_task(cx);
            s.places.planner = Planner {
                runs: true,
                ..Default::default()
            };
            s.focus_place(w, cx);
            cx.notify();
        })));
        let mut head = div()
            .flex()
            .flex_col()
            .flex_none()
            .w(wide)
            .mx_auto()
            .gap(space::s8())
            .child(
                PlaceHead::new("Tasks").end(
                    Button::new("task-menu", "Commands")
                        .size(ButtonSize::Small)
                        .on_press(act(cx, |s, _, cx| {
                            s.places.planner.menu = !s.places.planner.menu;
                            cx.notify();
                        })),
                ),
            )
            .child(tabs);
        let mut projects = div()
            .id("task-projects")
            .flex()
            .flex_wrap()
            .max_h(space::s32() * 3.)
            .overflow_y_scroll()
            .gap(space::s6());
        for (i, p) in plan.projects.iter().enumerate() {
            let list = List::Project(p.id);
            projects = projects.child(self.plan_tab(i + 5, list, &p.title, plan.list == list, cx));
        }
        projects = projects.child(
            Chip::new("new-project", "New project")
                .on_press(act(cx, |s, w, cx| s.run_command("project", w, cx))),
        );
        if let List::Project(id) = plan.list
            && let Some(p) = plan.projects.iter().find(|p| p.id == id)
        {
            projects = projects
                .child(
                    Chip::new("new-heading", "Add heading")
                        .on_press(act(cx, |s, w, cx| s.run_command("heading", w, cx))),
                )
                .child(Chip::new("project-notes", "Edit notes").on_press(act(
                    cx,
                    move |s, w, cx| {
                        s.run_command("notes", w, cx);
                        if let Some(p) = s.places.planner.projects.iter().find(|p| p.id == id) {
                            s.write_in_place(&p.notes.clone(), w, cx);
                        }
                    },
                )));
            projects = projects
                .child(div().w_full().step(text::small()).child(p.notes.clone()))
                .child(
                    div()
                        .w_full()
                        .step(text::small())
                        .child(p.headings.join(" · ")),
                );
        }
        head = head.child(projects);
        if plan.menu {
            let mut menu = div()
                .id("commands")
                .flex()
                .flex_wrap()
                .max_h(space::s32() * 4.)
                .overflow_y_scroll()
                .gap(space::s6());
            for &(key, name) in COMMANDS {
                let hint = match key {
                    "undo" => {
                        if cfg!(windows) {
                            "Ctrl Z"
                        } else {
                            "⌘Z"
                        }
                    }
                    "enter" => "Return / Space",
                    "steps" => "",
                    _ => key,
                };
                menu = menu.child(
                    Chip::new(key, format!("{name}  {hint}"))
                        .on_press(act(cx, move |s, w, cx| s.run_command(key, w, cx))),
                );
            }
            head = head.child(menu);
        }
        if plan.card.is_some() {
            let name = if plan.quote.is_empty() {
                "Page attached"
            } else {
                "Page and selected text attached"
            };
            head = head.child(
                Chip::new("detach-page", format!("{name} · Remove")).on_press(act(
                    cx,
                    |s, _, cx| {
                        let plan = &mut s.places.planner;
                        plan.selection = None;
                        plan.card = None;
                        plan.quote.clear();
                        cx.notify();
                    },
                )),
            );
        }
        if let Some(key) = plan.command {
            let prompt = match key {
                "s" => "Planned day and time, Someday, or leave empty to clear",
                "d" => "Deadline or leave empty to clear",
                "p" => "Project name / heading, or leave empty to clear",
                "m" => "Workspace name",
                "l" => "Label",
                "?" => "How many minutes do you have?",
                "/" => "Find in this list",
                "heading" => "New heading",
                "notes" => "Project notes",
                _ => "New project name",
            };
            head = head.child(div().step(text::small()).child(prompt));
        } else if !plan.paste.is_empty() {
            head = head.child(
                Button::new("add-lines", format!("Add {} tasks", plan.paste.len()))
                    .on_press(act(cx, |s, w, cx| s.submit_plan(w, cx))),
            );
        }
        let mut footer = div().w(wide).mx_auto().flex().gap(space::s8());
        let list = plan.list;
        let offset = plan.offset;
        if !plan.filter.is_empty() {
            footer = footer.child(
                Chip::new("clear-find", format!("Clear “{}”", plan.filter)).on_press(act(
                    cx,
                    move |s, w, cx| {
                        s.places.planner.filter.clear();
                        s.show_list(list, 0, w, cx);
                    },
                )),
            );
        }
        if offset > 0 {
            footer = footer.child(Chip::new("previous", "Previous").on_press(act(
                cx,
                move |s, w, cx| {
                    s.show_list(list, offset.saturating_sub(p::TASK_PAGE as u32), w, cx)
                },
            )));
        }
        if plan.page.as_ref().is_some_and(|p| p.more) {
            footer = footer.child(Chip::new("next", "Next").on_press(act(cx, move |s, w, cx| {
                s.show_list(list, offset + p::TASK_PAGE as u32, w, cx)
            })));
        }
        if !plan.selected.is_empty() {
            footer = footer.child(
                div()
                    .step(text::small())
                    .child(format!("{} selected", plan.selected.len())),
            );
        }
        footer = footer.child(
            Chip::new("task-undo", "Undo")
                .on_press(act(cx, |s, _, cx| s.commit_plan(Edit::Undo, cx))),
        );
        let body = if plan.rows().is_empty() {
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
            } else {
                Empty::new("No tasks here", "")
            };
            div().w(wide).mx_auto().child(empty).into_any_element()
        } else {
            let scroll = self.places.planner.scroll();
            gpui::list(
                scroll,
                cx.processor(move |s, i, w, cx| {
                    div()
                        .w(wide)
                        .mx_auto()
                        .child(s.plan_row(i, w, cx))
                        .into_any_element()
                }),
            )
            .size_full()
            .into_any_element()
        };
        head = head.child(self.render_compose(self.today(), window, cx));
        let focus = self
            .places
            .focus
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        div()
            .id("tasks-place")
            .key_context("Place")
            .track_focus(&focus)
            .on_key_down(cx.listener(Self::plan_key))
            .flex()
            .flex_col()
            .size_full()
            .gap(space::s8())
            .child(head)
            .child(
                div()
                    .id("task-list")
                    .role(gpui::Role::List)
                    .aria_label("Tasks")
                    .flex_1()
                    .min_h_0()
                    .child(body),
            )
            .child(footer.pb(space::s12()))
            .into_any_element()
    }

    fn plan_tab(
        &self,
        i: usize,
        list: List,
        name: &str,
        on: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let change = match list {
            List::Today => Change::Schedule(Some(self.today()), None),
            List::Upcoming => Change::Schedule(self.today().add_days(1), None),
            List::Anytime => Change::Schedule(None, None),
            List::Project(id) => Change::Project(Some(id), None),
            List::Done => Change::Complete,
            List::Someday => Change::Someday,
        };
        div()
            .id(("drop-tab", i))
            .on_drop(cx.listener(move |s, d: &Carry, _, cx| {
                if let Carry::Task(task) = *d {
                    s.drop_task(task.into(), change.clone(), cx);
                }
            }))
            .child(
                Chip::new(("plan-tab", i), name.to_owned())
                    .on(on)
                    .on_press(act(cx, move |s, w, cx| s.show_list(list, 0, w, cx))),
            )
            .into_any_element()
    }

    fn plan_row(&self, i: usize, window: &Window, cx: &Context<Self>) -> AnyElement {
        let plan = &self.places.planner;
        let Some(t) = plan.rows().get(i) else {
            return div().into_any_element();
        };
        let id = t.id;
        let key = |s: &str| SharedString::from(format!("{s}-{id}"));
        let selected = plan.selected.contains(&id);
        let cursor = self.places.cursor == Some(id);
        let done = t.state.closed();
        let toggle = act(cx, move |s, _, cx| {
            s.change_tasks(
                id,
                if done {
                    Change::Reopen
                } else {
                    Change::Complete
                },
                cx,
            )
        });
        let check = Check::new(
            key("done"),
            format!("Done: {}", t.title),
            if done { Checked::Yes } else { Checked::No },
        )
        .bare()
        .in_list()
        .on_change(move |_, w, cx| toggle(w, cx));
        let mut detail = Vec::new();
        if t.state == p::TaskState::NeedsYou {
            detail.push("Ready to tick off?".into());
        }
        if let Some(h) = &t.heading {
            detail.push(h.clone());
        }
        if t.priority != Priority::None {
            detail.push(format!("{:?}", t.priority));
        }
        if let Some(m) = t.duration {
            detail.push(format!("{m} min"));
        }
        if t.steps.1 > 0 {
            detail.push(format!("{}/{}", t.steps.0, t.steps.1));
        }
        detail.extend(t.labels.iter().map(|l| format!("#{l}")));
        if let Some(d) = t.deadline {
            detail.push(format!("By {}", say_day(d, self.today())));
        }
        let mut row = PlaceRow::new(key("row"), t.title.clone())
            .lead(check)
            .cursor(
                selected || cursor,
                cursor && window.last_input_was_keyboard(),
            )
            .on_press(act(cx, move |s, w, cx| s.unfold(id, false, w, cx)))
            .action(
                Button::new(key("select"), if selected { "Deselect" } else { "Select" })
                    .size(ButtonSize::Small)
                    .on_press(act(cx, move |s, w, cx| {
                        s.places.cursor = Some(id);
                        s.run_command("x", w, cx);
                    })),
            );
        row = row.action(
            Button::new(key("steps"), "Steps")
                .size(ButtonSize::Small)
                .on_press(act(cx, move |s, w, cx| s.unfold(id, true, w, cx))),
        );
        if !detail.is_empty() {
            row = row.detail(detail.join(" · "));
        }
        if t.agent {
            row = row.sign(Sign::Agent);
        }
        if !done {
            if let Some((run, state)) = t.run {
                let name = match state {
                    p::TaskState::Done => "Ready to look at",
                    p::TaskState::NeedsYou => "Needs you",
                    p::TaskState::Cancelled => "Stopped",
                    p::TaskState::Waiting => "Paused",
                    _ => "Working",
                };
                row = row.before_end(
                    Button::new(key("run"), name)
                        .size(ButtonSize::Small)
                        .on_press(act(cx, move |s, w, cx| {
                            s.place_intent(super::super::PlaceIntent::OpenTask(run), w, cx)
                        })),
                );
            } else if t.state == p::TaskState::Ready {
                let (title, workspace) = (t.title.clone(), t.workspace);
                row = row.action(
                    Button::new(key("start"), "Give to agent")
                        .size(ButtonSize::Small)
                        .on_press(act(cx, move |s, w, cx| {
                            s.place_intent(
                                super::super::PlaceIntent::Start(id, title.clone(), workspace),
                                w,
                                cx,
                            );
                        })),
                );
            }
        }
        if let Some(d) = t.due {
            let when = format!(
                "{} {}",
                say_day(d, self.today()),
                t.time.as_deref().unwrap_or("")
            );
            row = row.end(
                when,
                if d < self.today() && !done {
                    Tone::Wait
                } else {
                    Tone::Plain
                },
            );
        }
        if let Some(editor) = plan.editor.as_ref().filter(|e| e.task.id == id) {
            let card = editor
                .task
                .context
                .workspace
                .zip(editor.task.context.cards.first().copied());
            return div()
                .flex()
                .flex_col()
                .px(space::s8())
                .children(card.map(|(workspace, card)| {
                    Button::new(key("open-card"), "Open attached card")
                        .size(ButtonSize::Small)
                        .on_press(act(cx, move |s, w, cx| s.task_card(workspace, card, w, cx)))
                }))
                .child(
                    div()
                        .h(text::body().line * 6.)
                        .child(Textarea::new(&editor.text).h_full()),
                )
                .into_any_element();
        }
        let title = t.title.clone();
        let list = plan.list;
        let ink = cx.look().focus;
        div()
            .id(key("drop"))
            .on_drag(
                Carry::Task(u128::from_be_bytes(id.bytes())),
                move |_, _, _, cx| {
                    cx.new(|_| Drag {
                        title: title.clone(),
                    })
                },
            )
            .drag_over::<Carry>(move |el, d, _, _| {
                if matches!(d, Carry::Task(_)) {
                    el.border_t_2().border_color(ink)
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
            .child(row)
            .into_any_element()
    }
}
