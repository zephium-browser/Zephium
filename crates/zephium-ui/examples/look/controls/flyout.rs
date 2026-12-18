//! Menus and small panels that come out of a button, or from where the pointer
//! is. The kit places them and keeps them inside the window; this decides
//! when they are open, what the keyboard does in them and how they move.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    deferred, div, point, px, size as area, Anchor, AnyElement, App, Bounds, Div, ElementId,
    Entity, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement,
    Pixels, Point, RenderOnce, Size, Styled, Window,
};
use gpui_base::{Align, Placement, Popup, Positioner, POPUP_PRIORITY};

use super::menu::Menu;
use super::Handler;
use crate::material::{Lit, Reach, Relief};
use crate::motion::{arrival, Opening};
use crate::tokens::{motion, radius, size, space, ActiveLook, Depth};

/// A submenu that is open beside one of its menu's lines.
#[derive(Clone, Copy)]
struct Beside {
    line: usize,
    active: Option<usize>,
    by_keys: bool,
    opening: Opening,
}

/// Where the lines of a menu lie, as they were last laid out.
pub(super) type Places = Rc<RefCell<Vec<Bounds<Pixels>>>>;

/// What a flyout remembers between frames.
pub struct Flyout {
    opening: Opening,
    open: bool,
    /// Where it comes from when it has no button.
    from: Point<Pixels>,
    active: Option<usize>,
    by_keys: bool,
    beside: Option<Beside>,
    pointer: Point<Pixels>,
    focus: FocusHandle,
    /// Who had the keyboard, and gets it back.
    before: Option<FocusHandle>,
    trigger: Rc<Cell<Bounds<Pixels>>>,
    submenu: Rc<Cell<Bounds<Pixels>>>,
    rows: Places,
}

impl Flyout {
    pub fn new(cx: &mut App) -> Self {
        Self {
            opening: Opening::menu(),
            open: false,
            from: Point::default(),
            active: None,
            by_keys: false,
            beside: None,
            pointer: Point::default(),
            focus: cx.focus_handle(),
            before: None,
            trigger: Rc::default(),
            submenu: Rc::default(),
            rows: Places::default(),
        }
    }

    fn turn(&mut self, open: bool, window: &mut Window, cx: &mut App) {
        if self.open == open {
            return;
        }
        self.open = open;
        self.opening.turn(open, cx.look().reduce_motion);
        if open {
            self.before = window.focused(cx);
            self.active = None;
            self.beside = None;
            self.pointer = window.mouse_position();
            window.focus(&self.focus, cx);
        } else if let Some(before) = self.before.take() {
            window.focus(&before, cx);
        }
    }

    /// Opens where the pointer is.
    pub fn open_at(&mut self, from: Point<Pixels>, window: &mut Window, cx: &mut App) {
        self.from = from;
        self.open = false;
        self.trigger.set(Bounds::default());
        self.turn(true, window, cx);
    }
}

fn close(flyout: &Entity<Flyout>, window: &mut Window, cx: &mut App) {
    flyout.update(cx, |flyout, cx| {
        flyout.turn(false, window, cx);
        cx.notify();
    });
}

/// What a flyout shows.
pub enum Body {
    Menu(Menu),
    /// Anything of a known size.
    Panel(Size<Pixels>, AnyElement),
}

/// Which corner stays where it is while the rest comes out.
#[derive(Clone, Copy, Debug, Default)]
pub struct Corner {
    pub right: bool,
    pub foot: bool,
}

impl Corner {
    fn of(anchor: Anchor) -> Self {
        Self {
            right: matches!(anchor, Anchor::TopRight | Anchor::BottomRight),
            foot: matches!(anchor, Anchor::BottomLeft | Anchor::BottomRight),
        }
    }
}

/// A raised panel, `open` of the way out of its button. It takes its whole
/// room at once, so nothing around it moves.
pub(super) fn panel(
    whole: Size<Pixels>,
    open: f32,
    corner: Corner,
    content: impl IntoElement,
    cx: &App,
) -> Div {
    let look = cx.look();
    let grown = |whole: Pixels, from: f32| (whole * (from + (1. - from) * open)).round();
    div()
        .flex()
        .flex_col()
        .flex_none()
        .w(whole.width)
        .h(whole.height)
        .when(corner.foot, |el| el.justify_end())
        .when(corner.right, |el| el.items_end())
        .child(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .when(corner.foot, |el| el.justify_end())
                .when(corner.right, |el| el.items_end())
                .w(grown(whole.width, motion::menu_from().0))
                .h(grown(whole.height, motion::menu_from().1))
                .overflow_hidden()
                .opacity((open / motion::seen_by()).min(1.))
                .bg(look.tone.overlay)
                .shadow(look.shadow(Depth::Overlay))
                .lit(radius::card(), look.edge(Relief::Raised, Reach::Panel))
                .child(
                    div()
                        .relative()
                        .flex_none()
                        .w(whole.width)
                        .h(whole.height)
                        .opacity(arrival(open, motion::rows_from()))
                        .child(content),
                ),
        )
}

/// A line of an open menu as the keyboard sees it.
#[derive(Clone)]
pub(super) struct Line {
    pub press: Option<Handler>,
    pub disabled: bool,
    /// The lines of its submenu.
    pub inside: Vec<Line>,
}

/// The next line that can be used, going round.
fn next(lines: &[Line], from: Option<usize>, forward: bool) -> Option<usize> {
    let count = lines.len();
    let start = match (from, forward) {
        (Some(at), _) => at,
        (None, true) => count.checked_sub(1)?,
        (None, false) => 0,
    };
    (1..=count)
        .map(|step| {
            if forward {
                (start + step) % count
            } else {
                (start + count - step % count) % count
            }
        })
        .find(|at| !lines[*at].disabled)
}

/// Uses a line: opens what it holds, or does it and closes the menu.
fn pick(flyout: &Entity<Flyout>, lines: &[Line], at: usize, window: &mut Window, cx: &mut App) {
    let Some(line) = lines.get(at).filter(|line| !line.disabled) else {
        return;
    };
    if line.inside.is_empty() {
        close(flyout, window, cx);
        if let Some(press) = line.press.clone() {
            press(window, cx);
        }
    }
}

fn open_beside(flyout: &mut Flyout, line: usize, first: Option<usize>, reduce: bool) {
    if flyout.beside.is_some_and(|beside| beside.line == line) {
        return;
    }
    let mut opening = Opening::menu();
    opening.turn(true, reduce);
    flyout.beside = Some(Beside {
        line,
        active: first,
        by_keys: first.is_some(),
        opening,
    });
}

fn keys(
    flyout: &Entity<Flyout>,
    lines: &[Line],
    event: &KeyDownEvent,
    window: &mut Window,
    cx: &mut App,
) {
    let key = event.keystroke.key.as_str();
    let (active, beside) = {
        let flyout = flyout.read(cx);
        (flyout.active, flyout.beside.filter(|b| b.active.is_some()))
    };
    let reduce = cx.look().reduce_motion;
    // Once the keyboard is in the submenu, it works there.
    let (inner, at) = match beside {
        Some(beside) => (&lines[beside.line].inside[..], beside.active),
        None => (lines, active),
    };
    let to = match key {
        "down" => next(inner, at, true),
        "up" => next(inner, at, false),
        "home" => next(inner, None, true),
        "end" => next(inner, None, false),
        "escape" if beside.is_none() => {
            close(flyout, window, cx);
            cx.stop_propagation();
            return;
        }
        "escape" | "left" => {
            flyout.update(cx, |flyout, cx| {
                flyout.beside = None;
                cx.notify();
            });
            cx.stop_propagation();
            return;
        }
        "right" | "enter" | "space" => {
            cx.stop_propagation();
            let Some(at) = at else { return };
            if beside.is_none() && !inner[at].inside.is_empty() {
                let first = next(&inner[at].inside, None, true);
                flyout.update(cx, |flyout, cx| {
                    flyout.beside = None;
                    open_beside(flyout, at, first, reduce);
                    cx.notify();
                });
            } else if key != "right" {
                let inner = inner.to_vec();
                pick(flyout, &inner, at, window, cx);
            }
            return;
        }
        _ => return,
    };
    cx.stop_propagation();
    flyout.update(cx, |flyout, cx| {
        match &mut flyout.beside {
            Some(beside) if beside.active.is_some() => {
                beside.active = to;
                beside.by_keys = true;
            }
            _ => {
                flyout.active = to;
                flyout.by_keys = true;
                flyout.beside = None;
            }
        }
        cx.notify();
    });
}

/// The pointer comes to a line. On its way to an open submenu it may cross
/// other lines without closing it.
fn come_to(flyout: &Entity<Flyout>, at: usize, holds: bool, window: &Window, cx: &mut App) {
    let pointer = window.mouse_position();
    let reduce = cx.look().reduce_motion;
    flyout.update(cx, |flyout, cx| {
        if !flyout.open {
            return;
        }
        let went = pointer - flyout.pointer;
        flyout.pointer = pointer;
        let toward = went.x > px(0.) && went.x > went.y.abs() / 2.;
        if flyout.beside.is_some_and(|beside| beside.line != at) && toward {
            return;
        }
        let still = flyout.active == Some(at) && (!holds || flyout.beside.is_some());
        if still && flyout.beside.is_none_or(|beside| beside.active.is_none()) {
            return;
        }
        flyout.active = Some(at);
        flyout.by_keys = false;
        if holds {
            flyout.beside = flyout
                .beside
                .filter(|beside| beside.line == at)
                .map(|beside| Beside {
                    active: None,
                    ..beside
                });
            open_beside(flyout, at, None, reduce);
        } else {
            flyout.beside = None;
        }
        cx.notify();
    });
}

/// The open part of a flyout, or nothing while it is closed.
fn surface(
    flyout: &Entity<Flyout>,
    body: Body,
    corner: Corner,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let now = cx.background_executor().now();
    let (shown, moving, beside) = flyout.update(cx, |flyout, _| {
        let mut moving = flyout.opening.step(now);
        if let Some(beside) = &mut flyout.beside {
            moving |= beside.opening.step(now);
        }
        (
            flyout.open || flyout.opening.part() > 0.,
            moving,
            flyout.beside,
        )
    });
    if moving {
        window.request_animation_frame();
    }
    if beside.is_none() {
        flyout.read(cx).submenu.set(Bounds::default());
    }
    if !shown {
        return None;
    }
    let (open, active, at_once, focus, trigger, submenu) = {
        let flyout = flyout.read(cx);
        (
            flyout.opening.part(),
            flyout.active,
            !flyout.by_keys,
            flyout.focus.clone(),
            flyout.trigger.clone(),
            flyout.submenu.clone(),
        )
    };
    let mut lines = Vec::new();
    let mut inner = None;
    let content = match body {
        Body::Panel(size, content) => panel(size, open, corner, content, cx).into_any_element(),
        Body::Menu(mut menu) => {
            lines = menu.lines();
            let rows = flyout.read(cx).rows.clone();
            if let Some(beside) = beside {
                inner = menu.take_inside(beside.line).map(|menu| {
                    let (enter, leave) = (flyout.clone(), flyout.clone());
                    let inside = lines[beside.line].inside.clone();
                    let menu = menu
                        .open(beside.opening.part())
                        .guided(beside.active, !beside.by_keys, move |at, _, cx| {
                            enter.update(cx, |flyout, cx| {
                                let Some(beside) = &mut flyout.beside else {
                                    return;
                                };
                                if beside.active != Some(at) {
                                    beside.active = Some(at);
                                    beside.by_keys = false;
                                    cx.notify();
                                }
                            });
                        })
                        .picked(move |at, window, cx| pick(&leave, &inside, at, window, cx));
                    let row = rows.borrow().get(beside.line).copied();
                    (menu, row.unwrap_or_default())
                });
            }
            let (come, take) = (flyout.clone(), flyout.clone());
            let (held, picked) = (lines.clone(), lines.clone());
            menu.open(open)
                .corner(corner)
                .tells(rows)
                .guided(active, at_once, move |at, window, cx| {
                    come_to(&come, at, !held[at].inside.is_empty(), window, cx)
                })
                .picked(move |at, window, cx| pick(&take, &picked, at, window, cx))
                .into_any_element()
        }
    };
    let is_menu = !lines.is_empty();
    let (hear, out) = (flyout.clone(), flyout.clone());
    let seen = submenu.clone();
    Some(
        div()
            .id("flyout")
            .track_focus(&focus)
            .key_context(if is_menu { "Flyout Menu" } else { "Flyout" })
            .on_key_down(move |event, window, cx| {
                if is_menu {
                    keys(&hear, &lines, event, window, cx);
                } else if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    close(&hear, window, cx);
                }
            })
            .on_mouse_down_out(move |event, window, cx| {
                let on = |bounds: &Cell<Bounds<Pixels>>| bounds.get().contains(&event.position);
                if !out.read(cx).open || on(&trigger) || on(&seen) {
                    return;
                }
                // A press outside only closes the menu.
                cx.stop_propagation();
                close(&out, window, cx);
            })
            .child(content)
            .when_some(inner, |el, (menu, row)| {
                // Its first line stands beside the line it belongs to.
                let beside = Bounds::new(row.origin - point(px(0.), size::menu_pad()), row.size);
                el.child(
                    deferred(
                        Positioner::side(beside)
                            .placement(Placement::Right)
                            .align(Align::Start)
                            .offset(size::menu_pad() - space::s4())
                            .margin(space::s8())
                            .occlude()
                            .on_position(move |at| submenu.set(at.bounds))
                            .child(menu),
                    )
                    .with_priority(POPUP_PRIORITY + 1),
                )
            })
            .into_any_element(),
    )
}

type Trigger = Box<dyn FnOnce(bool, Handler) -> AnyElement>;

/// A button and what comes out of it. A press opens it at once, and letting
/// go over a line takes that line.
#[derive(IntoElement)]
pub struct Opens {
    id: ElementId,
    anchor: Anchor,
    trigger: Trigger,
    body: Body,
}

impl Opens {
    /// `trigger` draws the button; it is told whether it is open and what to
    /// run when the keyboard presses it.
    pub fn new<E: IntoElement>(
        id: impl Into<ElementId>,
        trigger: impl FnOnce(bool, Handler) -> E + 'static,
        body: Body,
    ) -> Self {
        Self {
            id: id.into(),
            anchor: Anchor::TopLeft,
            trigger: Box::new(move |open, press| trigger(open, press).into_any_element()),
            body,
        }
    }
    /// Which of its corners lies at the button.
    pub fn anchor(mut self, anchor: Anchor) -> Self {
        self.anchor = anchor;
        self
    }
}

impl RenderOnce for Opens {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let flyout =
            window.use_keyed_state((self.id.clone(), "flyout"), cx, |_, cx| Flyout::new(cx));
        let open = flyout.read(cx).open;
        let (press, key) = (flyout.clone(), flyout.clone());
        let toggle = |flyout: &Entity<Flyout>, window: &mut Window, cx: &mut App| {
            flyout.update(cx, |flyout, cx| {
                flyout.turn(!flyout.open, window, cx);
                cx.notify();
            })
        };
        let place = flyout.read(cx).trigger.clone();
        let trigger = div()
            .child((self.trigger)(
                open,
                Rc::new(move |window, cx| {
                    // The pointer has opened it already, on its way down.
                    if window.last_input_was_keyboard() {
                        toggle(&key, window, cx);
                        key.update(cx, |flyout, _| {
                            flyout.active = Some(0);
                            flyout.by_keys = true;
                        });
                    }
                }),
            ))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                cx.stop_propagation();
                toggle(&press, window, cx)
            });
        let content = surface(&flyout, self.body, Corner::of(self.anchor), window, cx);
        let popup = Popup::new(self.id, trigger)
            .anchor(self.anchor)
            .offset(space::s4())
            .on_position(move |_, trigger| place.set(trigger));
        match content {
            Some(content) => popup.content(content),
            None => popup,
        }
    }
}

/// A menu that opens where the pointer was pressed.
pub fn menu_at(
    flyout: &Entity<Flyout>,
    menu: Menu,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let from = flyout.read(cx).from;
    let content = surface(flyout, Body::Menu(menu), Corner::default(), window, cx)?;
    Some(
        deferred(
            Positioner::corner(Anchor::TopLeft, from)
                .margin(space::s8())
                .occlude()
                .child(content),
        )
        .with_priority(POPUP_PRIORITY)
        .into_any_element(),
    )
}

/// The size of a panel with `rows` controls in it.
pub fn panel_size(width: Pixels, rows: usize) -> Size<Pixels> {
    area(width, space::s8() * 2. + size::control_l() * rows as f32)
}
