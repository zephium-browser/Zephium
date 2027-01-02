//! Looking for words in what is open: one raised line with how many there
//! are, and the ways to the next one and back.

use gpui::{
    div, App, Entity, InteractiveElement, IntoElement, ParentElement, Pixels, RenderOnce, Role,
    SharedString, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::input::{Input, InputState};
use gpui_component::live_region::LiveRegion;

use super::{Button, ButtonSize, Handler, Typed};
use crate::material::{Lit, Reach, Relief};
use crate::sign::{Glyph, Sign};
use crate::tokens::{radius, size, space, text, ActiveLook, Depth};

#[derive(IntoElement)]
pub struct FindBar {
    input: Entity<InputState>,
    name: SharedString,
    count: Option<SharedString>,
    none: bool,
    previous: Handler,
    next: Handler,
    close: Handler,
}

impl FindBar {
    pub fn new(
        input: &Entity<InputState>,
        name: impl Into<SharedString>,
        previous: Handler,
        next: Handler,
        close: Handler,
    ) -> Self {
        Self {
            input: input.clone(),
            name: name.into(),
            count: None,
            none: false,
            previous,
            next,
            close,
        }
    }
    /// How many there are, in words; `none` when that is none.
    pub fn count(mut self, count: impl Into<SharedString>, none: bool) -> Self {
        self.count = Some(count.into());
        self.none = none;
        self
    }
    pub fn height() -> Pixels {
        size::field_bar()
    }
}

impl RenderOnce for FindBar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let still = self.count.is_none() || self.none;
        let tool = |id: &'static str, sign: Sign, name: &'static str, press: Handler| {
            Button::icon(id, sign, name)
                .size(ButtonSize::Small)
                .on_press(move |window, cx| press(window, cx))
        };
        div()
            .id("find-bar")
            .role(Role::Search)
            .flex()
            .items_center()
            .gap(space::s4())
            .w_full()
            .h(Self::height())
            .pl(space::s12())
            .pr(space::s8())
            .bg(look.tone.overlay)
            .lit(radius::card(), look.edge(Relief::Raised, Reach::Panel))
            .shadow(look.shadow(Depth::Overlay))
            .child(
                Glyph::new(Sign::Search)
                    .size(size::icon_m())
                    .color(look.ink.secondary),
            )
            .child(
                div().flex_1().min_w_0().ml(space::s4()).child(
                    Input::new(&self.input)
                        .appearance(false)
                        .px_0()
                        .py_0()
                        .h(text::body().line)
                        .text_size(text::body().size)
                        .line_height(text::body().line)
                        .aria_label(self.name),
                ),
            )
            // Read out as it changes, while the keyboard stays in the words.
            .children(self.count.map(|count| {
                LiveRegion::new("find-count", count)
                    .flex_none()
                    .px(space::s4())
                    .step(text::small())
                    .text_color(if self.none {
                        look.status.bad.text
                    } else {
                        look.ink.tertiary
                    })
            }))
            .child(tool("find-previous", Sign::Up, "Previous", self.previous).disabled(still))
            .child(tool("find-next", Sign::Down, "Next", self.next).disabled(still))
            .child(tool("find-close", Sign::Close, "Done", self.close))
    }
}
