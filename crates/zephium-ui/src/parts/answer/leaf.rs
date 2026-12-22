//! One part of something made of several that follow one another: what is
//! seen in it, when it comes, what it is called and its words.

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
    pub width: f32,
    pub scale: Scale,
}

/// How tall what is seen stands to its width.
const FRAME: f32 = 0.5625;
const IN: f32 = 6.;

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
        let frame = self.shown.map(|shown| {
            let high = ((self.width - IN * 2.) * FRAME).round();
            let seen = match shown {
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
            div()
                .p(s.at(IN))
                .pb_0()
                .child(div().h(s.at(high)).child(seen))
        });
        let timed = !self.at.is_empty();
        div().size_full().child(
            lifted(corner, &look)
                .flex()
                .flex_col()
                .children(frame)
                .child(
                    div()
                        .flex_1()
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
                ),
        )
    }
}
