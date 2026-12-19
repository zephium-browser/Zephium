//! What is known about a subject: papers, and figures over time.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, point, px, App, Bounds, Hsla, IntoElement, ParentElement, PathBuilder, Pixels,
    RenderOnce, SharedString, Styled, Window,
};

use super::entry::{dated, row, tick, Shelf, WHEN};
use super::{high, lines, say, Scale, Source};
use crate::parts::Typed as _;
use crate::tokens::{line, space, text, ActiveLook};

/// A paper: its year, its name and what it claims.
#[derive(IntoElement)]
pub struct Paper {
    pub year: SharedString,
    pub title: SharedString,
    pub claim: SharedString,
    pub source: Source,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl Paper {
    const CLAIM: usize = 3;
    pub fn height(title: &str, claim: &str, width: f32, cx: &App) -> f32 {
        let inside = width - WHEN;
        let claim = match lines(claim, text::body(), inside, Self::CLAIM, cx) {
            0 => 0.,
            n => high(text::body(), n) + 2.,
        };
        high(text::label(), lines(title, text::label(), inside, 2, cx))
            + claim
            + 4.
            + high(text::small(), 1)
    }
}

impl RenderOnce for Paper {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let marked = self.shelf.marked;
        row(self.shelf, &look, s)
            .child(
                div()
                    .size_full()
                    .flex()
                    .child(dated(self.year, &look, s))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(say(self.title, text::label(), 2, look.ink.primary, s))
                            .when(!self.claim.is_empty(), |el| {
                                el.child(div().pt(s.at(2.)).child(say(
                                    self.claim,
                                    text::body(),
                                    Self::CLAIM,
                                    look.ink.secondary,
                                    s,
                                )))
                            })
                            .child(div().pt(s.at(4.)).child(self.source.draw(&look, s))),
                    ),
            )
            .when(marked, |el| el.child(tick(&look, s)))
    }
}

/// A figure over time: where it stands, where it went.
#[derive(IntoElement)]
pub struct Series {
    pub name: SharedString,
    pub value: SharedString,
    /// The change over the whole line, and whether it is a gain.
    pub change: Option<(SharedString, bool)>,
    pub from: SharedString,
    pub to: SharedString,
    pub points: Vec<f32>,
    /// One line high, its course beside it, after a first one shown large.
    pub small: bool,
    pub shelf: Shelf,
    pub scale: Scale,
}

impl Series {
    const COURSE: f32 = 104.;
    pub fn height(small: bool) -> f32 {
        if small {
            high(text::small(), 1) + high(text::label(), 1) + 10.
        } else {
            198.
        }
    }
}

/// The line itself over a faint ground, its last point marked.
fn drawn(points: Vec<f32>, ink: Hsla, scale: Scale) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |b: Bounds<Pixels>, _, window, _: &mut App| {
            let (low, high) = points
                .iter()
                .fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(*v), h.max(*v)));
            if points.len() < 2 || !(high - low).is_finite() {
                return;
            }
            let span = (high - low).max(f32::EPSILON);
            let pad = f32::from(scale.at(4.));
            let (w, h) = (
                f32::from(b.size.width) - pad,
                f32::from(b.size.height) - pad * 2.,
            );
            let at = |i: usize| {
                point(
                    b.left() + px(w * i as f32 / (points.len() - 1) as f32),
                    b.top() + px(pad + h * (1. - (points[i] - low) / span)),
                )
            };
            let mut ground = PathBuilder::fill();
            ground.move_to(point(b.left(), b.bottom()));
            let mut path = PathBuilder::stroke(line::link() * 1.2);
            path.move_to(at(0));
            for i in 0..points.len() {
                ground.line_to(at(i));
                if i > 0 {
                    path.line_to(at(i));
                }
            }
            let last = at(points.len() - 1);
            ground.line_to(point(last.x, b.bottom()));
            ground.close();
            if let Ok(ground) = ground.build() {
                window.paint_path(ground, ink.opacity(0.07));
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, ink);
            }
            let r = scale.at(3.);
            let dot = Bounds::new(point(last.x - r, last.y - r), gpui::size(r * 2., r * 2.));
            window.paint_quad(gpui::fill(dot, ink).corner_radii(r));
        },
    )
    .size_full()
}

impl RenderOnce for Series {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let marked = self.shelf.marked;
        let end = |words| say(words, text::small(), 1, look.ink.tertiary, s).figures();
        let change = self.change.map(|(words, good)| {
            let tint = if good {
                look.status.good
            } else {
                look.status.bad
            };
            say(words, text::label(), 1, tint.text, s).figures()
        });
        if self.small {
            return row(self.shelf, &look, s)
                .child(
                    div()
                        .size_full()
                        .flex()
                        .items_center()
                        .gap(s.of(space::s12()))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(say(self.name, text::small(), 1, look.ink.secondary, s))
                                .child(
                                    div()
                                        .flex()
                                        .gap(s.of(space::s8()))
                                        .child(
                                            say(self.value, text::label(), 1, look.ink.primary, s)
                                                .figures(),
                                        )
                                        .children(change),
                                ),
                        )
                        .child(
                            div()
                                .flex_none()
                                .w(s.at(Self::COURSE))
                                .h_full()
                                .py(s.of(space::s4()))
                                .child(drawn(self.points, look.ink.secondary, s)),
                        ),
                )
                .when(marked, |el| el.child(tick(&look, s)));
        }
        row(self.shelf, &look, s)
            .child(
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .child(say(self.name, text::body(), 1, look.ink.secondary, s))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(s.of(space::s8()))
                            .child(
                                say(self.value, text::heading(), 1, look.ink.primary, s).figures(),
                            )
                            .children(change),
                    )
                    .child(div().flex_1().min_h_0().py(s.of(space::s8())).child(drawn(
                        self.points,
                        look.ink.primary,
                        s,
                    )))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .justify_between()
                            .child(end(self.from))
                            .child(end(self.to)),
                    ),
            )
            .when(marked, |el| el.child(tick(&look, s)))
    }
}
