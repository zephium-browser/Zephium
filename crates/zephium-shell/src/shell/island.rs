//! The tools of the canvas, in one line at its foot. What the agent says grows
//! out of them, and they stay where they are.

use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, point, px, size as area, AnyElement, Bounds, Context, IntoElement, ParentElement,
    Pixels, Styled,
};
use zephium_ui::parts::island::{apart, Island};
use zephium_ui::tokens::{size, space};

use super::Shell;

mod tools;

#[derive(Default)]
pub struct IslandState {
    /// A drag moves the canvas. Kept here too, for reading the canvas while
    /// the window is drawn would draw the window whenever the canvas moves.
    hand: bool,
    /// How wide its tools were laid out.
    tools: Rc<Cell<f32>>,
    /// Where it stands in the canvas.
    pub(super) at: Cell<Option<Bounds<Pixels>>>,
}

/// Notes how large the thing around it came out.
pub(super) fn noted(note: impl Fn(gpui::Size<Pixels>) -> bool + 'static) -> impl IntoElement {
    canvas(
        move |bounds, window, _| {
            if note(bounds.size) {
                window.request_animation_frame();
            }
        },
        |_, _, _, _| (),
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

impl Shell {
    /// Whether the canvas's own tools are there: never over an open page.
    pub(super) fn has_tools(&self, cx: &Context<Self>) -> bool {
        self.places.open.is_none()
            && !self.steps_alone(cx)
            && self.beside_card(cx) > 0.
            && (self.dock.target() >= 0.5 || self.is_today())
    }

    /// The tools, and where in the canvas, `well` large, they stand.
    pub(super) fn canvas_tools(
        &mut self,
        well: gpui::Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, Bounds<Pixels>)> {
        self.island.at.set(None);
        if self.whole_talk(well.width, cx).is_some() || !self.has_tools(cx) {
            return None;
        }
        // They stand in the middle of what is seen of the canvas.
        let seen = self.seen_in_well();
        let room = seen.1 - seen.0;
        let most = room - space::s16() * 2.;
        if most < size::control_m() * 5. {
            return None;
        }
        // Where the bar is short of room, names are the first to go.
        let tools = self.tools_row(room >= size::named_room(), most, cx);
        let wide = px(self.island.tools.get()) + Island::pad() * 2.;
        let at = Bounds::new(
            point(
                seen.0 + (room - wide) / 2.,
                well.height - space::s16() - Island::foot(),
            ),
            area(wide, Island::foot()),
        );
        self.island.at.set(Some(at));
        Some((tools, at))
    }

    /// Draws them there by themselves.
    pub(super) fn draw_tools(
        &self,
        (tools, at): (AnyElement, Bounds<Pixels>),
        cx: &Context<Self>,
    ) -> AnyElement {
        let width = at.size.width;
        div()
            .absolute()
            .left(at.left())
            .top(at.top())
            .opacity(self.beside_card(cx))
            .child(Island { width, tools })
            .into_any_element()
    }

    /// Without room for all of them, those go that have another way: who
    /// codes, then how near the canvas is.
    fn tools_row(&self, named: bool, room: Pixels, cx: &mut Context<Self>) -> AnyElement {
        let wide = self.island.tools.clone();
        let zoom = size::control_s() * 3. + space::s12();
        let least = size::control_m() * 3. + space::s32() + Island::pad() * 2.;
        let zooms = room >= least + zoom;
        let codes = room >= least + zoom + size::control_m() * 2.5;
        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s2())
            .child(self.pointer_tool(cx))
            .child(apart(cx))
            .child(self.adds(cx))
            .child(self.talk_tool(named, cx))
            .children(
                (codes && !self.store.link.private)
                    .then(|| self.starts(cx))
                    .flatten(),
            )
            .when(zooms, |el| el.child(apart(cx)).child(self.nearness(cx)))
            .child(noted(move |size| {
                let now = f32::from(size.width);
                (wide.replace(now) - now).abs() > 0.5
            }))
            .into_any_element()
    }
}
