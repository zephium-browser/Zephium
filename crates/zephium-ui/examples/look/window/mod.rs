//! One whole window, from these tokens and controls only. The pictures and the
//! live window are the same view.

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
    actions, canvas, div, img, linear_color_stop, linear_gradient, point, px, size as area, Anchor,
    AnyElement, App, AppContext as _, Bounds, ContentMask, Context, CursorStyle, Entity,
    FocusHandle, InteractiveElement, IntoElement, KeyBinding, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, NoAction, ParentElement, PathBuilder, Pixels,
    Point, Render, ScrollEvent, Size, StatefulInteractiveElement, Styled, Subscription,
    TransformationMatrix, Window, WindowControlArea,
};
use gpui_component::input::{InputEvent, InputState};

use cards::{AgentCard, AnswerCard, FileCard, Group, Hold, NoteCard, PageCard, Place};
use desks::{Card, Desk, Desks, Kind, REVIEWS};
use field::{Field, Found, To};
use pictures::Pictures;
use sidebar::Sidebar;

use crate::controls::{
    menu_at, panel_size, Body, Button, ButtonKind, ButtonSize, Flyout, Handler, KeyHint, Menu,
    MenuButton, MenuItem, Opens, Pointer, RunState, Segment, Segmented, Slider, Switch, Touch,
    Turning, Typed as _,
};
use crate::glyph::{self, Sign};
use crate::material::{Lit, Reach, Relief};
use crate::motion::{arrival, Opening, Spring};
use crate::studio::wear;
use crate::tokens::{line, motion as time, radius, size, space, text, ActiveLook as _, Look, Mode};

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

/// The canvas inside a window, beside as much of the sidebar as shows.
pub fn well(window: Size<Pixels>, sidebar: f32) -> Bounds<Pixels> {
    let left = size::rim() + (size::sidebar() - size::rim()) * sidebar;
    Bounds::from_corners(
        point(left.round(), size::rim()),
        point(window.width - size::rim(), window.height - size::rim()),
    )
}

/// The canvas's dots, which move with it.
fn grid(well: Bounds<Pixels>, pan: Point<Pixels>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |_, _, window, cx: &mut App| {
            let ink = cx.look().grid;
            let side = glyph::dots_side();
            let first = |pan: Pixels| px(f32::from(pan).rem_euclid(f32::from(side))) - side;
            // The rim of the canvas stays free.
            let rim = point(line::dot(), line::dot());
            let mask = Bounds::from_corners(well.origin + rim, well.bottom_right());
            window.with_content_mask(Some(ContentMask { bounds: mask }), |window| {
                let mut y = well.top() + first(pan.y);
                while y < well.bottom() {
                    let mut x = well.left() + first(pan.x);
                    while x < well.right() {
                        // A drawing that can't be read leaves its place empty.
                        let _ = window.paint_svg(
                            Bounds::new(point(x, y), area(side, side)),
                            glyph::dots(),
                            None,
                            TransformationMatrix::default(),
                            ink,
                            cx,
                        );
                        x += side;
                    }
                    y += side;
                }
            });
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// A line from one card to the next: straight out, one soft bend each way.
fn connector(from: Point<Pixels>, to: Point<Pixels>, window: &mut Window, cx: &App) {
    let ink = cx.look().link;
    let middle = (from.x + to.x) / 2.;
    let down = if to.y > from.y { 1. } else { -1. };
    let right = if to.x > from.x { 1. } else { -1. };
    let r = radius::groove()
        .min((to.y - from.y).abs() / 2.)
        .min((to.x - from.x).abs() / 2.);
    let mut path = PathBuilder::stroke(line::link());
    path.move_to(from);
    path.line_to(point(middle - r * right, from.y));
    path.curve_to(point(middle, from.y + r * down), point(middle, from.y));
    path.line_to(point(middle, to.y - r * down));
    path.curve_to(point(middle + r * right, to.y), point(middle, to.y));
    path.line_to(to);
    if let Ok(path) = path.build() {
        window.paint_path(path, ink);
    }
}

/// Where a line meets a card.
fn line_end(at: Point<Pixels>, cx: &App) -> AnyElement {
    let side = size::dot();
    div()
        .absolute()
        .left(at.x - side / 2.)
        .top(at.y - side / 2.)
        .size(side)
        .rounded(side / 2.)
        .bg(cx.look().link_end)
        .into_any_element()
}

fn links(pairs: Vec<(Point<Pixels>, Point<Pixels>)>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |_, _, window, cx: &mut App| {
            for (from, to) in pairs {
                connector(from, to, window, cx);
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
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

    fn found(&self, cx: &App) -> Vec<Found> {
        field::found(
            &self.input.read(cx).value(),
            self.agent,
            &self.desks,
            self.here,
        )
    }

    /// Sends the field's foot to where its rows end.
    fn measure(&mut self, cx: &mut Context<Self>) {
        let tall = field::height(self.found(cx).len());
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

    /// Chooses a card and brings it into sight.
    fn show(&mut self, card: usize, window: &Window, cx: &mut Context<Self>) {
        self.chosen = Some(card);
        let well = well(window.viewport_size(), self.sidebar.part());
        let desk = &mut self.desks.all[self.here];
        let Some(shown) = desk.cards.iter().find(|c| c.id == card) else {
            return;
        };
        let place = Self::place(shown, desk.pan, well);
        let gap = space::s24();
        let fit = |low: Pixels, high: Pixels, from: Pixels, to: Pixels| {
            if low < from {
                from - low
            } else if high > to {
                (to - high).max(from - low)
            } else {
                px(0.)
            }
        };
        desk.pan.x += fit(
            place.x,
            place.x + place.w,
            well.left() + gap,
            well.right() - gap,
        );
        desk.pan.y += fit(
            place.y,
            place.y + place.h,
            well.top() + size::field_bar() + gap,
            well.bottom() - gap,
        );
        cx.notify();
    }

    fn place(card: &Card, pan: Point<Pixels>, well: Bounds<Pixels>) -> Place {
        // A canvas too narrow for all of it starts with its left side.
        let middle = well.center().x.max(well.left() + desks::LAID_OUT / 2.);
        Place {
            x: middle + card.at.x + pan.x,
            y: well.top() + card.at.y + pan.y,
            w: card.size.width,
            h: card.size.height,
        }
    }

    fn card(&mut self, id: usize) -> Option<&mut Card> {
        let cards = &mut self.desks.all[self.here].cards;
        cards.iter_mut().find(|card| card.id == id)
    }

    fn remove(&mut self, id: usize, cx: &mut Context<Self>) {
        let reduce = cx.look().reduce_motion;
        if let Some(card) = self.card(id) {
            let mut leaving = Opening::leaving().opened();
            leaving.turn(false, reduce);
            card.leaving = Some(leaving);
        }
        if self.chosen == Some(id) {
            self.chosen = None;
        }
        cx.notify();
    }

    /// Takes out the cards that have gone, and keeps them for undoing.
    fn sweep(&mut self) {
        let desk = self.here;
        let cards = &mut self.desks.all[desk].cards;
        while let Some(at) = cards
            .iter()
            .position(|card| card.leaving.is_some_and(|leaving| leaving.part() <= 0.))
        {
            let mut card = cards.remove(at);
            card.leaving = None;
            self.undo.push(Done::Removed { desk, at, card });
        }
    }

    fn undo(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(Done::Removed { desk, at, card }) = self.undo.pop() else {
            return;
        };
        let id = card.id;
        let cards = &mut self.desks.all[desk].cards;
        cards.insert(at.min(cards.len()), card);
        self.go_to(desk, cx);
        self.show(id, window, cx);
    }

    fn move_to(&mut self, id: usize, desk: usize, cx: &mut Context<Self>) {
        let here = self.here;
        let cards = &mut self.desks.all[here].cards;
        let Some(at) = cards.iter().position(|card| card.id == id) else {
            return;
        };
        let mut card = cards.remove(at);
        card.folder = None;
        self.desks.all[desk].cards.push(card);
        self.desks.all[desk].raise(id);
        self.chosen = None;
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

    fn take(&mut self, id: usize, event: &MouseDownEvent) {
        // The card in the hand lies over the others.
        let cards = &mut self.desks.all[self.here].cards;
        let Some(at) = cards.iter().position(|card| card.id == id) else {
            return;
        };
        self.hand = Some(Hand {
            card: id,
            from: event.position,
            lay: cards[at].at,
            carries: false,
        });
    }

    fn carry(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(hand) = &mut self.hand else { return };
        if event.pressed_button != Some(MouseButton::Left) {
            self.put_down(cx);
            return;
        }
        let way = event.position - hand.from;
        let far = way.x.abs().max(way.y.abs()) >= size::drag();
        if !hand.carries && !far {
            return;
        }
        let (id, lay, first) = (hand.card, hand.lay, !hand.carries);
        hand.carries = true;
        let reduce = cx.look().reduce_motion;
        if first {
            self.desks.all[self.here].raise(id);
        }
        if let Some(card) = self.card(id) {
            card.at = lay + way;
            if first {
                card.lift.turn(true, reduce);
            }
        }
        cx.notify();
    }

    fn put_down(&mut self, cx: &mut Context<Self>) {
        let Some(hand) = self.hand.take() else { return };
        let reduce = cx.look().reduce_motion;
        if hand.carries {
            let desk = &mut self.desks.all[self.here];
            if let Some(card) = desk.cards.iter_mut().find(|card| card.id == hand.card) {
                card.lift.turn(false, reduce);
            }
        } else {
            self.chosen = Some(hand.card);
        }
        cx.notify();
    }

    fn pan(&mut self, event: &ScrollEvent, window: &Window, cx: &mut Context<Self>) {
        let by = event.delta.pixel_delta(window.line_height());
        let well = well(window.viewport_size(), self.sidebar.part());
        let desk = &mut self.desks.all[self.here];
        let places = desk
            .cards
            .iter()
            .map(|card| Self::place(card, desk.pan + by, well));
        let Some(all) = places
            .map(|p| Bounds::new(point(p.x, p.y), area(p.w, p.h)))
            .reduce(|a, b| a.union(&b))
        else {
            return;
        };
        let kept = size::kept();
        // Some of the cards always stays in sight.
        if all.right() > well.left() + kept && all.left() < well.right() - kept {
            desk.pan.x += by.x;
        }
        if all.bottom() > well.top() + kept && all.top() < well.bottom() - kept {
            desk.pan.y += by.y;
        }
        cx.notify();
    }

    fn face(&self, card: &Card, hold: Hold, window: &Window, cx: &Context<Self>) -> AnyElement {
        let pictures = self.pictures.clone();
        match &card.kind {
            Kind::Page { page, width } => PageCard {
                page: *page,
                width: *width,
                pictures,
                hold,
            }
            .into_any_element(),
            Kind::Answer => AnswerCard {
                pictures,
                width: card.size.width,
                hold,
            }
            .into_any_element(),
            Kind::Agent => {
                let (run, time) = self.run(window, cx);
                AgentCard {
                    pictures,
                    run,
                    time: time.into(),
                    turn: Some(act(&cx.entity(), |this, window, cx| {
                        this.turn_work(window, cx)
                    })),
                    hold,
                }
                .into_any_element()
            }
            Kind::Note { title, lines } => NoteCard {
                title: title.clone(),
                lines: lines.clone(),
                width: card.size.width,
                hold,
            }
            .into_any_element(),
            Kind::File => FileCard { pictures, hold }.into_any_element(),
            Kind::Reviews => Group {
                name: card.name(),
                pages: REVIEWS.to_vec(),
                pictures,
                hold,
            }
            .into_any_element(),
        }
    }

    fn cards(
        &mut self,
        well: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let now = cx.background_executor().now();
        let mut moving = false;
        for card in &mut self.desks.all[self.here].cards {
            moving |= card.lift.step(now);
            if let Some(leaving) = &mut card.leaving {
                moving |= leaving.step(now);
            }
        }
        self.sweep();
        if moving {
            window.request_animation_frame();
        }
        let view = cx.entity();
        let desk = &self.desks.all[self.here];
        let mut order: Vec<&Card> = desk.cards.iter().collect();
        // What the hand holds, or has just let go of, lies on top.
        order.sort_by_key(|card| (card.lift.part() > 0., card.height));
        let carried = self.hand.as_ref().filter(|hand| hand.carries);
        let mut out = Vec::new();
        let ends = |link: &desks::Link| {
            let place = |id: usize| {
                let card = desk.cards.iter().find(|card| card.id == id)?;
                let there = card.leaving.is_none();
                there.then(|| Self::place(card, desk.pan, well))
            };
            let (a, b) = (place(link.from.0)?, place(link.to.0)?);
            // The line leaves each card on the side that faces the other.
            Some(if a.x + a.w / 2. <= b.x + b.w / 2. {
                (a.right(link.from.1), b.left(link.to.1))
            } else {
                (a.left(link.from.1), b.right(link.to.1))
            })
        };
        // The lines run under every card, and each card keeps their ends on it.
        let mut pairs = Vec::new();
        let mut met = Vec::new();
        for link in &desk.links {
            if let Some((from, to)) = ends(link) {
                met.extend([(link.from.0, from), (link.to.0, to)]);
                pairs.push((from, to));
            }
        }
        out.push(links(pairs).into_any_element());
        for card in order {
            let id = card.id;
            let place = Self::place(card, desk.pan, well);
            let touch = Touch::new(&("card", id).into(), Default::default(), window, cx);
            let hold = Hold {
                lift: card.lift.part(),
                over: carried.is_none() && touch.pointer(cx) != Pointer::Away,
                chosen: self.chosen == Some(id) && carried.is_none() || touch.shows_focus(window),
            };
            let there = card.leaving.map_or(1., |leaving| leaving.part());
            let (take, menu) = (view.clone(), view.clone());
            let keys = view.clone();
            let el = div()
                .id(("card", id))
                .aria_label(card.name())
                .absolute()
                .left(place.x)
                .top(place.y)
                .w(place.w)
                .when(there < 1., |el| el.opacity(arrival(there, 0.)))
                .child(self.face(card, hold, window, cx));
            let el = touch
                .wire(
                    el,
                    Some(act(&view, move |this, _, _| this.chosen = Some(id))),
                )
                .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                    cx.stop_propagation();
                    take.update(cx, |this, cx| {
                        this.take(id, event);
                        cx.notify();
                    })
                })
                .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                    cx.stop_propagation();
                    menu.update(cx, |this, cx| {
                        this.chosen = Some(id);
                        this.menu_for = Some(id);
                        let at = event.position;
                        this.card_menu.update(cx, |flyout, cx| {
                            flyout.open_at(at, window, cx);
                            cx.notify();
                        });
                        cx.notify();
                    })
                })
                .on_key_down(move |event, _, cx| {
                    keys.update(cx, |this, cx| this.card_keys(id, event, cx));
                });
            out.push(el.into_any_element());
            let here = met.iter().filter(|(card, _)| *card == id);
            out.extend(here.map(|(_, at)| line_end(*at, cx)));
        }
        out
    }

    /// Arrows move a card from dot to dot, and Delete takes it away.
    fn card_keys(&mut self, id: usize, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let way = match event.keystroke.key.as_str() {
            "left" => point(-size::grid(), px(0.)),
            "right" => point(size::grid(), px(0.)),
            "up" => point(px(0.), -size::grid()),
            "down" => point(px(0.), size::grid()),
            "backspace" | "delete" => {
                cx.stop_propagation();
                self.remove(id, cx);
                return;
            }
            _ => return,
        };
        cx.stop_propagation();
        if let Some(card) = self.card(id) {
            card.at += way;
        }
        cx.notify();
    }

    fn menu_of(&self, id: usize, cx: &Context<Self>) -> Menu {
        let view = cx.entity();
        let watching = self.watching.contains(&id);
        let to = self.desks.all[..self.desks.workspaces()]
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != self.here)
            .map(|(i, desk)| {
                let name = desk.name.clone();
                MenuItem::new(("to", i), name)
                    .sign(desk.sign)
                    .on_press(press(act(&view, move |this, _, cx| {
                        this.move_to(id, i, cx)
                    })))
            })
            .collect();
        let watch = MenuItem::new("watch", "Keep watching")
            .sign(Sign::NeedsYou)
            .on_press(press(act(&view, move |this, _, _| {
                if !this.watching.remove(&id) {
                    this.watching.insert(id);
                }
            })));
        Menu::new("card-menu", px(248.))
            .group(vec![
                MenuItem::new("show", "Show all of it")
                    .sign(Sign::Open)
                    .on_press(press(act(&view, move |this, window, cx| {
                        this.show(id, window, cx)
                    }))),
                MenuItem::new("ask", "Ask about this")
                    .sign(Sign::Comment)
                    .on_press(press(act(&view, move |this, window, cx| {
                        this.agent = true;
                        this.turn_field(true, window, cx);
                    }))),
                MenuItem::new("move", "Move to")
                    .sign(Sign::Folder)
                    .opens(Menu::new("move-to", px(200.)).group(to)),
                if watching { watch.ticked() } else { watch },
                MenuItem::new("phone", "Open on the phone")
                    .sign(Sign::Share)
                    .disabled(true),
            ])
            .group(vec![MenuItem::new("remove", "Remove")
                .sign(Sign::Delete)
                .keys("⌫")
                .danger()
                .on_press(press(act(&view, move |this, _, cx| {
                    this.remove(id, cx)
                })))])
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
        let well = well(whole, side);
        let hang = field::Hang {
            well,
            open,
            tall: px(self.tall.value()),
        };
        let material = look.tone.material;
        let view = cx.entity();
        let layer = || div().absolute().top_0().left_0().size_full();
        let cards = self.cards(well, window, cx);
        let menu = self.menu_for.map(|id| self.menu_of(id, cx));
        let menu = menu.and_then(|menu| menu_at(&self.card_menu, menu, window, cx));
        let found = self.found(cx);
        let (run, time) = self.run(window, cx);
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
            // Over the sidebar the desktop comes through a little; from the
            // canvas on, the material is whole.
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .w(well.left())
                    .h_full()
                    .when(!self.live, |el| el.rounded_l(radius::window()))
                    .bg(material.opacity(look.sidebar_cover)),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left(well.left())
                    .right_0()
                    .h_full()
                    .when(!self.live, |el| el.rounded_r(radius::window()))
                    .bg(linear_gradient(
                        90.,
                        linear_color_stop(material.opacity(look.sidebar_cover), 0.),
                        linear_color_stop(material, size::sidebar() / SIZE.width),
                    )),
            )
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
            .when(self.dots, |el| el.child(grid(well, desk.pan)))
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
            .child(field::body(hang))
            .child(Field {
                hang,
                view: view.clone(),
                pictures: self.pictures.clone(),
                input: self.input.clone(),
                typed: !self.input.read(cx).value().is_empty(),
                found,
                row: self.row,
                row_by_keys: self.row_by_keys,
                agent: self.agent,
                mode: self.mode,
                speaking: self.speaking,
            })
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
                                .top_0()
                                .left(well.left() - size::sidebar())
                                .h_full()
                                .opacity(arrival(side, 0.))
                                .child(Sidebar {
                                    view,
                                    rows: self.rows(run, time.into()),
                                    fixed: self.desks.fixed,
                                    pictures: self.pictures.clone(),
                                    live: self.live,
                                }),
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
