use super::super::{
    act, act_at,
    words::{say_day, say_whole_day},
};
use super::lines::{day, works};
use super::*;
use crate::shell::{creature::at_work, menu::Subject, work};
use gpui::{
    canvas, div, prelude::FluentBuilder as _, Animation, AnimationExt as _, AnyElement, App,
    Bounds, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, RenderImage,
    SharedString, StatefulInteractiveElement, Styled,
};
use std::{cell::RefCell, collections::HashMap, rc::Rc, sync::Arc};
use zephium_ui::{
    material::{Lit as _, Reach, Relief},
    parts::{
        answer::{site_mark, Scale},
        place::{self, Empty, GroupHead},
        sidebar::Carry,
        Button, ButtonKind, ButtonSize, ListRow, Name, RunState, Segment, Segmented, Stand,
        StandButton, StandMark, Typed as _, Weight,
    },
    sign::{Glyph, Sign},
    tokens::{motion, radius, size, space, text, ActiveLook as _, Depth},
};

/// Where things that open a menu stand in the window.
pub(super) type Spots = Rc<RefCell<HashMap<&'static str, Bounds<Pixels>>>>;

pub(super) type Listed = (List, &'static str, Sign);
/// What is there to do, before the projects.
pub(super) const LISTS: [Listed; 3] = [
    (List::Today, "Today", Sign::Today),
    (List::Upcoming, "Upcoming", Sign::Calendar),
    (List::Anytime, "Anytime", Sign::Inbox),
];
pub(super) const DONE: Listed = (List::Done, "Done", Sign::Tick);
/// Seldom gone to, so they are kept in the menu of the list.
pub(super) const RARE: [Listed; 2] = [
    (List::All, "All tasks", Sign::Task),
    (List::Trash, "Removed", Sign::Delete),
];

fn bare(id: impl Into<gpui::ElementId>, name: impl Into<SharedString>) -> Button {
    Button::new(id, name)
        .size(ButtonSize::Small)
        .kind(ButtonKind::Bare)
}

/// How high a task is that says nothing but its name.
pub(super) fn row_height(two_lines: bool) -> Pixels {
    if two_lines {
        size::control_l()
    } else {
        size::table_row() - space::s4()
    }
}

fn icon(id: &'static str, sign: Sign, name: &'static str) -> Button {
    Button::icon(id, sign, name).kind(ButtonKind::Bare)
}

/// How much it matters and when it is, at the end of a line.
pub(crate) fn say_known(
    priority: Priority,
    when: String,
    late: bool,
    cx: &App,
) -> Option<gpui::Div> {
    let level = menus::level(priority);
    let look = cx.look();
    (level > 0 || !when.is_empty()).then(|| {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8())
            .step(text::small())
            .figures()
            .text_color(if late {
                look.status.bad.text
            } else {
                look.ink.tertiary
            })
            .when(level > 0, |el| el.child(Weight::new(level).quiet(late)))
            .when(!when.is_empty(), |el| el.child(when))
    })
}

/// What was understood of a task as it was written, `without` where it names
/// no day.
pub(crate) fn understood(w: &super::super::Written, without: &str, today: Date) -> String {
    let when = match (w.due, &w.time) {
        (Some(due), Some(time)) => format!("{}, {time}", say_day(due, today)),
        (Some(due), None) => say_day(due, today),
        (None, _) if w.later => "Someday".into(),
        (None, _) => without.into(),
    };
    let mut read = vec![when];
    read.extend(w.repeat.as_ref().map(words::say_repeat));
    read.extend(w.duration.map(menus::say_minutes));
    read.extend(w.deadline.map(|d| format!("by {}", say_day(d, today))));
    read.join("  ·  ")
}

/// What else is known of it by itself.
pub(crate) fn facts(t: &p::TaskSummary, today: Date) -> Vec<String> {
    let open = !t.state.closed();
    let mut words = Vec::new();
    if t.steps.1 > 0 {
        words.push(format!("{} of {}", t.steps.0, t.steps.1));
    }
    if let Some(m) = t.duration.filter(|_| open) {
        words.push(menus::say_minutes(m));
    }
    if let Some(d) = t.deadline.filter(|_| open && t.due.is_some()) {
        words.push(format!("by {}", say_day(d, today)));
    }
    words.extend(t.labels.iter().take(3).map(|l| format!("#{l}")));
    words
}

/// How a task stands, the way it is about to be when it was just pressed.
pub(crate) fn stand(state: p::TaskState, ticking: bool) -> Stand {
    use p::TaskState::*;
    match state {
        _ if ticking && state.closed() => Stand::Todo,
        _ if ticking => Stand::Done,
        Inbox | Ready => Stand::Todo,
        Running => Stand::Doing,
        Waiting => Stand::Waiting,
        NeedsYou => Stand::Asks,
        Done => Stand::Done,
        Cancelled => Stand::Dropped,
    }
}

pub(super) fn say_state(state: p::TaskState) -> &'static str {
    use p::TaskState::*;
    match state {
        Inbox | Ready => "To do",
        Running => "Doing",
        Waiting => "Waiting",
        NeedsYou => "Is it done?",
        Done => "Done",
        Cancelled => "Won’t do",
    }
}

/// "Fri" of the week ahead, "8 Jan" after it.
pub(super) fn weekday(day: Date, today: Date) -> String {
    let near = (0..7).any(|n| today.add_days(n) == Some(day));
    if near {
        words::say_weekday(day)
    } else {
        say_day(day, today)
    }
}

/// A task on its way under the pointer.
pub(super) struct Drag {
    pub title: SharedString,
    pub stand: Stand,
}
impl gpui::Render for Drag {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        div()
            .flex()
            .items_center()
            .gap(space::s12())
            .px(space::s12())
            .h(size::control_l())
            .max_w(size::peek())
            .bg(look.tone.overlay)
            .shadow(look.shadow(Depth::Overlay))
            .lit(radius::row(), look.edge(Relief::Raised, Reach::Panel))
            .step(text::label())
            .text_color(look.ink.primary)
            .child(StandMark::new(self.stand))
            .child(div().one_line().child(self.title.clone()))
    }
}

/// The mark of a page's site, or that it is a page.
pub(in crate::shell) fn page_mark(
    picture: Option<Arc<RenderImage>>,
    site: &str,
    side: Pixels,
    cx: &App,
) -> AnyElement {
    let look = cx.look();
    if picture.is_none() && site.is_empty() {
        return Glyph::new(Sign::Page)
            .size(side)
            .color(look.ink.tertiary)
            .into_any_element();
    }
    site_mark(picture, site, f32::from(side), &look, Scale(1.)).into_any_element()
}

impl Shell {
    /// Notes where `el` stands, so a menu can open under it.
    /// The mark of a task, also while somebody else has it: only a question
    /// is one for the person to answer.
    pub(super) fn stand_of(&self, id: ResourceId, state: p::TaskState, ticking: bool) -> Stand {
        let away = self.work.item(id).filter(|_| self.work.is_away(id));
        match away.map(|item| item.state) {
            Some(p::WorkState::Review | p::WorkState::Failed)
                if state == p::TaskState::NeedsYou =>
            {
                stand(p::TaskState::Ready, ticking)
            }
            _ => stand(state, ticking),
        }
    }

    pub(super) fn spot(&self, key: &'static str, el: AnyElement) -> gpui::Div {
        let spots = self.places.planner.spots.clone();
        div().relative().child(el).child(
            canvas(
                move |bounds, _, _| {
                    spots.borrow_mut().insert(key, bounds);
                },
                |_, _, _, _| (),
            )
            .absolute()
            .inset_0(),
        )
    }

    pub(super) fn ticking(&self, id: ResourceId) -> bool {
        let scope = self.store.scope().0;
        let mut ticks = self.places.ticks.iter();
        ticks.any(|tick| tick.scope == scope && tick.ids.contains(&id))
    }

    /// The name, the site and the picture of a page a task is about.
    /// What kind of thing a task is about.
    pub(super) fn sign_of(&self, card: p::CardId) -> Sign {
        let card = self.card(card);
        card.map_or(Sign::Page, |c| crate::shell::field::card_sign(&c.kind))
    }

    /// The mark of its site where it is a page, and of what it is otherwise.
    pub(super) fn mark_of(&self, card: p::CardId, side: Pixels, cx: &App) -> AnyElement {
        let (_, site, picture) = self.page_words(card);
        match self.sign_of(card) {
            Sign::Page => page_mark(picture, &site, side, cx),
            sign => Glyph::new(sign)
                .size(side)
                .color(cx.look().ink.tertiary)
                .into_any_element(),
        }
    }

    pub(super) fn page_words(
        &self,
        card: p::CardId,
    ) -> (SharedString, SharedString, Option<Arc<RenderImage>>) {
        let board = self.board.borrow();
        let Some(face) = board.faces.get(&card) else {
            return ("The page it is about".into(), "".into(), None);
        };
        let url = face.url.as_deref().unwrap_or_default();
        let host = crate::media::site(url);
        let site: SharedString = crate::media::site_name(url).unwrap_or_default().into();
        let title = if face.title.is_empty() {
            site.clone()
        } else {
            face.title.clone()
        };
        (title, site, board.icon(card, host.as_deref()))
    }

    pub(in crate::shell) fn show_runs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.fold_task(cx);
        if self.places.planner.editing() {
            return;
        }
        self.places.planner.runs = true;
        self.focus_at(At::Tasks, window, cx);
        cx.notify();
    }

    /// The tasks, beside the page or in the middle of the window.
    pub(in crate::shell::places) fn render_tasks(
        &mut self,
        room: Pixels,
        side: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let whole = self.places.open == Some(Panel::Tasks);
        if side && whole {
            return self.task_lists(cx);
        }
        // The card beside them shows the lists.
        let apart = self.lists_in_card(Panel::Tasks);
        if self.places.planner.runs {
            let wide = if side {
                room - space::s8() * 2.
            } else {
                place::column(room)
            };
            return self.render_runs(wide, window, cx);
        }
        self.load_list(cx);
        if !cx.has_active_drag() {
            self.places.planner.gap = None;
        }
        let folded = side || place::narrow(room);
        let nav = !folded && !apart;
        let width = if side {
            room - space::s8() * 2.
        } else {
            place::content_width(room)
        };
        let rail = size::menu_choices() - space::s24();
        let wide = if nav {
            width - rail - space::s32()
        } else {
            width
        };
        let plan = &mut self.places.planner;
        plan.on_board = plan.board && !side && !matches!(plan.list, List::Done | List::Trash);
        let on_board = plan.on_board;
        let list = plan.list;
        let two_lines = wide < size::menu_choices() * 3.;
        let finds = plan.command == Some("/");
        let head = self.list_head(side, folded && !apart, cx);
        let about = self.list_about(cx);
        let compose =
            (list != List::Trash || finds).then(|| self.render_compose(two_lines, window, cx));
        let plan = &self.places.planner;
        let open = plan.opened(At::Tasks);
        let over = open.filter(|_| on_board).map(|e| {
            div()
                .absolute()
                .top(size::table_row() * 2.)
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .id("opened-over")
                        .occlude()
                        .w(size::menu_choices() * 2.6 + space::s24() * 2.)
                        .max_h(size::place() * 0.8)
                        // The room its shadow needs.
                        .p(space::s24())
                        .overflow_y_scroll()
                        .child(self.render_opened(e, true, window, cx)),
                )
        });
        // A task that is in no list here still opens.
        let outside = open
            .filter(|e| !on_board && !plan.visible().contains(&e.task.id))
            .map(|e| self.render_opened(e, two_lines, window, cx));
        let body = if plan.rows().is_empty() {
            self.no_tasks(cx)
        } else if on_board {
            self.task_board(wide, cx)
        } else {
            let scroll = self.places.planner.scroll();
            gpui::list(
                scroll,
                cx.processor(move |s, i, window, cx| {
                    div()
                        .w(wide + space::s8() * 2.)
                        .px(space::s8())
                        .child(s.line_at(i, two_lines, window, cx))
                        .into_any_element()
                }),
            )
            .size_full()
            .into_any_element()
        };
        let main = div()
            .relative()
            .flex()
            .flex_col()
            .h_full()
            .w(wide)
            .flex_none()
            .child(head)
            .children(about)
            .children(compose)
            .children(outside)
            .child(
                div()
                    .id("task-list")
                    .role(gpui::Role::List)
                    .aria_label("Tasks")
                    .flex_1()
                    .min_h_0()
                    // The room the shadow of an open task needs.
                    .when(!on_board, |el| el.mx(-space::s8()))
                    .child(body),
            )
            .children(self.list_foot(cx))
            .children(over);
        self.place_frame(At::Tasks, "tasks-place", cx)
            .flex_row()
            .on_key_down(cx.listener(Self::plan_key))
            .on_action(cx.listener(|s, _: &crate::shell::actions::Undo, w, cx| {
                if s.places
                    .hands
                    .tasks
                    .focus
                    .as_ref()
                    .is_some_and(|f| f.is_focused(w))
                {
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
            .gap(space::s32())
            .w(width)
            .mx_auto()
            .h_full()
            .children(nav.then(|| {
                let nav = self.task_nav(false, cx).pt(size::table_row());
                nav.w(rail).h_full()
            }))
            .child(main)
            .into_any_element()
    }

    fn list_name(&self) -> SharedString {
        let plan = &self.places.planner;
        match plan.project() {
            Some(project) => project.title.clone().into(),
            None => LISTS
                .iter()
                .chain([&DONE])
                .chain(&RARE)
                .find(|(list, ..)| *list == plan.list)
                .map_or("Project", |(_, name, _)| *name)
                .into(),
        }
    }

    fn list_head(&self, side: bool, folded: bool, cx: &Context<Self>) -> AnyElement {
        let look = cx.look();
        let plan = &self.places.planner;
        let list = plan.list;
        let name = if folded && list == List::Today {
            "Tasks".into()
        } else {
            self.list_name()
        };
        let title = div()
            .id("task-title")
            .flex()
            .min_w_0()
            .items_center()
            .gap(space::s6())
            .step(if side { text::title() } else { text::heading() })
            .text_color(look.ink.primary)
            .child(div().one_line().child(name))
            .when(folded, |el| {
                let lists = act(cx, |s, w, cx| s.task_menu(TaskMenu::Lists, w, cx));
                el.cursor_pointer()
                    .child(
                        Glyph::new(Sign::Down)
                            .size(size::icon_s())
                            .color(look.ink.tertiary),
                    )
                    .on_mouse_down(MouseButton::Left, move |_, w, cx| {
                        cx.stop_propagation();
                        lists(w, cx)
                    })
            });
        let title = self
            .spot(TaskMenu::Lists.key(), title.into_any_element())
            .min_w_0();
        self.first_line(side)
            .gap(space::s4())
            .child(title)
            .when(list == List::Today && !folded, |el| {
                el.child(
                    div()
                        .pl(space::s6())
                        .pt(space::s4())
                        .step(text::body())
                        .text_color(look.ink.tertiary)
                        .child(say_whole_day(self.today())),
                )
            })
            .child(div().flex_1())
            .when(!plan.selected.is_empty(), |el| {
                let words = format!("{} selected", plan.selected.len());
                el.child(
                    bare("clear-selected", words)
                        .sign(Sign::Close)
                        .on_press(act(cx, |s, _, cx| {
                            s.places.planner.selected.clear();
                            cx.notify();
                        })),
                )
            })
            .when(!side, |el| {
                el.child(self.task_views(cx)).child(div().w(space::s4()))
            })
            .child(
                self.spot(
                    TaskMenu::List.key(),
                    icon("list-more", Sign::More, "More")
                        .on(self.menu_subject(cx) == Some(Subject::Task(TaskMenu::List)))
                        .on_open(act_at(cx, |s, _, w, cx| s.task_menu(TaskMenu::List, w, cx)))
                        .into_any_element(),
                ),
            )
            .child(
                place::split_button("split-tasks", side)
                    .help_keys("B")
                    .on_press(act(cx, |s, _, cx| s.split_panel(Panel::Tasks, cx))),
            )
            .into_any_element()
    }

    /// What a project is about, to press and change.
    fn list_about(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let project = self.places.planner.project()?;
        (!project.notes.is_empty()).then(|| {
            let look = cx.look();
            div()
                .id("project-notes")
                .flex_none()
                .px(space::s8())
                .pb(space::s4())
                .cursor_pointer()
                .step(text::body())
                .text_color(look.ink.secondary)
                .hover(|el| el.text_color(look.ink.primary))
                .line_clamp(2)
                .text_ellipsis()
                .child(project.notes.clone())
                .on_click(cx.listener(|s, _, w, cx| s.run_command("notes", w, cx)))
                .into_any_element()
        })
    }

    fn list_foot(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let plan = &self.places.planner;
        let (list, offset) = (plan.list, plan.offset);
        let more = plan.page.as_ref().is_some_and(|p| p.more);
        let page = p::TASK_PAGE as u32;
        let turn = |offset: u32| {
            act(cx, move |s, w, cx| {
                if s.places.planner.command != Some("/") {
                    return s.show_list(list, offset, w, cx);
                }
                s.places.planner.offset = offset;
                s.places.planner.key = None;
                cx.notify();
            })
        };
        let finds = plan.command == Some("/") && !plan.filter.is_empty() && list != List::Trash;
        (offset > 0 || more || finds).then(|| {
            div()
                .flex()
                .flex_none()
                .gap(space::s8())
                .py(space::s8())
                .when(offset > 0, |el| {
                    el.child(
                        bare("previous", "Earlier").on_press(turn(offset.saturating_sub(page))),
                    )
                })
                .when(more, |el| {
                    el.child(bare("next", "More tasks").on_press(turn(offset + page)))
                })
                .when(finds, |el| {
                    el.child(
                        bare("find-removed", "Look among removed tasks")
                            .sign(Sign::Delete)
                            .on_press(act(cx, |s, _, cx| s.find_removed(cx))),
                    )
                })
                .into_any_element()
        })
    }

    fn no_tasks(&self, cx: &Context<Self>) -> AnyElement {
        let plan = &self.places.planner;
        if plan.page.is_none() {
            // It is read in a moment, which needs no words.
            if plan.loading.is_some() {
                return div().into_any_element();
            }
            return Empty::new("Couldn’t open your tasks", "They are safe. Try once more.")
                .action(
                    Button::new("retry", "Try again").on_press(act(cx, |s, _, cx| {
                        s.places.planner.key = None;
                        cx.notify();
                    })),
                )
                .into_any_element();
        }
        if !plan.filter.is_empty() {
            return Empty::new("Nothing found", "Try another word or a label.").into_any_element();
        }
        let (name, about) = match plan.list {
            List::Today => ("A free day", ""),
            List::Upcoming => (
                "Nothing ahead",
                "Write a day with a task, like “Friday 15:00”.",
            ),
            List::Anytime | List::Someday => ("Nothing waits", "Tasks without a day stand here."),
            List::All => ("No tasks yet", ""),
            List::Done => ("Nothing done yet", "What you finish is kept here."),
            List::Trash => (
                "Nothing removed",
                "Removed tasks can be put back from here.",
            ),
            List::Project(_) => ("An empty project", "Write its first task above."),
        };
        if about.is_empty() {
            // A day with nothing in it needs no more than a word, where the
            // first task will stand.
            return div()
                .id("no-tasks")
                .px(space::s16())
                .pt(space::s12())
                .step(text::body())
                .text_color(cx.look().ink.tertiary)
                .child(name)
                .into_any_element();
        }
        Empty::new(name, about).into_any_element()
    }

    pub(super) fn task_views(&self, cx: &Context<Self>) -> impl IntoElement {
        let plan = &self.places.planner;
        let current = usize::from(plan.on_board);
        let weak = cx.weak_entity();
        let views = Segmented::new(
            "task-views",
            "Task view",
            vec![
                Segment::icon("List", Sign::Task),
                Segment::icon("Board", Sign::Canvas),
            ],
            current,
        )
        .on_change(move |i, w, cx| {
            if current == i {
                return;
            }
            let _ = weak.update(cx, |s, cx| {
                s.fold_task(cx);
                let today = s.today();
                let plan = &mut s.places.planner;
                plan.board = i == 1;
                plan.lay(None, today);
                if plan.board && matches!(plan.list, List::Done | List::Trash) {
                    return s.show_list(List::Today, 0, w, cx);
                }
                s.focus_at(At::Tasks, w, cx);
                cx.notify();
            });
        });
        #[cfg(all(debug_assertions, feature = "check-app"))]
        let views =
            crate::shell::check::locate_segment(views, self.places.control.clone(), 1 - current, 2);
        views
    }

    fn task_nav(&self, slim: bool, cx: &Context<Self>) -> gpui::Stateful<gpui::Div> {
        let look = cx.look();
        let plan = &self.places.planner;
        let nav = div()
            .id("task-nav")
            .overflow_y_scroll()
            .flex_none()
            .step(text::body())
            .text_color(look.ink.secondary);
        let today = self.today();
        let tab = |i: usize, list: List, name: &str, sign: Sign| {
            let change = match list {
                List::Today => Change::Day(Some(today)),
                List::Upcoming => Change::Day(today.add_days(1)),
                List::Anytime => Change::Schedule(None, None),
                List::Project(id) => Change::Project(Some(id), None),
                _ => Change::Complete,
            };
            let on = plan.list == list && !plan.runs;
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
                        .slim(slim)
                        .on_press(act(cx, move |s, w, cx| s.show_list(list, 0, w, cx)))
                        .chosen(on)
                        .lead(Glyph::new(sign).color(if on {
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
                                        .figures()
                                        .text_color(look.ink.tertiary)
                                        .child(count),
                                )
                            },
                        ),
                )
        };
        let head = div()
            .mt(space::s16())
            .h(size::row())
            .pl(if slim { space::s8() } else { space::s12() })
            .pr(space::s4())
            .flex()
            .items_center()
            .justify_between()
            .step(text::small())
            .text_color(look.ink.tertiary)
            .child("Projects")
            .child(
                Button::icon("new-project", Sign::Add, "New project")
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
                    .on_press(act(cx, |s, w, cx| s.run_command("project", w, cx))),
            );
        let projects = plan.projects.iter().enumerate();
        let lists = LISTS.iter().enumerate();
        let lists = lists.map(|(i, (list, name, sign))| tab(i, *list, name, *sign));
        let (done, name, sign) = DONE;
        nav.children(lists)
            .child(head)
            .children(projects.map(|(i, project)| {
                let at = LISTS.len() + 1 + i;
                tab(at, List::Project(project.id), &project.title, Sign::Folder)
            }))
            .child(div().h(space::s16()))
            // Nothing speaks of an agent before one has worked.
            .when(plan.runs || self.agent_worked(), |el| {
                el.child(
                    ListRow::new("agent-work", "Agent’s work")
                        .slim(slim)
                        .chosen(plan.runs)
                        .on_press(act(cx, |s, w, cx| s.show_runs(w, cx)))
                        .lead(Glyph::new(Sign::Agent).color(look.ink.secondary)),
                )
            })
            .child(tab(LISTS.len(), done, name, sign))
    }

    /// The lists in the card, while their tasks stand in the middle.
    fn task_lists(&self, cx: &Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .size_full()
            .px(space::s8())
            .child(
                self.first_line(true)
                    .step(text::title())
                    .text_color(cx.look().ink.primary)
                    .child("Tasks"),
            )
            .child(self.task_nav(true, cx).flex_1().min_h_0().pt(space::s8()))
            .into_any_element()
    }

    fn line_at(
        &mut self,
        i: usize,
        two_lines: bool,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let plan = &self.places.planner;
        let Some(line) = plan.lines.get(i) else {
            return div().into_any_element();
        };
        let look = cx.look();
        let today = self.today();
        let list = plan.list;
        match line {
            Line::Task(at) => self.plan_row(*at, two_lines, window, cx),
            Line::End => div()
                .id("after-last-task")
                .h(size::table_row())
                .drag_over::<Carry>(move |el, _, _, _| el.border_t_2().border_color(look.focus))
                .on_drop(cx.listener(move |s, d: &Carry, _, cx| {
                    if let Carry::Task(task) = *d {
                        s.drop_task(task.into(), Change::Before(list, None), cx);
                    }
                }))
                .into_any_element(),
            Line::Head { group, count, open } => {
                let name = group.name(today);
                let count = match group {
                    Group::Day(_) => 0,
                    _ => *count,
                };
                let takes = group.takes(list, today);
                let turned = group.clone();
                let head = GroupHead::new(("group", i), name, count);
                let head = if group.folds() {
                    let turn = act(cx, move |s, _, cx| s.fold_group(turned.clone(), cx));
                    head.folds(*open, turn)
                } else {
                    head
                };
                div()
                    .id(("group-drop", i))
                    .ml(-space::s4())
                    .when(i > 0, |el| el.pt(space::s8()))
                    .when_some(takes, |el, change| {
                        el.drag_over::<Carry>(move |el, _, _, _| el.bg(look.fill.quiet_on))
                            .on_drop(cx.listener(move |s, d: &Carry, _, cx| {
                                if let Carry::Task(task) = *d {
                                    s.drop_task(task.into(), change.clone(), cx);
                                }
                            }))
                    })
                    .child(head)
                    .into_any_element()
            }
        }
    }

    /// Its day and hour, where the list does not say them.
    fn say_when(&self, t: &p::TaskSummary) -> (String, bool) {
        let today = self.today();
        let list = self.places.planner.list;
        let due = day(t);
        let late = !t.state.closed() && due.is_some_and(|d| d < today);
        let said = match due {
            _ if t.state.closed() => None,
            Some(d) if list == List::Upcoming || list == List::Today && d == today => None,
            Some(d) => Some(say_day(d, today)),
            None => None,
        };
        let said = match (said, &t.time) {
            (Some(day), Some(time)) => format!("{day} {time}"),
            (Some(day), None) => day,
            (None, Some(time)) if !t.state.closed() => time.clone(),
            (None, _) => String::new(),
        };
        (said, late)
    }

    /// What an agent does on it right now, or what it waits for.
    fn say_doing(&self, t: &p::TaskSummary, mark: bool, cx: &Context<Self>) -> Option<AnyElement> {
        let look = cx.look();
        let line = div()
            .min_w_0()
            .step(text::small())
            .figures()
            .text_color(look.status.wait.text);
        let Some((run, state)) = t.run.filter(|_| !t.state.closed()) else {
            let asks = t.state == p::TaskState::NeedsYou;
            return asks.then(|| line.child(say_state(t.state)).into_any_element());
        };
        let (at, words) = self.say_work(run, state);
        let ink = match at {
            RunState::Waiting => look.status.wait.text,
            RunState::Done => look.status.good.text,
            _ => look.ink.secondary,
        };
        let open = act(cx, move |s, w, cx| s.open_work(run, w, cx));
        let line = line
            .id(SharedString::from(format!("doing-{}", t.id)))
            .role(gpui::Role::Button)
            .aria_label(words.clone())
            .tab_index(0)
            .focus_visible(|el| el.shadow(look.focus_shadow()))
            .flex()
            .items_center()
            .gap(space::s6())
            .text_color(ink)
            .cursor_pointer()
            .hover(|el| el.text_color(look.ink.primary))
            .when(mark, |el| el.child(at_work(at)))
            .child(div().min_w_0().one_line().child(words))
            .on_click(move |_, w, cx| {
                cx.stop_propagation();
                open(w, cx)
            });
        Some(line.into_any_element())
    }

    /// What else is known of it: the page, the project.
    fn say_facts(
        &self,
        t: &p::TaskSummary,
        two_lines: bool,
        short: bool,
        cx: &Context<Self>,
    ) -> Option<gpui::Div> {
        let look = cx.look();
        let plan = &self.places.planner;
        let today = self.today();
        let mut words: Vec<String> = Vec::new();
        let project = plan
            .projects
            .iter()
            .find(|p| Some(p.id) == t.project && plan.list != List::Project(p.id));
        if let Some(project) = project {
            words.push(project.title.clone());
        }
        words.extend(facts(t, today));
        if two_lines {
            // The rest shows when it is open.
            words.truncate(match (t.page.is_some(), short) {
                (true, true) => 0,
                (true, false) | (false, true) => 1,
                (false, false) => 2,
            });
        }
        let page = t.page.map(|card| {
            let (_, site, _) = self.page_words(card);
            let mark = self.mark_of(card, size::ring_m(), cx);
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(space::s4())
                .child(mark)
                .child(site)
        });
        (page.is_some() || !words.is_empty()).then(|| {
            div()
                .flex()
                .min_w_0()
                .items_center()
                .gap(space::s8())
                .step(text::small())
                .figures()
                .text_color(look.ink.tertiary)
                .children(page)
                .when(!words.is_empty(), |el| {
                    el.child(div().min_w_0().one_line().child(words.join("  ·  ")))
                })
        })
    }

    fn plan_row(
        &self,
        i: usize,
        two_lines: bool,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let plan = &self.places.planner;
        let Some(t) = plan.rows().get(i) else {
            return div().into_any_element();
        };
        let look = cx.look();
        let id = t.id;
        if let Some(editor) = plan.opened(At::Tasks).filter(|e| e.task.id == id) {
            return self.render_opened(editor, two_lines, window, cx);
        }
        let key = |s: &str| SharedString::from(format!("{s}-{id}"));
        let list = plan.list;
        let closed = t.state.closed();
        let ticking = self.ticking(id);
        let over = closed != ticking;
        let keys = self
            .places
            .hands
            .tasks
            .focus
            .as_ref()
            .is_some_and(|f| f.contains_focused(window, cx));
        let cursor = self.places.hands.tasks.cursor == Some(id) && keys;
        let about = self.menu_subject(cx) == Some(Subject::Task(TaskMenu::Task(id)));
        let marked = plan.selected.contains(&id) || cursor || about;
        let state = match t.state {
            p::TaskState::Ready if works(t) => p::TaskState::Running,
            state => state,
        };
        let (when, late) = self.say_when(t);
        let title = div()
            .min_w_0()
            .step(if two_lines {
                text::label()
            } else {
                text::reading()
            })
            .text_color(if over {
                look.ink.tertiary
            } else {
                look.ink.primary
            })
            .map(|el| {
                // Beside a page a long name may take a second line.
                if two_lines {
                    el.line_clamp(2).text_ellipsis().child(t.title.clone())
                } else {
                    el.child(Name::new(t.title.clone()))
                }
            });
        let has = self.who_has(id, cx).filter(|_| !closed);
        let (has, doing) = match has {
            Some((at, words, mark)) => {
                let ink = match at {
                    work::At::Asks => look.status.wait.text,
                    work::At::Ready => look.ink.primary,
                    _ => look.ink.tertiary,
                };
                let line = div()
                    .min_w_0()
                    .one_line()
                    .step(text::small())
                    .text_color(ink)
                    .child(words);
                (Some(mark), Some(line.into_any_element()))
            }
            None => (None, self.say_doing(t, false, cx)),
        };
        // Beside a page there is room for one of them.
        let facts = self
            .say_facts(t, two_lines, !when.is_empty(), cx)
            .filter(|_| !two_lines || doing.is_none());
        let priority = if over { Default::default() } else { t.priority };
        // The name has its line to itself where there is another one.
        let below = two_lines && (doing.is_some() || facts.is_some());
        let mut known = say_known(priority, when, late, cx);
        let words = if two_lines {
            let second = below.then(|| {
                div()
                    .flex()
                    .items_center()
                    .gap(space::s8())
                    .child(div().flex_1().min_w_0().children(doing).children(facts))
                    .children(known.take())
            });
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(title)
                .children(second)
        } else {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(space::s12())
                .child(title.flex_shrink_0().max_w_full())
                .children(doing)
                .children(facts)
        };
        let mark = if list == List::Trash {
            StandMark::new(stand(state, false)).into_any_element()
        } else {
            let press = act(cx, move |s, w, cx| {
                s.focus_at(At::Tasks, w, cx);
                s.tick_task(id, closed, cx);
            });
            StandButton::new(
                key("done"),
                format!("Done: {}", t.title),
                self.stand_of(id, state, ticking),
            )
            .fresh(ticking)
            .on_press(press)
            .into_any_element()
        };
        let run = t
            .run
            .filter(|_| !closed && has.is_none())
            .map(|(run, state)| {
                let open = act(cx, move |s, w, cx| s.open_work(run, w, cx));
                div()
                    .id(key("run"))
                    .flex_none()
                    .cursor_pointer()
                    .child(at_work(self.say_work(run, state).0))
                    .on_click(move |_, w, cx| {
                        cx.stop_propagation();
                        open(w, cx)
                    })
            });
        let waits = t.agent && run.is_none() && has.is_none() && !closed;
        let ends =
            known.is_some() || has.is_some() || waits || run.is_some() || list == List::Trash;
        let end = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8())
            .children(known)
            .when(waits, |el| el.child(at_work(RunState::Starting)))
            .children(run)
            .children(has)
            .when(list == List::Trash, |el| {
                el.child(
                    bare(key("back"), "Put back").on_press(act(cx, move |s, _, cx| {
                        s.commit_plan(Edit::Change(vec![id], Change::Restore), cx)
                    })),
                )
            });
        let first = |el: gpui::Div| {
            el.when(two_lines, |el| el.h(text::label().line))
                .flex()
                .items_center()
        };
        let row = div()
            .id(key("task"))
            .role(gpui::Role::ListItem)
            .aria_label(t.title.clone())
            .aria_selected(marked)
            .when(cursor && window.last_input_was_keyboard(), |el| {
                el.aria_active_descendant()
            })
            .w_full()
            .flex()
            .items_center()
            .min_h(row_height(two_lines))
            .py(space::s6())
            // What stands beside the name keeps to its first line.
            .when(two_lines, |el| {
                el.items_start()
                    .py((row_height(true) - text::label().line) / 2.)
            })
            .gap(space::s12())
            .px(space::s8())
            .rounded(radius::row())
            .cursor_pointer()
            .when(marked, |el| el.bg(look.fill.quiet))
            .when(!marked, |el| el.hover(|el| el.bg(look.fill.quiet_hover)))
            .child(first(div().flex_none()).child(mark))
            .child(words)
            .children(ends.then(|| first(end)))
            .on_click(cx.listener(move |s, event: &gpui::ClickEvent, w, cx| {
                s.places.hands.tasks.cursor = Some(id);
                if event.modifiers().shift || event.modifiers().secondary(cx) {
                    s.run_command("x", w, cx);
                } else if s.places.planner.list == List::Trash {
                    s.focus_at(At::Tasks, w, cx);
                    cx.notify();
                } else {
                    s.unfold(id, false, w, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |s, event: &gpui::MouseDownEvent, w, cx| {
                    s.fold_task(cx);
                    s.places.planner.month = None;
                    let menu = Subject::Task(TaskMenu::Task(id));
                    s.open_menu(menu, event.position, w, cx);
                    cx.stop_propagation();
                }),
            );
        let row = if self.places.hands.tasks.cursor == Some(id) {
            self.spot("row", row.into_any_element()).into_any_element()
        } else {
            row.into_any_element()
        };
        let (title, mark) = (SharedString::from(t.title.clone()), stand(state, false));
        div()
            .id(key("drop"))
            .w_full()
            .when(plan.gap == Some(id), |el| el.pt(size::control_l()))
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
                        stand: mark,
                    })
                },
            )
            .on_drop(cx.listener(move |s, d: &Carry, _, cx| {
                if let Carry::Task(task) = *d
                    && !s.places.planner.ids(task.into()).contains(&id)
                {
                    s.drop_task(task.into(), Change::Before(list, Some(id)), cx);
                }
            }))
            .child(match plan.folded.filter(|(folded, ..)| *folded == id) {
                Some((_, high, turn)) if !self.reduce() => div()
                    .child(row)
                    .with_animation(
                        ("fold", turn),
                        Animation::new(motion::fold()),
                        move |el, t| {
                            if t >= 1. {
                                return el;
                            }
                            el.min_h(high * (1. - t).powi(3))
                        },
                    )
                    .into_any_element(),
                _ => row,
            })
            .into_any_element()
    }

    fn task_board(&self, width: Pixels, cx: &Context<Self>) -> AnyElement {
        let look = cx.look();
        let plan = &self.places.planner;
        let mut board = div()
            .id("status-board")
            .track_scroll(&plan.board_scroll)
            .flex()
            .size_full()
            .pt(space::s16())
            .pb(space::s16())
            .gap(space::s12())
            .overflow_x_scroll();
        let col = ((width - space::s12() * 3.) / 4.).max(size::menu_choices() - space::s32());
        for (i, (state, name)) in lines::STATES.into_iter().enumerate() {
            let Some(scroll) = plan.lanes[i].clone() else {
                continue;
            };
            let count = plan.columns[i].len();
            let head = div()
                .flex()
                .flex_none()
                .items_center()
                .h(size::control_m())
                .px(space::s8())
                .gap(space::s8())
                .child(StandMark::new(stand(state, false)))
                .child(div().step(text::label()).child(name))
                .child(
                    div()
                        .step(text::small())
                        .figures()
                        .text_color(look.ink.tertiary)
                        .child(count.to_string()),
                );
            let lane = div()
                .id(("column", i))
                .aria_label(format!("{name}, {count} tasks"))
                .h_full()
                .w(col)
                .flex_none()
                .flex()
                .flex_col()
                .gap(space::s4())
                .p(space::s6())
                .rounded(radius::card())
                .drag_over::<Carry>(move |el, carry, _, _| {
                    if matches!(carry, Carry::Task(_)) {
                        el.bg(look.fill.quiet)
                    } else {
                        el
                    }
                })
                .on_drop(cx.listener(move |s, d: &Carry, _, cx| {
                    if let Carry::Task(task) = *d
                        && let Some(row) =
                            s.places.planner.rows().iter().find(|r| r.id == task.into())
                        && lines::column_for(row) != i
                    {
                        s.commit_plan(Edit::Change(vec![row.id], Change::MoveTo(state)), cx)
                    }
                }))
                .child(head)
                .child(
                    div().flex_1().min_h_0().child(
                        gpui::list(
                            scroll,
                            cx.processor(move |s, at, _, cx| s.board_card(i, at, cx)),
                        )
                        .size_full(),
                    ),
                );
            board = board.child(lane);
        }
        board.into_any_element()
    }

    fn board_card(&self, column: usize, at: usize, cx: &Context<Self>) -> AnyElement {
        let plan = &self.places.planner;
        let row = plan.columns[column]
            .get(at)
            .and_then(|i| plan.rows().get(*i));
        let Some(t) = row else {
            return div().into_any_element();
        };
        let look = cx.look();
        let id = t.id;
        let key = |s: &str| SharedString::from(format!("{s}-{id}"));
        let title = SharedString::from(t.title.clone());
        let mark = stand(t.state, false);
        let (when, late) = self.say_when(t);
        let closed = t.state.closed();
        let priority = if closed { Priority::None } else { t.priority };
        let doing = self.say_doing(t, true, cx);
        let facts = self
            .say_facts(t, true, !when.is_empty(), cx)
            .filter(|_| doing.is_none());
        // One line says it all; an icon never stands on a line of its own.
        let foot = !when.is_empty() || facts.is_some() || doing.is_some();
        let mut known = say_known(priority, when, late, cx);
        let foot = foot.then(|| {
            div()
                .flex()
                .items_center()
                .gap(space::s8())
                .child(div().flex_1().min_w_0().children(doing).children(facts))
                .children(known.take())
        });
        let on = self.places.hands.tasks.cursor == Some(id);
        div()
            .w_full()
            .pb(space::s6())
            .child(
                div()
                    .id(key("board-task"))
                    .cursor_pointer()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(space::s6())
                    .p(space::s12())
                    .bg(if on {
                        look.tone.overlay
                    } else {
                        look.tone.raised
                    })
                    .lit(radius::row(), look.edge(Relief::Raised, Reach::Panel))
                    .child(
                        div()
                            .flex()
                            .gap(space::s8())
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .step(text::label())
                                    .line_clamp(3)
                                    .text_ellipsis()
                                    .text_color(if closed {
                                        look.ink.tertiary
                                    } else {
                                        look.ink.primary
                                    })
                                    .child(title.clone()),
                            )
                            .children(known.map(|el| el.pt(space::s2()))),
                    )
                    .children(foot)
                    .on_click(cx.listener(move |s, _, w, cx| s.unfold(id, false, w, cx)))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |s, event: &gpui::MouseDownEvent, w, cx| {
                            s.places.planner.month = None;
                            let menu = Subject::Task(TaskMenu::Task(id));
                            s.open_menu(menu, event.position, w, cx);
                            cx.stop_propagation();
                        }),
                    )
                    .on_drag(
                        Carry::Task(u128::from_be_bytes(id.bytes())),
                        move |_, _, _, cx| {
                            cx.new(|_| Drag {
                                title: title.clone(),
                                stand: mark,
                            })
                        },
                    ),
            )
            .into_any_element()
    }

    /// The line new tasks are written on, and what was understood from it.
    pub(in crate::shell::places) fn render_compose(
        &mut self,
        narrow: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let field = self.compose_field(narrow, window, cx);
        let look = cx.look();
        let today = self.today();
        let plan = &self.places.planner;
        let command = plan.command;
        let agent = self.places.hands.tasks.to_agent;
        let mut said = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(space::s6())
            .px(space::s8())
            .pt(space::s6())
            .step(text::small())
            .text_color(look.ink.secondary);
        let mut any = false;
        if command.is_none() && !plan.paste.is_empty() {
            any = true;
            said = said.child(
                Button::new("add-lines", format!("Add {} tasks", plan.paste.len()))
                    .size(ButtonSize::Small)
                    .on_press(act(cx, |s, w, cx| s.submit_plan(w, cx))),
            );
        } else if command.is_none()
            && let Some(w) = &self.places.hands.tasks.written
        {
            any = true;
            let without = match plan.list {
                _ if agent => "Now",
                List::Today => "Today",
                List::Upcoming => "Tomorrow",
                _ => "Any day",
            };
            let read = understood(w, without, today);
            // Where there is little room it stands above what can be pressed.
            let words = div()
                .map(|el| if narrow { el.w_full() } else { el.flex_1() })
                .min_w_0()
                .one_line()
                .child(read);
            let gives = (agent || self.others_help()).then(|| {
                Button::new("to-agent", "Give to agent")
                    .sign(Sign::Agent)
                    .help_keys(if cfg!(windows) {
                        "Ctrl Enter"
                    } else {
                        "⌘↩"
                    })
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
                    .on(agent)
                    .on_press(act(cx, |s, _, cx| {
                        s.places.hands.tasks.to_agent = !s.places.hands.tasks.to_agent;
                        cx.notify();
                    }))
            });
            said = said
                .child(words)
                .children(self.page_chip(cx))
                .children(gives);
        } else if command.is_none()
            && let Some(chip) = self.page_chip(cx).filter(|_| plan.card.is_some())
        {
            any = true;
            said = said.child(chip);
        } else if command == Some("/") && !plan.filter.is_empty() {
            any = true;
            let words = match plan.rows().len() {
                1 => "1 task".to_owned(),
                many => format!("{many} tasks"),
            };
            said = said.child(words);
        }
        let said = any.then(|| {
            said.with_animation("said", Animation::new(motion::menu_seen()), |el, t| {
                el.opacity(t)
            })
        });
        div()
            .flex_none()
            .pt(space::s4())
            .pb(space::s4())
            .child(field)
            .children(said)
            .into_any_element()
    }

    /// The page in front, to write the task about.
    fn page_chip(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let plan = &self.places.planner;
        let card = plan.card.or(self.front_page())?;
        let on = plan.card.is_some();
        let (_, site, picture) = self.page_words(card);
        let mark = page_mark(picture, &site, size::icon_s(), cx);
        let name = if plan.quote.is_empty() {
            "This page"
        } else {
            "This page and the words you chose"
        };
        Some(
            zephium_ui::parts::Chip::new("about-page", name)
                .flat()
                .picture(mark)
                .on(on)
                .on_press(act(cx, move |s, _, cx| {
                    let plan = &mut s.places.planner;
                    plan.selection = None;
                    plan.quote.clear();
                    plan.card = if plan.card.is_some() {
                        None
                    } else {
                        Some(card)
                    };
                    cx.notify();
                }))
                .into_any_element(),
        )
    }
}
