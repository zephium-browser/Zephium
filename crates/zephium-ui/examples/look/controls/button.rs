use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, linear_color_stop, linear_gradient, px, App, Background, Div, ElementId, Hsla,
    InteractiveElement, IntoElement, ParentElement, Pixels, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, Styled, Window,
};

use super::menu::Tooltip;
use super::{held, Handler, Held, Pointer, RunMark, RunState, Touch, Typed};
use crate::glyph::{Glyph, Sign};
use crate::material::{focus_ring, Edge, Lit, Reach, Relief};
use crate::tokens::{opacity, size, space, text, ActiveLook, Buttons, Depth, Look, Step};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonKind {
    /// The one main action in a place, in ink.
    Main,
    /// A lit piece on whatever holds it.
    Usual,
    /// Words or an icon until the pointer comes.
    Bare,
    /// Can't be undone.
    Danger,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonSize {
    Small,
    Medium,
    Large,
}

impl ButtonSize {
    pub fn height(self) -> Pixels {
        match self {
            Self::Small => size::control_s(),
            Self::Medium => size::control_m(),
            Self::Large => size::control_l(),
        }
    }
    pub fn icon(self) -> Pixels {
        match self {
            Self::Small => size::icon_s(),
            Self::Medium => size::icon_m(),
            Self::Large => size::icon_l(),
        }
    }
    fn step(self) -> Step {
        match self {
            Self::Small => Step {
                weight: text::label().weight,
                ..text::small()
            },
            Self::Medium | Self::Large => text::label(),
        }
    }
    /// Words need more room at a round end than an icon does.
    fn pad(self, icon: bool) -> Pixels {
        let (by_icon, by_words) = match self {
            Self::Small => size::pad_s(),
            Self::Medium => size::pad_m(),
            Self::Large => size::pad_l(),
        };
        if icon {
            by_icon
        } else {
            by_words
        }
    }
    /// The ring that turns in it while it works.
    fn ring(self) -> Pixels {
        match self {
            Self::Small => size::ring_s(),
            Self::Medium | Self::Large => size::ring_m(),
        }
    }
    fn gap(self) -> Pixels {
        match self {
            Self::Small => size::gap_s(),
            Self::Medium | Self::Large => space::s6(),
        }
    }
}

/// How a button is painted in one state.
pub(super) struct Paint {
    pub fill: Background,
    pub edge: Option<Edge>,
    pub words: Hsla,
    pub sign: Hsla,
    pub depth: Depth,
}

/// What a button's words lie on.
pub(super) struct Ground {
    pub tone: Hsla,
    pub edge: Option<Edge>,
    pub depth: Depth,
}

/// The usual ground of everything that is pressed: a raised piece with a lit
/// edge, which sinks under the finger.
pub(super) fn ground(pointer: Pointer, on: bool, look: &Look) -> Ground {
    let fill = &look.fill;
    if look.buttons == Buttons::Quiet {
        return Ground {
            tone: match pointer {
                Pointer::Away if on => fill.quiet_on,
                Pointer::Away => fill.quiet,
                Pointer::Over => fill.quiet_hover,
                Pointer::Down => fill.quiet_pressed,
            },
            edge: None,
            depth: Depth::Level,
        };
    }
    let raised = look.edge(Relief::Raised, Reach::Control);
    let lit = raised.gain(look.edge.hover_gain);
    let (tone, edge, depth) = match pointer {
        Pointer::Away if on => (fill.on, lit, Depth::Level),
        Pointer::Away => (fill.rest, raised, Depth::Control),
        Pointer::Over => (fill.hover, lit, Depth::Control),
        Pointer::Down => (
            fill.pressed,
            look.edge(Relief::Sunken, Reach::Control),
            Depth::Level,
        ),
    };
    Ground {
        tone,
        edge: Some(edge),
        depth,
    }
}

pub(super) fn paint(kind: ButtonKind, pointer: Pointer, on: bool, look: &Look) -> Paint {
    let (fill, ink) = (&look.fill, &look.ink);
    match kind {
        ButtonKind::Main => {
            let m = &look.main;
            let shade = |top: Hsla, bottom: Hsla| {
                linear_gradient(
                    180.,
                    linear_color_stop(top, 0.),
                    linear_color_stop(bottom, 1.),
                )
            };
            Paint {
                fill: match pointer {
                    Pointer::Away => shade(m.top, m.bottom),
                    Pointer::Over => shade(m.hover_top, m.hover_bottom),
                    Pointer::Down => m.pressed.into(),
                },
                edge: (pointer != Pointer::Down).then(|| look.main_edge()),
                words: ink.on_ink,
                sign: ink.on_ink,
                depth: if pointer == Pointer::Down {
                    Depth::Level
                } else {
                    Depth::Control
                },
            }
        }
        ButtonKind::Usual | ButtonKind::Danger => {
            let danger = kind == ButtonKind::Danger;
            let words = if danger {
                look.status.bad.text
            } else {
                ink.primary
            };
            let ground = ground(pointer, on, look);
            let tone = match pointer {
                Pointer::Over if danger => ground.tone.blend(look.status.bad.wash),
                _ => ground.tone,
            };
            Paint {
                fill: tone.into(),
                edge: ground.edge,
                words,
                sign: if danger || on || pointer != Pointer::Away {
                    words
                } else {
                    ink.secondary
                },
                depth: ground.depth,
            }
        }
        ButtonKind::Bare => Paint {
            fill: match pointer {
                Pointer::Away if on => fill.quiet_on,
                Pointer::Away => gpui::transparent_black(),
                Pointer::Over => fill.quiet,
                Pointer::Down => fill.quiet_pressed,
            }
            .into(),
            edge: None,
            words: if pointer == Pointer::Away && !on {
                ink.secondary
            } else {
                ink.primary
            },
            sign: if pointer == Pointer::Away && !on {
                ink.secondary
            } else {
                ink.primary
            },
            depth: Depth::Level,
        },
    }
}

/// A capsule with words, an icon, or both.
#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    name: SharedString,
    words: bool,
    sign: Option<Sign>,
    kind: ButtonKind,
    size: ButtonSize,
    keys: Option<SharedString>,
    /// The keys shown in its help, for a button without words.
    help_keys: Option<SharedString>,
    on: bool,
    /// Seconds into its work, while it works.
    busy: Option<f32>,
    held: Held,
    press: Option<Handler>,
}

held!(Button);

impl Button {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            words: true,
            sign: None,
            kind: ButtonKind::Usual,
            size: ButtonSize::Medium,
            keys: None,
            help_keys: None,
            on: false,
            busy: None,
            held: Held::default(),
            press: None,
        }
    }

    /// A round button that shows only an icon; `name` is read aloud and shown
    /// in its tooltip.
    pub fn icon(id: impl Into<ElementId>, sign: Sign, name: impl Into<SharedString>) -> Self {
        Self {
            words: false,
            sign: Some(sign),
            kind: ButtonKind::Bare,
            ..Self::new(id, name)
        }
    }

    pub fn kind(mut self, kind: ButtonKind) -> Self {
        self.kind = kind;
        self
    }
    pub fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }
    pub fn sign(mut self, sign: Sign) -> Self {
        self.sign = Some(sign);
        self
    }
    pub fn keys(mut self, keys: impl Into<SharedString>) -> Self {
        self.keys = Some(keys.into());
        self
    }
    pub fn help_keys(mut self, keys: impl Into<SharedString>) -> Self {
        self.help_keys = Some(keys.into());
        self
    }
    /// Held down, for a button that stays on.
    pub fn on(mut self, on: bool) -> Self {
        self.on = on;
        self
    }
    /// Works: a small ring turns in it, `seconds` into the work.
    pub fn busy(mut self, seconds: Option<f32>) -> Self {
        self.busy = seconds;
        self
    }
    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, self.held, window, cx);
        let pointer = touch.pointer(cx);
        let mut paint = paint(self.kind, pointer, self.on, &look);
        let h = self.size.height();
        let round = h / 2.;
        let has_sign = self.sign.is_some();
        // A small ring takes the place of the icon, or of the words where they
        // stand alone. The button stays as wide as it is.
        let ring = self.busy.map(|seconds| {
            RunMark::new(RunState::Working(seconds))
                .size(self.size.ring())
                .ink(paint.words)
        });
        if ring.is_some() {
            let left = if has_sign { opacity::busy_words() } else { 0. };
            paint.words = paint.words.opacity(left);
        }
        let el = div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(self.name.clone())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(self.size.gap())
            .h(h)
            .when(!self.words, |el| el.w(h))
            .when(self.words, |el| {
                el.pl(self.size.pad(has_sign))
                    .pr(self.size.pad(self.keys.is_some()))
            })
            .rounded(round)
            .bg(paint.fill)
            .shadow(look.shadow(paint.depth))
            .step(self.size.step())
            .text_color(paint.words)
            .whitespace_nowrap()
            .when_some(paint.edge, |el, edge| el.lit(round, edge))
            .when(self.held.disabled, |el| el.opacity(opacity::disabled()))
            .map(|el| match (ring, self.sign) {
                (Some(ring), None) => el.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(ring),
                ),
                (Some(ring), Some(_)) => el.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(self.size.icon())
                        .child(ring),
                ),
                (None, Some(sign)) => {
                    el.child(Glyph::new(sign).size(self.size.icon()).color(paint.sign))
                }
                (None, None) => el,
            })
            .when(self.words, |el| el.child(self.name.clone()))
            .when_some(self.keys, |el, keys| {
                el.child(
                    div()
                        .ml(space::s2())
                        .step(text::caption())
                        .text_color(paint.words.opacity(0.6))
                        .child(keys),
                )
            })
            .when(touch.shows_focus(window), |el| {
                el.child(focus_ring(round, &look))
            });
        let help = (!self.words && !self.on).then(|| match self.help_keys {
            Some(keys) => Tooltip::new(self.name).keys(keys),
            None => Tooltip::new(self.name),
        });
        let el = el.when_some(help, |el, help| {
            el.tooltip(move |_, cx| help.clone().view(cx))
        });
        touch.wire(el, self.press.filter(|_| self.busy.is_none()))
    }
}

/// A button that opens a menu: what is chosen now, and a small arrow.
#[derive(IntoElement)]
pub struct MenuButton {
    id: ElementId,
    value: SharedString,
    sign: Option<Sign>,
    kind: ButtonKind,
    size: ButtonSize,
    open: bool,
    held: Held,
    press: Option<Handler>,
}

held!(MenuButton);

impl MenuButton {
    pub fn new(id: impl Into<ElementId>, value: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            value: value.into(),
            sign: None,
            kind: ButtonKind::Usual,
            size: ButtonSize::Medium,
            open: false,
            held: Held::default(),
            press: None,
        }
    }
    pub fn sign(mut self, sign: Sign) -> Self {
        self.sign = Some(sign);
        self
    }
    pub fn kind(mut self, kind: ButtonKind) -> Self {
        self.kind = kind;
        self
    }
    pub fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }
    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }
}

impl RenderOnce for MenuButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, self.held, window, cx);
        let pointer = if self.open {
            Pointer::Away
        } else {
            touch.pointer(cx)
        };
        let paint = paint(self.kind, pointer, self.open, &look);
        let h = self.size.height();
        let has_sign = self.sign.is_some();
        let el = div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(self.value.clone())
            .aria_expanded(self.open)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(self.size.gap())
            .h(h)
            .pl(self.size.pad(has_sign))
            .pr(space::s8())
            .rounded(h / 2.)
            .bg(paint.fill)
            .shadow(look.shadow(paint.depth))
            .step(self.size.step())
            .text_color(paint.words)
            .whitespace_nowrap()
            .when_some(paint.edge, |el, edge| el.lit(h / 2., edge))
            .when(self.held.disabled, |el| el.opacity(opacity::disabled()))
            .when_some(self.sign, |el, sign| {
                el.child(Glyph::new(sign).size(self.size.icon()).color(paint.sign))
            })
            .child(self.value)
            .child(
                Glyph::new(Sign::Down)
                    .size(size::icon_s())
                    .color(look.ink.tertiary),
            )
            .when(touch.shows_focus(window), |el| {
                el.child(focus_ring(h / 2., &look))
            });
        touch.wire(el, self.press)
    }
}

/// Two buttons in one capsule: the usual action, and the others.
#[derive(IntoElement)]
pub struct SplitButton {
    id: ElementId,
    name: SharedString,
    kind: ButtonKind,
    /// Draws the pointer on the arrow's half.
    on_more: bool,
    held: Held,
    press: Option<Handler>,
    more: Option<Handler>,
}

held!(SplitButton);

impl SplitButton {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            kind: ButtonKind::Usual,
            on_more: false,
            held: Held::default(),
            press: None,
            more: None,
        }
    }
    pub fn kind(mut self, kind: ButtonKind) -> Self {
        self.kind = kind;
        self
    }
    pub fn on_more(mut self, on_more: bool) -> Self {
        self.on_more = on_more;
        self
    }
    pub fn on_press(
        mut self,
        press: impl Fn(&mut Window, &mut App) + 'static,
        more: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.press = Some(Rc::new(press));
        self.more = Some(Rc::new(more));
        self
    }
}

impl RenderOnce for SplitButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let (first, second) = (
            Touch::new(&(self.id.clone(), "first").into(), self.held, window, cx),
            Touch::new(&(self.id.clone(), "second").into(), self.held, window, cx),
        );
        // In the gallery one half shows the pointer; alive, each has its own.
        let shown = |touch: &Touch, mine: bool, cx: &App| match self.held.pointer {
            Some(_) if !mine => Pointer::Away,
            _ => touch.pointer(cx),
        };
        let (a, b) = (
            shown(&first, !self.on_more, cx),
            shown(&second, self.on_more, cx),
        );
        let size = ButtonSize::Medium;
        let (h, round) = (size.height(), size.height() / 2.);
        let rest = paint(self.kind, Pointer::Away, false, &look);
        let whole = match (a, b) {
            (Pointer::Away, Pointer::Away) => rest,
            _ => Paint {
                edge: paint(self.kind, Pointer::Over, false, &look).edge,
                ..rest
            },
        };
        let half = |pointer: Pointer| -> (Hsla, Hsla) {
            let p = paint(
                if self.kind == ButtonKind::Main {
                    ButtonKind::Main
                } else {
                    ButtonKind::Usual
                },
                pointer,
                false,
                &look,
            );
            let wash = match (self.kind, pointer) {
                (_, Pointer::Away) => gpui::transparent_black(),
                (ButtonKind::Main, Pointer::Over) => look.ink.on_ink.opacity(0.08),
                (ButtonKind::Main, Pointer::Down) => look.ink.on_ink.opacity(0.16),
                (_, Pointer::Over) => look.fill.quiet,
                (_, Pointer::Down) => look.fill.quiet_pressed,
            };
            let words = if self.kind == ButtonKind::Main {
                p.words
            } else {
                look.ink.primary
            };
            (wash, words)
        };
        let (wash_a, words) = half(a);
        let (wash_b, _) = half(b);
        let part = |el: Div| {
            el.h_full()
                .flex()
                .items_center()
                .text_color(words)
                .relative()
        };
        let name = self.name.clone();
        let more_name: SharedString = format!("More ways: {name}").into();
        div()
            .flex()
            .flex_none()
            .h(h)
            .rounded(round)
            .bg(whole.fill)
            .shadow(look.shadow(whole.depth))
            .step(text::label())
            .whitespace_nowrap()
            .when_some(whole.edge, |el, edge| el.lit(round, edge))
            .when(self.held.disabled, |el| el.opacity(opacity::disabled()))
            .child(
                first.wire(
                    part(div())
                        .gap(size.gap())
                        .pl(size.pad(false))
                        .pr(space::s8())
                        .rounded_l(round)
                        .bg(wash_a)
                        .child(name.clone())
                        .when(first.shows_focus(window), |el| {
                            el.child(focus_ring(round, &look))
                        })
                        .id((self.id.clone(), "first-part"))
                        .role(Role::Button)
                        .aria_label(name),
                    self.press,
                ),
            )
            .child(
                div()
                    .flex_none()
                    .w(px(1.))
                    .my(space::s8())
                    .bg(words.opacity(0.16)),
            )
            .child(
                second.wire(
                    part(div())
                        .pl(space::s6())
                        .pr(space::s8())
                        .rounded_r(round)
                        .bg(wash_b)
                        .child(
                            Glyph::new(Sign::Down)
                                .size(size::icon_s())
                                .color(words.opacity(0.7)),
                        )
                        .id((self.id, "second-part"))
                        .role(Role::Button)
                        .aria_label(more_name),
                    self.more,
                ),
            )
    }
}
