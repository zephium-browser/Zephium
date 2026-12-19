//! One thing read two ways: a time here and there, an amount in two units, a
//! journey from its start to its end. What was given stands back, and what
//! was asked for stands out.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, point, App, Bounds, Div, IntoElement, ParentElement, PathBuilder, Pixels,
    RenderOnce, SharedString, Styled, Window,
};

use super::{words, Scale};
use crate::material::edge_layer;
use crate::parts::card::pane_edge;
use crate::parts::found::ground_for;
use crate::parts::Typed as _;
use crate::sign::{Glyph, Sign};
use crate::tokens::{line, size, space, text, ActiveLook, Look, Step};

/// One side of it.
#[derive(Clone, Default)]
pub struct Reading {
    /// The hour and minute, for a clock before the words.
    pub clock: Option<(u8, u8)>,
    pub large: SharedString,
    pub name: SharedString,
    pub note: SharedString,
}

#[derive(IntoElement)]
pub struct Pair {
    pub from: Reading,
    pub to: Reading,
    /// What the two have to do with each other, in words under them.
    pub about: SharedString,
    pub sign: Option<Sign>,
    /// Both ends matter alike, as on a journey.
    pub alike: bool,
    pub scale: Scale,
}

const CLOCK: f32 = 44.;

/// A clock as it hangs there: light by day and dark by night.
fn clock(hour: u8, minute: u8, look: &Look, s: Scale) -> impl IntoElement {
    let day = (6..18).contains(&hour);
    let hands = if day { gpui::black() } else { gpui::white() }.opacity(0.88);
    let side = s.at(CLOCK);
    div()
        .relative()
        .flex_none()
        .size(side)
        .rounded_full()
        .bg(ground_for(day))
        .child(
            canvas(
                |_, _, _| (),
                move |at: Bounds<Pixels>, _, window, _: &mut App| {
                    let (middle, round) = (at.center(), at.size.width / 2.);
                    let turn = std::f32::consts::TAU;
                    let short = (f32::from(hour % 12) + f32::from(minute) / 60.) / 12. * turn;
                    let long = f32::from(minute) / 60. * turn;
                    for (angle, reach, wide) in [(short, 0.46, 2.4), (long, 0.7, 1.8)] {
                        let mut hand = PathBuilder::stroke(s.at(wide));
                        hand.move_to(middle);
                        let (x, y) = (angle.sin(), -angle.cos());
                        hand.line_to(middle + point(round * reach * x, round * reach * y));
                        if let Ok(hand) = hand.build() {
                            window.paint_path(hand, hands);
                        }
                    }
                    let pin = s.at(2.2);
                    let pin = Bounds::new(middle - point(pin, pin), gpui::size(pin * 2., pin * 2.));
                    window.paint_quad(gpui::fill(pin, hands).corner_radii(pin.size.width / 2.));
                },
            )
            .absolute()
            .size_full(),
        )
        .child(edge_layer(side / 2., pane_edge(look)))
}

impl Reading {
    fn draw(self, strong: bool, step: Step, look: &Look, s: Scale) -> Div {
        let (ink, name) = if strong {
            (look.ink.primary, look.ink.primary)
        } else {
            (look.ink.secondary, look.ink.secondary)
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(s.of(space::s12()))
            .children(
                self.clock
                    .map(|(hour, minute)| clock(hour, minute, look, s)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(words(self.large, step, 1, ink, s).figures())
                    .child(words(self.name, text::label(), 1, name, s))
                    .when(!self.note.is_empty(), |el| {
                        el.child(words(self.note, text::small(), 1, look.ink.tertiary, s))
                    }),
            )
    }
}

impl RenderOnce for Pair {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let rule = || {
            div()
                .flex_1()
                .min_w(s.of(space::s12()))
                .h(line::link())
                .bg(look.link)
        };
        // Two clocks stand beside each other; a way leads from one end to
        // the other.
        let clocks = self.to.clock.is_some();
        let way = (!clocks).then(|| {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(s.of(space::s8()))
                .child(rule())
                .children(self.sign.map(|sign| {
                    Glyph::new(sign)
                        .size(s.of(size::icon_m()))
                        .color(look.ink.tertiary)
                }))
                .child(rule())
        });
        let step = if self.alike {
            text::heading()
        } else {
            text::display()
        };
        let half = |el: Div| if clocks { el.flex_1().min_w_0() } else { el };
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(s.of(space::s16()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(s.of(space::s16()))
                    .child(half(self.from.draw(self.alike, step, &look, s)))
                    .children(way)
                    .child(half(self.to.draw(true, step, &look, s))),
            )
            .when(!self.about.is_empty(), |el| {
                el.child(words(self.about, text::reading(), 2, look.ink.secondary, s))
            })
    }
}
