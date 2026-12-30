//! The board, and what a task that is carried does: the others make room for
//! it, and the days of the week come out to take it.
use super::super::act;
use super::*;
use crate::shell::menu::Subject;
use gpui::{
    canvas, div, prelude::FluentBuilder as _, Animation, AnimationExt as _, AnyElement, App,
    DragMoveEvent, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels,
    RenderImage, SharedString, StatefulInteractiveElement, Styled,
};
use std::sync::Arc;
use zephium_ui::{
    material::{Lit as _, Reach, Relief},
    parts::{
        beside::{dot, thumb, Days},
        sidebar::Carry,
        Button, ButtonKind, ButtonSize, Fold, StandMark, Typed as _, Weight,
    },
    sign::Sign,
    tokens::{motion, radius, size, space, text, ActiveLook as _, Depth},
};

/// What is carried, and where it would come to stand.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Carried {
    pub id: Option<ResourceId>,
    /// How high it is, which is the room the others make.
    pub high: Pixels,
    /// The column, and the one it comes before. A list is one column.
    pub over: Option<(usize, Option<ResourceId>)>,
    pub day: Option<i32>,
    /// It was let go, and keeps its place until the list says so too.
    pub lands: bool,
}

/// The card on its way under the pointer.
pub(super) struct Held {
    title: SharedString,
    picture: Option<Arc<RenderImage>>,
    list: Option<(SharedString, gpui::Hsla)>,
    when: String,
    wide: Pixels,
}

impl gpui::Render for Held {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let known = self.list.is_some() || !self.when.is_empty();
        let foot = known.then(|| {
            foot(cx)
                .children(self.list.clone().map(|(name, ink)| named(name, ink)))
                .child(div().flex_1())
                .child(self.when.clone())
        });
        let look = cx.look();
        face(
            self.title.clone(),
            false,
            self.wide,
            self.picture.clone(),
            cx,
        )
        .w(self.wide)
        .bg(look.tone.overlay)
        .shadow(look.shadow(Depth::Overlay))
        .children(foot)
        .with_animation("lifts", Animation::new(motion::peek()), |el, t| {
            el.opacity(0.7 + 0.3 * t)
        })
    }
}

fn foot(cx: &App) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(space::s8())
        .step(text::small())
        .figures()
        .text_color(cx.look().ink.tertiary)
}

fn named(name: SharedString, ink: gpui::Hsla) -> gpui::Div {
    div()
        .flex()
        .min_w_0()
        .items_center()
        .gap(space::s6())
        .child(dot(ink))
        .child(div().min_w_0().one_line().child(name))
}

/// A card: the page it is about, and what it is called.
fn face(
    title: SharedString,
    over: bool,
    wide: Pixels,
    picture: Option<Arc<RenderImage>>,
    cx: &App,
) -> gpui::Div {
    let look = cx.look();
    let inner = wide - space::s12() * 2.;
    div()
        .flex()
        .flex_none()
        .flex_col()
        .gap(space::s8())
        .p(space::s12())
        .bg(look.tone.raised)
        .shadow(look.shadow(Depth::Control))
        .lit(radius::card(), look.edge(Relief::Raised, Reach::Panel))
        .children(picture.map(|picture| {
            let none = div().into_any_element();
            thumb(
                Some(picture),
                none,
                (inner, inner * 0.5),
                radius::row(),
                &look,
            )
        }))
        .child(
            div()
                .step(text::label())
                .line_clamp(3)
                .text_ellipsis()
                .text_color(if over {
                    look.ink.tertiary
                } else {
                    look.ink.primary
                })
                .child(title),
        )
}

impl Shell {
    pub(super) fn task_board(&self, width: Pixels, cx: &Context<Self>) -> AnyElement {
        let look = cx.look();
        let plan = &self.places.planner;
        let gap = space::s8();
        let col = ((width - gap * 3.) / 4.).max(size::menu_choices() - space::s16());
        let columns = lines::STATES
            .into_iter()
            .enumerate()
            .filter_map(|(i, (state, name))| {
                let scroll = plan.lanes[i].clone()?;
                let count = plan.columns[i].len();
                let head = div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(size::control_l())
                    .pl(space::s12())
                    .pr(space::s8())
                    .gap(space::s8())
                    .step(text::label())
                    .child(StandMark::new(draw::stand(state, false)))
                    .child(name)
                    .child(
                        div()
                            .step(text::caption())
                            .figures()
                            .text_color(look.ink.tertiary)
                            .child(count.to_string()),
                    )
                    .child(div().flex_1())
                    .when(state != p::TaskState::Done, |el| {
                        el.child(
                            Button::icon(("add-in", i), Sign::Add, "Add one here")
                                .kind(ButtonKind::Bare)
                                .size(ButtonSize::Small)
                                .on_press(act(cx, move |s, w, cx| {
                                    s.add_into(Change::MoveTo(state), w, cx)
                                })),
                        )
                    });
                let takes = plan.carried.over.is_some_and(|(column, _)| column == i);
                Some(
                    div()
                        .id(("column", i))
                        .aria_label(format!("{name}, {count} tasks"))
                        .h_full()
                        .w(col)
                        .flex_none()
                        .flex()
                        .flex_col()
                        .px(space::s4())
                        .pb(space::s4())
                        .rounded(radius::card())
                        .when(takes && cx.has_active_drag(), |el| {
                            el.bg(look.fill.quiet.opacity(0.6))
                        })
                        .on_drag_move(cx.listener(move |s, e: &DragMoveEvent<Carry>, _, cx| {
                            s.carry_over(i, e, cx)
                        }))
                        .on_drop(cx.listener(move |s, d: &Carry, _, cx| {
                            if let Carry::Task(task) = *d {
                                s.land_task(task.into(), i, cx)
                            }
                        }))
                        .child(head)
                        .child(
                            div().flex_1().min_h_0().child(
                                gpui::list(
                                    scroll,
                                    cx.processor(move |s, at, _, cx| s.board_card(i, at, col, cx)),
                                )
                                .size_full(),
                            ),
                        ),
                )
            });
        div()
            .id("status-board")
            .track_scroll(&plan.board_scroll)
            .flex()
            .h_full()
            .w(width)
            .pt(space::s12())
            .pb(space::s16())
            .mx(-space::s4())
            .gap(gap)
            .overflow_x_scroll()
            .children(columns)
            .into_any_element()
    }

    /// Finds the place under what is carried.
    fn carry_over(&mut self, column: usize, e: &DragMoveEvent<Carry>, cx: &mut Context<Self>) {
        let at = e.event.position;
        let inside = e.bounds.contains(&at);
        let plan = &mut self.places.planner;
        if !matches!(e.dragged_item().downcast_ref(), Some(Carry::Task(_))) {
            return;
        }
        let over = if inside {
            let seats = plan.seats.borrow();
            let rows = plan.columns[column].iter().map(|i| plan.rows()[*i].id);
            let below = rows
                .filter(|id| Some(*id) != plan.carried.id)
                .find(|id| seats.get(id).is_some_and(|b| at.y < b.center().y));
            Some((column, below))
        } else {
            // Another column has it now, or none.
            let other = |(over, _): &(usize, _)| *over != column;
            plan.carried.over.filter(other)
        };
        if plan.carried.over != over {
            plan.carried.over = over;
            cx.notify();
        }
    }

    /// It is let go on a column: it takes its place, and becomes what the
    /// column says.
    fn land_task(&mut self, id: ResourceId, column: usize, cx: &mut Context<Self>) {
        let plan = &mut self.places.planner;
        let carried = plan.carried.clone();
        let list = plan.list;
        let moves = plan
            .rows()
            .iter()
            .find(|r| r.id == id)
            .is_some_and(|row| lines::column_for(row) != column);
        let before = carried.over.and_then(|(_, before)| before);
        let ordered = !matches!(list, List::All | List::Done | List::Trash);
        // Its place first: one step back then takes back what was meant.
        if ordered && before != Some(id) && (before.is_some() || !moves) {
            self.drop_task(id, Change::Before(list, before), cx);
        }
        if moves {
            self.drop_task(id, Change::MoveTo(lines::STATES[column].0), cx);
        }
        cx.notify();
    }

    fn board_card(&self, column: usize, at: usize, col: Pixels, cx: &Context<Self>) -> AnyElement {
        let plan = &self.places.planner;
        let row = plan.columns[column]
            .get(at)
            .and_then(|i| plan.rows().get(*i));
        let Some(t) = row else {
            return div().into_any_element();
        };
        let look = cx.look();
        let id = t.id;
        let wide = col - space::s8();
        let title = SharedString::from(t.title.clone());
        let (when, late) = self.say_when(t);
        let ticking = self.ticking(id, t.state.closed());
        let closed = t.state.closed() != ticking;
        let level = if closed { 0 } else { menus::level(t.priority) };
        let picture = t.page.filter(|_| !closed);
        let picture = picture.and_then(|card| self.board.borrow().media.clear_picture(card));
        let own = |id: ResourceId| plan.list == List::Project(id);
        let list = plan.list_named(t.project.filter(|id| !own(*id)));
        let doing = self.say_doing(t, true, cx);
        let known = list.is_some() || !when.is_empty() || level > 0 || t.steps.1 > 0;
        let foot = known.then(|| {
            foot(cx)
                .children(list.clone().map(|(name, ink)| named(name, ink)))
                .when(t.steps.1 > 0, |el| {
                    el.child(
                        div()
                            .flex_none()
                            .child(format!("{}/{}", t.steps.0, t.steps.1)),
                    )
                })
                .child(div().flex_1())
                .when(level > 0, |el| el.child(Weight::new(level).quiet(late)))
                .when(!when.is_empty(), |el| {
                    let ink = late.then_some(look.status.bad.text);
                    let said = div().flex_none().child(when.clone());
                    el.child(said.when_some(ink, |el, ink| el.text_color(ink)))
                })
        });
        let last = at + 1 == plan.columns[column].len();
        let on = self.places.hands.tasks.cursor == Some(id) || plan.selected.contains(&id);
        let open = plan.opened(At::Tasks).is_some_and(|e| e.task.id == id);
        let held = (title.clone(), picture.clone(), list, when);
        let owner = cx.weak_entity();
        let seats = plan.seats.clone();
        let card = face(title.clone(), closed, wide, picture, cx)
            .id(SharedString::from(format!("board-{id}")))
            .role(gpui::Role::ListItem)
            .aria_label(title)
            .aria_selected(on || open)
            .relative()
            .w_full()
            .cursor_pointer()
            .when(on || open, |el| el.bg(look.tone.overlay))
            .children(doing)
            .children(foot)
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
            .on_click(cx.listener(move |s, e: &gpui::ClickEvent, w, cx| {
                s.places.hands.tasks.cursor = Some(id);
                if e.modifiers().shift || e.modifiers().secondary(cx) {
                    s.run_command("x", w, cx)
                } else {
                    s.unfold(id, false, w, cx)
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |s, e: &gpui::MouseDownEvent, w, cx| {
                    s.places.planner.month = None;
                    let menu = Subject::Task(TaskMenu::Task(id));
                    s.open_menu(menu, e.position, w, cx);
                    cx.stop_propagation();
                }),
            )
            .on_drag(
                Carry::Task(u128::from_be_bytes(id.bytes())),
                move |_, _, _, cx| {
                    let _ = owner.update(cx, |s, cx| s.carry_task(id, cx));
                    let (title, picture, list, when) = held.clone();
                    cx.new(|_| Held {
                        title,
                        picture,
                        list,
                        when,
                        wide,
                    })
                },
            );
        let card = div().w_full().pb(space::s8()).child(card);
        self.makes_room(id, column, last, card.into_any_element(), cx)
    }

    /// While one is carried, the others make room where it would come to
    /// stand, and close the room it left.
    pub(super) fn makes_room(
        &self,
        id: ResourceId,
        column: usize,
        last: bool,
        item: AnyElement,
        cx: &Context<Self>,
    ) -> AnyElement {
        let c = &self.places.planner.carried;
        if c.id.is_none() || !(c.lands || cx.has_active_drag()) {
            return item;
        }
        let gap = |open: bool, key: &'static str| {
            let key = SharedString::from(format!("{key}-{id}"));
            Fold::new(key, open, c.high, vec![div().h(c.high).into_any_element()])
        };
        let mine = c.id == Some(id);
        let here = SharedString::from(format!("carried-{id}"));
        let item = div().when(mine, |el| el.opacity(0.35)).child(item);
        div()
            .w_full()
            .child(gap(c.over == Some((column, Some(id))), "before"))
            .child(Fold::new(
                here,
                !(mine && c.over.is_some()),
                c.high,
                vec![item.into_any_element()],
            ))
            .when(last, |el| {
                el.child(gap(c.over == Some((column, None)), "after"))
            })
            .into_any_element()
    }

    /// A task is taken up.
    pub(super) fn carry_task(&mut self, id: ResourceId, cx: &mut Context<Self>) {
        let plan = &mut self.places.planner;
        let high = plan.seats.borrow().get(&id).map(|b| b.size.height);
        let between = if plan.on_board {
            space::s8()
        } else {
            space::s2() * 0.
        };
        plan.carried = Carried {
            id: Some(id),
            high: high.unwrap_or(size::control_l()) + between,
            ..Default::default()
        };
        cx.notify();
    }

    /// The days ahead, over the place a task is written in, while one is
    /// carried. They take it, and nothing else moves for them.
    pub(super) fn days_over(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let plan = &self.places.planner;
        plan.carried.id.filter(|_| cx.has_active_drag())?;
        let look = cx.look();
        let today = self.today();
        let days = self.days_from(today);
        let targets = days.iter().map(|day| {
            let key = day.key;
            div()
                .id(("day-takes", key as u64))
                .flex_1()
                .on_drag_move(cx.listener(move |s, e: &DragMoveEvent<Carry>, _, cx| {
                    let here = e.bounds.contains(&e.event.position);
                    let day = &mut s.places.planner.carried.day;
                    if here != (*day == Some(key)) {
                        *day = here.then_some(key);
                        cx.notify();
                    }
                }))
                .on_drop(cx.listener(move |s, d: &Carry, _, cx| {
                    s.places.planner.carried = Default::default();
                    if let Carry::Task(task) = *d {
                        let day = today.add_days(key - today.epoch_days());
                        s.drop_task(task.into(), Change::Day(day), cx);
                    }
                    cx.notify();
                }))
        });
        let targets: Vec<_> = targets.collect();
        let strip = div()
            .size_full()
            .flex()
            .flex_col()
            .justify_center()
            .bg(look.tone.overlay)
            .shadow(look.shadow(Depth::Card))
            .lit(radius::card(), look.edge(Relief::Raised, Reach::Panel))
            .child(
                div()
                    .relative()
                    .px(space::s6())
                    .child(Days::new("days-over", days, None, |_, _, _| {}).over(plan.carried.day))
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .px(space::s6())
                            .flex()
                            .children(targets),
                    ),
            )
            .with_animation("days-come", Animation::new(motion::menu_seen()), |el, t| {
                el.opacity(t)
            });
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .child(strip)
                .into_any_element(),
        )
    }
}

/// A card is let go somewhere else on the board.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_let_go_on_a_column_takes_its_place_and_its_state() -> anyhow::Result<()> {
        crate::shell::bench::run(|b| {
            b.update(|s, _, cx| s.show_panel(Some(Panel::Tasks), cx))?;
            for name in ["One", "Two", "Three"] {
                b.update(|s, w, cx| {
                    s.focus_line(At::Tasks, w, cx);
                    s.write_in_place(name, w, cx);
                    s.submit_plan(w, cx);
                })?;
                b.settle(|_| true, |s| s.settled_tasks())?;
            }
            b.settle(|_| true, |s| s.places.planner.rows().len() == 3)?;
            b.update(|s, _, cx| s.tasks_on_board(cx))?;
            b.cx.update_window(b.window, |_, w, cx| w.draw(cx).clear(cx))?;
            let ids = b.read(|s| {
                s.places.planner.columns[0]
                    .iter()
                    .map(|i| s.places.planner.rows()[*i].id)
                    .collect::<Vec<_>>()
            });
            assert_eq!(ids.len(), 3);
            let (first, last) = (ids[0], ids[2]);
            let drop = |b: &mut crate::shell::bench::Bench, column, before| {
                b.update(|s, _, cx| {
                    s.carry_task(last, cx);
                    s.places.planner.carried.over = Some((column, before));
                    s.land_task(last, column, cx);
                })?;
                // It keeps its place until the list was read again.
                b.settle(|_| true, |s| s.places.planner.carried.id.is_none())
            };
            drop(b, 0, Some(first))?;
            let order = b.read(|s| {
                let plan = &s.places.planner;
                plan.columns[0]
                    .iter()
                    .map(|i| plan.rows()[*i].id)
                    .collect::<Vec<_>>()
            });
            assert_eq!(order[0], last);
            drop(b, 1, None)?;
            assert_eq!(
                b.read(|s| s.places.planner.columns.each_ref().map(Vec::len)),
                [2, 1, 0, 0]
            );
            Ok(())
        })
    }
}
