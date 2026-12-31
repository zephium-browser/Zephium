//! One piece of work as a place of its own on the canvas. It is made as a
//! page there is: a frame that says whose it is, and in it the talk. At its
//! foot stands the line to speak to it.

use gpui::prelude::FluentBuilder as _;
use gpui::{div, AnyElement, App, IntoElement, ParentElement, Pixels, RenderOnce, Styled, Window};

use super::Scale;
use crate::material::{written, Lit as _, Reach, Relief};
use crate::parts::card;
use crate::tokens::{radius, space, ActiveLook, Depth};

#[derive(IntoElement)]
pub struct Section {
    pub head: Option<AnyElement>,
    pub talk: Option<AnyElement>,
    pub foot: Option<AnyElement>,
    /// What is read of it from far off, and how far that is there.
    pub gist: Option<(AnyElement, f32)>,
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
        let far = self.gist.as_ref().map_or(0., |(_, far)| *far);
        let near = move |el: gpui::Div| el.when(far > 0., |el| el.opacity(1. - far));
        div()
            .relative()
            .flex()
            .flex_col()
            .w(self.size.width)
            .h(self.size.height)
            .bg(look.tone.raised)
            .shadow(look.shadow(Depth::Card))
            .children(self.head.map(|head| {
                near(div().flex().flex_none().items_center())
                    .h(s.at(Self::HEAD))
                    .child(head)
            }))
            .children(self.talk.map(|talk| {
                near(div())
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .mx(rim)
                    .when(!footed, |el| el.mb(rim))
                    .rounded(inner)
                    .bg(look.tone.well)
                    .overflow_hidden()
                    .child(talk)
            }))
            .children(self.foot.map(|foot| near(div().flex_none()).child(foot)))
            .children(self.gist.map(|(gist, far)| {
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .overflow_hidden()
                    .p(space::s12())
                    .opacity(far)
                    .child(gist)
            }))
            .lit(corner, edge)
    }
}
