use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, linear_color_stop, linear_gradient, px, App, Background, Bounds, Div, ElementId,
    Hsla, InteractiveElement, IntoElement, ParentElement, Pixels, Point, RenderOnce, Role,
    SharedString, StatefulInteractiveElement, Styled, Window,
};

use super::menu::Tooltip;
use super::{
    flyout, held, Handler, Held, OpensAt, Pointer, RunMark, RunState, Touch, Turning, Typed, Warm,
};
use crate::material::{focus_ring, Edge, Lit, Reach, Relief};
use crate::movement::Opening;
use crate::sign::{Glyph, Sign};
use crate::tokens::{
    motion, opacity, size, space, text, ActiveLook, Buttons, Depth, Look, Near, Step,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonKind {
    /// The one main action in a place, in ink.
    Main,
    /// A lit piece on whatever holds it.
    Usual,
    /// The second one beside the main one: a soft tone, hardly raised.
    Soft,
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
pub(super) fn ground(warm: Warm, on: bool, look: &Look) -> Ground {
    let fill = &look.fill;
    let quiet = look.buttons == Buttons::Quiet;
    let (away, over, down) = if quiet {
        (fill.quiet, fill.quiet_hover, fill.quiet_pressed)
    } else {
        (fill.rest, fill.hover, fill.pressed)
    };
    let away = match (on, quiet) {
        (false, _) => away,
        (true, true) => fill.quiet_on,
        (true, false) => fill.on,
    };
    let raised = look.edge(Relief::Raised, Reach::Control);
    let lit = raised.gain(look.edge.hover_gain);
    let sunken = look.edge(Relief::Sunken, Reach::Control);
    Ground {
        tone: warm.tone(away, over, down),
        edge: (!quiet).then(|| warm.edge(if on { lit } else { raised }, lit, sunken)),
        depth: if quiet || on || warm.down {
            Depth::Level
        } else {
            Depth::Control
        },
    }
}

pub(super) fn paint(kind: ButtonKind, warm: Warm, on: bool, look: &Look) -> Paint {
    let (fill, ink) = (&look.fill, &look.ink);
    let sign = warm.tone(
        if on { ink.primary } else { ink.secondary },
        ink.primary,
        ink.primary,
    );
    match kind {
        ButtonKind::Main => {
            let m = &look.main;
            let top = warm.tone(m.top, m.hover_top, m.pressed);
            let bottom = warm.tone(m.bottom, m.hover_bottom, m.pressed);
            Paint {
                fill: linear_gradient(
                    180.,
                    linear_color_stop(top, 0.),
                    linear_color_stop(bottom, 1.),
                ),
                edge: (!warm.down).then(|| look.main_edge()),
                words: ink.on_ink,
                sign: ink.on_ink,
                depth: if warm.down {
                    Depth::Level
                } else {
                    Depth::Control
                },
            }
        }
        ButtonKind::Usual => {
            let ground = ground(warm, on, look);
            Paint {
                fill: ground.tone.into(),
                edge: ground.edge,
                words: ink.primary,
                sign,
                depth: ground.depth,
            }
        }
        ButtonKind::Soft => Paint {
            fill: warm
                .tone(fill.quiet_hover, fill.quiet_on, fill.quiet)
                .into(),
            edge: (!warm.down).then(|| look.edge(Relief::Sheet, Reach::Control)),
            words: ink.primary,
            sign,
            depth: Depth::Level,
        },
        ButtonKind::Danger => {
            let ground = ground(warm, on, look);
            let wash = look.status.bad.wash;
            let wash = warm.tone(wash.opacity(0.), wash, wash.opacity(0.));
            Paint {
                fill: ground.tone.blend(wash).into(),
                edge: ground.edge,
                words: look.status.bad.text,
                sign: look.status.bad.text,
                depth: ground.depth,
            }
        }
        ButtonKind::Bare => Paint {
            fill: warm
                .tone(
                    if on {
                        fill.quiet_on
                    } else {
                        gpui::transparent_black()
                    },
                    fill.quiet,
                    fill.quiet_pressed,
                )
                .into(),
            edge: None,
            words: sign,
            sign,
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
    image: Option<std::sync::Arc<gpui::RenderImage>>,
    makers: Vec<crate::maker::Maker>,
    face: bool,
    kind: ButtonKind,
    size: ButtonSize,
    keys: Option<SharedString>,
    /// The keys that stand in the place of its words.
    instead: Option<SharedString>,
    /// The keys shown in its help, for a button without words.
    help_keys: Option<SharedString>,
    spoken: Option<SharedString>,
    on: bool,
    /// The light of its ring, while it works.
    busy: Option<Turning>,
    near: Near,
    held: Held,
    press: Option<Handler>,
    open: Option<OpensAt>,
    help: Option<SharedString>,
    help_above: bool,
    softly: bool,
    crossed: bool,
    warn_on_hover: bool,
}

held!(Button);

impl Button {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            words: true,
            sign: None,
            image: None,
            makers: vec![],
            face: false,
            kind: ButtonKind::Usual,
            size: ButtonSize::Medium,
            keys: None,
            instead: None,
            help_keys: None,
            spoken: None,
            on: false,
            busy: None,
            near: Near::HERE,
            held: Held::default(),
            press: None,
            open: None,
            help: None,
            help_above: false,
            softly: false,
            crossed: false,
            warn_on_hover: false,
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

    /// A decoded site or extension mark in place of the fallback sign.
    pub fn image(mut self, image: std::sync::Arc<gpui::RenderImage>) -> Self {
        self.image = Some(image);
        self
    }

    /// The mark of whoever made what it starts, in place of a sign.
    pub fn maker(mut self, maker: crate::maker::Maker) -> Self {
        self.makers = vec![maker];
        self
    }

    /// Several of them joined to one button.
    pub fn makers(mut self, makers: Vec<crate::maker::Maker>) -> Self {
        self.makers = makers;
        self
    }

    /// A face in place of the sign, as large as the button. What it is at is
    /// all it says, so nothing stands behind it.
    pub fn face(mut self, face: std::sync::Arc<gpui::RenderImage>) -> Self {
        self.face = true;
        self.image(face)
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
    /// While `held` its keys stand where its words are. It stays as wide.
    pub fn instead(mut self, keys: impl Into<SharedString>, held: bool) -> Self {
        self.instead = held.then(|| keys.into()).filter(|keys| !keys.is_empty());
        self
    }
    pub fn crossed(mut self, crossed: bool) -> Self {
        self.crossed = crossed;
        self
    }
    pub fn warn_on_hover(mut self) -> Self {
        self.warn_on_hover = true;
        self
    }
    pub fn help_keys(mut self, keys: impl Into<SharedString>) -> Self {
        self.help_keys = Some(keys.into());
        self
    }
    /// What it is called aloud, where its words alone don't say of what.
    pub fn spoken(mut self, spoken: impl Into<SharedString>) -> Self {
        self.spoken = Some(spoken.into());
        self
    }
    /// Held down, for a button that stays on.
    pub fn on(mut self, on: bool) -> Self {
        self.on = on;
        self
    }
    /// On the canvas, which may be nearer or further away.
    pub fn near(mut self, near: Near) -> Self {
        self.near = near;
        self
    }
    /// Works: a small ring turns in it, `seconds` into the work.
    pub fn busy(mut self, turning: Option<Turning>) -> Self {
        self.busy = turning;
        self
    }
    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }
    /// What its tooltip says, where its name is not enough. It shows while the
    /// button is held down too.
    pub fn help(mut self, words: impl Into<SharedString>) -> Self {
        self.help = Some(words.into());
        self
    }
    /// Its help stands over it, not at the pointer: it is at the window's foot.
    pub fn help_above(mut self) -> Self {
        self.help_above = true;
        self
    }
    /// A sign that changes comes in, rather than being there at once.
    pub fn softly(mut self) -> Self {
        self.softly = true;
        self
    }
    /// What it opens at a point, on the way down, in place of a press.
    pub fn on_open(
        mut self,
        open: impl Fn(Point<Pixels>, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.open = Some(Rc::new(open));
        self
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, self.held, window, cx);
        let warm = touch.warm(window, cx);
        let mut paint = paint(self.kind, warm, self.on && !self.face, &look);
        if self.warn_on_hover {
            paint.words = warm.tone(paint.words, look.status.bad.text, look.status.bad.text);
            paint.sign = warm.tone(paint.sign, look.status.bad.text, look.status.bad.text);
        }
        let near = self.near;
        let picture = near.of(match self.face {
            true => self.size.height() - space::s2(),
            false => self.size.icon(),
        });
        let h = near.of(self.size.height());
        let round = h / 2.;
        let has_sign = self.sign.is_some();
        let from = self
            .open
            .as_ref()
            .map(|_| flyout::opener(&self.id, window, cx));
        let seen = match self.sign {
            Some(sign) if self.softly => coming(&self.id, sign, window, cx),
            _ => 1.,
        };
        // A small ring takes the place of the icon, or of the words where they
        // stand alone. The button stays as wide as it is.
        let ring = self.busy.map(|turning| {
            RunMark::new(RunState::Working(turning))
                .size(near.of(self.size.ring()))
                .ink(paint.words)
        });
        if ring.is_some() {
            let left = if has_sign { opacity::busy_words() } else { 0. };
            paint.words = paint.words.opacity(left);
        }
        let el = div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(self.spoken.unwrap_or_else(|| self.name.clone()))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(near.of(self.size.gap()))
            .h(h)
            .when(!self.words && self.makers.len() < 2, |el| el.w(h))
            .when(!self.words && self.makers.len() > 1, |el| {
                el.px(crate::tokens::space::s4())
            })
            .when(self.words, |el| {
                el.pl(near.of(self.size.pad(has_sign)))
                    .pr(near.of(self.size.pad(self.keys.is_some())))
            })
            .rounded(round)
            .bg(paint.fill)
            .shadow(near.shadows(look.shadow(paint.depth)))
            .step(near.step(self.size.step()))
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
                        .size(near.of(self.size.icon()))
                        .child(ring),
                ),
                (None, _) if self.image.is_some() => {
                    el.children(self.image.map(|image| gpui::img(image).size(picture)))
                }
                (None, Some(sign)) if self.crossed => {
                    let side = near.of(self.size.icon());
                    let ink = look.ink.secondary;
                    el.child(super::row::crossed(
                        Glyph::new(sign).size(side).color(ink),
                        side,
                        ink,
                    ))
                }
                (None, Some(sign)) if self.makers.is_empty() => el.child(
                    Glyph::new(sign)
                        .size(near.of(self.size.icon()))
                        .color(paint.sign.opacity(seen)),
                ),
                (None, _) if self.makers.len() == 1 => {
                    el.children(self.makers.first().map(|maker| {
                        crate::maker::MakerMark::new(*maker)
                            .size(near.of(self.size.icon()))
                            .ink(paint.sign)
                    }))
                }
                (None, _) if !self.makers.is_empty() => {
                    // Round pieces, each a little over the one before it.
                    let side = h - crate::tokens::space::s8();
                    let over = side * 0.28;
                    let under = self.makers.len() - 1;
                    el.child(div().flex().items_center().children(
                        self.makers.iter().enumerate().map(|(i, maker)| {
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .justify_center()
                                .size(side)
                                .when(i < under, |el| el.mr(-over))
                                .bg(look.tone.raised)
                                .shadow(look.shadow(Depth::Control))
                                .child(
                                    crate::maker::MakerMark::new(*maker)
                                        .size(side * 0.62)
                                        .ink(paint.sign),
                                )
                                .lit(side / 2., look.edge(Relief::Raised, Reach::Control))
                        }),
                    ))
                }
                (None, _) => el,
            })
            .when(self.words, |el| match self.instead {
                None => el.child(self.name.clone()),
                Some(keys) => el.child(div().opacity(0.).child(self.name.clone())).child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(keys),
                ),
            })
            .when_some(self.keys, |el, keys| {
                el.child(
                    div()
                        .ml(near.of(space::s2()))
                        .step(near.step(text::caption()))
                        .text_color(paint.words.opacity(0.6))
                        .map(|el| match Sign::of_key(&keys) {
                            Some(sign) => el.child(
                                Glyph::new(sign)
                                    .size(near.of(size::key_sign()))
                                    .color(paint.words.opacity(0.6)),
                            ),
                            None => el.child(keys),
                        }),
                )
            })
            .when(touch.shows_focus(window), |el| {
                el.child(focus_ring(round, &look))
            });
        let usual = !self.on && (!self.words || self.help_keys.is_some());
        let help = self.help.or_else(|| usual.then_some(self.name));
        let help = help.map(|words| match self.help_keys {
            Some(keys) => Tooltip::new(words).keys(keys),
            None => Tooltip::new(words),
        });
        let el = match help {
            Some(help) => helped(el, help, self.help_above),
            None => el,
        };
        match (self.open, from) {
            (Some(open), Some((spot, records))) => touch.opens(el.child(records), spot, open),
            _ => touch.wire(el, self.press.filter(|_| self.busy.is_none())),
        }
    }
}

/// Gives `el` its help, at the pointer or over itself.
fn helped<E: ParentElement + StatefulInteractiveElement>(el: E, help: Tooltip, above: bool) -> E {
    if !above {
        return el.tooltip(move |_, cx| help.clone().view(cx));
    }
    let at = Rc::new(Cell::new(Bounds::default()));
    let records = canvas(
        {
            let at = at.clone();
            move |bounds, _, _| at.set(bounds)
        },
        |_, _, _, _| (),
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full();
    el.child(records)
        .tooltip(move |window, cx| help.clone().above(at.get(), window).view(cx))
}

/// How much of a sign is seen that has taken another's place.
fn coming(id: &ElementId, sign: Sign, window: &mut Window, cx: &mut App) -> f32 {
    let state = window.use_keyed_state((id.clone(), "sign"), cx, |_, _| {
        let opening = Opening::new(motion::menu_seen(), motion::menu_close());
        (sign, opening.opened())
    });
    let reduce = cx.look().reduce_motion;
    let now = cx.background_executor().now();
    let (seen, moving) = state.update(cx, |(had, opening), _| {
        if *had != sign {
            *had = sign;
            opening.jump(false);
            opening.turn(true, reduce);
        }
        let moving = opening.step(now);
        (opening.part(), moving)
    });
    if moving {
        window.request_animation_frame();
    }
    seen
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
    help: Option<SharedString>,
    help_above: bool,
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
            help: None,
            help_above: false,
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
    /// What it chooses, for a tooltip while its menu is away.
    pub fn help(mut self, words: impl Into<SharedString>) -> Self {
        self.help = Some(words.into());
        self
    }
    /// Its help stands over it: it is at the window's foot.
    pub fn help_above(mut self) -> Self {
        self.help_above = true;
        self
    }
}

impl RenderOnce for MenuButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, self.held, window, cx);
        let warm = if self.open {
            Pointer::Away.into()
        } else {
            touch.warm(window, cx)
        };
        let paint = paint(self.kind, warm, self.open, &look);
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
            })
            .map(|el| match self.help.filter(|_| !self.open) {
                Some(words) => helped(el, Tooltip::new(words), self.help_above),
                None => el,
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
        let mut shown = |touch: &Touch, mine: bool| match self.held.pointer {
            Some(_) if !mine => Pointer::Away.into(),
            _ => touch.warm(window, cx),
        };
        let (a, b) = (shown(&first, !self.on_more), shown(&second, self.on_more));
        let size = ButtonSize::Medium;
        let (h, round) = (size.height(), size.height() / 2.);
        // The edge is one, and warms with either half.
        let heat = a.heat.max(b.heat);
        let whole = Paint {
            edge: paint(self.kind, Warm { down: false, heat }, false, &look).edge,
            ..paint(self.kind, Pointer::Away.into(), false, &look)
        };
        let (words, over, down) = if self.kind == ButtonKind::Main {
            let ink = look.ink.on_ink;
            (ink, ink.opacity(0.08), ink.opacity(0.16))
        } else {
            (look.ink.primary, look.fill.quiet, look.fill.quiet_pressed)
        };
        let wash = |warm: Warm| warm.tone(over.opacity(0.), over, down);
        let (wash_a, wash_b) = (wash(a), wash(b));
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
