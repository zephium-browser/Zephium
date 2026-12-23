//! One whole window, from these tokens and controls only. The pictures and the
//! live window are the same view.

mod canvas;
pub mod cards;
mod desks;
pub mod field;
pub mod pages;
pub mod pictures;
mod sidebar;

use std::collections::HashSet;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    actions, div, img, px, Anchor, AnyElement, App, AppContext as _, Bounds, Context, CursorStyle,
    Entity, FocusHandle, InteractiveElement, IntoElement, KeyBinding, MouseButton, MouseUpEvent,
    NoAction, ParentElement, Pixels, Point, Render, ScrollHandle, Size, Styled, Subscription,
    Window, WindowControlArea,
};
use gpui_component::input::{InputEvent, InputState};

use desks::{Card, Desk, Desks, Kind};
use field::{Hit, To};
use pictures::Pictures;

use zephium_ui::dress::wear;
use zephium_ui::material::{Lit, Reach, Relief};
use zephium_ui::movement::{arrival, Opening, Spring};
use zephium_ui::parts::field::{body, height, Hang, Under};
use zephium_ui::parts::ground::{self, Layout};
use zephium_ui::parts::{
    menu_at, panel_size, Body, Button, ButtonKind, ButtonSize, Flyout, Handler, KeyHint, Menu,
    MenuButton, MenuItem, Opens, RunState, Segment, Segmented, Slider, Switch, Turning, Typed as _,
};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{motion as time, radius, size, space, text, ActiveLook as _, Look, Mode};

pub const SIZE: Size<Pixels> = Size {
    width: px(1440.),
    height: px(900.),
};

/// Seconds into its work at which the pictures catch the agent.
const CAUGHT: f32 = 0.2;
/// How long the agent had worked when the window opened.
const WORKED: f32 = 42.;

actions!(
    look,
    [
        FocusNext,
        FocusPrevious,
        OpenField,
        Leave,
        RowDown,
        RowUp,
        TurnMode,
        TurnSidebar,
        NewWorkspace,
        Undo
    ]
);

/// The keys of the live window.
pub fn bind_keys(cx: &mut App) {
    const TYPING: Option<&str> = Some("Field > Input");
    let main = |mac, other| {
        if cfg!(target_os = "macos") {
            mac
        } else {
            other
        }
    };
    cx.bind_keys([
        KeyBinding::new("tab", FocusNext, None),
        KeyBinding::new("shift-tab", FocusPrevious, None),
        KeyBinding::new("tab", FocusNext, TYPING),
        KeyBinding::new("shift-tab", FocusPrevious, TYPING),
        KeyBinding::new(main("cmd-l", "ctrl-l"), OpenField, None),
        KeyBinding::new(main("cmd-d", "ctrl-d"), TurnMode, None),
        KeyBinding::new(main("cmd-b", "ctrl-b"), TurnSidebar, None),
        KeyBinding::new(main("cmd-n", "ctrl-n"), NewWorkspace, None),
        KeyBinding::new(main("cmd-z", "ctrl-z"), Undo, Some("Window && !Input")),
        // Menus and panels answer these keys themselves.
        KeyBinding::new("escape", Leave, None),
        KeyBinding::new("escape", NoAction {}, Some("Flyout")),
        KeyBinding::new("tab", NoAction {}, Some("Menu")),
        KeyBinding::new("shift-tab", NoAction {}, Some("Menu")),
        KeyBinding::new("escape", Leave, TYPING),
        KeyBinding::new("down", RowDown, TYPING),
        KeyBinding::new("up", RowUp, TYPING),
    ]);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scene {
    /// Choosing headphones, with an agent at work.
    Busy,
    /// Today, with nearly nothing on it.
    Quiet,
}

/// A card under the hand.
struct Hand {
    card: usize,
    /// Where the pointer took it, and where it lay.
    from: Point<Pixels>,
    lay: Point<Pixels>,
    carries: bool,
}

/// The agent's clock.
struct Work {
    before: f32,
    since: Option<Instant>,
    /// Something draws it as it goes on.
    beats: bool,
}

impl Work {
    fn seconds(&self, now: Instant) -> f32 {
        let here = self.since.map(|since| now.duration_since(since));
        self.before + here.unwrap_or_default().as_secs_f32()
    }
}

/// What was done last and can be undone.
enum Done {
    Removed { desk: usize, at: usize, card: Card },
}

pub struct Workspace {
    pictures: Pictures,
    desks: Desks,
    here: usize,
    chosen: Option<usize>,
    /// How far the sidebar's list is scrolled.
    places: ScrollHandle,
    /// Folders that are folded.
    folded: HashSet<&'static str>,
    watching: HashSet<usize>,
    opening: Opening,
    input: Entity<InputState>,
    /// How tall the open field is; it follows the number of rows.
    tall: Spring,
    row: usize,
    row_by_keys: bool,
    agent: bool,
    mode: usize,
    speaking: bool,
    sidebar: Opening,
    hand: Option<Hand>,
    over: Option<usize>,
    card_menu: Entity<Flyout>,
    menu_for: Option<usize>,
    work: Work,
    dots: bool,
    undo: Vec<Done>,
    focus: FocusHandle,
    /// Runs in a real window, which brings its own buttons and material.
    live: bool,
    _subscriptions: Vec<Subscription>,
}

/// A time as a clock shows it.
fn clock(seconds: f32) -> String {
    let whole = seconds as u32;
    format!("{}:{:02}", whole / 60, whole % 60)
}

/// Runs something on the window's view.
fn act(
    view: &Entity<Workspace>,
    act: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
) -> Handler {
    let view = view.clone();
    Rc::new(move |window, cx| {
        view.update(cx, |workspace, cx| {
            act(workspace, window, cx);
            cx.notify();
        })
    })
}

impl Workspace {
    pub fn new(pictures: Pictures, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx));
        let typing = cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
            InputEvent::Change => {
                this.row = 0;
                this.row_by_keys = false;
                this.measure(cx);
                cx.notify();
            }
            InputEvent::PressEnter { .. } => this.take_row(this.row, window, cx),
            InputEvent::Focus | InputEvent::Blur => {}
        });
        let focus = cx.focus_handle();
        let mut this = Self {
            pictures,
            desks: Desks::new(),
            here: Desks::HEADPHONES,
            chosen: None,
            places: ScrollHandle::new(),
            folded: HashSet::from(["Reviews"]),
            watching: HashSet::new(),
            opening: Opening::field(),
            input,
            tall: Spring::at(f32::from(field::open_height()), time::close()),
            row: 0,
            row_by_keys: false,
            agent: false,
            mode: 0,
            speaking: false,
            sidebar: Opening::sidebar().opened(),
            hand: None,
            over: None,
            card_menu: cx.new(|cx| Flyout::new(cx)),
            menu_for: None,
            work: Work {
                before: CAUGHT,
                since: None,
                beats: false,
            },
            dots: true,
            undo: Vec::new(),
            focus,
            live: false,
            _subscriptions: vec![typing],
        };
        this.measure(cx);
        this
    }

    /// As the pictures show it.
    pub fn pictured(
        scene: Scene,
        open: bool,
        pictures: Pictures,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self::new(pictures, window, cx);
        this.here = match scene {
            Scene::Busy => Desks::HEADPHONES,
            Scene::Quiet => Desks::TODAY,
        };
        this.input
            .update(cx, |input, cx| input.set_value(field::ASKED, window, cx));
        this.measure(cx);
        this.tall = Spring::at(this.tall.target(), time::close());
        if open {
            this.opening = this.opening.opened();
            this.input.update(cx, |input, cx| input.focus(window, cx));
        }
        this
    }

    /// In a real window, with the agent at work.
    pub fn live(pictures: Pictures, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = Self::new(pictures, window, cx);
        this.live = true;
        this.work.before = WORKED;
        this.go_on(window, cx);
        window.focus(&this.focus, cx);
        this
    }

    pub fn turn_field(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.opening.turn(open, cx.look().reduce_motion);
        if open {
            self.input.update(cx, |input, cx| {
                input.focus(window, cx);
                input.select_all(window, cx);
            });
            self.row = 0;
            self.measure(cx);
        } else {
            self.speaking = false;
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    fn found(&self, cx: &App) -> Vec<Hit> {
        field::found(
            &self.input.read(cx).value(),
            self.agent,
            &self.desks,
            self.here,
        )
    }

    /// Sends the field's foot to where its rows end.
    fn measure(&mut self, cx: &mut Context<Self>) {
        let tall = height(self.found(cx).len());
        let open = self.opening.part() > 0.;
        let reduce = cx.look().reduce_motion || !open;
        self.tall.aim(f32::from(tall), time::close(), reduce);
    }

    fn take_row(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(found) = self.found(cx).into_iter().nth(row) else {
            return;
        };
        self.turn_field(false, window, cx);
        match found.to {
            To::Search => self.go_to(Desks::HEADPHONES, cx),
            To::Desk(desk) => self.go_to(desk, cx),
            To::Card(desk, card) => {
                self.go_to(desk, cx);
                self.show(card, window, cx);
            }
        }
    }

    fn go_to(&mut self, desk: usize, cx: &mut Context<Self>) {
        self.here = desk;
        self.chosen = None;
        self.over = None;
        cx.notify();
    }

    fn new_workspace(&mut self, cx: &mut Context<Self>) {
        let at = self.desks.add();
        self.go_to(at, cx);
    }

    fn go_on(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.work.since = Some(cx.background_executor().now());
        self.beat(window, cx);
    }

    /// An agent at work is in sight, as a card and as a row.
    fn shows_work(&self) -> bool {
        let cards = &self.desks.all[self.here].cards;
        let agent = cards.iter().any(|card| matches!(card.kind, Kind::Agent));
        self.live && self.work.since.is_some() && agent
    }

    /// Moves the clock on each second, for as long as it is in sight. The
    /// light beside it goes round without anything being drawn again.
    fn beat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.work.beats || !self.shows_work() {
            return;
        }
        self.work.beats = true;
        cx.spawn_in(window, async move |this, cx| loop {
            let Ok(next) = this.update(cx, |this, cx| {
                if !this.shows_work() {
                    this.work.beats = false;
                    return None;
                }
                cx.notify();
                let seconds = this.work.seconds(cx.background_executor().now());
                Some(Duration::from_secs_f32(1. - seconds.fract()))
            }) else {
                return;
            };
            let Some(next) = next else { return };
            cx.background_executor().timer(next).await;
        })
        .detach();
    }

    fn turn_work(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.work.since.is_some() {
            self.work.before = self.work.seconds(cx.background_executor().now());
            self.work.since = None;
        } else {
            self.go_on(window, cx);
        }
        cx.notify();
    }

    fn run(&self, window: &Window, cx: &App) -> (RunState, String) {
        let seconds = self.work.seconds(cx.background_executor().now());
        if !self.live {
            return (RunState::Working(Turning::Caught(CAUGHT)), clock(WORKED));
        }
        // Nothing moves in a window nobody looks at.
        let moves = window.is_window_active() && !cx.look().reduce_motion;
        let state = if self.work.since.is_some() {
            RunState::Working(if moves {
                Turning::Going
            } else {
                Turning::Caught(0.)
            })
        } else {
            RunState::Stopped
        };
        (state, clock(seconds))
    }

    fn turn_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mode = if cx.look().is_dark() {
            Mode::Light
        } else {
            Mode::Dark
        };
        self.set_mode(mode, window, cx);
    }

    fn set_mode(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        let now = cx.look();
        wear(
            Look {
                reduce_motion: now.reduce_motion,
                ..Look::new(mode)
            },
            cx,
        );
        window.refresh();
    }

    /// How the window looks, to change by hand.
    fn look_panel(&self, cx: &Context<Self>) -> Body {
        let look = cx.look();
        let view = cx.entity();
        let row = |name: &'static str, control: AnyElement| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_between()
                .h(size::control_l())
                .child(name)
                .child(control)
        };
        let (mode, cover) = (view.clone(), view.clone());
        let (dots, calm) = (view.clone(), view.clone());
        let content = div()
            .flex()
            .flex_col()
            .px(space::s16())
            .py(space::s8())
            .step(text::body())
            .text_color(look.ink.primary)
            .child(row(
                "Light",
                Segmented::new(
                    "light",
                    "Light",
                    vec![Segment::new("Day"), Segment::new("Night")],
                    usize::from(look.is_dark()),
                )
                .on_change(move |chosen, window, cx| {
                    let to = if chosen == 0 { Mode::Light } else { Mode::Dark };
                    mode.update(cx, |this, cx| this.set_mode(to, window, cx));
                })
                .into_any_element(),
            ))
            .child(row(
                "See through the sidebar",
                Slider::new("cover", "See through the sidebar", 1. - look.sidebar_cover)
                    .width(px(120.))
                    .on_change(move |value, window, cx| {
                        cover.update(cx, |_, cx| {
                            let look = Look {
                                sidebar_cover: 1. - value,
                                ..cx.look()
                            };
                            wear(look, cx);
                        });
                        window.refresh();
                    })
                    .into_any_element(),
            ))
            .child(row(
                "Dots on the canvas",
                Switch::new("dots", "Dots on the canvas", self.dots)
                    .on_change(move |on, _, cx| {
                        dots.update(cx, |this, cx| {
                            this.dots = on;
                            cx.notify();
                        })
                    })
                    .into_any_element(),
            ))
            .child(row(
                "Less movement",
                Switch::new("calm", "Less movement", look.reduce_motion)
                    .on_change(move |on, window, cx| {
                        calm.update(cx, |_, cx| {
                            let look = Look {
                                reduce_motion: on,
                                ..cx.look()
                            };
                            wear(look, cx);
                        });
                        window.refresh();
                    })
                    .into_any_element(),
            ));
        Body::Panel(panel_size(px(336.), 4), content.into_any_element())
    }

    fn head(&self, well: Bounds<Pixels>, side: f32, cx: &Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let view = cx.entity();
        let share = Menu::new("share-menu", px(200.)).group(vec![
            MenuItem::new("copy", "Copy a link").sign(Sign::Share),
            MenuItem::new("paper", "Save as a page").sign(Sign::Pdf),
        ]);
        let away = 1. - side;
        div()
            .absolute()
            .left(well.left() + space::s12() + size::window_buttons() * away)
            .right(size::rim() + space::s12())
            .top(well.top())
            .h(size::field_bar())
            .flex()
            .items_center()
            .when(away > 0., |el| {
                el.child(
                    div().mr(-size::control_m() * side).opacity(away).child(
                        Button::icon("show-sidebar", Sign::Sidebar, "Show the sidebar")
                            .help_keys("⌘B")
                            .on_press(press(act(&view, |this, _, cx| this.turn_sidebar(cx)))),
                    ),
                )
            })
            .child(
                div()
                    .px(space::s8())
                    .step(text::title())
                    .text_color(look.ink.primary)
                    .child(self.desks.all[self.here].name.clone()),
            )
            .child(div().flex_1())
            .child(
                Opens::new(
                    "share-opens",
                    |open, key| {
                        Button::icon("share", Sign::Share, "Share")
                            .on(open)
                            .on_press(press(key))
                    },
                    Body::Menu(share),
                )
                .anchor(Anchor::TopRight),
            )
            .child(
                Opens::new(
                    "more-opens",
                    |open, key| {
                        Button::icon("more", Sign::More, "How it looks")
                            .on(open)
                            .on_press(press(key))
                    },
                    self.look_panel(cx),
                )
                .anchor(Anchor::TopRight),
            )
    }

    /// How near the canvas is, and the way back to its middle.
    fn foot(&self, cx: &Context<Self>) -> impl IntoElement {
        let view = cx.entity();
        let menu = Menu::new("zoom-menu", px(200.)).group(vec![
            MenuItem::new("whole", "100%").ticked(),
            MenuItem::new("middle", "Back to the middle")
                .on_press(press(act(&view, |this, _, _| {
                    this.desks.all[this.here].pan = Point::default()
                }))),
        ]);
        div()
            .absolute()
            .right(size::rim() + space::s16())
            .bottom(size::rim() + space::s16())
            .child(
                Opens::new(
                    "zoom-opens",
                    |open, key| {
                        MenuButton::new("zoom", "100%")
                            .size(ButtonSize::Small)
                            .kind(ButtonKind::Usual)
                            .open(open)
                            .on_press(press(key))
                    },
                    Body::Menu(menu),
                )
                .anchor(Anchor::BottomRight),
            )
    }

    fn move_row(&mut self, down: bool, cx: &mut Context<Self>) {
        let count = self.found(cx).len().max(1);
        self.row = (self.row + if down { 1 } else { count - 1 }) % count;
        self.row_by_keys = true;
        cx.notify();
    }

    fn turn_sidebar(&mut self, cx: &mut Context<Self>) {
        let open = !self.sidebar.heads_open();
        self.sidebar.turn(open, cx.look().reduce_motion);
        cx.notify();
    }

    /// What an empty canvas says.
    fn empty(desk: &Desk, well: Bounds<Pixels>, look: &Look) -> AnyElement {
        div()
            .absolute()
            .left(well.left())
            .top(well.top())
            .w(well.size.width)
            .h(well.size.height)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(space::s8())
            .child(
                div()
                    .step(text::title())
                    .text_color(look.ink.secondary)
                    .child(desk.empty),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::s8())
                    .step(text::body())
                    .text_color(look.ink.tertiary)
                    .child("Find or ask for something")
                    .child(KeyHint("⌘L".into())),
            )
            .into_any_element()
    }
}

/// A shared handler as a closure.
fn press(handler: Handler) -> impl Fn(&mut Window, &mut App) + 'static {
    move |window, cx| handler(window, cx)
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        self.beat(window, cx);
        let now = cx.background_executor().now();
        let moving = [
            self.opening.step(now),
            self.tall.step(now),
            self.sidebar.step(now),
        ];
        if moving.contains(&true) {
            window.request_animation_frame();
        }
        let whole = window.viewport_size();
        let (open, side) = (self.opening.part(), self.sidebar.part());
        let well = Layout {
            window: whole,
            kept: side,
            ..Layout::default()
        }
        .well();
        let hang = Hang {
            well,
            whole: well,
            open,
            tall: px(self.tall.value()),
            below: px(0.),
            beside: px(0.),
            over: None,
            corners: (None, None),
        };
        // A real window has its own corners.
        let corner = if self.live { px(0.) } else { radius::window() };
        let layer = || div().absolute().top_0().left_0().size_full();
        let cards = self.cards(well, window, cx);
        let menu = self.menu_for.map(|id| self.menu_of(id, cx));
        let menu = menu.and_then(|menu| menu_at(&self.card_menu, menu, window, cx));
        let (run, time) = self.run(window, cx);
        let sidebar = (side > 0.).then(|| self.sidebar(run, time.into(), cx));
        let field = self.field(hang, cx);
        let desk = &self.desks.all[self.here];
        let carries = self.hand.as_ref().is_some_and(|hand| hand.carries);
        div()
            .id("window")
            .key_context("Window")
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .overflow_hidden()
            .when(!self.live, |el| el.rounded(radius::window()))
            .when(carries, |el| el.cursor(CursorStyle::ClosedHand))
            .on_action(|_: &FocusNext, window, cx| window.focus_next(cx))
            .on_action(|_: &FocusPrevious, window, cx| window.focus_prev(cx))
            .on_action(
                cx.listener(|this, _: &OpenField, window, cx| this.turn_field(true, window, cx)),
            )
            .on_action(cx.listener(|this, _: &Leave, window, cx| {
                if this.opening.heads_open() {
                    this.turn_field(false, window, cx);
                } else {
                    this.chosen = None;
                    window.focus(&this.focus, cx);
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &RowDown, _, cx| this.move_row(true, cx)))
            .on_action(cx.listener(|this, _: &RowUp, _, cx| this.move_row(false, cx)))
            .on_action(cx.listener(|this, _: &TurnMode, window, cx| this.turn_mode(window, cx)))
            .on_action(cx.listener(|this, _: &TurnSidebar, _, cx| this.turn_sidebar(cx)))
            .on_action(cx.listener(|this, _: &NewWorkspace, _, cx| this.new_workspace(cx)))
            .on_action(cx.listener(|this, _: &Undo, window, cx| this.undo(window, cx)))
            .on_mouse_move(cx.listener(|this, event, _, cx| this.carry(event, cx)))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, cx| this.put_down(cx)),
            )
            .when_some(self.pictures.desktop(look.mode), |el, desktop| {
                let desktop = img(desktop).w(SIZE.width).h(SIZE.height);
                el.child(layer().child(desktop.rounded(radius::window())))
            })
            .child(ground::material(corner, &look))
            .child(
                div()
                    .id("canvas")
                    .absolute()
                    .left(well.left())
                    .top(well.top())
                    .w(well.size.width)
                    .h(well.size.height)
                    .rounded(radius::well())
                    .bg(look.tone.well)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| {
                            this.chosen = None;
                            if this.opening.heads_open() {
                                this.turn_field(false, window, cx);
                            }
                            cx.notify();
                        }),
                    )
                    .on_scroll(cx.listener(|this, event, window, cx| this.pan(event, window, cx))),
            )
            .when(self.dots, |el| el.child(ground::dots(well, desk.pan, 1.)))
            .when(desk.cards.is_empty(), |el| {
                el.child(Self::empty(desk, well, &look))
            })
            .child(
                // Cards keep the window's own coordinates and end at the canvas.
                div()
                    .absolute()
                    .left(well.left())
                    .top(well.top())
                    .w(well.size.width)
                    .h(well.size.height)
                    .overflow_hidden()
                    .child(
                        div()
                            .absolute()
                            .left(-well.left())
                            .top(-well.top())
                            .w(whole.width)
                            .h(whole.height)
                            .children(cards),
                    ),
            )
            .child(self.head(well, side, cx))
            .child(self.foot(cx))
            .child(body(hang, Under::Own))
            .child(field)
            .when(side > 0., |el| {
                el.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .w(well.left())
                        .h_full()
                        .overflow_hidden()
                        .child(
                            div()
                                .absolute()
                                .left(size::tools())
                                .top(size::rim() + size::field_bar())
                                .bottom(size::rim())
                                .w(size::card())
                                .opacity(arrival(side, 0.))
                                .children(sidebar),
                        ),
                )
            })
            .when(!self.live, |el| {
                el.child(layer().lit(radius::window(), look.edge(Relief::Raised, Reach::Window)))
            })
            .children(menu)
            .when(self.live, |el| {
                // Empty parts of the top move the window.
                el.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .h(size::rim())
                        .window_control_area(WindowControlArea::Drag),
                )
            })
    }
}
