//! What is seen while a part of a text is said: its time and its name, and
//! under them the lines of code, the page, or in words what is there.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, App, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window,
};

use super::offer::Plate;
use super::{words, Scale};
use crate::look::text::mono;
use crate::material::{edge_layer, Reach, Relief};
use crate::parts::found::Still;
use crate::parts::Typed as _;
use crate::tokens::{radius, space, text, ActiveLook as _};

#[derive(IntoElement)]
pub struct Scene {
    pub at: SharedString,
    pub name: AnyElement,
    pub code: SharedString,
    pub still: Still,
    pub seen: Option<AnyElement>,
    pub width: f32,
    pub scale: Scale,
}

/// How tall a page stands to its width.
const FRAME: f32 = 0.5;

impl RenderOnce for Scene {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        let corner = s.of(radius::row());
        let frame = |el: gpui::Div| {
            el.relative()
                .rounded(corner)
                .overflow_hidden()
                .bg(look.fill.quiet)
        };
        let shown = if !self.code.is_empty() {
            let step = s.step(text::small());
            let lines = self.code.lines().map(|line| {
                div()
                    .whitespace_nowrap()
                    .min_h(step.line)
                    .child(line.to_owned())
            });
            Some(
                frame(div())
                    .px(s.of(space::s12()))
                    .py(s.of(space::s8() + space::s2()))
                    .font_family(mono())
                    .text_size(step.size)
                    .line_height(step.line)
                    .text_color(look.ink.primary)
                    .children(lines),
            )
        } else if !self.still.is_none() {
            let plate = Plate {
                still: self.still,
                corner: radius::row(),
                air: space::s8(),
                scale: s,
            };
            Some(
                frame(div())
                    .h(s.at((self.width * FRAME).round()))
                    .child(plate)
                    .child(edge_layer(
                        corner,
                        look.edge(Relief::Raised, Reach::Control),
                    )),
            )
        } else {
            None
        };
        let timed = !self.at.is_empty();
        div()
            .flex()
            .flex_col()
            .gap(s.of(space::s6()))
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(s.of(space::s8()))
                    .when(timed, |el| {
                        let at = words(self.at, text::small(), 1, look.ink.tertiary, s);
                        el.child(at.figures().flex_none())
                    })
                    .child(div().flex_1().min_w_0().child(self.name)),
            )
            .children(shown)
            .children(self.seen)
    }
}
