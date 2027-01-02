//! Where the one that does the work stands and speaks while the chat is
//! closed. On the canvas it grows out of the bar of tools and is one piece
//! with it. Where there are none it stands in the lower right corner.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyElement, App, InteractiveElement as _, IntoElement, MouseButton, ParentElement,
    Pixels, RenderOnce, Size, Styled, Window,
};

use crate::material::{Lit as _, Reach, Relief};
use crate::parts::island::Island;
use crate::tokens::{line, size, space, ActiveLook, Depth};

#[derive(IntoElement)]
pub struct Capsule {
    /// How large it is now, on its way to what it holds.
    size: Size<Pixels>,
    held: AnyElement,
    /// How far that has come in.
    seen: f32,
    /// The bar it has grown out of.
    tools: Option<AnyElement>,
}

impl Capsule {
    pub fn new(size: Size<Pixels>, held: AnyElement, seen: f32) -> Self {
        Self {
            size,
            held,
            seen,
            tools: None,
        }
    }
    /// The tools stand at its foot, in the same piece.
    pub fn tools(mut self, tools: AnyElement) -> Self {
        self.tools = Some(tools);
        self
    }
    /// The room on each side of what it holds.
    pub fn pad() -> Pixels {
        space::s6()
    }
    /// How large the face in it is.
    pub fn face() -> Pixels {
        size::capsule_face()
    }
    /// How high one line in it is.
    pub fn line() -> Pixels {
        size::capsule_face()
    }
}

impl RenderOnce for Capsule {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        // Its lowest line is a capsule, whatever stands over that.
        let foot = self.tools.as_ref().map(|_| Island::foot());
        let corner = foot.map_or(Self::line() / 2. + Self::pad(), |foot| foot / 2.);
        let foot = foot.unwrap_or_default();
        let grown = self.size.height - foot;
        div()
            .id("capsule")
            .relative()
            .w(self.size.width)
            .h(self.size.height)
            .occlude()
            .bg(look.tone.overlay)
            .shadow(look.shadow(Depth::Overlay))
            .rounded(corner)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .w_full()
                    .h(grown)
                    .rounded_t(corner)
                    .when(foot == px(0.), |el| el.rounded_b(corner))
                    .overflow_hidden()
                    .child(
                        div()
                            .absolute()
                            .bottom(Self::pad())
                            .right(Self::pad())
                            .opacity(self.seen)
                            .child(self.held),
                    ),
            )
            .children(self.tools.map(|tools| {
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .w_full()
                    .h(foot)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(tools)
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left(corner)
                            .right(corner)
                            .h(line::edge())
                            .opacity((grown / foot).clamp(0., 1.))
                            .bg(look.guide),
                    )
            }))
            .lit(corner, look.edge(Relief::Raised, Reach::Panel))
    }
}
