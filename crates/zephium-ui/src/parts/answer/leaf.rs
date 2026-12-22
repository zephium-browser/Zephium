//! One part of something made of several that follow one another: when it
//! comes, what it is called, its words, and what is seen meanwhile. What is
//! seen stands beside what is said, or over it.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, App, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window,
};

use super::offer::Plate;
use super::{words, Scale};
use crate::parts::found::{lifted, Still};
use crate::parts::Typed as _;
use crate::sign::{Glyph, Sign};
use crate::tokens::{radius, size, space, text, ActiveLook, Step};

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
        let empty = |el: AnyElement| {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .rounded(s.of(inner))
                .bg(look.fill.quiet)
                .child(el)
        };
        let beside = self.seen.is_some();
        let across = match beside {
            true => (self.width * BESIDE).round(),
            false => self.width - IN * 2.,
        };
        let mut pictured = false;
        let mut said_there = self.seen;
        let frame = self.shown.map(|shown| {
            let high = (across * FRAME).round();
            pictured = matches!(shown, Shown::Still(_));
            let seen = match shown {
                Shown::Still(still) => Plate {
                    still: filling(still),
                    corner: inner,
                    air: space::s8(),
                    scale: s,
                }
                .into_any_element(),
                // Words say what is to be seen there.
                Shown::Number(_) if beside => div()
                    .size_full()
                    .flex()
                    .items_center()
                    .px(s.of(space::s16()))
                    .rounded(s.of(inner))
                    .bg(look.fill.quiet)
                    .children(said_there.take())
                    .into_any_element(),
                Shown::Number(n) => empty(
                    words(n.to_string(), text::heading(), 1, look.ink.faint, s)
                        .figures()
                        .into_any_element(),
                )
                .into_any_element(),
                Shown::Yours => empty(
                    Glyph::new(Sign::Person)
                        .size(s.of(size::icon_l()))
                        .color(look.ink.tertiary)
                        .into_any_element(),
                )
                .into_any_element(),
            };
            let frame = match pictured || !beside {
                true => div().h(s.at(high)),
                false => div().min_h(s.of(size::control_l() * 2.)).flex(),
            };
            let frame = frame.child(seen);
            match beside {
                // The frame grows with the words where nothing has a shape.
                true => div()
                    .flex_none()
                    .w(s.at(across))
                    .p(s.at(IN))
                    .pl_0()
                    .flex()
                    .flex_col()
                    .child(match pictured {
                        true => frame.flex_none(),
                        false => frame.flex_1(),
                    }),
                false => div().p(s.at(IN)).pb_0().child(frame),
            }
        });
        let under = said_there.filter(|_| pictured).map(|seen| {
            div()
                .px(s.of(space::s4()))
                .pt(s.of(space::s4()))
                .pb(s.of(space::s8()))
                .child(seen)
        });
        let frame = frame.map(|frame| frame.children(under));
        let (over, aside) = match beside {
            true => (None, frame),
            false => (frame, None),
        };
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
                                .items_baseline()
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
                        .child(self.said),
                )
                .children(aside),
        )
    }
}
