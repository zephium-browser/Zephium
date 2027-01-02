//! The board, and what a task that is carried does: the others make room for
//! it, and the days of the week come out to take it.
use super::super::act;
use super::*;
use crate::shell::menu::Subject;
use gpui::{
    canvas, div, point, prelude::FluentBuilder as _, Animation, AnimationExt as _, AnyElement, App,
    DragMoveEvent, Entity, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels,
    Point, RenderImage, SharedString, StatefulInteractiveElement, Styled,
};
use std::{cell::Cell, rc::Rc, sync::Arc};
use zephium_ui::{
    material::{Lit as _, Reach, Relief},
    movement::{arrival, Opening},
    parts::{
        beside::{dot, thumb, Days},
        sidebar::Carry,
        Button, ButtonKind, ButtonSize, Fold, Stand, StandMark, Typed as _, Weight,
    },
    sign::Sign,
    tokens::{motion, radius, size, space, text, ActiveLook as _, Depth},
};

/// What is carried, and where it would come to stand.
#[derive(Clone, Default)]
pub(super) struct Carried {
    pub id: Option<ResourceId>,
    /// How high it is, which is the room the others make.
    pub high: Pixels,
    /// The column, and the one it comes before. In a list each group is one,
    /// known by the line it begins at.
    pub over: Option<(usize, Option<ResourceId>)>,
    /// The row of the list under it. Past the last it is none.
    pub under: Option<Option<usize>>,
    pub day: Option<i32>,
    /// It was let go, and keeps its place until the list says so too.
    pub lands: bool,
    /// What the hand holds, where it is, and where in it the pointer is.
    pub held: Option<Entity<Held>>,
    pub at: Point<Pixels>,
    pub grip: Point<Pixels>,
}

/// Let go, it goes from the hand to its place.
pub(super) struct Landing {
    id: ResourceId,
    held: Entity<Held>,
    from: Point<Pixels>,
    /// Known once the place was drawn. A day takes it where it is.
    to: Rc<Cell<Option<Point<Pixels>>>>,
    /// A card is what lies there. A line in the hand turns into a row.
    card: bool,
    day: Option<i32>,
    opening: Opening,
}

/// The column of what a day would take: it leaves the list.
const AWAY: usize = usize::MAX;

/// The card on its way under the pointer.
pub(super) struct Held {
    title: SharedString,
    stand: Stand,
    /// The card it was taken up as, or a line of the list.
    card: Option<Card>,
    /// Over the days it makes itself small and hangs under the pointer, so
    /// the day it would go to can be seen.
    small: bool,
    grip: Point<Pixels>,
}

#[derive(Clone)]
struct Card {
    picture: Option<Arc<RenderImage>>,
    facts: Facts,
    wide: Pixels,
}

/// What a card says under its name.
#[derive(Clone)]
struct Facts {
    list: Option<(SharedString, gpui::Hsla)>,
    when: String,
    late: bool,
    level: u8,
    steps: (usize, usize),
}

impl Facts {
    fn draw(&self, cx: &App) -> Option<gpui::Div> {
        let (level, steps) = (self.level, self.steps);
        let none = self.list.is_none() && self.when.is_empty() && level == 0 && steps.1 == 0;
        if none {
            return None;
        }
        let foot = foot(cx)
            .children(self.list.clone().map(|(name, ink)| named(name, ink)))
            .when(steps.1 > 0, |el| {
                let said = format!("{}/{}", steps.0, steps.1);
                el.child(div().flex_none().child(said))
            })
            .child(div().flex_1())
            .when(level > 0, |el| {
                el.child(Weight::new(level).quiet(self.late))
            })
            .when(!self.when.is_empty(), |el| {
                let ink = self.late.then_some(cx.look().status.bad.text);
                let said = div().flex_none().child(self.when.clone());
                el.child(said.when_some(ink, |el, ink| el.text_color(ink)))
            });
        Some(foot)
    }
}

impl gpui::Render for Held {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = self.title.clone();
        if self.small {
            let hangs = self.grip + point(space::s8(), space::s16());
            let line = draw::pill(title, self.stand, cx);
            return div().pl(hangs.x).pt(hangs.y).child(line);
        }
        let Some(card) = &self.card else {
            return draw::pill(title, self.stand, cx);
        };
        let look = cx.look();
        face(title, false, card.wide, card.picture.clone(), cx)
            .w(card.wide)
            .bg(look.tone.overlay)
            .shadow(look.shadow(Depth::Overlay))
            .children(card.facts.draw(cx))
    }
}

impl Held {
    pub fn line(title: SharedString, stand: Stand, grip: Point<Pixels>) -> Self {
        Self {
            title,
            stand,
            card: None,
            small: false,
            grip,
        }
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

impl Landing {
    /// How far the row is there that the line in the hand turns into.
    fn settled(&self) -> f32 {
        if self.card {
            0.
        } else {
            arrival(self.opening.part(), 0.6)
        }
    }
    /// Tells where the place is that this is put into.
    fn finds(&self) -> impl IntoElement {
        let to = self.to.clone();
        canvas(
            move |bounds, _, _| to.set(Some(bounds.origin)),
            |_, _, _, _| (),
        )
        .absolute()
        .inset_0()
    }
}

impl Shell {
    /// The columns keep their width in less room, and are scrolled.
    pub(super) fn task_board(&self, width: Pixels, room: Pixels, cx: &Context<Self>) -> AnyElement {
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
            .w(room)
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
        plan.carried.at = at;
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
        // Before nothing is the end, also of a column it was not in.
        if ordered && carried.over.is_some() && before != Some(id) {
            self.drop_task(id, Change::Before(list, before), cx);
        }
        if moves {
            self.drop_task(id, Change::MoveTo(lines::STATES[column].0), cx);
        }
        self.put_back();
        cx.notify();
    }

    /// What is still in the hand goes back to where it was.
    pub(super) fn put_back(&mut self) {
        if self.places.planner.carried.held.is_some() {
            self.set_down();
        } else if self.places.planner.carried.lands {
            return;
        }
        self.places.planner.carried = Default::default();
    }

    /// Over the upper half of a row it comes before that, over the lower half
    /// before the next of its group, or to the end of it.
    pub(super) fn carry_over_row(
        &mut self,
        row: Option<usize>,
        e: &DragMoveEvent<Carry>,
        cx: &mut Context<Self>,
    ) {
        let Some(Carry::Task(task)) = e.dragged_item().downcast_ref::<Carry>() else {
            return;
        };
        let y = e.event.position.y;
        let inside = e.bounds.contains(&e.event.position);
        let plan = &mut self.places.planner;
        plan.carried.at = e.event.position;
        let was = (plan.carried.over, plan.carried.under);
        if inside {
            let moving = plan.ids((*task).into());
            let last = plan.rows().len().checked_sub(1);
            let group = row.or(last).and_then(|at| plan.group_around(at));
            let over = group.map(|(group, rows)| {
                let seats = plan.seats.borrow();
                let ids = rows.iter().map(|at| plan.rows()[*at].id);
                let before = ids
                    .filter(|id| !moving.contains(id))
                    .find(|id| seats.get(id).is_some_and(|b| y < b.center().y));
                (group, before.filter(|_| row.is_some()))
            });
            // Its own place needs no room.
            let own = row.is_some_and(|at| moving.contains(&plan.rows()[at].id));
            plan.carried.over = over.filter(|_| !own);
            plan.carried.under = Some(row);
        } else if plan.carried.under == Some(row) {
            (plan.carried.over, plan.carried.under) = (None, None);
        }
        if was != (plan.carried.over, plan.carried.under) {
            cx.notify();
        }
    }

    /// It is let go in the list: it takes its place there, and becomes what
    /// the group says.
    pub(super) fn land_in_list(&mut self, id: ResourceId, cx: &mut Context<Self>) {
        let today = self.today();
        let plan = &self.places.planner;
        let list = plan.list;
        let last = plan.rows().len().checked_sub(1);
        let there = plan.carried.under.and_then(|row| row.or(last));
        let group = |t: &p::TaskSummary| Group::of(t, list, today);
        let to = there.and_then(|at| plan.rows().get(at)).map(group);
        let at = plan.rows().iter().position(|t| t.id == id);
        let from = at.map(|at| group(&plan.rows()[at]));
        let moving = plan.ids(id);
        let next = at.and_then(|at| {
            let (_, rows) = plan.group_around(at)?;
            let below = rows.into_iter().filter(|row| *row > at);
            let id = |row: usize| plan.rows()[row].id;
            below.map(id).find(|id| !moving.contains(id))
        });
        if let (Some((_, before)), Some(to), Some(from)) = (plan.carried.over, to, from) {
            let becomes = match &to {
                _ if to == from => None,
                Some(group) => group.takes(list, today),
                None => Some(Change::Schedule(None, None)),
            };
            // Nothing can be made overdue.
            let may = to == from || becomes.is_some();
            // Among what has no day, someday has an order of its own.
            let ordered = !matches!(list, List::All | List::Done | List::Trash)
                && !(list == List::Anytime && becomes.is_some());
            let stays = to == from && before == next && moving.len() == 1;
            if may && ordered && !stays {
                self.drop_task(id, Change::Before(list, before), cx);
            }
            if let Some(change) = becomes {
                self.drop_task(id, change, cx);
            }
        }
        self.put_back();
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
        let facts = Facts {
            list,
            when,
            late,
            level,
            steps: t.steps,
        };
        let last = at + 1 == plan.columns[column].len();
        let on = self.places.hands.tasks.cursor == Some(id) || plan.selected.contains(&id);
        let open = plan.opened(At::Tasks).is_some_and(|e| e.task.id == id);
        let stand = draw::stand(t.state, false);
        let held = Card {
            picture: picture.clone(),
            facts: facts.clone(),
            wide,
        };
        let held = (title.clone(), held);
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
            .children(facts.draw(cx))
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
                move |_, grip, _, cx| {
                    let (title, card) = held.clone();
                    let held = cx.new(|_| Held {
                        card: Some(card),
                        ..Held::line(title, stand, grip)
                    });
                    let _ = owner.update(cx, |s, cx| s.carry_task(id, held.clone(), grip, cx));
                    held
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
        let landing = self.places.planner.landing.as_ref();
        if c.id.is_none() || !(c.lands || cx.has_active_drag()) {
            // Its place is there, and it is still on its way.
            let Some(landing) = landing.filter(|l| l.id == id) else {
                return item;
            };
            return div()
                .relative()
                .w_full()
                .child(div().opacity(landing.settled()).child(item))
                .child(landing.finds())
                .into_any_element();
        }
        let gap = |open: bool, key: &'static str| {
            let key = SharedString::from(format!("{key}-{id}"));
            let room = div()
                .relative()
                .h(c.high)
                .children(landing.filter(|_| open && c.lands).map(Landing::finds));
            Fold::new(key, open, c.high, vec![room.into_any_element()])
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
    pub(super) fn carry_task(
        &mut self,
        id: ResourceId,
        held: Entity<Held>,
        grip: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let plan = &mut self.places.planner;
        plan.landing = None;
        let high = plan.seats.borrow().get(&id).map(|b| b.size.height);
        let between = if plan.on_board {
            space::s8()
        } else {
            space::s2() * 0.
        };
        plan.carried = Carried {
            id: Some(id),
            high: high.unwrap_or(size::control_l()) + between,
            held: Some(held),
            grip,
            ..Default::default()
        };
        cx.notify();
    }

    /// The hand lets go of it.
    pub(super) fn set_down(&mut self) {
        let reduce = self.reduce();
        let plan = &mut self.places.planner;
        let c = &mut plan.carried;
        let Some((id, held)) = c.id.zip(c.held.take()) else {
            return;
        };
        c.lands = true;
        let mut opening = Opening::lift();
        opening.turn(true, reduce);
        plan.landing = (!reduce).then(|| Landing {
            id,
            held,
            from: c.at - c.grip,
            to: Default::default(),
            card: plan.on_board && c.day.is_none(),
            day: c.day,
            opening,
        });
    }

    /// What was let go, on its way to its place, over everything it passes.
    pub(super) fn landing(&mut self, window: &mut Window, cx: &App) -> Option<AnyElement> {
        let now = cx.background_executor().now();
        let plan = &mut self.places.planner;
        let landing = plan.landing.as_mut()?;
        if landing.opening.step(now) {
            window.request_animation_frame();
        } else if plan.carried.id.is_none() {
            plan.landing = None;
            window.request_animation_frame();
            return None;
        }
        let part = landing.opening.part();
        let way = landing
            .to
            .get()
            .map_or_else(Point::default, |to| to - landing.from);
        let at = landing.from + way * part;
        let shown = if landing.card {
            1.
        } else {
            1. - landing.settled()
        };
        let held = div().opacity(shown).child(landing.held.clone());
        let over = gpui::anchored().position(at).child(held);
        Some(gpui::deferred(over).into_any_element())
    }

    /// The days ahead, over the place a task is written in, while one is
    /// carried. They take it, and nothing else moves for them.
    pub(super) fn days_over(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let plan = &self.places.planner;
        // The day that took it is seen until it has it.
        let took = plan.landing.as_ref().filter(|l| l.day.is_some());
        let carried = plan.carried.id.is_some() && cx.has_active_drag();
        if !carried && took.is_none() {
            return None;
        }
        let day = took.map_or(plan.carried.day, |l| l.day);
        let shown = took.map_or(1., |l| 1. - arrival(l.opening.part(), 0.6));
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
                    let carried = &mut s.places.planner.carried;
                    carried.at = e.event.position;
                    if here != (carried.day == Some(key)) {
                        carried.day = here.then_some(key);
                        // The others close its room.
                        carried.over = here.then_some((AWAY, None));
                        if let Some(held) = carried.held.clone() {
                            held.update(cx, |held, cx| {
                                held.small = here;
                                cx.notify();
                            });
                        }
                        cx.notify();
                    }
                }))
                .on_drop(cx.listener(move |s, d: &Carry, _, cx| {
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
                    .child(Days::new("days-over", days, None, |_, _, _| {}).over(day))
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
                .opacity(shown)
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
                    let mark = draw::stand(p::TaskState::Ready, false);
                    let held = cx.new(|_| Held::line("Three".into(), mark, Default::default()));
                    s.carry_task(last, held, Default::default(), cx);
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

    #[test]
    fn one_let_go_at_the_end_of_another_column_stands_last_there() -> anyhow::Result<()> {
        crate::shell::bench::run(|b| {
            b.update(|s, _, cx| s.show_panel(Some(Panel::Tasks), cx))?;
            for name in ["One", "Two"] {
                b.update(|s, w, cx| {
                    s.focus_line(At::Tasks, w, cx);
                    s.write_in_place(name, w, cx);
                    s.submit_plan(w, cx);
                })?;
                b.settle(|_| true, |s| s.settled_tasks())?;
            }
            b.settle(|_| true, |s| s.places.planner.rows().len() == 2)?;
            b.update(|s, _, cx| s.tasks_on_board(cx))?;
            b.cx.update_window(b.window, |_, w, cx| w.draw(cx).clear(cx))?;
            let column = |s: &Shell, n: usize| {
                let plan = &s.places.planner;
                let rows = plan.columns[n].iter().map(|i| plan.rows()[*i].id);
                rows.collect::<Vec<_>>()
            };
            let ids = b.read(|s| column(s, 0));
            let (first, second) = (ids[0], ids[1]);
            // The one that stands first in the list goes there last.
            for id in [second, first] {
                b.update(|s, _, cx| {
                    let mark = draw::stand(p::TaskState::Ready, false);
                    let held = cx.new(|_| Held::line("It".into(), mark, Default::default()));
                    s.carry_task(id, held, Default::default(), cx);
                    s.places.planner.carried.over = Some((1, None));
                    s.land_task(id, 1, cx);
                })?;
                b.settle(|_| true, |s| s.places.planner.carried.id.is_none())?;
                b.settle(
                    |_| true,
                    |s| column(s, 1).contains(&id) && s.settled_tasks(),
                )?;
            }
            assert_eq!(b.read(|s| column(s, 1)), [second, first]);
            Ok(())
        })
    }

    /// Carried down by one, a task comes to stand after the other, also as
    /// the last, and let go beside everything it goes back.
    #[test]
    fn a_row_let_go_on_the_lower_half_of_another_comes_after_it() -> anyhow::Result<()> {
        use crate::shell::bench::{run, Bench};
        run(|b| {
            let draw = |b: &mut Bench| {
                b.cx.update_window(b.window, |_, w, cx| w.draw(cx).clear(cx))
            };
            let order = |b: &mut Bench| {
                b.read(|s| {
                    s.places
                        .planner
                        .rows()
                        .iter()
                        .map(|t| t.id)
                        .collect::<Vec<_>>()
                })
            };
            b.update(|s, _, cx| s.show_panel(Some(Panel::Tasks), cx))?;
            for name in ["One", "Two"] {
                b.update(|s, w, cx| {
                    s.focus_line(At::Tasks, w, cx);
                    s.write_in_place(name, w, cx);
                    s.submit_plan(w, cx);
                })?;
                b.settle(|_| true, |s| s.settled_tasks())?;
            }
            b.settle(|_| true, |s| s.places.planner.rows().len() == 2)?;
            // What was just written comes in first.
            b.update(|s, _, _| s.places.planner.fresh.clear())?;
            draw(b)?;
            let ids = order(b);
            let seat = |b: &mut Bench, id| b.read(|s| s.places.planner.seats.borrow()[&id]);
            let mouse = |b: &mut Bench, event: gpui::PlatformInput| {
                b.cx.update_window(b.window, |_, w, cx| {
                    w.dispatch_event(event, cx);
                    w.draw(cx).clear(cx);
                })
            };
            let carry = |b: &mut Bench, to: Point<Pixels>| -> anyhow::Result<()> {
                let from = seat(b, ids[0]).center();
                let left = MouseButton::Left;
                let down = gpui::MouseDownEvent {
                    button: left,
                    position: from,
                    click_count: 1,
                    ..Default::default()
                };
                mouse(b, gpui::PlatformInput::MouseDown(down))?;
                for position in [from + point(space::s8(), space::s8()), to, to] {
                    let moved = gpui::MouseMoveEvent {
                        position,
                        pressed_button: Some(left),
                        ..Default::default()
                    };
                    mouse(b, gpui::PlatformInput::MouseMove(moved))?;
                }
                Ok(())
            };
            let release = |b: &mut Bench, position| {
                let up = gpui::MouseUpEvent {
                    button: MouseButton::Left,
                    position,
                    click_count: 1,
                    ..Default::default()
                };
                mouse(b, gpui::PlatformInput::MouseUp(up))
            };
            // Beside everything it goes back, and is seen on its way.
            let nowhere = Point::default();
            carry(b, nowhere)?;
            b.read(|s| assert!(s.places.planner.carried.id == Some(ids[0])));
            release(b, nowhere)?;
            b.read(|s| {
                let plan = &s.places.planner;
                assert!(plan.carried.id.is_none());
                assert!(s.reduce() || plan.landing.is_some());
            });
            assert_eq!(order(b), ids);

            let second = seat(b, ids[1]);
            let lower = point(second.center().x, second.bottom() - space::s2());
            carry(b, lower)?;
            b.read(|s| assert!(matches!(s.places.planner.carried.over, Some((_, None)))));
            release(b, lower)?;
            b.settle(|_| true, |s| s.places.planner.carried.id.is_none())?;
            let turned = [ids[1], ids[0]];
            assert_eq!(order(b), turned);
            b.update(|s, _, cx| {
                s.places.planner.key = None;
                s.places.planner.page = None;
                cx.notify();
            })?;
            draw(b)?;
            b.settle(|_| true, |s| s.places.planner.rows().len() == 2)?;
            assert_eq!(order(b), turned);
            // The day tells them in the same order.
            b.settle(|_| true, |s| s.due_today().len() == 2)?;
            assert_eq!(
                b.read(|s| s.due_today().iter().map(|t| t.id).collect::<Vec<_>>()),
                turned
            );
            Ok(())
        })
    }
}
