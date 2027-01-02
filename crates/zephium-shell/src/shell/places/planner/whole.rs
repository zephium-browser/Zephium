//! All tasks in the middle of the window: the list or the board, and one of
//! them open at the right.
use super::super::{act, act_at};
use super::*;
use crate::shell::menu::Subject;
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Pixels, SharedString, StatefulInteractiveElement, Styled,
};
use zephium_ui::{
    material::{Lit as _, Reach, Relief},
    movement::{arrival, Opening},
    parts::{
        beside::dot,
        place::{self},
        Button, ButtonKind, ButtonSize, Name, Typed as _,
    },
    sign::Sign,
    tokens::{radius, size, space, text, ActiveLook as _, Depth},
};

/// How wide the open task is beside the list.
pub(super) fn panel() -> Pixels {
    size::site() + space::s8()
}

impl Shell {
    pub(super) fn tasks_whole(
        &mut self,
        room: Pixels,
        apart: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let folded = place::narrow(room);
        let nav = !folded && !apart;
        let width = place::content_width(room);
        let rail = size::menu_choices() - space::s24();
        let wide = if nav {
            width - rail - space::s32()
        } else {
            width
        };
        let plan = &mut self.places.planner;
        plan.on_board = plan.board && !matches!(plan.list, List::Done | List::Trash);
        plan.wide = panel() - space::s8() * 2.;
        let (on_board, list) = (plan.on_board, plan.list);
        let beside = wide - panel() - space::s24();
        // It lies over what has no room to give way.
        let over = beside < size::card();
        // One form for the list, open or not: nothing jumps when one opens.
        let two_lines = beside < size::menu_wide() * 2.2;
        let opened = plan.opened(At::Tasks).map(|e| e.task.id);
        let part = self.beside_part("task-aside-comes", opened.is_some(), window, cx);
        let column = if over {
            wide
        } else {
            wide - (panel() + space::s24()) * part
        };
        let finds = self.places.planner.command == Some("/");
        let head = self.list_head(false, folded && !apart, cx);
        let about = self.list_about(cx);
        let adding = (list != List::Trash || finds).then(|| {
            let adding = self.render_add(false, window, cx);
            div()
                .relative()
                .flex_none()
                .pt(space::s4())
                .child(adding)
                .children(self.days_over(cx))
        });
        let landing = self.landing(window, cx);
        let aside = opened.and_then(|id| self.task_aside(id, part, window, cx));
        let body = if self.places.planner.rows().is_empty() {
            self.no_tasks(cx)
        } else if on_board {
            self.task_board(wide + space::s8(), column + space::s8(), cx)
        } else {
            let scroll = self.places.planner.scroll();
            gpui::list(
                scroll,
                cx.processor(move |s, i, window, cx| {
                    div()
                        .w(column)
                        .child(s.line_at(i, two_lines, window, cx))
                        .into_any_element()
                }),
            )
            .size_full()
            .into_any_element()
        };
        let main = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .w(column)
            .children(about)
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
        let main = div()
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .h_full()
            .w(wide)
            .child(head)
            .child(main)
            .children(aside)
            .children(landing);
        self.tasks_frame(cx)
            .flex_row()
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

    /// How far the open task has come out.
    pub(in crate::shell::places) fn beside_part(
        &self,
        key: &'static str,
        open: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> f32 {
        let reduce = self.reduce();
        let now = cx.background_executor().now();
        let start = move |_: &mut Window, _: &mut Context<Opening>| {
            if open {
                Opening::fold().opened()
            } else {
                Opening::fold()
            }
        };
        let state = window.use_keyed_state(key, cx, start);
        let (part, moving) = state.update(cx, |opening, _| {
            opening.turn(open, reduce);
            let moving = opening.step(now);
            (opening.part(), moving)
        });
        if moving {
            window.request_animation_frame();
        }
        part
    }

    /// One task at the right, which stays while one goes through the list.
    fn task_aside(
        &self,
        id: ResourceId,
        part: f32,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let look = cx.look();
        let e = self.places.planner.opened(At::Tasks)?;
        let ids = self.places.planner.visible();
        let at = ids.iter().position(|other| *other == id);
        let go = |key: &'static str, sign, name: &'static str, hint: &'static str, step: isize| {
            let to = at.and_then(|at| ids.get(at.checked_add_signed(step)?).copied());
            Button::icon(key, sign, name)
                .kind(ButtonKind::Bare)
                .size(ButtonSize::Small)
                .disabled(to.is_none())
                .help_keys(hint)
                .on_press(act(cx, move |s, w, cx| {
                    if let Some(to) = to {
                        s.unfold(to, false, w, cx)
                    }
                }))
        };
        let menu = TaskMenu::Task(id);
        let more = Button::icon("aside-more", Sign::More, "More")
            .kind(ButtonKind::Bare)
            .size(ButtonSize::Small)
            .help_keys(".")
            .on(self.menu_subject(cx) == Some(Subject::Task(menu)))
            .on_open(act_at(cx, move |s, _, w, cx| s.task_menu(menu, w, cx)));
        let close = Button::icon("fold-task", Sign::Close, "Close")
            .kind(ButtonKind::Bare)
            .size(ButtonSize::Small)
            .help_keys("Esc")
            .on_press(act(cx, |s, w, cx| {
                s.fold_task(cx);
                s.focus_at(At::Tasks, w, cx);
            }));
        let end = div()
            .flex()
            .flex_none()
            .mt(-space::s2())
            .mr(-space::s6())
            .child(go("task-before", Sign::Up, "The one above", "K", -1))
            .child(go("task-after", Sign::Down, "The next one", "J", 1))
            .child(self.spot(menu.key(), more.into_any_element()))
            .child(close);
        let content = self.opened_task(e, Some(end.into_any_element()), window, cx);
        Some(
            div()
                .absolute()
                .top(size::table_row() + space::s4())
                .bottom(space::s16())
                .right(-space::s24() * (1. - part))
                .w(panel())
                // The list has made its room by then.
                .opacity(arrival(part, 0.65))
                .flex()
                .flex_col()
                .child(
                    div()
                        .id("task-aside")
                        .occlude()
                        .flex()
                        .flex_col()
                        .min_h_0()
                        .overflow_y_scroll()
                        .p(space::s8())
                        .bg(look.tone.raised)
                        .shadow(look.shadow(Depth::Card))
                        .lit(radius::card(), look.edge(Relief::Raised, Reach::Panel))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(content),
                )
                .into_any_element(),
        )
    }

    /// A task on one line: what it is at the left, what is known of it at the
    /// right, each under the one above.
    pub(super) fn words_wide(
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
                .child(site)
        });
        let labels = t.labels.iter().take(2).map(|l| format!("#{l}"));
        let mut facts: Vec<String> = Vec::new();
        if t.steps.1 > 0 {
            facts.push(format!("{}/{}", t.steps.0, t.steps.1));
        }
        facts.extend(labels);
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(space::s12())
            .step(text::small())
            .figures()
            .text_color(quiet)
            .child(
                div()
                    .min_w_0()
                    .step(text::body())
                    .text_color(if over { quiet } else { look.ink.primary })
                    .child(Name::new(t.title.clone())),
            )
            .children(facts.into_iter().map(|fact| div().flex_none().child(fact)))
            .children(site)
            .children(doing.map(|doing| div().flex_none().child(doing)))
            .child(div().flex_1())
            .children(list.map(|(name, ink)| {
                div()
                    .flex()
                    .flex_none()
                    .max_w(size::menu_choices() * 0.7)
                    .items_center()
                    .gap(space::s6())
                    .text_color(look.ink.secondary)
                    .child(dot(ink))
                    .child(div().min_w_0().one_line().child(name))
            }))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .min_w(size::app() - space::s8())
                    .justify_end()
                    .text_color(if late { look.status.bad.text } else { quiet })
                    .child(SharedString::from(when)),
            )
    }

    /// The head of some tasks in the middle, with a way to add to them.
    pub(super) fn group_band(
        &self,
        name: SharedString,
        count: usize,
        end: Option<AnyElement>,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let look = cx.look();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8())
            .h(size::control_m())
            .mt(space::s12())
            .mb(space::s2())
            .pl(space::s12())
            .pr(space::s4())
            .rounded(radius::row())
            .bg(look.fill.quiet.opacity(0.6))
            .step(text::label())
            .text_color(look.ink.secondary)
            .child(div().min_w_0().one_line().child(name))
            .when(count > 0, |el| {
                el.child(
                    div()
                        .step(text::caption())
                        .figures()
                        .text_color(look.ink.tertiary)
                        .child(count.to_string()),
                )
            })
            .child(div().flex_1())
            .children(end)
    }

    /// The next one written belongs to this.
    pub(super) fn add_into(&mut self, change: Change, w: &mut Window, cx: &mut Context<Self>) {
        self.choose_part(change, cx);
        self.focus_line(At::Tasks, w, cx);
    }
}
