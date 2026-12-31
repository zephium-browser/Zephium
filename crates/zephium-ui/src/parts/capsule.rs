//! Where the one that does the work stands and speaks while the chat is
//! closed: one piece in the lower right corner that grows out of it.

use gpui::{
    div, AnyElement, App, InteractiveElement as _, IntoElement, MouseButton, ParentElement, Pixels,
    RenderOnce, Size, Styled, Window,
};

use crate::material::{Lit as _, Reach, Relief};
use crate::tokens::{size, space, ActiveLook, Depth};

#[derive(IntoElement)]
pub struct Capsule {
    /// How large it is now, on its way to what it holds.
    size: Size<Pixels>,
    held: AnyElement,
    /// How far that has come in.
    seen: f32,
}

impl Capsule {
    pub fn new(size: Size<Pixels>, held: AnyElement, seen: f32) -> Self {
        Self { size, held, seen }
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
        let corner = Self::line() / 2. + Self::pad();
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
                    .size_full()
                    .rounded(corner)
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
            .lit(corner, look.edge(Relief::Raised, Reach::Panel))
    }
}
