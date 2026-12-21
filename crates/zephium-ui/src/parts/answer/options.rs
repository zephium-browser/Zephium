//! Options in their order. One that no longer fits what the person set steps
//! back under the others.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, App, InteractiveElement as _, IntoElement, ParentElement, RenderOnce, SharedString,
    Styled, Window,
};

use super::{lifted, rule, words, Cite, Scale, Trace};
use crate::parts::found::{Pane, Still};
use crate::parts::Typed as _;
use crate::tokens::{line, opacity, radius, size, space, text, ActiveLook};

#[derive(Clone)]
pub struct Choice {
    pub name: SharedString,
    pub about: SharedString,
    pub picture: Still,
    pub values: Vec<SharedString>,
    /// Within what the person set.
    pub fits: bool,
    pub best: bool,
    pub source: Option<Cite>,
    /// How far down it is now.
    pub top: f32,
}

#[derive(IntoElement)]
pub struct Options {
    pub id: u16,
    pub heads: Vec<SharedString>,
    pub options: Vec<Choice>,
    /// How far down the line between those that fit and the rest is.
    pub cut: Option<f32>,
    pub height: f32,
    pub trace: Trace,
    pub scale: Scale,
}

impl Options {
    pub const ROW: f32 = 60.;
    /// The room the line between the two kinds takes.
    pub const CUT: f32 = 36.;
    const VALUE: f32 = 96.;
}

impl RenderOnce for Options {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let trace = self.trace;
        let none = !self.options.iter().any(|o| o.fits);
        let head = div()
            .flex()
            .gap(s.of(space::s12()))
            .pb(s.of(space::s4()))
            .child(div().flex_1())
            .children(self.heads.into_iter().map(|head| {
                words(head, text::body(), 1, look.ink.secondary, s)
                    .flex_none()
                    .w(s.at(Self::VALUE))
            }));
        let rows = self.options.into_iter().enumerate().map(|(i, o)| {
            let lit = trace.is(o.source);
            let corner = s.of(radius::row() + space::s2());
            let out = s.of(space::s12());
            let spoken = if o.best {
                format!("{}, best fit", o.name).into()
            } else {
                o.name.clone()
            };
            let el = div()
                .id(("option", (self.id as usize) << 8 | i))
                .absolute()
                .left(-out)
                .right(-out)
                .top(s.at(o.top))
                .h(s.at(Self::ROW))
                .px(out)
                .flex()
                .items_center()
                .gap(s.of(space::s12()))
                // Laid out with an edge of its own, so put by what holds it.
                .when(o.best, |el| {
                    el.child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .size_full()
                            .child(lifted(corner, &look)),
                    )
                })
                .when(lit && !o.best, |el| el.bg(look.fill.quiet))
                .when(!o.fits, |el| el.opacity(opacity::disabled().max(0.5)))
                .child({
                    let place = div().flex_none().size(s.at(40.));
                    if matches!(o.picture, Still::Ready { .. }) {
                        place.child(Pane {
                            still: o.picture,
                            corner: radius::badge(),
                            scale: s,
                        })
                    } else {
                        let initial = o.name.chars().find(|c| c.is_alphanumeric()).map_or_else(
                            || (i + 1).to_string(),
                            |c| c.to_ascii_uppercase().to_string(),
                        );
                        place
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(s.of(radius::badge()))
                            .bg(look.fill.quiet_on)
                            .child(words(initial, text::title(), 1, look.ink.primary, s))
                    }
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(s.of(space::s8()))
                                .child(words(o.name, text::title(), 1, look.ink.primary, s))
                                .when(o.best, |el| {
                                    el.child(
                                        div()
                                            .flex_none()
                                            .flex()
                                            .items_center()
                                            .h(s.of(size::badge()))
                                            .px(s.of(size::badge_pad()))
                                            .rounded(s.of(radius::badge()))
                                            .bg(look.fill.quiet_on)
                                            .child(words(
                                                "Best fit",
                                                text::caption(),
                                                1,
                                                look.ink.secondary,
                                                s,
                                            )),
                                    )
                                }),
                        )
                        .when(!o.about.is_empty(), |el| {
                            el.child(words(o.about, text::body(), 1, look.ink.secondary, s))
                        }),
                )
                .children(o.values.into_iter().map(|v| {
                    words(v, text::title(), 2, look.ink.primary, s)
                        .figures()
                        .flex_none()
                        .w(s.at(Self::VALUE))
                }));
            trace.wire(el, o.source, spoken, corner, &look)
        });
        div()
            .flex()
            .flex_col()
            .child(head)
            .when(none, |el| {
                el.child(
                    words(
                        "Nothing fits what you set",
                        text::reading(),
                        1,
                        look.ink.primary,
                        s,
                    )
                    .pb(s.of(space::s8())),
                )
            })
            .child(
                div()
                    .relative()
                    .h(s.at(self.height))
                    .children(self.cut.filter(|_| !none).map(|y| {
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .top(s.at(y))
                            .h(s.at(Self::CUT))
                            .flex()
                            .items_center()
                            .gap(s.of(space::s8()))
                            .child(words(
                                "Outside what you set",
                                text::small(),
                                1,
                                look.ink.secondary,
                                s,
                            ))
                            .child(div().flex_1().h(line::edge()).bg(rule(&look)))
                    }))
                    .children(rows),
            )
    }
}
