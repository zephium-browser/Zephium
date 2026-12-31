//! Menus and small panels that come out of a button, or from where the pointer
//! is. The kit places them and keeps them inside the window; this decides
//! when they are open, what the keyboard does in them and how they move.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::Instant;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, deferred, div, point, px, size as area, Action, Anchor, AnyElement, App, Bounds,
    Context, Div, ElementId, Entity, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent,
    MouseButton, ParentElement, Pixels, Point, RenderOnce, Size, Styled, Subscription, Window,
};
use gpui_base::{popups_beyond_window, Align, Placement, Positioner, POPUP_PRIORITY};

use super::menu::Menu;
use super::{Handler, Release};
use crate::material::{Lit, Reach, Relief};
use crate::movement::{pointer_when, takes_pointer, Arrival, Shown};
use crate::tokens::{motion, radius, size, space, ActiveLook, Depth};

/// A submenu that is open beside one of its menu's lines.
#[derive(Clone, Copy)]
struct Beside {
    line: usize,
    active: Option<usize>,
    by_keys: bool,
    opening: Arrival,
}

/// What a release may still take in a menu that is out.
type Armed = Rc<Cell<Release>>;

fn went(armed: &Armed, to: Point<Pixels>) {
    let mut now = armed.get();
    now.moved(to);
    armed.set(now);
}

/// Where a button or an open menu lies.
type Spot = Rc<Cell<Bounds<Pixels>>>;
/// The same, for as long as its owner is there.
type Lent = Weak<Cell<Bounds<Pixels>>>;

thread_local! {
    /// The buttons that open something. A press on one of them closes what
    /// another has open and opens its own at once.
    static BUTTONS: RefCell<Vec<Lent>> = const { RefCell::new(Vec::new()) };
    /// The control that is opening something at a place right now, and whether
    /// the keys asked for it.
    static OPENING: RefCell<Option<(Lent, bool)>> = const { RefCell::new(None) };
    /// When the last flyout closed, and whose it was.
    static CLOSED: RefCell<Option<(Instant, Lent)>> = const { RefCell::new(None) };
    /// Where every panel that is out was placed last.
    static PANELS: RefCell<Vec<Weak<Cell<Bounds<Pixels>>>>> = const { RefCell::new(Vec::new()) };
    /// Of those, the ones that come out of a button.
    static MENUS: RefCell<Vec<Lent>> = const { RefCell::new(Vec::new()) };
}

/// Whether a menu or a small panel is out of its button.
pub fn menus_open() -> bool {
    MENUS.with_borrow_mut(|menus| {
        menus.retain(|menu| menu.strong_count() > 0);
        let mut there = menus.iter().filter_map(Weak::upgrade);
        there.any(|menu| !menu.get().is_empty())
    })
}

/// Whether one of them is out and the pointer is not in any. What it rests on
/// is known by then, and help would lie over it.
pub(super) fn menus_elsewhere(window: &Window) -> bool {
    let at = window.mouse_position();
    MENUS.with_borrow(|menus| {
        let there = menus.iter().filter_map(Weak::upgrade);
        let mut out = there.map(|menu| menu.get()).filter(|menu| !menu.is_empty());
        let first = out.next();
        first.is_some_and(|menu| !menu.contains(&at)) && out.all(|menu| !menu.contains(&at))
    })
}

/// Where a control that opens something at a place stands: a button at the end
/// of a row, a chip. The second value records it, laid over the control.
pub(super) fn opener(id: &ElementId, window: &mut Window, cx: &mut App) -> (Spot, AnyElement) {
    let spot: Spot = window
        .use_keyed_state((id.clone(), "opener"), cx, |_, _| {
            let spot = Spot::default();
            BUTTONS.with_borrow_mut(|buttons| buttons.push(Rc::downgrade(&spot)));
            spot
        })
        .read(cx)
        .clone();
    let records = record(spot.clone());
    (spot, records)
}

/// Runs `open` as that control's, so what it opens closes on a press there.
pub(super) fn opening(from: &Spot, by_keys: bool, open: impl FnOnce()) {
    OPENING.with_borrow_mut(|opening| *opening = Some((Rc::downgrade(from), by_keys)));
    open();
    OPENING.with_borrow_mut(|opening| *opening = None);
}

/// Remembers where something that lies over the window stands, for as long as
/// `spot` is kept.
fn stands(spot: &Spot) {
    PANELS.with_borrow_mut(|panels| panels.push(Rc::downgrade(spot)));
}

/// The pointer is on a button that opens something.
fn on_button(at: Point<Pixels>) -> bool {
    BUTTONS.with_borrow_mut(|buttons| {
        buttons.retain(|button| button.strong_count() > 0);
        let mut there = buttons.iter().filter_map(Weak::upgrade);
        there.any(|button| button.get().contains(&at))
    })
}

/// The parts of the window that open menus, panels and notices cover.
pub fn flyouts() -> Vec<Bounds<Pixels>> {
    PANELS.with_borrow_mut(|panels| {
        panels.retain(|panel| panel.strong_count() > 0);
        let there = panels.iter().filter_map(Weak::upgrade);
        there
            .map(|panel| panel.get())
            .filter(|bounds| !bounds.is_empty())
            .collect()
    })
}

/// Laid into something that lies over the window, it tells the pages, which
/// the system draws, to leave that place free. The parent must be `relative`.
pub fn covers(id: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> AnyElement {
    let spot: Spot = window
        .use_keyed_state(id, cx, |_, _| {
            let spot = Spot::default();
            stands(&spot);
            spot
        })
        .read(cx)
        .clone();
    record(spot)
}

fn record(spot: Spot) -> AnyElement {
    canvas(
        move |bounds, window, _| record_input(&spot, bounds, window),
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0()
    .size_full()
    .into_any_element()
}

fn record_input(spot: &Spot, bounds: Bounds<Pixels>, window: &Window) {
    spot.set(if takes_pointer(window) {
        bounds
    } else {
        Bounds::default()
    });
}

/// Where the lines of a menu lie, as they were last laid out.
pub(super) type Places = Rc<RefCell<Vec<Bounds<Pixels>>>>;

/// What a flyout remembers between frames.
pub struct Flyout {
    opening: Arrival,
    open: bool,
    /// Where it comes from when it has no button.
    from: Point<Pixels>,
    active: Option<usize>,
    by_keys: bool,
    beside: Option<Beside>,
    /// The submenu that is fading away.
    gone: Option<Beside>,
    pointer: Point<Pixels>,
    focus: FocusHandle,
    /// Who had the keyboard, and gets it back.
    before: Option<FocusHandle>,
    trigger: Spot,
    submenu: Spot,
    /// Where its panel was placed.
    out: Spot,
    rows: Places,
    release: Armed,
    /// The same for the submenu, which may come out under the pointer too.
    beside_release: Armed,
    /// The control it was opened from, where that is not its own button.
    opener: Option<Lent>,
    /// Where to draw from, even when the button itself is sliding away.
    anchor: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// The side of its button it last came out on.
    side: Rc<Cell<Option<Placement>>>,
    /// Hears the keys that lead somewhere else, while it is out.
    keys: Option<Subscription>,
}

impl Flyout {
    pub fn new(cx: &mut App) -> Self {
        let trigger = Spot::default();
        BUTTONS.with_borrow_mut(|buttons| buttons.push(Rc::downgrade(&trigger)));
        let (submenu, out) = (Spot::default(), Spot::default());
        stands(&submenu);
        stands(&out);
        MENUS.with_borrow_mut(|menus| menus.push(Rc::downgrade(&out)));
        Self {
            opening: Arrival::new(),
            open: false,
            from: Point::default(),
            active: None,
            by_keys: false,
            beside: None,
            gone: None,
            pointer: Point::default(),
            focus: cx.focus_handle(),
            before: None,
            trigger,
            submenu,
            out,
            rows: Places::default(),
            release: Armed::default(),
            beside_release: Armed::default(),
            opener: None,
            anchor: Rc::default(),
            side: Rc::default(),
            keys: None,
        }
    }

    /// A key that does something elsewhere takes them away from here. One that
    /// only edits what is written in it does not.
    fn hear_keys(&mut self, cx: &mut Context<Self>) {
        if !self.open {
            self.keys = None;
        } else if self.keys.is_none() {
            self.keys = Some(cx.observe_keystrokes(|flyout, event, window, cx| {
                let held = event.keystroke.modifiers;
                let is_held = held.platform || held.control || held.alt;
                let leads = |act: &dyn Action| !act.name().starts_with("input::");
                if flyout.open && is_held && event.action.as_deref().is_some_and(leads) {
                    flyout.turn(false, window, cx);
                    cx.notify();
                }
            }));
        }
    }

    fn turn(&mut self, open: bool, window: &mut Window, cx: &mut App) {
        if self.open == open {
            return;
        }
        self.open = open;
        let now = cx.background_executor().now();
        let reduce = cx.look().reduce_motion;
        if open && self.follows(now) {
            self.opening = Arrival::new().arrived();
        } else {
            self.opening.turn(open, reduce);
        }
        if !open {
            // The native pages and sidebar follow these spots independently
            // of GPUI's hitboxes.
            self.out.set(Bounds::default());
            let mine = Rc::downgrade(&self.trigger);
            CLOSED.with_borrow_mut(|closed| *closed = Some((now, mine)));
            self.let_go(reduce);
        }
        if open {
            self.before = window.focused(cx);
            self.active = None;
            self.beside = None;
            self.gone = None;
            self.pointer = window.mouse_position();
            self.release.set(Release::out_at(self.pointer));
            self.side.set(None);
            window.focus(&self.focus, cx);
        } else if let Some(before) = self.before.take() {
            // Who took the keyboard since then keeps it.
            let taken = window.focused(cx).is_some() && !self.focus.contains_focused(window, cx);
            if !taken {
                window.focus(&before, cx);
            }
        }
    }

    /// Another flyout has closed a moment ago, and this one takes its place.
    fn follows(&self, now: Instant) -> bool {
        CLOSED.with_borrow(|closed| {
            closed.as_ref().is_some_and(|(at, whose)| {
                let other = whose
                    .upgrade()
                    .is_none_or(|w| !Rc::ptr_eq(&w, &self.trigger));
                other && now.duration_since(*at) < motion::menu_next()
            })
        })
    }

    /// Lets the submenu fade away.
    fn let_go(&mut self, reduce: bool) {
        if let Some(mut beside) = self.beside.take() {
            self.submenu.set(Bounds::default());
            beside.opening.turn(false, reduce);
            self.gone = Some(beside);
        }
    }

    /// Whether it is out. It may still be on its way.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The same while it still fades away.
    pub fn is_out(&self) -> bool {
        self.open || self.opening.shown().seen > 0.
    }

    /// Opens at its button, asked for from elsewhere.
    pub fn open(&mut self, window: &mut Window, cx: &mut App) {
        self.turn(true, window, cx);
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut App) {
        self.turn(false, window, cx);
    }

    /// The menu of something inside it is out, so a press there is still
    /// about it.
    fn holds(&self, at: Point<Pixels>) -> bool {
        MENUS.with_borrow(|menus| {
            let mut there = menus.iter().filter_map(Weak::upgrade);
            there.any(|menu| !Rc::ptr_eq(&menu, &self.out) && menu.get().contains(&at))
        })
    }

    /// Opens where the pointer is.
    pub fn open_at(&mut self, from: Point<Pixels>, window: &mut Window, cx: &mut App) {
        self.from = from;
        self.open = false;
        self.opening = Arrival::new();
        self.trigger.set(Bounds::default());
        let by = OPENING.with_borrow(Clone::clone);
        self.opener = by.as_ref().map(|(from, _)| from.clone());
        self.turn(true, window, cx);
        // Opened with the keys, its first line is marked.
        if by.is_some_and(|(_, keys)| keys) {
            self.active = Some(0);
            self.by_keys = true;
        }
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
    /// Anything as high as it needs, up to the height given here.
    Fits(Size<Pixels>, AnyElement),
}

/// The side of its button it comes from.
#[derive(Clone, Copy, Debug, Default)]
pub enum From {
    #[default]
    Above,
    Below,
    /// A line of another menu, to its left.
    Beside,
}

/// A raised panel on its way out of its button. It has its whole size from
/// the first frame and moves as one piece, while the light on its edge comes
/// to rest with it.
pub(super) fn panel(
    whole: Size<Pixels>,
    shown: Shown,
    from: From,
    content: impl IntoElement,
    cx: &App,
) -> Div {
    raised(shown, from, content, cx)
        .w(whole.width)
        .h(whole.height)
}

fn raised(shown: Shown, from: From, content: impl IntoElement, cx: &App) -> Div {
    let look = cx.look();
    let left = 1. - shown.way;
    let rise = motion::menu_rise() * left;
    let (x, y) = match from {
        From::Above => (px(0.), -rise),
        From::Below => (px(0.), rise),
        From::Beside => (-rise, px(0.)),
    };
    let edge = look.edge(Relief::Raised, Reach::Panel);
    div()
        .relative()
        .left(x)
        .top(y)
        .flex()
        .flex_col()
        .flex_none()
        .opacity(shown.seen)
        .bg(look.tone.overlay)
        .shadow(look.shadow(Depth::Overlay))
        .lit(radius::card(), edge.turned(-motion::menu_light() * left))
        .child(content)
}

/// A line of an open menu as the keyboard sees it.
#[derive(Clone)]
pub(super) struct Line {
    pub press: Option<Handler>,
    pub disabled: bool,
    /// The second thing it does.
    pub also: Option<Handler>,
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
    // A release can arrive before the first frame after dismissal.
    if !flyout.read(cx).open {
        return;
    }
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

fn open_beside(
    flyout: &mut Flyout,
    line: usize,
    first: Option<usize>,
    pointer: Point<Pixels>,
    reduce: bool,
) {
    if flyout.beside.is_some_and(|beside| beside.line == line) {
        return;
    }
    flyout.beside_release.set(Release::out_at(pointer));
    // Back to the one that is fading, or straight to the next one.
    let back = flyout.gone.take().filter(|gone| gone.line == line);
    let next = flyout.beside.is_some();
    let mut opening = match back {
        Some(back) => back.opening,
        None if next => Arrival::new().arrived(),
        None => Arrival::new(),
    };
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
                flyout.let_go(reduce);
                cx.notify();
            });
            cx.stop_propagation();
            return;
        }
        "right" | "enter" | "space" => {
            cx.stop_propagation();
            // The key that opened it is often still down: only a press of
            // its own uses a line.
            if event.is_held {
                return;
            }
            let Some(at) = at else { return };
            if beside.is_none() && !inner[at].inside.is_empty() {
                let first = next(&inner[at].inside, None, true);
                let pointer = window.mouse_position();
                flyout.update(cx, |flyout, cx| {
                    if let Some(beside) = flyout.beside.as_mut().filter(|b| b.line == at) {
                        beside.active = first;
                        beside.by_keys = true;
                    }
                    open_beside(flyout, at, first, pointer, reduce);
                    cx.notify();
                });
            } else if key != "right" {
                let inner = inner.to_vec();
                pick(flyout, &inner, at, window, cx);
            } else if let Some(also) = inner[at].also.clone() {
                also(window, cx);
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
                flyout.let_go(reduce);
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
        went(&flyout.release, pointer);
        let moved = pointer - flyout.pointer;
        flyout.pointer = pointer;
        // A submenu that had no room on the right stands on the left.
        let sub = flyout.submenu.get();
        let ahead = if !sub.is_empty() && sub.center().x < pointer.x {
            -moved.x
        } else {
            moved.x
        };
        let toward = ahead > px(0.) && ahead > moved.y.abs() / 2.;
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
            if let Some(beside) = flyout.beside.as_mut().filter(|b| b.line == at) {
                beside.active = None;
            }
            open_beside(flyout, at, None, pointer, reduce);
        } else {
            flyout.let_go(reduce);
        }
        cx.notify();
    });
}

/// The open part of a flyout, or nothing while it is closed.
fn surface(
    flyout: &Entity<Flyout>,
    body: Body,
    from: From,
    interactive: bool,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let now = cx.background_executor().now();
    let (there, moving, beside, gone) = flyout.update(cx, |flyout, cx| {
        flyout.hear_keys(cx);
        let mut moving = flyout.opening.step(now);
        for beside in [&mut flyout.beside, &mut flyout.gone].into_iter().flatten() {
            moving |= beside.opening.step(now);
        }
        flyout.gone = flyout.gone.filter(|gone| gone.opening.shown().seen > 0.);
        (
            flyout.open || flyout.opening.shown().seen > 0.,
            moving,
            flyout.beside,
            flyout.gone,
        )
    });
    if moving {
        window.request_animation_frame();
    }
    if !interactive || beside.is_none() {
        flyout.read(cx).submenu.set(Bounds::default());
    }
    if !interactive {
        flyout.read(cx).out.set(Bounds::default());
    }
    if !there {
        return None;
    }
    let (shown, active, at_once, focus, trigger, submenu) = {
        let flyout = flyout.read(cx);
        (
            flyout.opening.shown(),
            flyout.active,
            !flyout.by_keys,
            flyout.focus.clone(),
            flyout.trigger.clone(),
            flyout.submenu.clone(),
        )
    };
    let mut lines = Vec::new();
    let mut inner = None;
    let mut going = None;
    let content = match body {
        Body::Panel(size, content) => panel(size, shown, from, content, cx).into_any_element(),
        Body::Fits(most, content) => raised(shown, from, content, cx)
            .w(most.width)
            .max_h(most.height)
            .into_any_element(),
        Body::Menu(mut menu) => {
            lines = menu.lines();
            let rows = flyout.read(cx).rows.clone();
            let place = |line: usize| rows.borrow().get(line).copied().unwrap_or_default();
            if let Some(gone) = gone.filter(|gone| beside.is_none_or(|b| b.line != gone.line)) {
                going = menu.take_inside(gone.line).map(|menu| {
                    let menu = menu.shown(gone.opening.shown()).from(From::Beside);
                    (menu, place(gone.line))
                });
            }
            let (release, beside_release) = {
                let flyout = flyout.read(cx);
                (flyout.release.clone(), flyout.beside_release.clone())
            };
            if let Some(beside) = beside {
                inner = menu.take_inside(beside.line).map(|menu| {
                    let (enter, leave) = (flyout.clone(), flyout.clone());
                    let inside = lines[beside.line].inside.clone();
                    let menu = menu
                        .shown(beside.opening.shown())
                        .from(From::Beside)
                        .guided(beside.active, !beside.by_keys, move |at, window, cx| {
                            let pointer = window.mouse_position();
                            enter.update(cx, |flyout, cx| {
                                went(&flyout.beside_release, pointer);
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
                        .picked(beside_release, move |at, window, cx| {
                            if leave.read(cx).beside.is_some_and(|b| b.line == beside.line) {
                                pick(&leave, &inside, at, window, cx)
                            }
                        });
                    (menu, place(beside.line))
                });
            }
            let (come, take) = (flyout.clone(), flyout.clone());
            let (held, picked) = (lines.clone(), lines.clone());
            menu.shown(shown)
                .from(from)
                .tells(rows)
                .guided(active, at_once, move |at, window, cx| {
                    come_to(&come, at, !held[at].inside.is_empty(), window, cx)
                })
                .picked(release, move |at, window, cx| {
                    pick(&take, &picked, at, window, cx)
                })
                .into_any_element()
        }
    };
    let is_menu = !lines.is_empty();
    let (hear, out) = (flyout.clone(), flyout.clone());
    let seen = submenu.clone();
    let opener = flyout.read(cx).opener.clone();
    let out_at = flyout.read(cx).out.clone();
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
                let mine = out.read(cx);
                if !interactive
                    || !mine.open
                    || on(&trigger)
                    || on(&seen)
                    || mine.holds(event.position)
                {
                    return;
                }
                // A press outside only closes the menu, unless it is meant
                // for another one. On what opened it, it only closes.
                let again = opener
                    .as_ref()
                    .and_then(Weak::upgrade)
                    .is_some_and(|from| from.get().contains(&event.position));
                if again || !on_button(event.position) {
                    cx.stop_propagation();
                }
                close(&out, window, cx);
            })
            .child(content)
            .when(interactive, |el| el.child(record(out_at)))
            .when_some(going, |el, (menu, row)| {
                let placed = at_line(row).child(menu);
                el.child(deferred(pointer_when(false, placed)).with_priority(POPUP_PRIORITY))
            })
            .when_some(inner, |el, (menu, row)| {
                let placed = at_line(row)
                    .occlude()
                    .on_position(move |at| {
                        if interactive {
                            submenu.set(at.bounds);
                        }
                    })
                    .child(menu);
                el.child(
                    deferred(pointer_when(interactive, placed)).with_priority(POPUP_PRIORITY + 1),
                )
            })
            .into_any_element(),
    )
}

/// Where a submenu stands: its first line beside the line it belongs to.
fn at_line(row: Bounds<Pixels>) -> Positioner {
    let beside = Bounds::new(row.origin - point(px(0.), size::menu_pad()), row.size);
    Positioner::side(beside)
        .placement(Placement::Right)
        .align(Align::Start)
        .offset(size::menu_pad() - space::s4())
        .margin(space::s8())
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
    asked: usize,
    beside: Option<Align>,
    flyout: Option<Entity<Flyout>>,
    gap: Pixels,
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
            asked: 0,
            beside: None,
            flyout: None,
            gap: space::s4(),
        }
    }
    /// Its owner keeps what it remembers, to know when it is out and to close
    /// it.
    pub fn kept(mut self, flyout: &Entity<Flyout>) -> Self {
        self.flyout = Some(flyout.clone());
        self
    }
    /// How far from the button it stands, where that lies on something.
    pub fn gap(mut self, gap: Pixels) -> Self {
        self.gap = gap;
        self
    }
    /// Stands to the right of the button, their tops in one line, or their
    /// feet when the button is at the foot of the window.
    pub fn beside(mut self, foot: bool) -> Self {
        self.beside = Some(if foot { Align::End } else { Align::Start });
        self
    }
    /// How often it was asked for from elsewhere, like a key: it opens each
    /// time this has grown.
    pub fn asked(mut self, asked: usize) -> Self {
        self.asked = asked;
        self
    }
    /// Which of its corners lies at the button.
    pub fn anchor(mut self, anchor: Anchor) -> Self {
        self.anchor = anchor;
        self
    }
}

impl RenderOnce for Opens {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let flyout = self.flyout.unwrap_or_else(|| {
            window.use_keyed_state((self.id.clone(), "flyout"), cx, |_, cx| Flyout::new(cx))
        });
        let heard = window.use_keyed_state((self.id.clone(), "asked"), cx, |_, _| self.asked);
        if *heard.read(cx) != self.asked {
            heard.update(cx, |heard, _| *heard = self.asked);
            flyout.update(cx, |flyout, cx| {
                if !flyout.open {
                    flyout.turn(true, window, cx);
                    flyout.active = Some(0);
                    flyout.by_keys = true;
                }
            });
        }
        let open = flyout.read(cx).open;
        let (press, key) = (flyout.clone(), flyout.clone());
        let toggle = |flyout: &Entity<Flyout>, window: &mut Window, cx: &mut App| {
            flyout.update(cx, |flyout, cx| {
                flyout.turn(!flyout.open, window, cx);
                cx.notify();
            })
        };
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
        let (place, anchor, side) = {
            let flyout = flyout.read(cx);
            (
                flyout.trigger.clone(),
                flyout.anchor.clone(),
                flyout.side.clone(),
            )
        };
        let at = anchor.get();
        let (wanted, align) = match self.beside {
            Some(align) => (Placement::Right, align),
            None => beneath(self.anchor),
        };
        let from = match side.get().unwrap_or(wanted) {
            Placement::Bottom => From::Above,
            Placement::Top => From::Below,
            Placement::Left | Placement::Right => From::Beside,
        };
        let interactive = open && takes_pointer(window);
        let content = surface(&flyout, self.body, from, interactive, window, cx);
        if content.is_some() && at.is_none() {
            window.request_animation_frame();
        }
        let leaves = self.beside.is_none() && popups_beyond_window(cx);
        let there = content.is_some();
        div()
            .id(self.id)
            .relative()
            .child(trigger)
            .child(
                canvas(
                    move |bounds, window, _| {
                        // What is out follows a button that moves.
                        if anchor.replace(Some(bounds)) != Some(bounds) && there {
                            window.request_animation_frame();
                        }
                        record_input(&place, bounds, window);
                    },
                    |_, _, _, _| (),
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .children(content.zip(at).map(|(content, at)| {
                let placed = Positioner::side(at)
                    .placement(wanted)
                    .align(align)
                    .offset(self.gap)
                    .margin(space::s8())
                    .on_position(move |position| side.set(position.placement))
                    .occlude()
                    .child(content);
                let out = deferred(pointer_when(interactive, placed)).with_priority(POPUP_PRIORITY);
                // A menu under its button may reach past the window.
                if leaves {
                    out.beyond_window()
                } else {
                    out
                }
            }))
    }
}

/// The side of its button a menu wants, and how it lines up with it, for the
/// corner it was said to hang from.
fn beneath(anchor: Anchor) -> (Placement, Align) {
    match anchor {
        Anchor::TopLeft | Anchor::LeftCenter => (Placement::Bottom, Align::Start),
        Anchor::TopCenter => (Placement::Bottom, Align::Center),
        Anchor::TopRight | Anchor::RightCenter => (Placement::Bottom, Align::End),
        Anchor::BottomLeft => (Placement::Top, Align::Start),
        Anchor::BottomCenter => (Placement::Top, Align::Center),
        Anchor::BottomRight => (Placement::Top, Align::End),
    }
}

/// A menu that opens where the pointer was pressed: under it and to the right,
/// or the other way where the window ends.
pub fn menu_at(
    flyout: &Entity<Flyout>,
    mut menu: Menu,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let from = flyout.read(cx).from;
    let view = window.viewport_size();
    let (wide, high) = menu.size(window);
    let margin = space::s8();
    let over = |from: Pixels, need: Pixels, room: Pixels| {
        from + need + margin > room && from - need - margin >= px(0.)
    };
    let (up, left) = (
        over(from.y, high, view.height),
        over(from.x, wide, view.width),
    );
    let anchor = match (up, left) {
        (false, false) => Anchor::TopLeft,
        (false, true) => Anchor::TopRight,
        (true, false) => Anchor::BottomLeft,
        (true, true) => Anchor::BottomRight,
    };
    let comes = if up { From::Below } else { From::Above };
    let interactive = flyout.read(cx).open && takes_pointer(window);
    let content = surface(flyout, Body::Menu(menu), comes, interactive, window, cx)?;
    let placed = Positioner::corner(anchor, from)
        .margin(margin)
        .occlude()
        .child(content);
    Some(
        deferred(pointer_when(interactive, placed))
            .with_priority(POPUP_PRIORITY)
            .into_any_element(),
    )
}

/// The size of a panel with `rows` controls in it.
pub fn panel_size(width: Pixels, rows: usize) -> Size<Pixels> {
    area(width, space::s8() * 2. + size::control_l() * rows as f32)
}

#[cfg(test)]
mod tests;
