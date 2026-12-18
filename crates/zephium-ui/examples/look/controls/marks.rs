//! Small marks: states, counts, keys, people and apps.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, fill, img, point, px, relative, size as area, App, Background, Bounds, Hsla,
    IntoElement, ParentElement, Pixels, RenderImage, RenderOnce, SharedString, Styled, Window,
};

use image::{Frame, RgbaImage};

use super::{Pointer, Typed};
use crate::glyph::{Glyph, Sign};
use crate::material::{Edge, Lit, Outline, Reach, Relief};
use crate::motion;
use crate::tokens::{light, line, radius, size, space, text, ActiveLook, Look};

/// What a colour says. Neutral unless there is something to say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Accent,
    Good,
    Wait,
    Bad,
}

impl Tone {
    /// The wash, the words and the dot of this tone.
    fn inks(self, look: &Look) -> (Hsla, Hsla, Hsla) {
        let t = match self {
            Self::Plain => return (look.fill.chosen, look.ink.secondary, look.ink.tertiary),
            Self::Accent => look.accent,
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
            .gap(size::GAP_S)
            .h(size::BADGE)
            .px(size::BADGE_PAD)
            .rounded(radius::BADGE)
            .bg(wash)
            .step(text::CAPTION)
            .text_color(words)
            .whitespace_nowrap()
            .when(self.dot, |el| {
                el.child(div().size(size::DOT).rounded_full().bg(dot))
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
        div().flex_none().size(size::DOT).rounded_full().bg(dot)
    }
}

/// What is written on a key.
enum Cap {
    Sign(Sign),
    Word(String),
}

/// The caps of `keys`. Signs stand alone; a named key like "Tab" is one word.
fn caps(keys: &str) -> Vec<Cap> {
    let mut caps = Vec::new();
    let mut word = false;
    for c in keys.chars() {
        let letter = c.is_ascii_alphanumeric();
        match (Sign::key(c), caps.last_mut()) {
            (Some(sign), _) => caps.push(Cap::Sign(sign)),
            (None, Some(Cap::Word(cap))) if letter && word => cap.push(c),
            _ => caps.push(Cap::Word(c.into())),
        }
        word = letter;
    }
    caps
}

/// Keys as bare signs and words, for use inside a button.
pub fn bare_keys(keys: &str, ink: Hsla) -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(space::S2)
        .step(text::CAPTION)
        .text_color(ink)
        .children(caps(keys).into_iter().map(move |cap| {
            match cap {
                Cap::Sign(sign) => Glyph::new(sign)
                    .size(size::KEY_SIGN)
                    .color(ink)
                    .into_any_element(),
                Cap::Word(word) => word.into_any_element(),
            }
        }))
}

/// The keys that do the same, one cap for each.
#[derive(IntoElement)]
pub struct KeyHint(pub SharedString);

impl RenderOnce for KeyHint {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        div()
            .flex()
            .flex_none()
            .gap(space::S2)
            .children(caps(&self.0).into_iter().map(move |cap| {
                let (pad, cap) = match cap {
                    Cap::Sign(sign) => (
                        px(0.),
                        Glyph::new(sign).size(size::KEY_SIGN).into_any_element(),
                    ),
                    Cap::Word(word) => (space::S4, word.into_any_element()),
                };
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .h(size::KEY)
                    .min_w(size::KEY)
                    .px(pad)
                    .bg(look.fill.rest)
                    .step(text::CAPTION)
                    .text_color(look.ink.secondary)
                    .lit(
                        radius::MARK,
                        look.edge(Relief::Level, Reach::Control)
                            .gain(look.edge.panel_gain),
                    )
                    .child(cap)
            }))
    }
}

/// Where an agent's work stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RunState {
    Starting,
    /// Seconds into its work; the light goes around the ring.
    Working(f32),
    Waiting,
    Stopped,
    Failed,
    Done,
}

impl RunState {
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
}

impl RunMark {
    pub fn new(state: RunState) -> Self {
        Self {
            state,
            size: size::MARK,
        }
    }
    pub fn size(mut self, size: Pixels) -> Self {
        self.size = size;
        self
    }
}

impl RenderOnce for RunMark {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let state = self.state;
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
                                ring.paint(&Edge::closed(look.ink.faint, line::MARK), window)
                            }
                            RunState::Working(seconds) => ring.paint(
                                &Edge::travelling(
                                    look.ink.primary,
                                    light::AROUND,
                                    line::MARK,
                                    motion::turning(seconds),
                                ),
                                window,
                            ),
                            RunState::Waiting => {
                                ring.paint(&Edge::closed(solid, line::MARK), window);
                                let dot = middle(round);
                                window.paint_quad(fill(dot, solid).corner_radii(round));
                            }
                            RunState::Stopped => {
                                ring.paint(&Edge::closed(look.ink.tertiary, line::MARK), window);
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
            .when_some(glyph, |el, glyph| {
                el.child(Glyph::new(glyph).size(self.size * 0.78).color(words))
            })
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
                let t = (seconds / light::TURN).fract();
                (
                    (t * 1.3 - 0.3).max(0.),
                    (t * 1.3).min(1.) - (t * 1.3 - 0.3).max(0.),
                )
            }
        };
        div()
            .relative()
            .w_full()
            .h(space::S4)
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

/// A person, by picture or first letter.
#[derive(IntoElement)]
pub struct Avatar {
    name: SharedString,
    size: Pixels,
}

impl Avatar {
    pub fn new(name: impl Into<SharedString>) -> Self {
        Self {
            name: name.into(),
            size: size::CONTROL_S,
        }
    }
    pub fn size(mut self, size: Pixels) -> Self {
        self.size = size;
        self
    }
}

impl RenderOnce for Avatar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let first: String = self
            .name
            .chars()
            .take(1)
            .flat_map(char::to_uppercase)
            .collect();
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(self.size)
            .bg(look.fill.slab)
            .step(text::CAPTION)
            .text_color(look.ink.primary)
            .lit(self.size / 2., look.edge(Relief::Raised, Reach::Control))
            .child(first)
    }
}

/// A picture in the order the renderer wants its bytes.
pub fn to_render(mut image: RgbaImage) -> Arc<RenderImage> {
    for pixel in image.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Arc::new(RenderImage::new(vec![Frame::new(image)]))
}

/// A site's icon. One drawn in black alone can't be seen in the dark, so it
/// is kept in white as well.
#[derive(Clone)]
pub struct AppIcon {
    light: Arc<RenderImage>,
    dark: Arc<RenderImage>,
}

impl AppIcon {
    pub fn new(image: RgbaImage) -> Self {
        /// The brightest a channel may be, and the most channels may differ.
        const BLACK: u8 = 64;
        const SEEN: u8 = 128;
        let alone = image.pixels().filter(|p| p.0[3] > SEEN).all(|p| {
            let [r, g, b, _] = p.0;
            r.max(g).max(b) < BLACK
        });
        let light = to_render(image.clone());
        let dark = if alone {
            let mut white = image;
            for pixel in white.pixels_mut() {
                pixel.0 = [u8::MAX, u8::MAX, u8::MAX, pixel.0[3]];
            }
            to_render(white)
        } else {
            light.clone()
        };
        Self { light, dark }
    }
}

/// A site that belongs to you, as its own icon on a piece of the panel.
#[derive(IntoElement)]
pub struct AppTile {
    icon: AppIcon,
    width: Option<Pixels>,
    height: Pixels,
    icon_size: Pixels,
    pointer: Pointer,
    open: bool,
    news: bool,
}

impl AppTile {
    pub fn new(icon: AppIcon) -> Self {
        Self {
            icon,
            width: None,
            height: size::CONTROL_L,
            icon_size: size::ICON_M,
            pointer: Pointer::Away,
            open: false,
            news: false,
        }
    }
    pub fn pointer(mut self, pointer: Pointer) -> Self {
        self.pointer = pointer;
        self
    }
    /// Takes the width it is given instead of being square.
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = Some(width);
        self
    }
    /// The app is what fills the window now.
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }
    /// Something new in it.
    pub fn news(mut self, news: bool) -> Self {
        self.news = news;
        self
    }
}

impl RenderOnce for AppTile {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let raised = look.edge(Relief::Raised, Reach::Control);
        let (tone, edge): (Background, _) = match self.pointer {
            Pointer::Away if self.open => {
                (look.fill.hover.into(), raised.gain(look.edge.hover_gain))
            }
            Pointer::Away => (look.fill.rest.into(), raised.gain(look.edge.panel_gain)),
            Pointer::Over => (look.fill.hover.into(), raised.gain(look.edge.hover_gain)),
            Pointer::Down => (
                look.fill.pressed.into(),
                look.edge(Relief::Sunken, Reach::Control),
            ),
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(self.width.unwrap_or(self.height))
            .h(self.height)
            .bg(tone)
            .lit(radius::GROOVE, edge)
            .child(
                img(if look.is_dark() {
                    self.icon.dark
                } else {
                    self.icon.light
                })
                .size(self.icon_size)
                .rounded(self.icon_size * 0.22),
            )
            .when(self.news, |el| {
                el.child(
                    div()
                        .absolute()
                        .top(space::S6)
                        .right(space::S6)
                        .child(Dot(Tone::Accent)),
                )
            })
    }
}
