//! The island at the foot of the canvas: one piece that grows upwards out of
//! its tools, which never move, and goes back into them.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, App, InteractiveElement as _, IntoElement, MouseButton, ParentElement, Pixels,
    RenderOnce, SharedString, Styled, Window,
};

use super::Typed as _;
use crate::material::{Lit as _, Reach, Relief};
use crate::sign::{Glyph, Sign};
use crate::tokens::{line, radius, size, space, text, ActiveLook, Depth};

#[derive(IntoElement)]
pub struct Island {
    /// How large it is now, on its way to what it holds.
    pub width: Pixels,
    pub height: Pixels,
    /// What grew out of it, how wide that is, and how far it has come in.
    pub over: Option<(AnyElement, Pixels, f32)>,
    pub tools: Option<AnyElement>,
}

impl Island {
    /// How high its tools are, and the room on each side of what it holds.
    pub fn foot() -> Pixels {
        size::control_m() + space::s6() * 2.
    }
    pub fn pad() -> Pixels {
        space::s6()
    }
}

impl RenderOnce for Island {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let corner = Self::foot() / 2.;
        let foot = if self.tools.is_some() {
            Self::foot()
        } else {
            gpui::px(0.)
        };
        let width = self.width;
        div()
            .id("island")
            .relative()
            .w(self.width)
            .h(self.height)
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
                    .overflow_hidden()
                    .children(self.over.map(|(el, wide, seen)| {
                        div()
                            .absolute()
                            .bottom(foot)
                            .left((width - wide) / 2.)
                            .opacity(seen)
                            .child(el)
                    }))
                    .when(foot > gpui::px(0.), |el| {
                        el.child(
                            div()
                                .absolute()
                                .bottom_0()
                                .left_0()
                                .w_full()
                                .h(foot)
                                .flex()
                                .items_center()
                                .justify_center()
                                .children(self.tools),
                        )
                    }),
            )
            .lit(corner, look.edge(Relief::Raised, Reach::Panel))
    }
}

/// A quiet line between two kinds of tools.
pub fn apart(cx: &App) -> impl IntoElement {
    div()
        .flex_none()
        .w(line::edge())
        .h(size::icon_m())
        .mx(space::s4())
        .bg(cx.look().guide)
}

/// The person speaks, or is spoken to: how loud it is, and the words.
#[derive(IntoElement)]
pub struct Spoken {
    /// From 0 to 1, the newest last.
    pub loud: [f32; 5],
    pub words: SharedString,
    /// The person is heard, and is not being spoken to.
    pub own: bool,
}

impl RenderOnce for Spoken {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let high = size::icon_l();
        div()
            .flex()
            .items_center()
            .gap(space::s12())
            .min_w_0()
            .child(
                Glyph::new(if self.own { Sign::Speak } else { Sign::Sound })
                    .color(look.ink.tertiary),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(space::s2())
                    .h(high)
                    .children(self.loud.map(|loud| {
                        div()
                            .w(space::s2())
                            .h((high * loud.clamp(0., 1.)).max(space::s4()))
                            .rounded(radius::mark())
                            .bg(look.ink.primary)
                    })),
            )
            .child(
                div()
                    .min_w_0()
                    .step(text::body())
                    .text_color(look.ink.primary)
                    .when(self.own, |el| {
                        el.flex_1()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis_start()
                    })
                    .when(!self.own, |el| el.lines(2))
                    .child(self.words),
            )
    }
}

/// Only the meter and transcript change as audio arrives.
impl gpui::Render for Spoken {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        Self {
            loud: self.loud,
            words: self.words.clone(),
            own: self.own,
        }
    }
}
