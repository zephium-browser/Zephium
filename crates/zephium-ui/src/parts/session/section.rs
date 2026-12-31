//! One piece of work as a place of its own on the canvas. It is made as a
//! page there is: a frame that says whose it is, and in it the talk. At its
//! foot stands the line to speak to it.

use gpui::prelude::FluentBuilder as _;
use gpui::{div, AnyElement, App, IntoElement, ParentElement, Pixels, RenderOnce, Styled, Window};

use super::Scale;
use crate::material::{written, Lit as _, Reach, Relief};
use crate::parts::card;
use crate::tokens::{radius, ActiveLook, Depth};

#[derive(IntoElement)]
pub struct Section {
    pub head: AnyElement,
    pub talk: AnyElement,
    pub foot: Option<AnyElement>,
    /// It is the one that is spoken to.
    pub chosen: bool,
    pub size: gpui::Size<Pixels>,
    pub scale: Scale,
}

impl Section {
    pub const HEAD: f32 = 52.;
    /// How far the words lie from the edge of the frame.
    pub const PAD: f32 = 24.;
}

impl RenderOnce for Section {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let rim = s.of(card::frame());
        let corner = s.of(radius::card());
        let inner = s.of(card::pane_corner());
        let edge = match self.chosen {
            true => written(&look),
            false => look.edge(Relief::Raised, Reach::Panel),
        };
        let footed = self.foot.is_some();
        div()
            .relative()
            .flex()
            .flex_col()
            .w(self.size.width)
            .h(self.size.height)
            .bg(look.tone.raised)
            .shadow(look.shadow(Depth::Card))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(s.at(Self::HEAD))
                    .child(self.head),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .mx(rim)
                    .when(!footed, |el| el.mb(rim))
                    .rounded(inner)
                    .bg(look.tone.well)
                    .overflow_hidden()
                    .child(self.talk),
            )
            .children(self.foot)
            .lit(corner, edge)
    }
}
