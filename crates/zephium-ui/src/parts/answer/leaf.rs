//! One part of something made of several that follow one another: when it
//! comes, what it is called, its words, and what is seen meanwhile. What is
//! seen stands beside what is said, or over it.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, App, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window,
};

use super::offer::Plate;
use super::{rule, words, Scale};
use crate::parts::found::{lifted, Still};
use crate::parts::Typed as _;
use crate::sign::{Glyph, Sign};
use crate::tokens::{line, radius, size, space, text, ActiveLook, Step};

/// What stands over its words.
pub enum Shown {
    Still(Still),
    /// Nothing shows it yet: its number, as on an empty frame.
    Number(usize),
    /// It is the person's own.
    Yours,
}

#[derive(IntoElement)]
pub struct Leaf {
    pub shown: Option<Shown>,
    pub at: SharedString,
    pub name: AnyElement,
    pub said: AnyElement,
    /// What is seen while that is said, in words. It stands beside them.
    pub seen: Option<AnyElement>,
    /// What the person has to add to it.
    pub own: Option<AnyElement>,
    pub width: f32,
    pub scale: Scale,
}

/// How tall what is seen stands to its width.
const FRAME: f32 = 0.5625;
const IN: f32 = 6.;
/// How much of the width it takes beside the words.
const BESIDE: f32 = 0.42;

/// A picture of about the frame's own shape fills it.
fn filling(still: Still) -> Still {
    match still {
        Still::Ready { image, seen, .. } if near(&image) => Still::Ready {
            image,
            ground: None,
            seen,
        },
        still => still,
    }
}

fn near(image: &gpui::RenderImage) -> bool {
    let size = image.size(0);
    let shape = size.height.0 as f32 / size.width.0.max(1) as f32;
    (0.42..0.85).contains(&shape)
}

impl RenderOnce for Leaf {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let corner = s.of(radius::card());
        let inner = radius::card() - gpui::px(IN);
        let beside = self.seen.is_some();
        let pictured = matches!(self.shown, Some(Shown::Still(_)));
        let across = match beside {
            true => (self.width * BESIDE).round(),
            false => self.width - IN * 2.,
        };
        let empty = |el: AnyElement| {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .rounded(s.of(inner))
                .bg(look.fill.quiet)
                .child(el)
                .into_any_element()
        };
        let sign = |sign: Sign| {
            let glyph = Glyph::new(sign)
                .size(s.of(size::icon_s()))
                .color(look.ink.tertiary);
            div()
                .flex_none()
                .h(s.of(text::body().line))
                .flex()
                .items_center()
                .child(glyph)
        };
        let noted = |mark: Sign, el: AnyElement| {
            div()
                .flex()
                .items_start()
                .gap(s.of(space::s8()))
                .child(sign(mark))
                .child(div().flex_1().min_w_0().child(el))
        };
        let shown = self.shown.filter(|_| pictured || !beside).map(|shown| {
            let shown = match shown {
                Shown::Still(still) => Plate {
                    still: filling(still),
                    corner: inner,
                    air: space::s8(),
                    scale: s,
                }
                .into_any_element(),
                Shown::Number(n) => empty(
                    words(n.to_string(), text::heading(), 1, look.ink.faint, s)
                        .figures()
                        .into_any_element(),
                ),
                Shown::Yours => empty(
                    Glyph::new(Sign::Person)
                        .size(s.of(size::icon_l()))
                        .color(look.ink.tertiary)
                        .into_any_element(),
                ),
            };
            div()
                .flex_none()
                .h(s.at((across * FRAME).round()))
                .child(shown)
        });
        let (over, aside) = match (self.seen, shown) {
            (None, shown) => (shown.map(|el| div().p(s.at(IN)).pb_0().child(el)), None),
            (Some(told), Some(picture)) => {
                let told = div()
                    .px(s.of(space::s4()))
                    .pt(s.of(space::s4()))
                    .pb(s.of(space::s8()))
                    .child(told);
                let column = div().p(s.at(IN)).pl_0().child(picture).child(told);
                (None, Some(column))
            }
            // Only words say what is seen, so they stand as plainly as the
            // others.
            (Some(told), None) => {
                let column = div()
                    .my(s.of(space::s12()))
                    .pl(s.of(space::s16()))
                    .pr(s.of(space::s16()))
                    .border_l(line::edge())
                    .border_color(rule(&look))
                    .child(noted(Sign::Monitor, told));
                (None, Some(column))
            }
        };
        let aside = aside.map(|el| el.flex_none().w(s.at(across)));
        let timed = !self.at.is_empty();
        div().size_full().child(
            lifted(corner, &look)
                .flex()
                .when(!beside, |el| el.flex_col())
                .children(over)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .px(s.of(space::s16()))
                        .pt(s.of(space::s12()))
                        .pb(s.of(space::s16()))
                        .flex()
                        .flex_col()
                        .gap(s.of(space::s6()))
                        .child(
                            div()
                                .flex()
                                .items_start()
                                .gap(s.of(space::s8()))
                                .when(timed, |el| {
                                    let step = Step {
                                        line: text::reading().line,
                                        ..text::label()
                                    };
                                    let at = words(self.at, step, 1, look.ink.tertiary, s);
                                    el.child(at.flex_none().figures())
                                })
                                .child(div().flex_1().min_w_0().child(self.name)),
                        )
                        .child(self.said)
                        .children(self.own.map(|own| {
                            div().pt(s.of(space::s4())).child(noted(Sign::Person, own))
                        })),
                )
                .children(aside),
        )
    }
}
