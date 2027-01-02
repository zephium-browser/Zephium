//! How a menu answers the hand: a press and release in place leaves it open,
//! a press held and taken to a line picks that line, and the release that
//! opened it never picks what came up under it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    div, point, px, size as area, Anchor, Bounds, Context, Entity, IntoElement, KeyDownEvent,
    KeyUpEvent, Keystroke, Modifiers, MouseButton, Pixels, Point, Render, TestAppContext,
    VisualTestContext, Window,
};
use gpui_component::input::InputState;

use super::{flyouts, menu_at, Body, Flyout, Opens};
use crate::maker::Maker;
use crate::parts::field::piece::Choice;
use crate::parts::minds::{Deep, Group, Mind, Minds, Presses};
use crate::parts::{Button, ButtonSize, KeyHint, Menu, MenuItem, TabRow, Typed as _};
use crate::sign::Sign;
use crate::tokens::{motion, size, space, text};

const WIDE: f32 = 200.;
const INSIDE: f32 = 160.;
const LOW: f32 = 120.;
const HIGH: f32 = 400.;
const LEFT: MouseButton = MouseButton::Left;
const RIGHT: MouseButton = MouseButton::Right;

#[derive(Clone, Default)]
struct Told {
    picked: Rc<RefCell<Vec<String>>>,
    open: Rc<Cell<bool>>,
    behind: Rc<Cell<usize>>,
    clicks: Rc<Cell<usize>>,
    hovered: Rc<Cell<bool>>,
    scrolled: Rc<Cell<usize>>,
    extra: Option<fn() -> MenuItem>,
}

impl Told {
    fn target(&self) -> impl IntoElement + use<> {
        let clicks = self.clicks.clone();
        let (press, hover, scroll) = (
            self.behind.clone(),
            self.hovered.clone(),
            self.scrolled.clone(),
        );
        div()
            .id("target")
            .absolute()
            .inset_0()
            .size_full()
            .on_mouse_down(LEFT, move |_, _, _| press.set(press.get() + 1))
            .on_click(move |_, _, _| clicks.set(clicks.get() + 1))
            .on_hover(move |over, _, _| hover.set(*over))
            .on_scroll(move |_, _, _| scroll.set(scroll.get() + 1))
    }

    fn item(&self, name: impl Into<String>) -> MenuItem {
        let name: String = name.into();
        let (picked, told) = (self.picked.clone(), name.clone());
        MenuItem::new(gpui::SharedString::from(name.clone()), name)
            .on_press(move |_, _| picked.borrow_mut().push(told.clone()))
    }

    fn menu(&self, lines: usize, inside: bool) -> Menu {
        let mut items: Vec<_> = (0..lines).map(|i| self.item(format!("line {i}"))).collect();
        if let Some(extra) = self.extra {
            items.push(extra());
        }
        if inside {
            let inner = Menu::new("inner", px(INSIDE))
                .group(vec![self.item("inner 0"), self.item("inner 1")]);
            items.push(MenuItem::new("more", "More").opens(inner));
        }
        Menu::new("menu", px(WIDE)).group(items)
    }

    fn picked(&self) -> Vec<String> {
        self.picked.borrow().clone()
    }
}

/// A button that opens a menu, somewhere in a window.
struct Opener {
    told: Told,
    anchor: Anchor,
    at: Point<Pixels>,
    lines: usize,
    inside: bool,
    panel: Option<Told>,
    /// As high as it needs and beside its button, as the bell is.
    beside: bool,
}

impl Render for Opener {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let open = self.told.open.clone();
        let body = match &self.panel {
            Some(panel) if self.beside => {
                let inside = div().relative().h(px(LOW)).child(panel.target());
                Body::Fits(area(px(WIDE), px(HIGH)), inside.into_any_element())
            }
            Some(panel) => Body::Panel(area(px(WIDE), px(LOW)), panel.target().into_any_element()),
            None => Body::Menu(self.told.menu(self.lines, self.inside)),
        };
        div()
            .size_full()
            .relative()
            .child(self.told.target())
            .child(
                div().absolute().left(self.at.x).top(self.at.y).child(
                    Opens::new(
                        "opens",
                        move |now, key| {
                            open.set(now);
                            Button::new("opener", "Open")
                                .on(now)
                                .on_press(move |window, cx| key(window, cx))
                        },
                        body,
                    )
                    .anchor(self.anchor)
                    .when(self.beside, |el| el.beside(true)),
                ),
            )
    }
}

/// A surface whose menu comes where it is pressed with the other button.
struct Surface {
    told: Told,
    flyout: Entity<Flyout>,
}

impl Render for Surface {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let flyout = self.flyout.clone();
        self.told.open.set(flyout.read(cx).is_open());
        let menu = menu_at(&self.flyout, self.told.menu(3, false), window, cx);
        div()
            .id("surface")
            .size_full()
            .relative()
            .child(self.told.target())
            .on_mouse_down(RIGHT, move |e, window, cx| {
                flyout.update(cx, |flyout, cx| {
                    flyout.open_at(e.position, window, cx);
                    cx.notify();
                });
            })
            .children(menu)
    }
}

/// A place in the test window, and a length in it.
fn spot(x: f32, y: f32) -> Point<Pixels> {
    point(px(x), px(y))
}

fn long(length: f32) -> Pixels {
    px(length)
}

/// Lets what moves come to rest, and draws it.
fn settle(cx: &mut VisualTestContext) {
    for _ in 0..4 {
        cx.executor().advance_clock(motion::open() * 2);
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
}

struct Set {
    anchor: Anchor,
    at: (f32, f32),
    lines: usize,
    inside: bool,
    panel: Option<Told>,
    beside: bool,
}

impl Default for Set {
    fn default() -> Self {
        Self {
            anchor: Anchor::TopLeft,
            at: (40., 40.),
            lines: 3,
            inside: false,
            panel: None,
            beside: false,
        }
    }
}

fn opener<'a>(cx: &'a mut TestAppContext, told: &Told, set: Set) -> &'a mut VisualTestContext {
    let told = told.clone();
    let (_, cx) = cx.add_window_view(move |_, _| Opener {
        told,
        anchor: set.anchor,
        at: point(px(set.at.0), px(set.at.1)),
        lines: set.lines,
        inside: set.inside,
        panel: set.panel,
        beside: set.beside,
    });
    settle(cx);
    cx
}

/// The middle of the opener's button.
fn on(at: (f32, f32)) -> Point<Pixels> {
    point(px(at.0 + 20.), px(at.1 + 10.))
}

fn press(cx: &mut VisualTestContext, at: Point<Pixels>, button: MouseButton) {
    cx.simulate_mouse_move(at, None, Modifiers::default());
    cx.simulate_mouse_down(at, button, Modifiers::default());
    settle(cx);
}

fn drag(cx: &mut VisualTestContext, to: Point<Pixels>, button: MouseButton) {
    cx.simulate_mouse_move(to, Some(button), Modifiers::default());
    settle(cx);
}

fn release(cx: &mut VisualTestContext, at: Point<Pixels>, button: MouseButton) {
    cx.simulate_mouse_up(at, button, Modifiers::default());
    settle(cx);
}

fn click(cx: &mut VisualTestContext, at: Point<Pixels>) {
    press(cx, at, LEFT);
    release(cx, at, LEFT);
}

/// Where the menu as wide as `wide` is.
fn panel(wide: f32) -> Bounds<Pixels> {
    let mut all = flyouts().into_iter();
    all.find(|b| b.size.width == px(wide))
        .expect("the menu is out")
}

fn line(panel: Bounds<Pixels>, i: usize) -> Point<Pixels> {
    let row = size::menu_row();
    point(
        panel.center().x,
        panel.top() + size::menu_pad() + row * i as f32 + row / 2.,
    )
}

/// A click on the opener, wherever it is, with the menu in the window and in a
/// surface of its own as on the screen.
#[gpui::test]
fn a_click_on_the_opener_leaves_the_menu_open(cx: &mut TestAppContext) {
    let high = 1080.;
    for (anchor, at) in [
        (Anchor::TopLeft, (40., 40.)),
        (Anchor::TopRight, (600., 40.)),
        // The bar at the foot.
        (Anchor::BottomLeft, (40., high - 46.)),
        (Anchor::BottomRight, (600., high - 46.)),
        // No room below: it goes above, not over its button.
        (Anchor::TopLeft, (40., high - 46.)),
        (Anchor::TopRight, (600., high - 46.)),
    ] {
        for own_surface in [false, true] {
            let told = Told::default();
            let set = Set {
                anchor,
                at,
                ..Set::default()
            };
            let cx = opener(cx, &told, set);
            if own_surface {
                cx.update(|window, _| {
                    let room = area(window.viewport_size().width, px(high));
                    window.simulate_popup_room(Some(Bounds::new(spot(0., 0.), room)));
                });
                settle(cx);
            }
            press(cx, on(at), LEFT);
            assert!(told.open.get(), "{anchor:?} {at:?} opens on the press");
            assert!(
                !panel(WIDE).contains(&on(at)),
                "{anchor:?} {at:?} leaves its button free"
            );
            release(cx, on(at), LEFT);
            assert!(told.open.get(), "{anchor:?} {at:?} stays open");
            assert_eq!(told.picked(), Vec::<String>::new(), "{anchor:?} {at:?}");
            cx.update(|window, _| window.remove_window());
            cx.run_until_parked();
        }
    }
}

#[gpui::test]
fn a_press_held_and_taken_to_a_line_picks_it(cx: &mut TestAppContext) {
    let told = Told::default();
    let cx = opener(cx, &told, Set::default());
    press(cx, on((40., 40.)), LEFT);
    let to = line(panel(WIDE), 1);
    drag(cx, to, LEFT);
    release(cx, to, LEFT);
    assert_eq!(told.picked(), ["line 1"]);
    assert!(!told.open.get());
}

#[gpui::test]
fn a_press_on_the_opener_again_closes_it(cx: &mut TestAppContext) {
    let told = Told::default();
    let at = (40., 900.);
    let set = Set {
        anchor: Anchor::BottomLeft,
        at,
        ..Set::default()
    };
    let cx = opener(cx, &told, set);
    click(cx, on(at));
    assert!(told.open.get());
    click(cx, on(at));
    assert!(!told.open.get());
    assert_eq!(told.picked(), Vec::<String>::new());
}

/// Nine lines in a window of 400: there is no room beside a button in its
/// middle, so the menu lies over it.
fn over_its_button<'a>(cx: &'a mut TestAppContext, told: &Told) -> &'a mut VisualTestContext {
    let set = Set {
        at: (40., 180.),
        lines: 9,
        ..Set::default()
    };
    let cx = opener(cx, told, set);
    cx.simulate_resize(area(long(800.), long(400.)));
    settle(cx);
    press(cx, on((40., 180.)), LEFT);
    assert!(panel(WIDE).contains(&on((40., 180.))));
    cx
}

/// The line under the pointer is not what the person asked for.
#[gpui::test]
fn a_line_that_comes_up_under_the_pointer_is_not_taken(cx: &mut TestAppContext) {
    let told = Told::default();
    let cx = over_its_button(cx, &told);
    // A finger is never quite still.
    let jitter = on((40., 180.)) + spot(2., 2.);
    drag(cx, jitter, LEFT);
    release(cx, jitter, LEFT);
    assert!(told.open.get());
    assert_eq!(told.picked(), Vec::<String>::new());

    // A press of its own takes it.
    let to = line(panel(WIDE), 2);
    click(cx, to);
    assert_eq!(told.picked(), ["line 2"]);
    assert!(!told.open.get());
}

#[gpui::test]
fn a_covered_button_s_press_picks_what_the_pointer_goes_to(cx: &mut TestAppContext) {
    let told = Told::default();
    let cx = over_its_button(cx, &told);
    let to = line(panel(WIDE), 7);
    drag(cx, to, LEFT);
    release(cx, to, LEFT);
    assert_eq!(told.picked(), ["line 7"]);
}

fn with_submenu<'a>(cx: &'a mut TestAppContext, told: &Told) -> &'a mut VisualTestContext {
    let set = Set {
        lines: 2,
        inside: true,
        ..Set::default()
    };
    let cx = opener(cx, told, set);
    press(cx, on((40., 40.)), LEFT);
    cx
}

#[gpui::test]
fn a_submenu_stays_out_and_takes_a_click(cx: &mut TestAppContext) {
    let told = Told::default();
    let cx = with_submenu(cx, &told);
    let parent = line(panel(WIDE), 2);
    drag(cx, parent, LEFT);
    // Letting go on the line that holds it leaves all of it out.
    release(cx, parent, LEFT);
    assert!(told.open.get());
    assert_eq!(told.picked(), Vec::<String>::new());

    let to = line(panel(INSIDE), 1);
    drag(cx, to, LEFT);
    click(cx, to);
    assert_eq!(told.picked(), ["inner 1"]);
    assert!(!told.open.get());
}

#[gpui::test]
fn a_press_taken_into_a_submenu_picks_there(cx: &mut TestAppContext) {
    let told = Told::default();
    let cx = with_submenu(cx, &told);
    let parent = line(panel(WIDE), 2);
    drag(cx, parent, LEFT);
    let to = line(panel(INSIDE), 0);
    drag(cx, to, LEFT);
    release(cx, to, LEFT);
    assert_eq!(told.picked(), ["inner 0"]);
}

fn surface<'a>(cx: &'a mut TestAppContext, told: &Told) -> &'a mut VisualTestContext {
    let told = told.clone();
    let (_, cx) = cx.add_window_view(move |_, cx| {
        let flyout = cx.new(|cx| Flyout::new(cx));
        cx.observe(&flyout, |_, _, cx| cx.notify()).detach();
        Surface { told, flyout }
    });
    settle(cx);
    cx
}

/// Draw one frame of the exit without advancing the clock to rest. A test
/// that accidentally waited for removal would also let the press through.
fn leaving(cx: &mut VisualTestContext, row: Point<Pixels>) {
    cx.executor().advance_clock(motion::menu_close() / 8);
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
        let at = row.scale(window.scale_factor());
        assert!(window
            .painted_quads()
            .iter()
            .any(|q| q.bounds.contains(&at) && q.content_mask.bounds.contains(&at)));
    });
}

#[gpui::test]
fn a_second_press_meets_only_what_is_under_the_departing_row(cx: &mut TestAppContext) {
    let told = Told::default();
    let cx = surface(cx, &told);
    let at = spot(100., 100.);
    press(cx, at, RIGHT);
    release(cx, at, RIGHT);
    let row = line(panel(WIDE), 1);
    cx.simulate_click(row, Modifiers::default());
    assert_eq!(told.picked(), ["line 1"]);
    assert_eq!(told.behind.get(), 0);
    leaving(cx, row);
    assert!(!told.open.get());
    cx.simulate_click(row, Modifiers::default());
    assert_eq!(told.behind.get(), 1);
    assert_eq!(told.clicks.get(), 1);
    assert_eq!(told.picked(), ["line 1"]);
    assert!(flyouts().is_empty());
}

#[gpui::test]
fn a_departing_submenu_cannot_take_its_row_again(cx: &mut TestAppContext) {
    let told = Told::default();
    let cx = with_submenu(cx, &told);
    let parent = line(panel(WIDE), 2);
    drag(cx, parent, LEFT);
    release(cx, parent, LEFT);
    let row = line(panel(INSIDE), 1);
    cx.simulate_click(row, Modifiers::default());
    assert_eq!(told.picked(), ["inner 1"]);
    assert_eq!(told.behind.get(), 0);
    leaving(cx, row);
    assert!(!told.open.get());
    cx.simulate_click(row, Modifiers::default());
    assert_eq!(told.behind.get(), 1);
    assert_eq!(told.clicks.get(), 1);
    assert_eq!(told.picked(), ["inner 1"]);
    assert!(flyouts().is_empty());
}

#[gpui::test]
fn hover_passes_through_a_departing_submenu_while_its_parent_stays_open(cx: &mut TestAppContext) {
    let told = Told::default();
    let cx = with_submenu(cx, &told);
    let parent = panel(WIDE);
    drag(cx, line(parent, 2), LEFT);
    release(cx, line(parent, 2), LEFT);
    let row = line(panel(INSIDE), 1);
    cx.simulate_mouse_move(line(parent, 0), None, Modifiers::default());
    leaving(cx, row);
    assert_eq!(flyouts(), [parent]);
    cx.simulate_mouse_move(row, None, Modifiers::default());
    assert!(told.hovered.get());
    assert!(told.open.get());
}

#[gpui::test]
fn hover_and_scroll_pass_through_a_menu_dismissed_from_outside(cx: &mut TestAppContext) {
    let told = Told::default();
    let cx = opener(cx, &told, Set::default());
    click(cx, on((40., 40.)));
    let row = line(panel(WIDE), 1);
    let over = |cx: &mut VisualTestContext| {
        cx.simulate_mouse_move(row, None, Modifiers::default());
        cx.simulate_event(gpui::ScrollEvent {
            position: row,
            delta: gpui::ScrollDelta::Lines(point(0., -1.)),
            ..Default::default()
        });
    };
    over(cx);
    assert!(!told.hovered.get());
    assert_eq!(told.scrolled.get(), 0);
    cx.simulate_click(spot(600., 500.), Modifiers::default());
    assert_eq!(told.behind.get(), 0, "the dismissing press is consumed");
    leaving(cx, row);
    assert!(!told.open.get());
    over(cx);
    assert!(told.hovered.get());
    assert_eq!(told.scrolled.get(), 1);
    assert!(told.picked().is_empty());
}

#[gpui::test]
fn controls_in_a_departing_panel_lose_hover_and_cannot_share_a_press(cx: &mut TestAppContext) {
    departs(cx, false);
}

#[gpui::test]
fn a_departing_panel_beside_its_button_lets_presses_through_too(cx: &mut TestAppContext) {
    departs(cx, true);
}

fn departs(cx: &mut TestAppContext, beside: bool) {
    let (below, above) = (Told::default(), Told::default());
    let set = Set {
        panel: Some(above.clone()),
        beside,
        ..Set::default()
    };
    let cx = opener(cx, &below, set);
    let button = on((40., 40.));
    click(cx, button);
    let at = panel(WIDE).center();
    cx.simulate_mouse_move(at, None, Modifiers::default());
    assert!(above.hovered.get() && !below.hovered.get());
    cx.simulate_click(button, Modifiers::default());
    leaving(cx, at);
    assert!(!below.open.get());
    cx.simulate_mouse_move(at, None, Modifiers::default());
    assert!(below.hovered.get() && !above.hovered.get());
    cx.simulate_click(at, Modifiers::default());
    assert_eq!((below.behind.get(), above.behind.get()), (1, 0));
}

#[gpui::test]
fn a_menu_at_the_pointer_answers_either_button(cx: &mut TestAppContext) {
    let told = Told::default();
    let cx = surface(cx, &told);
    let at = spot(100., 100.);
    press(cx, at, RIGHT);
    release(cx, at, RIGHT);
    assert!(told.open.get(), "a click leaves it open");
    assert_eq!(told.picked(), Vec::<String>::new());
    click(cx, line(panel(WIDE), 0));
    assert_eq!(told.picked(), ["line 0"]);
    assert!(!told.open.get());

    // Held, taken to a line and let go.
    press(cx, at, RIGHT);
    let to = line(panel(WIDE), 2);
    drag(cx, to, RIGHT);
    release(cx, to, RIGHT);
    assert_eq!(told.picked(), ["line 0", "line 2"]);
}

/// At the window's foot and right it opens the other way, so the pointer is
/// never put on a line.
#[gpui::test]
fn a_menu_at_the_window_s_end_opens_away_from_it(cx: &mut TestAppContext) {
    let told = Told::default();
    let cx = surface(cx, &told);
    let view = cx.update(|window, _| window.viewport_size());
    let at = point(view.width - long(20.), view.height - long(20.));
    press(cx, at, RIGHT);
    let menu = panel(WIDE);
    assert!(menu.right() <= at.x && menu.bottom() <= at.y, "{menu:?}");
    release(cx, at, RIGHT);
    assert!(told.open.get());
    assert_eq!(told.picked(), Vec::<String>::new());
}

struct PageActions {
    flyout: Entity<Flyout>,
    name: &'static str,
    natural: Rc<Cell<Pixels>>,
}

impl Render for PageActions {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let keys = "Ctrl Shift Alt B";
        let item = MenuItem::new("bookmark", self.name)
            .sign(Sign::Bookmark)
            .keys(keys);
        let menu = Menu::new("actions", size::menu_wide())
            .group(vec![MenuItem::new("back", "Back"), item]);
        let menu = menu_at(&self.flyout, menu, window, cx);

        // Let layout give the untruncated name and real key caps all the
        // space they want, independently of the menu's measurement.
        let natural = self.natural.clone();
        let reference = div()
            .relative()
            .flex()
            .flex_none()
            .step(text::body())
            .whitespace_nowrap()
            .child(self.name)
            .child(KeyHint(keys.into()))
            .child(
                gpui::canvas(
                    move |bounds, _, _| natural.set(bounds.size.width),
                    |_, _, _, _| (),
                )
                .absolute()
                .size_full(),
            );
        div().size_full().flex().child(reference).children(menu)
    }
}

#[test]
fn a_page_action_fits_and_opens_to_the_left_at_each_scale() {
    let mut app = TestAppContext::build_with_text_system(
        gpui::TestDispatcher::new(0),
        None,
        gpui_platform::current_text_system(),
    );
    app.update(|cx| crate::typeface::load(cx).unwrap());
    let natural = Rc::new(Cell::new(px(0.)));
    let (view, cx) = app.add_window_view(|window, cx| {
        let at = window.viewport_size().width - size::menu_wide() - space::s16();
        let flyout = cx.new(|cx| Flyout::new(cx));
        flyout.update(cx, |f, cx| f.open_at(point(at, long(100.)), window, cx));
        PageActions {
            flyout,
            name: "Bookmark this page",
            natural: natural.clone(),
        }
    });
    let original = crate::tokens::recipe();
    for scale in [1., 1.25, 1.5] {
        cx.simulate_scale_factor_change(scale);
        let mut previous = px(0.);
        for text in [crate::recipe::Type::Regular, crate::recipe::Type::Large] {
            crate::tokens::set_recipe(crate::recipe::Recipe { text, ..original });
            settle(cx);
            let bounds = flyouts()[0];
            // Two panel insets, two row insets and three gaps between
            // the icon, name, minimum spacer and keys.
            let (needed, width) = cx.update(|w, _| {
                assert_eq!(w.scale_factor(), scale);
                let needed = natural.get()
                    + w.pixel_snap(size::menu_pad()) * 2.
                    + w.pixel_snap(space::s8()) * 5.
                    + w.pixel_snap(size::icon_m())
                    + w.pixel_snap(space::s16());
                (w.pixel_snap(needed), w.viewport_size().width)
            });
            assert!(needed > size::menu_wide() && needed < size::menu_max());
            assert_eq!(bounds.size.width, needed, "{scale} {text:?}");
            // The positioner rounds its final offset to a logical pixel.
            let pointer = width - size::menu_wide() - space::s16();
            assert!((bounds.right() - pointer).abs() < px(1.));
            assert!(bounds.size.width > previous);
            previous = bounds.size.width;
        }
    }
    crate::tokens::set_recipe(original);

    // Change the rows in place, keeping the same flyout and item ids.
    view.update(cx, |view, cx| {
        view.name = "OK";
        cx.notify();
    });
    settle(cx);
    assert_eq!(flyouts()[0].size.width, size::menu_wide());
    view.update(cx, |view, cx| {
        view.name = "Dodaj tę stronę do zakładek i zachowaj ją do przeczytania później";
        cx.notify();
    });
    settle(cx);
    assert_eq!(flyouts()[0].size.width, size::menu_max());
    let room = area(long(180.), long(400.));
    cx.simulate_resize(room);
    settle(cx);
    let narrow = flyouts()[0];
    assert_eq!(narrow.size.width, room.width - space::s8() * 2.);
    assert!(narrow.left() >= px(0.) && narrow.right() <= room.width);
}

#[gpui::test]
fn a_button_menu_makes_room_for_the_value_and_submenu_arrow(cx: &mut TestAppContext) {
    let told = Told {
        extra: Some(|| {
            MenuItem::new("folder", "Move to folder")
                .end("Project documents")
                .submenu()
        }),
        ..Told::default()
    };
    let at = (600., 40.);
    let cx = opener(
        cx,
        &told,
        Set {
            at,
            anchor: Anchor::TopRight,
            ..Set::default()
        },
    );
    click(cx, on(at));
    let menu = flyouts()[0];
    assert!(menu.size.width > px(WIDE));
    assert!(menu.left() < px(at.0) && menu.right() >= px(at.0));
}

fn key(cx: &mut VisualTestContext, name: &'static str, held: bool) {
    cx.simulate_event(KeyDownEvent {
        keystroke: Keystroke::parse(name).expect("a key"),
        is_held: held,
        prefer_character_input: false,
    });
    settle(cx);
}

fn lift(cx: &mut VisualTestContext, name: &'static str) {
    cx.simulate_event(KeyUpEvent {
        keystroke: Keystroke::parse(name).expect("a key"),
    });
    settle(cx);
}

#[gpui::test]
fn a_key_held_on_the_opener_does_not_pick(cx: &mut TestAppContext) {
    for name in ["enter", "space"] {
        let told = Told::default();
        let cx = opener(cx, &told, Set::default());
        cx.update(|window, cx| window.focus_next(cx));
        settle(cx);
        key(cx, name, false);
        assert!(told.open.get(), "{name} opens it");
        for _ in 0..3 {
            key(cx, name, true);
        }
        lift(cx, name);
        assert!(told.open.get(), "{name} held down leaves it open");
        assert_eq!(told.picked(), Vec::<String>::new());

        // Pressed again it takes the marked line, and held on it does not
        // open the menu anew.
        key(cx, name, false);
        for _ in 0..3 {
            key(cx, name, true);
        }
        lift(cx, name);
        assert_eq!(told.picked(), ["line 0"]);
        assert!(!told.open.get());
        cx.update(|window, _| window.remove_window());
        cx.run_until_parked();
    }
}

struct Counts(Rc<Cell<usize>>);

impl Render for Counts {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let count = self.0.clone();
        div()
            .size_full()
            .child(Button::new("counts", "Count").on_press(move |_, _| count.set(count.get() + 1)))
    }
}

/// A key or a click presses a button once.
#[gpui::test]
fn a_button_hears_one_press_of_a_key(cx: &mut TestAppContext) {
    let count = Rc::new(Cell::new(0));
    let told = count.clone();
    let (_, cx) = cx.add_window_view(move |_, _| Counts(told));
    settle(cx);
    cx.update(|window, cx| window.focus_next(cx));
    settle(cx);
    for (presses, name) in [(1, "enter"), (2, "space")] {
        key(cx, name, false);
        key(cx, name, true);
        lift(cx, name);
        assert_eq!(count.get(), presses, "{name}");
    }
    click(cx, spot(20., 10.));
    assert_eq!(count.get(), 3);
}

struct Rows(Told);

impl Render for Rows {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let heard = |name: &'static str| {
            let picked = self.0.picked.clone();
            move |_: &mut Window, _: &mut gpui::App| picked.borrow_mut().push(name.into())
        };
        let around = self.0.picked.clone();
        let more = Button::icon("more", Sign::More, "More")
            .size(ButtonSize::Small)
            .on_press(heard("more"));
        div().size_full().child(
            div()
                .id("hold")
                .w(long(240.))
                .on_click(move |_, _, _| around.borrow_mut().push("around".into()))
                .child(TabRow::new("tab", "A tab").action(more)),
        )
    }
}

/// The button at a row's end, which opens its menu, is pressed by itself.
#[gpui::test]
fn a_rows_button_does_not_press_the_row(cx: &mut TestAppContext) {
    let told = Told::default();
    let seen = told.clone();
    let (_, cx) = cx.add_window_view(move |_, _| Rows(seen));
    settle(cx);
    click(cx, spot(224., 14.));
    assert_eq!(told.picked(), ["more"]);
    click(cx, spot(60., 14.));
    assert_eq!(told.picked(), ["more", "around"]);
}

/// The field's choice of who answers: its button, and the list where the field
/// draws it, here laid over the button as the worst it can be.
struct Choosing {
    told: Told,
    open: bool,
    find: Entity<InputState>,
    over: Rc<Cell<usize>>,
}

impl Render for Choosing {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shell = cx.entity();
        let button = Choice::new("model", "Model", "Automatic")
            .open(self.open)
            .on_open(move |_, cx| {
                shell.update(cx, |this, cx| {
                    this.open = !this.open;
                    cx.notify();
                })
            });
        let told = |what: &'static str| {
            let picked = self.told.picked.clone();
            Rc::new(move |i: usize, _: &mut Window, _: &mut gpui::App| {
                picked.borrow_mut().push(format!("{what} {i}"))
            })
        };
        let over = self.over.clone();
        let list = self.open.then(|| Minds {
            deep: Some(Deep {
                name: "".into(),
                about: "".into(),
                at: 0,
                stops: 3,
            }),
            find: Some(self.find.clone()),
            finding: false,
            groups: vec![Group {
                name: "Zephium".into(),
                minds: (0..3)
                    .map(|i| Mind {
                        maker: Maker::Zephium,
                        name: format!("Model {i}").into(),
                        about: None,
                        plan: None,
                        kept: Some(true),
                        chosen: false,
                        leads: false,
                        more: false,
                    })
                    .collect(),
            }],
            at: 0,
            by_keys: false,
            scroll: Default::default(),
            without: None,
            presses: Presses {
                pick: told("pick"),
                keep: told("keep"),
                over: Rc::new(move |i, _, _| over.set(i)),
                deep: Rc::new(|_, _, _| {}),
                settings: Some(Rc::new(|_, _| {})),
            },
        });
        div()
            .size_full()
            .relative()
            .child(
                div()
                    .absolute()
                    .left(long(100.))
                    .top(long(150.))
                    .child(button),
            )
            .children(list.map(|list| {
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .w(long(420.))
                    .h(Minds::height(Some(3), 1, 3))
                    .child(list)
            }))
    }
}

/// Where the pointer must be for the list to say it is on model `i`.
fn model(cx: &mut VisualTestContext, over: &Rc<Cell<usize>>, i: usize) -> Point<Pixels> {
    for y in (10..400).step_by(4) {
        let at = point(long(200.), px(y as f32));
        cx.simulate_mouse_move(at, None, Modifiers::default());
        settle(cx);
        if over.get() == i {
            return at + spot(0., 8.);
        }
    }
    panic!("no model {i} under the pointer");
}

#[gpui::test]
fn the_model_list_answers_as_a_menu_does(cx: &mut TestAppContext) {
    cx.update(gpui_component::init);
    let told = Told::default();
    let over = Rc::new(Cell::new(usize::MAX));
    let (seen, under) = (told.clone(), over.clone());
    let (view, cx) = cx.add_window_view(move |window, cx| Choosing {
        told: seen,
        open: false,
        find: cx.new(|cx| InputState::new(window, cx)),
        over: under,
    });
    settle(cx);
    let button = spot(120., 160.);
    press(cx, button, LEFT);
    assert!(view.read_with(cx, |v, _| v.open), "it opens on the press");
    release(cx, button, LEFT);
    assert_eq!(told.picked(), Vec::<String>::new());

    let one = model(cx, &over, 1);
    click(cx, one);
    assert_eq!(told.picked(), ["pick 1"]);

    // Held from the button and taken to a model.
    view.update(cx, |v, cx| {
        v.open = false;
        cx.notify();
    });
    settle(cx);
    press(cx, button, LEFT);
    drag(cx, one, LEFT);
    release(cx, one, LEFT);
    assert_eq!(told.picked(), ["pick 1", "pick 1"]);

    // The star keeps a model and does not choose it.
    let mut kept = false;
    for x in (250..560).step_by(6) {
        told.picked.borrow_mut().clear();
        // It is smaller than the line and stands in its middle.
        click(cx, point(px(x as f32), one.y + long(14.)));
        let did = told.picked();
        assert!(did.len() <= 1, "at {x}: {did:?}");
        kept |= did == ["keep 1"];
    }
    assert!(kept, "the star was never met");
}

gpui::actions!(flyout_tests, [Elsewhere]);
gpui::actions!(input, [Within]);

/// A key that does something elsewhere takes the menu away. One that only
/// edits what is written in it, or does nothing, leaves it.
#[gpui::test]
fn a_key_that_leads_elsewhere_closes_it(cx: &mut TestAppContext) {
    let told = Told::default();
    let cx = opener(cx, &told, Set::default());
    cx.update(|_, cx| {
        cx.bind_keys([
            gpui::KeyBinding::new("alt-j", Elsewhere, None),
            gpui::KeyBinding::new("alt-k", Within, None),
        ]);
        cx.on_action(|_: &Elsewhere, _| ());
        cx.on_action(|_: &Within, _| ());
    });
    click(cx, on((40., 40.)));
    for stays in ["alt-k", "alt-l"] {
        key(cx, stays, false);
        assert!(told.open.get(), "{stays}");
    }
    key(cx, "alt-j", false);
    assert!(!told.open.get());
}
