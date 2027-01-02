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
        beside::dot,
        place::{self, Empty},
        sidebar::Carry,
        Button, ButtonKind, ButtonSize, ListRow, RunState, Segment, Segmented, Stand, StandButton,
        StandMark, Typed as _, Weight,
    },
    sign::{Glyph, Sign},
    tokens::{motion, radius, size, space, text, ActiveLook as _, Depth, People},
};

/// Where things that open a menu stand in the window.
pub(super) type Spots = Rc<RefCell<HashMap<&'static str, Bounds<Pixels>>>>;

pub(super) type Listed = (List, &'static str, Sign);
/// What is there to do, before the projects.
pub(super) const LISTS: [Listed; 5] = [
    (List::Inbox, "Inbox", Sign::Inbox),
    (List::Today, "Today", Sign::Today),
    (List::Upcoming, "Upcoming", Sign::Calendar),
    (List::Someday, "Someday", Sign::Moon),
    (List::All, "All tasks", Sign::Task),
];
pub(super) const DONE: Listed = (List::Done, "Done", Sign::Tick);
/// Seldom gone to, so they are kept in the menu of the list.
pub(super) const RARE: [Listed; 1] = [(List::Trash, "Removed", Sign::Delete)];

pub(super) fn sign_of_list(list: List) -> Sign {
    let mut all = LISTS.iter().chain([&DONE]).chain(&RARE);
    all.find(|(other, ..)| *other == list)
        .map_or(Sign::Task, |(_, _, sign)| *sign)
}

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
        pill(self.title.clone(), self.stand, cx)
    }
}

/// A task in the hand, as one line.
pub(super) fn pill(title: SharedString, stand: Stand, cx: &App) -> gpui::Div {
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
        .child(StandMark::new(stand))
        .child(div().one_line().child(title))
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
    site_mark(picture, f32::from(side), &look, Scale(1.)).into_any_element()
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

    /// It was ticked, or the other way round, and what was read of it does not
    /// say so yet.
    pub(in crate::shell::places) fn ticking(&self, id: ResourceId, closed: bool) -> bool {
        self.tick_of(id, closed).is_some()
    }

    fn tick_of(&self, id: ResourceId, closed: bool) -> Option<&Tick> {
        let scope = self.store.scope().0;
        let mut ticks = self.places.ticks.iter();
        ticks.find(|tick| {
            tick.scope == scope
                && tick.ids.contains(&id)
                && closed == matches!(tick.change, Change::Reopen)
        })
    }

    /// The name, the site and the picture of a page a task is about.
    /// What kind of thing a task is about.
    pub(super) fn sign_of(&self, card: p::CardId) -> Sign {
        let card = self.card(card);
        card.map_or(Sign::Page, |c| crate::shell::field::card_sign(&c.kind))
    }

    /// The mark of its site where it is a page, and of what it is otherwise.
    pub(in crate::shell::places) fn mark_of(
        &self,
        card: p::CardId,
        side: Pixels,
        cx: &App,
    ) -> AnyElement {
        let (_, site, picture) = self.page_words(card);
        match self.sign_of(card) {
            Sign::Page => page_mark(picture, &site, side, cx),
            sign => Glyph::new(sign)
                .size(side)
                .color(cx.look().ink.tertiary)
                .into_any_element(),
        }
    }

    pub(in crate::shell::places) fn page_words(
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
        let open = self.places.planner.current_task();
        self.look_for_notes(open, cx);
        // The card beside them shows the lists.
        let apart = self.lists_in_card(Panel::Tasks);
        if self.places.planner.runs {
            let narrow = side || place::narrow(room);
            let wide = match narrow {
                true if side => room - space::s8() * 2.,
                true => place::column(room),
                false => place::content_width(room),
            };
            return self.render_runs(wide, narrow, window, cx);
        }
        self.load_list(cx);
        if !cx.has_active_drag() && !self.places.planner.carried.lands {
            // Let go where nothing takes it.
            self.put_back();
        }
        if side {
            self.places.planner.on_board = false;
            return self.tasks_beside(room, window, cx);
        }
        self.tasks_whole(room, apart, window, cx)
    }

    /// What the keys and what is let go do anywhere among the tasks.
    pub(super) fn tasks_frame(&mut self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        self.place_frame(At::Tasks, "tasks-place", cx)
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
    }

    pub(super) fn list_name(&self) -> SharedString {
        let plan = &self.places.planner;
        match plan.project() {
            Some(project) => project.title.clone().into(),
            None => LISTS
                .iter()
                .chain([&DONE])
                .chain(&RARE)
                .find(|(list, ..)| *list == plan.list)
                .map_or("List", |(_, name, _)| *name)
                .into(),
        }
    }

    pub(super) fn list_head(&self, side: bool, folded: bool, cx: &Context<Self>) -> AnyElement {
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
    pub(super) fn list_about(&self, cx: &Context<Self>) -> Option<AnyElement> {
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

    pub(super) fn list_foot(&self, cx: &Context<Self>) -> Option<AnyElement> {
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

    pub(super) fn no_tasks(&self, cx: &Context<Self>) -> AnyElement {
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
            return Empty::new("No matching tasks", "Try another word or a label")
                .into_any_element();
        }
        if let Some(first) = self.first_tasks(cx) {
            return first;
        }
        let (name, about) = match plan.list {
            List::Today => ("Nothing left today", ""),
            List::Inbox => ("Your inbox is empty", ""),
            List::Upcoming => (
                "Nothing coming up",
                "Give a task a day, like “Friday 15:00”",
            ),
            List::Anytime => (
                "No tasks without a date",
                "What you can do any time shows up here",
            ),
            List::Someday => (
                "Nothing for someday",
                "Keep what can wait here. It’s never overdue",
            ),
            List::All => ("No tasks yet", ""),
            List::Done => ("Nothing finished yet", "Finished tasks show up here"),
            List::Trash => (
                "No deleted tasks",
                "You can bring deleted tasks back from here",
            ),
            List::Project(_) => ("This list is empty", "Write its first task above"),
        };
        if matches!(plan.list, List::Today | List::All) {
            return Empty::new(name, about)
                .drawing(zephium_ui::parts::Drawing::Tasks)
                .into_any_element();
        }
        if about.is_empty() {
            // A day with nothing in it needs no more than a word, where the
            // first task will stand.
            return div()
                .id("no-tasks")
                .px(space::s8())
                .pt(space::s16())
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

    pub(super) fn task_nav(&self, slim: bool, cx: &Context<Self>) -> gpui::Stateful<gpui::Div> {
        let look = cx.look();
        let plan = &self.places.planner;
        let nav = div()
            .id("task-nav")
            .overflow_y_scroll()
            .flex_none()
            .step(text::body())
            .text_color(look.ink.secondary);
        let counts = &plan.counts;
        let tab = |i: usize, list: List, name: &str, sign: Sign, ink: Option<u8>| {
            let change = self.list_change(list);
            let count = match list {
                List::Inbox => counts.inbox,
                List::Today => counts.today,
                List::Project(id) => {
                    let mut all = counts.projects.iter();
                    all.find(|(other, _)| *other == id).map_or(0, |c| c.1)
                }
                _ => 0,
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
                        .lead(match ink {
                            Some(ink) => div()
                                .flex()
                                .w(size::icon_m())
                                .justify_center()
                                .child(dot(People::of(ink)))
                                .into_any_element(),
                            None => Glyph::new(sign)
                                .color(if on {
                                    look.ink.primary
                                } else {
                                    look.ink.secondary
                                })
                                .into_any_element(),
                        })
                        .when_some((count > 0).then(|| count.to_string()), |el, count| {
                            el.end(
                                div()
                                    .step(text::small())
                                    .figures()
                                    .text_color(look.ink.tertiary)
                                    .child(count),
                            )
                        }),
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
            .child("Lists")
            .child(
                Button::icon("new-project", Sign::Add, "New list")
                    .kind(ButtonKind::Bare)
                    .size(ButtonSize::Small)
                    .on_press(act(cx, |s, w, cx| s.run_command("project", w, cx))),
            );
        let projects = plan.projects.iter().enumerate();
        let lists = LISTS.iter().enumerate();
        let lists = lists.map(|(i, (list, name, sign))| tab(i, *list, name, *sign, None));
        let (done, name, sign) = DONE;
        nav.children(lists)
            .child(head)
            .children(projects.map(|(i, project)| {
                let at = LISTS.len() + 1 + i;
                tab(
                    at,
                    List::Project(project.id),
                    &project.title,
                    Sign::Folder,
                    Some(project.ink),
                )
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
            .child(tab(LISTS.len(), done, name, sign, None))
    }

    /// What a task becomes when it is let go on a list.
    pub(super) fn list_change(&self, list: List) -> Change {
        let today = self.today();
        match list {
            List::Today => Change::Day(Some(today)),
            List::Upcoming => Change::Day(today.add_days(1)),
            List::Inbox => Change::Project(None, None),
            List::Someday => Change::Someday,
            List::Project(id) => Change::Project(Some(id), None),
            List::Done => Change::Complete,
            List::Trash => Change::Remove,
            _ => Change::Schedule(None, None),
        }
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

    pub(super) fn line_at(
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
            // The first has the room a heading would give it.
            Line::Task(at) => div()
                .when(i == 0, |el| el.pt(space::s8()))
                .child(self.plan_row(*at, two_lines, window, cx))
                .into_any_element(),
            Line::End => div()
                .id("after-last-task")
                .h(size::table_row())
                .on_drag_move(cx.listener(|s, e: &gpui::DragMoveEvent<Carry>, _, cx| {
                    s.carry_over_row(None, e, cx)
                }))
                .on_drop(cx.listener(|s, d: &Carry, _, cx| {
                    if let Carry::Task(task) = *d {
                        s.land_in_list(task.into(), cx)
                    }
                }))
                .into_any_element(),
            Line::Head { group, count, open } => {
                let takes = group.takes(list, today);
                let whole = self.places.open == Some(Panel::Tasks);
                let head = self.group_head(i, group, *count, *open, whole, cx);
                div()
                    .id(("group-drop", i))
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
    pub(super) fn say_when(&self, t: &p::TaskSummary) -> (String, bool) {
        let today = self.today();
        let list = self.places.planner.list;
        let due = day(t);
        let late = !t.state.closed() && due.is_some_and(|d| d < today);
        let said = match due {
            _ if t.state.closed() => None,
            Some(_) if list == List::Upcoming => None,
            Some(d) if list == List::Today && (d == today || today.add_days(1) == Some(d)) => None,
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
    pub(super) fn say_doing(
        &self,
        t: &p::TaskSummary,
        mark: bool,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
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
        let key = |s: &str| SharedString::from(format!("{s}-{id}"));
        let list = plan.list;
        let open = plan.opened(At::Tasks).is_some_and(|e| e.task.id == id);
        let closed = t.state.closed();
        let tick = self.tick_of(id, closed);
        let (ticking, leaves) = (tick.is_some(), tick.is_some_and(|t| t.leaves));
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
        let marked = plan.selected.contains(&id) || cursor || about || open;
        let state = match t.state {
            p::TaskState::Ready if works(t) => p::TaskState::Running,
            state => state,
        };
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
        let words = if two_lines {
            self.words_beside(t, over, doing, cx)
        } else {
            self.words_wide(t, over, doing, cx)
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
        let last = (list != List::Trash && (has.is_none() || !two_lines))
            .then(|| self.row_end(t, over || !two_lines, key("task"), cx));
        let ends = last.is_some() || has.is_some() || waits || run.is_some() || list == List::Trash;
        let end = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8())
            .when(waits, |el| el.child(at_work(RunState::Starting)))
            .children(run)
            .children(has)
            .children(last)
            .when(list == List::Trash, |el| {
                el.child(
                    bare(key("back"), "Put back").on_press(act(cx, move |s, _, cx| {
                        s.commit_plan(Edit::Change(vec![id], Change::Restore), cx)
                    })),
                )
            });
        let first = |el: gpui::Div| {
            el.when(two_lines, |el| el.h(text::body().line))
                .flex()
                .items_center()
        };
        let row = div()
            .id(key("task"))
            .group(key("task"))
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
            .when(two_lines, |el| el.items_start().py(space::s6()))
            .gap(space::s12())
            .px(space::s8())
            .rounded(radius::row())
            .cursor_pointer()
            .when(marked, |el| el.bg(look.fill.quiet))
            .when(!marked, |el| el.hover(|el| el.bg(look.fill.quiet_hover)))
            .when(!two_lines, |el| {
                let level = if over { 0 } else { menus::level(t.priority) };
                let late = self.say_when(t).1;
                let slot = div().flex().flex_none().w(size::icon_s()).justify_center();
                let slot = slot.when(level > 0, |el| el.child(Weight::new(level).quiet(late)));
                el.child(slot)
            })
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
                } else if open {
                    // Pressed once more, it goes away again.
                    s.fold_task(cx);
                    s.focus_at(At::Tasks, w, cx);
                } else {
                    s.unfold(id, false, w, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |s, event: &gpui::MouseDownEvent, w, cx| {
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
        // Where it stands matters only while one is carried.
        let (group, last) = match plan.carried.id.and_then(|_| plan.group_around(i)) {
            Some((group, rows)) => (group, rows.last() == Some(&i)),
            None => (0, false),
        };
        let (title, mark) = (SharedString::from(t.title.clone()), stand(state, false));
        let owner = cx.weak_entity();
        div()
            .id(key("drop"))
            .w_full()
            .on_drag_move(
                cx.listener(move |s, e: &gpui::DragMoveEvent<Carry>, _, cx| {
                    s.carry_over_row(Some(i), e, cx)
                }),
            )
            .on_drag(
                Carry::Task(u128::from_be_bytes(id.bytes())),
                move |_, grip, _, cx| {
                    let held = cx.new(|_| board::Held::line(title.clone(), mark, grip));
                    let _ = owner.update(cx, |s, cx| s.carry_task(id, held.clone(), grip, cx));
                    held
                },
            )
            .on_drop(cx.listener(move |s, d: &Carry, _, cx| {
                if let Carry::Task(task) = *d {
                    s.land_in_list(task.into(), cx)
                }
            }))
            .child(
                self.makes_room(
                    id,
                    group,
                    last,
                    match () {
                        () if leaves && !self.reduce() => {
                            let high = plan.seats.borrow().get(&id).map(|b| b.size.height);
                            let high = high.unwrap_or(row_height(two_lines));
                            div()
                                .overflow_hidden()
                                .child(row)
                                .with_animation(
                                    SharedString::from(format!("leaves-{id}")),
                                    Animation::new(motion::fold()),
                                    move |el, t| {
                                        let left = (1. - t).powi(3);
                                        el.h(high * left).opacity(left)
                                    },
                                )
                                .into_any_element()
                        }
                        () if plan.fresh.contains(&id) && !self.reduce() => div()
                            .overflow_hidden()
                            .rounded(radius::row())
                            .child(row)
                            .with_animation(
                                SharedString::from(format!("fresh-{id}")),
                                Animation::new(motion::fold() * 2),
                                move |el, t| {
                                    // It makes its room first, and is there after.
                                    let room = (t * 2.).min(1.);
                                    let way = 1. - (1. - room).powi(3);
                                    el.when(room < 1., |el| el.max_h(size::table_row() * 2. * way))
                                        .opacity(way)
                                        .bg(look.fill.quiet_on.opacity(1. - t))
                                },
                            )
                            .into_any_element(),
                        () => {
                            let seats = plan.seats.clone();
                            div()
                                .relative()
                                .child(row)
                                .child(
                                    canvas(
                                        move |bounds, _, _| {
                                            seats.borrow_mut().insert(id, bounds);
                                        },
                                        |_, _, _, _| (),
                                    )
                                    .absolute()
                                    .inset_0(),
                                )
                                .into_any_element()
                        }
                    },
                    cx,
                ),
            )
            .into_any_element()
    }
}
