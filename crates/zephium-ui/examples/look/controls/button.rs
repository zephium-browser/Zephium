use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, linear_color_stop, linear_gradient, px, App, Background, Div, ElementId, Hsla,
    InteractiveElement, IntoElement, ParentElement, Pixels, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, Styled, Window,
};

use super::menu::Tooltip;
use super::{held, Handler, Held, Pointer, Touch, Typed};
use crate::glyph::{Glyph, Sign};
use crate::material::{focus_ring, Edge, Lit, Reach, Relief};
use crate::motion;
use crate::tokens::{size, space, text, ActiveLook, Depth, Look, Step, DISABLED};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonKind {
    /// The one main action in a place, in ink.
    Main,
    /// A piece of the panel with a lit edge.
    Normal,
    /// Words or an icon until the pointer comes.
    Quiet,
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
            Self::Small => size::CONTROL_S,
            Self::Medium => size::CONTROL_M,
            Self::Large => size::CONTROL_L,
        }
    }
    pub fn icon(self) -> Pixels {
        match self {
            Self::Small => size::ICON_S,
            Self::Medium => size::ICON_M,
            Self::Large => size::ICON_L,
        }
    }
    fn step(self) -> Step {
        match self {
            Self::Small => Step {
                weight: text::LABEL.weight,
                ..text::SMALL
            },
            Self::Medium | Self::Large => text::LABEL,
        }
    }
    /// Words need more room at a round end than an icon does.
    fn pad(self, icon: bool) -> Pixels {
        let (by_icon, by_words) = match self {
            Self::Small => size::PAD_S,
            Self::Medium => size::PAD_M,
            Self::Large => size::PAD_L,
        };
        if icon {
            by_icon
        } else {
            by_words
        }
    }
    fn gap(self) -> Pixels {
        match self {
            Self::Small => size::GAP_S,
            Self::Medium | Self::Large => space::S6,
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

pub(super) fn paint(kind: ButtonKind, pointer: Pointer, on: bool, look: &Look) -> Paint {
    let (fill, ink) = (&look.fill, &look.ink);
    let raised = look.edge(Relief::Raised, Reach::Control);
    let sunken = look.edge(Relief::Sunken, Reach::Control);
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
        ButtonKind::Normal | ButtonKind::Danger => {
            let words = if kind == ButtonKind::Danger {
                look.status.bad.text
            } else {
                ink.primary
            };
            let (tone, edge, depth) = match pointer {
                Pointer::Away if on => {
                    (fill.chosen, raised.gain(look.edge.hover_gain), Depth::Level)
                }
                Pointer::Away => (fill.rest, raised, Depth::Control),
                Pointer::Over => (
                    fill.hover,
                    raised.gain(look.edge.hover_gain),
                    Depth::Control,
                ),
                Pointer::Down => (fill.pressed, sunken, Depth::Level),
            };
            let tone = match (kind, pointer) {
                // Opaque, so its own shadow does not show through it.
                (ButtonKind::Danger, Pointer::Over) => look.tone.raised.blend(look.status.bad.wash),
                _ => tone,
            };
            Paint {
                fill: tone.into(),
                edge: Some(edge),
                words,
                sign: if kind == ButtonKind::Danger {
                    words
                } else if pointer == Pointer::Away {
                    ink.secondary
                } else {
                    ink.primary
                },
                depth: if look.is_dark() { Depth::Level } else { depth },
            }
        }
        ButtonKind::Quiet => Paint {
            fill: match pointer {
                Pointer::Away if on => fill.chosen,
                Pointer::Away => gpui::transparent_black(),
                Pointer::Over => fill.chosen,
                Pointer::Down => fill.pressed,
            }
            .into(),
            edge: (pointer == Pointer::Down).then_some(sunken),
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
            kind: ButtonKind::Normal,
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
            kind: ButtonKind::Quiet,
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
    /// Works: the light runs around its edge, `seconds` into the work.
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
        if let Some(seconds) = self.busy {
            let ink = if self.kind == ButtonKind::Main {
                look.ink.on_ink
            } else {
                look.ink.primary
            };
            paint.edge = Some(Edge::travelling(
                ink,
                0.12,
                crate::tokens::line::MARK,
                motion::turning(seconds),
            ));
            paint.words = paint.words.opacity(0.6);
        }
        let has_sign = self.sign.is_some();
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
            .when(self.held.disabled, |el| el.opacity(DISABLED))
            .when_some(self.sign, |el, sign| {
                el.child(Glyph::new(sign).size(self.size.icon()).color(paint.sign))
            })
            .when(self.words, |el| el.child(self.name.clone()))
            .when_some(self.keys, |el, keys| {
                el.child(
                    div()
                        .ml(space::S2)
                        .step(text::CAPTION)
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
            kind: ButtonKind::Normal,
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
            Pointer::Down
        } else {
            touch.pointer(cx)
        };
        let paint = paint(self.kind, pointer, false, &look);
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
            .pr(space::S8)
            .rounded(h / 2.)
            .bg(paint.fill)
            .shadow(look.shadow(paint.depth))
            .step(self.size.step())
            .text_color(paint.words)
            .whitespace_nowrap()
            .when_some(paint.edge, |el, edge| el.lit(h / 2., edge))
            .when(self.held.disabled, |el| el.opacity(DISABLED))
            .when_some(self.sign, |el, sign| {
                el.child(Glyph::new(sign).size(self.size.icon()).color(paint.sign))
            })
            .child(self.value)
            .child(
                Glyph::new(Sign::Down)
                    .size(size::ICON_S)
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
            kind: ButtonKind::Normal,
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
                    ButtonKind::Quiet
                },
                pointer,
                false,
                &look,
            );
            let wash = match (self.kind, pointer) {
                (_, Pointer::Away) => gpui::transparent_black(),
                (ButtonKind::Main, Pointer::Over) => look.ink.on_ink.opacity(0.08),
                (ButtonKind::Main, Pointer::Down) => look.ink.on_ink.opacity(0.16),
                (_, Pointer::Over) => look.fill.chosen,
                (_, Pointer::Down) => look.fill.pressed,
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
            .step(text::LABEL)
            .whitespace_nowrap()
            .when_some(whole.edge, |el, edge| el.lit(round, edge))
            .when(self.held.disabled, |el| el.opacity(DISABLED))
            .child(
                first.wire(
                    part(div())
                        .gap(size.gap())
                        .pl(size.pad(false))
                        .pr(space::S8)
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
                    .my(space::S8)
                    .bg(words.opacity(0.16)),
            )
            .child(
                second.wire(
                    part(div())
                        .pl(space::S6)
                        .pr(space::S8)
                        .rounded_r(round)
                        .bg(wash_b)
                        .child(
                            Glyph::new(Sign::Down)
                                .size(size::ICON_S)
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
