//! Where a thing to do is written: its words, and under them what is known of
//! it, each to press. What a press has to offer unfolds in the same piece.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, App, ElementId, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement, Pixels, Point, RenderOnce, Role, SharedString, StatefulInteractiveElement as _,
    Styled, Window,
};

use super::{flyout, Fold, Handler, Held, OpensAt, Tooltip, Touch, Typed as _};
use crate::material::{focus_ring, written, Lit as _, Reach, Relief};
use crate::sign::{Glyph, Sign};
use crate::tokens::{radius, size, space, text, ActiveLook as _, Depth};

/// One of what a task has or could have: quiet until it is known.
#[derive(IntoElement)]
pub struct Field {
    id: ElementId,
    name: SharedString,
    help: SharedString,
    sign: Sign,
    lead: Option<AnyElement>,
    plain: bool,
    known: bool,
    short: bool,
    gives: bool,
    on: bool,
    press: Option<Handler>,
    open: Option<OpensAt>,
}

impl Field {
    /// `help` says what it is, `name` what it has.
    pub fn new(
        id: impl Into<ElementId>,
        sign: Sign,
        help: impl Into<SharedString>,
        name: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            help: help.into(),
            sign,
            lead: None,
            plain: false,
            known: false,
            short: false,
            gives: false,
            on: false,
            press: None,
            open: None,
        }
    }
    /// What it has in a picture, in place of the sign.
    pub fn lead(mut self, lead: Option<AnyElement>) -> Self {
        self.lead = lead;
        self
    }
    /// Its name says enough without a sign.
    pub fn plain(mut self) -> Self {
        self.plain = true;
        self
    }
    pub fn known(mut self, known: bool) -> Self {
        self.known = known;
        self
    }
    /// Only its sign, where there is no room for its name.
    pub fn short(mut self, short: bool) -> Self {
        self.short = short;
        self
    }
    /// Its name is cut where the others need the room.
    pub fn gives(mut self) -> Self {
        self.gives = true;
        self
    }
    /// What it has to offer is unfolded.
    pub fn on(mut self, on: bool) -> Self {
        self.on = on;
        self
    }
    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }
    /// It opens a menu, on the way down.
    pub fn on_open(
        mut self,
        open: impl Fn(Point<Pixels>, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.open = Some(Rc::new(open));
        self
    }
}

impl RenderOnce for Field {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx);
        let warm = touch.warm(window, cx);
        let (fill, ink) = (look.fill, look.ink);
        let rest = match (self.on, self.known) {
            (true, _) => fill.quiet_on,
            (_, true) => fill.quiet_hover,
            _ => gpui::transparent_black(),
        };
        let words = if self.known || self.on {
            ink.primary
        } else {
            warm.tone(ink.tertiary, ink.secondary, ink.primary)
        };
        let sign = if self.known { ink.secondary } else { words };
        let round = size::control_s() / 2.;
        let from = self
            .open
            .as_ref()
            .map(|_| flyout::opener(&self.id, window, cx));
        let spoken = format!("{}: {}", self.help, self.name);
        let el = div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(spoken.clone())
            .aria_expanded(self.on)
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .gap(space::s6())
            .h(size::control_s())
            .min_w(size::control_s())
            .when(!self.gives, |el| el.flex_none())
            .rounded(round)
            .bg(warm.tone(rest, fill.quiet_on, fill.quiet_pressed))
            .step(text::small())
            .text_color(words)
            .children(match self.lead {
                Some(lead) => Some(div().flex_none().child(lead).into_any_element()),
                None if self.plain => None,
                None => Some(
                    Glyph::new(self.sign)
                        .size(size::icon_s())
                        .color(sign)
                        .into_any_element(),
                ),
            })
            .when(!self.short, |el| {
                el.pl(if self.plain { space::s8() } else { space::s6() })
                    .pr(space::s8())
                    .child(div().min_w_0().one_line().child(self.name.clone()))
            })
            .when(touch.shows_focus(window), |el| {
                el.child(focus_ring(round, &look))
            });
        let help = if self.short && self.known {
            spoken.into()
        } else {
            self.help
        };
        let el = el.tooltip(move |_, cx| Tooltip::new(help.clone()).view(cx));
        match (self.open, from) {
            (Some(open), Some((spot, records))) => touch.opens(el.child(records), spot, open),
            _ => touch.wire(el, self.press),
        }
    }
}

/// A line of what is known: its name, and what it is, to press and change.
#[derive(IntoElement)]
pub struct Fact {
    id: ElementId,
    name: SharedString,
    said: SharedString,
    lead: Option<AnyElement>,
    /// What was never said, but holds.
    quiet: bool,
    on: bool,
    open: OpensAt,
}

impl Fact {
    pub fn new(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        said: impl Into<SharedString>,
        open: impl Fn(Point<Pixels>, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            said: said.into(),
            lead: None,
            quiet: false,
            on: false,
            open: Rc::new(open),
        }
    }
    pub fn lead(mut self, lead: impl IntoElement) -> Self {
        self.lead = Some(lead.into_any_element());
        self
    }
    pub fn sign(self, sign: Sign, cx: &App) -> Self {
        let ink = cx.look().ink.secondary;
        self.lead(Glyph::new(sign).size(size::icon_s()).color(ink))
    }
    pub fn quiet(mut self, quiet: bool) -> Self {
        self.quiet = quiet;
        self
    }
    pub fn on(mut self, on: bool) -> Self {
        self.on = on;
        self
    }
    pub fn height() -> Pixels {
        size::row() - space::s2()
    }
}

impl RenderOnce for Fact {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx);
        let warm = touch.warm(window, cx);
        let (spot, records) = flyout::opener(&self.id, window, cx);
        let rest = if self.on {
            look.fill.quiet
        } else {
            gpui::transparent_black()
        };
        let el = div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(format!("{}: {}", self.name, self.said))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(Self::height())
            .px(space::s8())
            .rounded(radius::row())
            .bg(warm.tone(rest, look.fill.quiet, look.fill.quiet_pressed))
            .step(text::body())
            .child(
                div()
                    .flex_none()
                    .w(size::app())
                    .text_color(look.ink.tertiary)
                    .child(self.name),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(space::s8())
                    .figures()
                    .text_color(if self.quiet {
                        look.ink.tertiary
                    } else {
                        look.ink.primary
                    })
                    .children(self.lead.map(|lead| {
                        div()
                            .flex()
                            .flex_none()
                            .w(size::icon_s())
                            .justify_center()
                            .child(lead)
                    }))
                    .child(div().min_w_0().one_line().child(self.said)),
            )
            .when(touch.shows_focus(window), |el| {
                el.child(focus_ring(radius::row(), &look))
            })
            .child(records);
        touch.opens(el, spot, self.open)
    }
}

#[derive(IntoElement)]
pub struct Adding {
    id: ElementId,
    words: AnyElement,
    /// The keyboard is in it.
    writes: bool,
    fields: Vec<AnyElement>,
    end: Option<AnyElement>,
    /// What else is said, and what unfolds, with its height.
    below: Vec<AnyElement>,
    unfolds: Option<(bool, Pixels, AnyElement)>,
    focus: Option<Handler>,
}

impl Adding {
    pub fn new(id: impl Into<ElementId>, words: impl IntoElement) -> Self {
        Self {
            id: id.into(),
            words: words.into_any_element(),
            writes: false,
            fields: Vec::new(),
            end: None,
            below: Vec::new(),
            unfolds: None,
            focus: None,
        }
    }
    pub fn writes(mut self, writes: bool) -> Self {
        self.writes = writes;
        self
    }
    pub fn fields(mut self, fields: Vec<AnyElement>) -> Self {
        self.fields = fields;
        self
    }
    /// What stands at the end of the words.
    pub fn end(mut self, end: impl IntoElement) -> Self {
        self.end = Some(end.into_any_element());
        self
    }
    pub fn below(mut self, below: impl IntoElement) -> Self {
        self.below.push(below.into_any_element());
        self
    }
    pub fn unfolds(mut self, open: bool, height: Pixels, content: impl IntoElement) -> Self {
        self.unfolds = Some((open, height, content.into_any_element()));
        self
    }
    /// A press beside the words goes to them.
    pub fn on_focus(mut self, focus: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.focus = Some(Rc::new(focus));
        self
    }
}

impl RenderOnce for Adding {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx);
        let warm = touch.warm(window, cx);
        let edge = look.edge(Relief::Raised, Reach::Panel);
        let lit = edge.gain(look.edge.hover_gain);
        let edge = if self.writes {
            written(&look)
        } else {
            warm.edge(edge, lit, lit)
        };
        let tile = look.raised;
        let ground = if self.writes {
            tile.tile_hover
        } else {
            warm.tone(tile.tile, tile.tile_hover, tile.tile_hover)
        };
        let id = self.id.clone();
        let words = div()
            .flex()
            .items_end()
            .gap(space::s4())
            .pl(space::s12())
            .pr(space::s6())
            .pt(space::s8())
            .child(div().flex_1().min_w_0().py(space::s2()).child(self.words))
            .children(self.end);
        let el = div()
            .id(self.id)
            .flex()
            .flex_none()
            .flex_col()
            .bg(ground)
            .shadow(look.shadow(Depth::Control))
            .lit(radius::card(), edge)
            .child(words)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::s2())
                    .px(space::s6())
                    .pt(space::s4())
                    .pb(space::s6())
                    .children(self.fields),
            )
            .children(self.below)
            .children(self.unfolds.map(|(open, height, content)| {
                Fold::new((id, "unfolds"), open, height, vec![content])
            }))
            .when_some(self.focus, |el, focus| {
                el.cursor_text()
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| focus(window, cx))
            });
        touch.near(el)
    }
}
