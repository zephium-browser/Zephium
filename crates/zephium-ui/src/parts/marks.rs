//! Small marks: states, counts, keys, people and apps.

use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, fill, img, point, px, radians, relative, size as area, svg, AnyElement, App,
    Bounds, Div, ElementId, FontWeight, Hsla, Img, InteractiveElement, IntoElement, ParentElement,
    Pixels, RenderImage, RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled, Svg,
    TimedTransformation, Transformation, Window,
};

use image::{Frame, RgbaImage};

use super::menu::Tooltip;
use super::{Handler, Held, Pointer, Touch, Typed};
use crate::material::{focus_ring, Edge, Lit, Outline, Reach, Relief};
use crate::movement;
use crate::sign::{self, Glyph, Sign};
use crate::tokens::{glint, line, radius, size, space, text, ActiveLook, Look, Pieces};

/// What a colour says. Neutral unless there is something to say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Good,
    Wait,
    Bad,
}

impl Tone {
    /// The wash, the words and the dot of this tone.
    fn inks(self, look: &Look) -> (Hsla, Hsla, Hsla) {
        let t = match self {
            Self::Plain => return (look.fill.quiet, look.ink.secondary, look.ink.primary),
            Self::Good => look.status.good,
            Self::Wait => look.status.wait,
            Self::Bad => look.status.bad,
        };
        (t.wash, t.text, t.solid)
    }
}

/// A word about a state.
#[derive(IntoElement)]
pub struct Badge {
    words: SharedString,
    tone: Tone,
    dot: bool,
}

impl Badge {
    pub fn new(words: impl Into<SharedString>, tone: Tone) -> Self {
        Self {
            words: words.into(),
            tone,
            dot: false,
        }
    }
    pub fn dot(mut self) -> Self {
        self.dot = true;
        self
    }
}

impl RenderOnce for Badge {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let (wash, words, dot) = self.tone.inks(&cx.look());
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(size::gap_s())
            .h(size::badge())
            .px(size::badge_pad())
            .rounded(radius::badge())
            .bg(wash)
            .step(text::caption())
            .text_color(words)
            .whitespace_nowrap()
            .when(self.dot, |el| {
                el.child(div().size(size::dot()).rounded_full().bg(dot))
            })
            .child(self.words)
    }
}

/// One dot that says "something new here".
#[derive(IntoElement)]
pub struct Dot(pub Tone);

impl RenderOnce for Dot {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let (_, _, dot) = self.0.inks(&cx.look());
        div().flex_none().size(size::dot()).rounded_full().bg(dot)
    }
}

/// The keys that do the same, one cap for each.
#[derive(IntoElement)]
pub struct KeyHint(pub SharedString);

impl KeyHint {
    pub(super) fn caps(&self) -> Vec<String> {
        // Signs stand alone; a named key like "Tab" stays one word.
        let mut caps: Vec<String> = Vec::new();
        let mut word = false;
        for c in self.0.chars() {
            if c.is_whitespace() {
                word = false;
                continue;
            }
            let letter = c.is_ascii_alphanumeric();
            match caps.last_mut() {
                Some(cap) if letter && word => cap.push(c),
                _ => caps.push(c.to_string()),
            }
            word = letter;
        }
        caps
    }
}

impl RenderOnce for KeyHint {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        div()
            .flex()
            .flex_none()
            .gap(space::s2())
            .children(self.caps().into_iter().map(move |cap| {
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .h(size::key())
                    .min_w(size::key())
                    .px(space::s4())
                    .rounded(radius::mark())
                    .bg(look.fill.quiet)
                    .step(text::caption())
                    .text_color(look.ink.secondary)
                    .map(|el| match Sign::of_key(&cap) {
                        Some(sign) => el.child(Glyph::new(sign).size(size::key_sign())),
                        None => el.child(cap),
                    })
            }))
    }
}

/// The light of something that works.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Turning {
    /// It goes round by itself.
    Going,
    /// It stands where it is so many seconds into the work: in a picture, and
    /// wherever nothing may move.
    Caught(f32),
}

/// Where an agent's work stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RunState {
    Starting,
    /// The light goes around the ring.
    Working(Turning),
    Waiting,
    Stopped,
    Failed,
    Done,
}

impl RunState {
    pub fn works(self) -> bool {
        matches!(self, Self::Working(_))
    }
    pub fn word(self) -> &'static str {
        match self {
            Self::Starting => "Starting",
            Self::Working(_) => "Working",
            Self::Waiting => "Waiting for you",
            Self::Stopped => "Stopped",
            Self::Failed => "Failed",
            Self::Done => "Done",
        }
    }
    pub fn tone(self) -> Tone {
        match self {
            Self::Starting | Self::Working(_) | Self::Stopped => Tone::Plain,
            Self::Waiting => Tone::Wait,
            Self::Failed => Tone::Bad,
            Self::Done => Tone::Good,
        }
    }
}

/// An agent's state as a small ring. While it works, the light that lies
/// still on everything else goes around it.
#[derive(IntoElement)]
pub struct RunMark {
    state: RunState,
    size: Pixels,
    /// Its ink, on something that is not the panel.
    ink: Option<Hsla>,
}

impl RunMark {
    pub fn new(state: RunState) -> Self {
        Self {
            state,
            size: size::mark(),
            ink: None,
        }
    }
    pub fn size(mut self, size: Pixels) -> Self {
        self.size = size;
        self
    }
    pub fn ink(mut self, ink: Hsla) -> Self {
        self.ink = Some(ink);
        self
    }
}

impl RenderOnce for RunMark {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let state = self.state;
        let ink = self.ink.unwrap_or(look.ink.primary);
        let (wash, words, solid) = state.tone().inks(&look);
        let glyph = match state {
            RunState::Done => Some(Sign::Tick),
            RunState::Failed => Some(Sign::Close),
            _ => None,
        };
        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(self.size)
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        let round = bounds.size.width / 2.;
                        let ring = Outline::rounded(bounds, round);
                        let middle = |side: Pixels| {
                            Bounds::new(
                                bounds.center() - point(side / 2., side / 2.),
                                area(side, side),
                            )
                        };
                        match state {
                            RunState::Starting => {
                                ring.paint(&Edge::closed(look.ink.faint, line::mark()), window)
                            }
                            // Drawn on its own, over this.
                            RunState::Working(_) => {}
                            RunState::Waiting => {
                                let dot = middle(size::dot());
                                window.paint_quad(fill(dot, solid).corner_radii(size::dot() / 2.));
                            }
                            RunState::Stopped => {
                                ring.paint(&Edge::closed(look.ink.tertiary, line::mark()), window);
                                let square = middle(round * 0.7);
                                window.paint_quad(
                                    fill(square, look.ink.tertiary).corner_radii(px(1.)),
                                );
                            }
                            RunState::Failed | RunState::Done => {
                                window.paint_quad(fill(bounds, wash).corner_radii(round));
                            }
                        }
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .when_some(
                match state {
                    RunState::Working(turning) => Some(turning),
                    _ => None,
                },
                |el, turning| el.child(working_ring(self.size, turning).text_color(ink)),
            )
            .when_some(glyph, |el, glyph| {
                el.child(Glyph::new(glyph).size(self.size * 0.78).color(words))
            })
    }
}

/// A ring with a light going round it. It is drawn once and turned where it
/// lies in the finished window, so nothing is drawn again while it goes.
pub(super) fn working_ring(side: Pixels, turning: Turning) -> Svg {
    let ring = svg().path(sign::ring(side)).size(side).flex_none();
    match turning {
        Turning::Going => ring.with_timed_transformation(
            TimedTransformation::rotation(glint::turn(), Transformation::default())
                .with_max_fps(glint::frames()),
        ),
        Turning::Caught(seconds) => {
            ring.with_transformation(Transformation::rotate(radians(movement::turning(seconds))))
        }
    }
}

/// How far something is, or that it goes on when nobody can say how far.
#[derive(IntoElement)]
pub struct Progress {
    part: Result<f32, f32>,
    tone: Tone,
}

impl Progress {
    pub fn new(part: f32) -> Self {
        Self {
            part: Ok(part.clamp(0., 1.)),
            tone: Tone::Plain,
        }
    }
    /// Goes on, `seconds` into it.
    pub fn unknown(seconds: f32) -> Self {
        Self {
            part: Err(seconds),
            tone: Tone::Plain,
        }
    }
    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }
}

impl RenderOnce for Progress {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let ink = match self.tone {
            Tone::Plain => look.ink.primary,
            tone => tone.inks(&look).2,
        };
        let (left, width) = match self.part {
            Ok(part) => (0., part),
            Err(seconds) => {
                let t = (seconds / glint::turn().as_secs_f32()).fract();
                (
                    (t * 1.3 - 0.3).max(0.),
                    (t * 1.3).min(1.) - (t * 1.3 - 0.3).max(0.),
                )
            }
        };
        div()
            .relative()
            .w_full()
            .h(space::s4())
            .rounded_full()
            .overflow_hidden()
            .bg(look.track())
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left(relative(left))
                    .w(relative(width))
                    .h_full()
                    .rounded_full()
                    .bg(ink),
            )
    }
}

/// Says that a window keeps nothing: over the list of its sidebar, and beside
/// the field while the sidebar is away.
#[derive(IntoElement, Default)]
pub struct Private;

impl Private {
    pub fn new() -> Self {
        Self
    }
}

impl RenderOnce for Private {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let ink = cx.look().ink.primary;
        div()
            .id("private")
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8())
            .h(size::control_s())
            .step(text::label())
            .text_color(ink)
            .whitespace_nowrap()
            .child(Glyph::new(Sign::Private).color(ink))
            .child("Private")
    }
}

/// A picture in the order the renderer wants its bytes.
pub fn to_render(mut image: RgbaImage) -> Arc<RenderImage> {
    for pixel in image.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Arc::new(RenderImage::new(vec![Frame::new(image)]))
}

/// What a thing is known by at the start of its row: a sign, its own picture,
/// its first letter, or the state of the agent it is.
#[derive(Clone)]
pub enum Lead {
    Sign(Sign),
    Picture(Arc<RenderImage>),
    Letter(SharedString),
    /// A leaf of the calendar with this day on it.
    Leaf(u8),
    Run(RunState),
    /// An agent somebody else made.
    Maker(crate::maker::Maker),
    /// The same with the picture of who does it.
    By(RunState, Arc<RenderImage>),
}

impl Lead {
    /// Draws it in the middle of an icon's place, a sign in `ink`.
    pub fn draw(self, ink: Hsla, look: &Look) -> AnyElement {
        let slot = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(size::icon_m());
        match self {
            Self::Sign(sign) => Glyph::new(sign)
                .size(size::icon_m())
                .color(ink)
                .into_any_element(),
            Self::Picture(picture) => slot
                .child(seen(picture, size::favicon(), look))
                .into_any_element(),
            Self::Maker(maker) => slot
                .child(
                    crate::maker::MakerMark::new(maker)
                        .size(size::icon_s())
                        .ink(ink),
                )
                .into_any_element(),
            Self::Letter(name) => slot
                .child(letter(&name, size::favicon(), look).text_size(size::favicon() * LETTER))
                .into_any_element(),
            Self::Leaf(day) => slot
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(size::favicon())
                        .rounded(size::favicon() / 4.)
                        .bg(look.fill.quiet_on)
                        .step(text::caption())
                        .figures()
                        .text_size(size::favicon() * LETTER * 0.85)
                        .text_color(look.ink.secondary)
                        .child(day.to_string()),
                )
                .into_any_element(),
            Self::Run(run) => slot.child(RunMark::new(run)).into_any_element(),
            Self::By(run, who) => slot
                .relative()
                .child(img(who).flex_none().size(size::icon_l()))
                .when(run == RunState::Waiting, |el| {
                    // It asks: the one thing here that has a colour.
                    el.child(
                        div()
                            .absolute()
                            .top(-space::s2())
                            .right(-space::s2())
                            .size(space::s6())
                            .rounded_full()
                            .bg(look.status.wait.solid),
                    )
                })
                .into_any_element(),
        }
    }
}

/// How large a letter is in the square it stands in.
const LETTER: f32 = 0.7;

/// A site's small picture.
pub fn site(picture: Arc<RenderImage>) -> Img {
    img(picture)
        .size(size::favicon())
        .rounded(size::favicon() / 4.)
}

/// The same on a light ground where it would be lost: an icon drawn in black
/// on nothing, in a dark window.
pub fn seen(picture: Arc<RenderImage>, side: Pixels, look: &Look) -> AnyElement {
    if look.mode != crate::tokens::Mode::Dark || !black(&picture) {
        let picture = img(picture).flex_none().size(side);
        return picture.rounded(side / 4.).into_any_element();
    }
    div()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .size(side)
        .rounded(side / 4.)
        .bg(look.ink.primary)
        .child(img(picture).size(side * 0.75))
        .into_any_element()
}

/// Whether a picture is dark on a clear ground, by some of its points.
fn black(picture: &RenderImage) -> bool {
    let points = picture.as_bytes(0).unwrap_or_default().as_chunks::<4>().0;
    let corner = points.first().is_some_and(|p| p[3] < 100);
    let (mut sum, mut all) = (0u32, 0u32);
    for [b, g, r, seen] in points.iter().step_by((points.len() / 256).max(1) | 1) {
        if *seen > 100 {
            sum += u32::from(*b) + u32::from(*g) + u32::from(*r);
            all += 3;
        }
    }
    corner && all > 0 && sum / all < 70
}

/// The first letter of something that has no picture, on a quiet square.
fn letter(name: &str, side: Pixels, look: &Look) -> Div {
    let first: String = first_letter(name);
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(side)
        .rounded(side * 0.25)
        .bg(look.fill.quiet_on)
        .font_weight(FontWeight(text::label().weight))
        .line_height(side)
        .text_color(look.ink.primary)
        .child(first)
}

pub(super) fn first_letter(name: &str) -> String {
    let first = name.chars().find(|c| c.is_alphanumeric());
    first.into_iter().flat_map(char::to_uppercase).collect()
}

/// A site's icon. One drawn in black alone can't be seen in the dark, so it
/// is kept in white as well. Looking for that takes a moment: make it once
/// and keep it.
#[derive(Clone)]
pub enum AppIcon {
    Picture {
        light: Arc<RenderImage>,
        dark: Arc<RenderImage>,
    },
    /// It has no picture yet.
    Letter(SharedString),
    /// Not an app, but a way to one.
    Sign(Sign),
}

impl AppIcon {
    pub fn new(image: RgbaImage) -> Self {
        Self::drawn(to_render(image))
    }

    /// From a picture the renderer has already.
    pub fn drawn(light: Arc<RenderImage>) -> Self {
        /// The brightest a channel may be, and how solid a pixel has to be
        /// to count.
        const BLACK: u8 = 64;
        const SEEN: u8 = 128;
        let bytes = light.as_bytes(0).unwrap_or_default();
        let pixels = bytes.as_chunks::<4>().0;
        let alone = pixels
            .iter()
            .filter(|p| p[3] > SEEN)
            .all(|[a, b, c, _]| *a.max(b).max(c) < BLACK);
        let white = alone.then(|| {
            let bytes = pixels
                .iter()
                .flat_map(|p| [u8::MAX, u8::MAX, u8::MAX, p[3]]);
            let side = light.size(0);
            RgbaImage::from_raw(side.width.0 as u32, side.height.0 as u32, bytes.collect())
        });
        let dark = match white.flatten() {
            Some(white) => Arc::new(RenderImage::new(vec![Frame::new(white)])),
            None => light.clone(),
        };
        Self::Picture { light, dark }
    }
}

/// A site that belongs to you, as its own icon on a quiet ground.
#[derive(IntoElement)]
pub struct AppTile {
    id: ElementId,
    name: Option<SharedString>,
    icon: AppIcon,
    width: Option<Pixels>,
    height: Pixels,
    icon_size: Pixels,
    held: Held,
    open: bool,
    running: bool,
    news: bool,
    ticked: Option<bool>,
    corner: Pixels,
    press: Option<Handler>,
}

impl AppTile {
    pub fn pointer(mut self, pointer: Pointer) -> Self {
        self.held.pointer = Some(pointer);
        self
    }
    pub fn new(id: impl Into<ElementId>, icon: AppIcon) -> Self {
        Self {
            id: id.into(),
            name: None,
            icon,
            width: None,
            height: size::control_l(),
            icon_size: size::icon_m(),
            held: Held::default(),
            open: false,
            running: false,
            news: false,
            ticked: None,
            corner: radius::groove(),
            press: None,
        }
    }
    /// What it is called, for help and for those who listen.
    pub fn name(mut self, name: impl Into<SharedString>) -> Self {
        self.name = Some(name.into());
        self
    }
    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }
    /// Takes the width it is given instead of being square.
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = Some(width);
        self
    }
    /// As it stands at the foot of the sidebar.
    pub fn pinned(mut self) -> Self {
        self.icon_size = size::icon_l();
        self
    }
    /// The size apps are chosen at.
    pub fn large(mut self) -> Self {
        self.height = size::app();
        self.icon_size = size::app_icon();
        self.corner = radius::window();
        self
    }
    /// One of many to choose from, and whether it is chosen.
    pub fn ticked(mut self, ticked: bool) -> Self {
        self.ticked = Some(ticked);
        self.open = ticked;
        self
    }
    /// The app is what fills the window now.
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }
    pub fn running(mut self, running: bool) -> Self {
        self.running = running;
        self
    }
    /// Something new in it.
    pub fn news(mut self, news: bool) -> Self {
        self.news = news;
        self
    }
}

/// An app's icon by itself, this large.
pub(super) fn pictured(icon: AppIcon, side: Pixels, look: &Look) -> AnyElement {
    match icon {
        AppIcon::Picture { light, dark } => img(if look.is_dark() { dark } else { light })
            .size(side)
            .rounded(side * 0.22)
            .into_any_element(),
        AppIcon::Letter(name) => letter(&name, side, look)
            .text_size(side * LETTER)
            .into_any_element(),
        AppIcon::Sign(sign) => Glyph::new(sign)
            .size(size::icon_l())
            .color(look.ink.secondary)
            .into_any_element(),
    }
}

impl RenderOnce for AppTile {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, self.held, window, cx);
        let warm = touch.warm(window, cx);
        let raised = look.sidebar_pieces == Pieces::Raised;
        let (fill, piece) = (&look.fill, &look.raised);
        let (away, open, over, down) = if raised {
            let (on, over) = (piece.tile_on, piece.tile_hover);
            let over = if self.open { on } else { over };
            (piece.tile, on, over, piece.tile_pressed)
        } else {
            let (over, down) = (fill.quiet_hover, fill.quiet_pressed);
            (fill.quiet, fill.quiet_on, over, down)
        };
        let tone = warm.tone(if self.open { open } else { away }, over, down);
        let edge = raised.then(|| {
            let edge = look.edge(Relief::Raised, Reach::Control);
            let lit = edge.gain(look.edge.hover_gain);
            let rest = edge.gain(look.edge.panel_gain);
            let sunken = look.edge(Relief::Sunken, Reach::Control);
            warm.edge(if self.open { lit } else { rest }, lit, sunken)
        });
        let el = div()
            .id(self.id)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(self.width.unwrap_or(self.height))
            .h(self.height)
            .rounded(self.corner)
            .bg(tone)
            .when(raised && !warm.down && !self.open, |el| {
                el.shadow(look.shadow(look.slip_depth()))
            })
            .when_some(edge, |el, edge| el.lit(self.corner, edge))
            .child(pictured(self.icon, self.icon_size, &look))
            .when(self.running, |el| {
                el.child(
                    div()
                        .absolute()
                        .bottom(space::s2())
                        .w(space::s8())
                        .h(space::s2())
                        .rounded_full()
                        .bg(if self.open {
                            look.ink.primary
                        } else {
                            look.ink.secondary
                        }),
                )
            })
            .when(self.news, |el| {
                el.child(
                    div()
                        .absolute()
                        .top(space::s4())
                        .right(space::s4())
                        .child(Dot(Tone::Plain)),
                )
            })
            .when(self.ticked == Some(true), |el| {
                el.child(
                    div()
                        .absolute()
                        .top(space::s6())
                        .right(space::s6())
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(size::key())
                        .rounded_full()
                        .bg(look.ink.primary)
                        .child(
                            Glyph::new(Sign::Tick)
                                .size(size::key_sign())
                                .color(look.tone.well),
                        ),
                )
            })
            .when(touch.shows_focus(window), |el| {
                el.child(focus_ring(self.corner, &look))
            })
            .when_some(self.name, |el, name| {
                el.role(if self.ticked.is_some() {
                    Role::CheckBox
                } else {
                    Role::Button
                })
                .when_some(self.ticked, |el, on| el.aria_toggled(on.into()))
                .when(self.running, |el| el.aria_toggled(self.open.into()))
                .aria_label(name.clone())
                .tooltip(move |_, cx| Tooltip::new(name.clone()).view(cx))
            });
        touch.wire(el, self.press)
    }
}
