//! Amounts against each other, longest reading first: their names, a thin
//! bar from one shared start, and the amount itself at its end.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, relative, App, InteractiveElement as _, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, Window,
};

use super::{fresh, words, Cite, Fresh, Scale, Trace};
use crate::parts::Typed as _;
use crate::tokens::{line, radius, space, text, ActiveLook};

#[derive(Clone)]
pub struct Bar {
    pub name: SharedString,
    /// The amount as it is read.
    pub value: SharedString,
    /// Its length now, which may be on its way to another.
    pub long: f32,
    pub source: Option<Cite>,
    /// The one the answer picks.
    pub picked: bool,
    pub new: Fresh,
}

#[derive(IntoElement)]
pub struct Bars {
    pub id: u16,
    pub bars: Vec<Bar>,
    /// What the amounts are, in words.
    pub unit: SharedString,
    /// Lines closer together, where several of these stand on one sheet.
    pub dense: bool,
    pub trace: Trace,
    pub scale: Scale,
}

/// Figures stand under each other here, each as wide as the widest.
fn evened(value: &str) -> String {
    value.replace(|c: char| c.is_ascii_digit(), "0")
}

/// How high a line is, and how thick what lies in it.
const ROOMY: (f32, f32) = (34., 10.);
const DENSE: (f32, f32) = (24., 8.);

impl RenderOnce for Bars {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let (row, thick) = if self.dense { DENSE } else { ROOMY };
        let longs = || self.bars.iter().map(|b| b.long);
        let (low, high) = (longs().fold(0f32, f32::min), longs().fold(0f32, f32::max));
        let span = (high - low).max(f32::EPSILON);
        let zero = -low / span;
        let names = self
            .bars
            .iter()
            .map(|b| super::wide(&b.name, text::label(), cx));
        let names = names.fold(72f32, f32::max).min(220.).ceil() + 1.;
        let values = self
            .bars
            .iter()
            .map(|b| super::wide(&evened(&b.value), text::label(), cx));
        let values = values.fold(43f32, f32::max).min(180.).ceil() + 1.;
        let any = self.bars.iter().any(|b| b.picked);
        let trace = self.trace;
        div()
            .flex()
            .flex_col()
            .when(!self.unit.is_empty(), |el| {
                el.child(
                    words(self.unit, text::small(), 1, look.ink.tertiary, s).pb(s.of(space::s6())),
                )
            })
            .children(self.bars.into_iter().enumerate().map(|(i, bar)| {
                let lit = trace.is(bar.source);
                let (from, to) = if bar.long >= 0. {
                    (zero, zero + bar.long / span)
                } else {
                    (zero + bar.long / span, zero)
                };
                let strong = bar.picked || !any;
                let ink = if bar.long < 0. {
                    look.ink.tertiary
                } else if strong || lit {
                    look.ink.primary
                } else {
                    look.ink.primary.opacity(0.34)
                };
                let spoken = format!("{}: {}", bar.name, bar.value).into();
                let round = s.at(thick * 0.4);
                let el = div()
                    .id(("bar", (self.id as usize) << 8 | i))
                    .flex()
                    .items_center()
                    .h(s.at(row))
                    .gap(s.of(space::s12()))
                    .child(
                        words(
                            bar.name,
                            if bar.picked {
                                text::label()
                            } else {
                                text::body()
                            },
                            1,
                            if strong || lit {
                                look.ink.primary
                            } else {
                                look.ink.secondary
                            },
                            s,
                        )
                        .flex_none()
                        .w(s.at(names)),
                    )
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .h(s.at(thick))
                            .child(
                                div()
                                    .absolute()
                                    .top(-s.at((row - thick) / 2.))
                                    .bottom(-s.at((row - thick) / 2.))
                                    .left(relative(zero))
                                    .w(line::edge())
                                    .bg(look.link),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .top_0()
                                    .bottom_0()
                                    .left(relative(from))
                                    .w(relative((to - from).max(0.004)))
                                    .map(|el| {
                                        if bar.long < 0. {
                                            el.rounded_l(round)
                                        } else {
                                            el.rounded_r(round)
                                        }
                                    })
                                    .bg(ink),
                            ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .w(s.at(values))
                            .flex()
                            .justify_end()
                            .child(
                                words(
                                    bar.value,
                                    text::label(),
                                    1,
                                    if bar.long < 0. {
                                        look.ink.secondary
                                    } else {
                                        look.ink.primary
                                    },
                                    s,
                                )
                                .figures()
                                .rounded(s.of(radius::mark()))
                                .bg(fresh(bar.new, &look)),
                            ),
                    );
                trace.wire(el, bar.source, spoken, s.of(radius::mark()), &look)
            }))
    }
}
