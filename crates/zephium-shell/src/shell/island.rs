//! The tools of the canvas, in one line at its foot. What the agent says grows
//! out of them, and they stay where they are.

use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, point, px, size as area, AnyElement, Bounds, Context, IntoElement, ParentElement,
    Pixels, Styled,
};
use zephium_ui::motion::{self, Fade, Spring};
use zephium_ui::parts::island::{apart, Island};
use zephium_ui::tokens::{size, space};

use super::Shell;
use crate::model::CardId;

mod chosen;
mod tools;

#[derive(Default)]
pub struct IslandState {
    /// A drag moves the canvas. Kept here too, for reading the canvas while
    /// the window is drawn would draw the window whenever the canvas moves.
    hand: bool,
    /// What is chosen, for the same reason.
    chosen: Vec<CardId>,
    /// How wide its tools were laid out, and how wide it is on its way there.
    tools: Rc<Cell<f32>>,
    wide: Option<Spring>,
    /// What they are for, and how far those have come in.
    holds: Holds,
    comes: Fade,
    /// Where it stands in the canvas.
    pub(super) at: Cell<Option<Bounds<Pixels>>>,
}

/// What is at hand, and so what the tools are for.
#[derive(Clone, Copy, Default, PartialEq)]
enum Holds {
    #[default]
    Canvas,
    Several,
    Earlier,
}

impl IslandState {
    /// It grows and shrinks to what its tools need now. Whether it still does.
    pub(super) fn step(&mut self, now: std::time::Instant, reduce: bool) -> bool {
        let needs = self.tools.get();
        if needs == 0. {
            return false;
        }
        let wide = self.wide.get_or_insert_with(|| Spring::new(needs));
        wide.set(needs, reduce);
        wide.step(now) | self.comes.progress(now).1
    }

    fn moves(&self, now: std::time::Instant) -> bool {
        self.wide.is_some_and(|wide| wide.moving()) || self.comes.progress(now).1
    }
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
        let wide = self.island.wide.map_or(0., |wide| wide.value());
        let wide = px(wide) + Island::pad() * 2.;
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
        let now = cx.background_executor().now();
        // On its way it shows no more than there is room for.
        let tools = match self.island.moves(now) {
            true => div()
                .flex()
                .justify_center()
                .w_full()
                .overflow_hidden()
                .opacity(self.island.comes.progress(now).0)
                .child(tools)
                .into_any_element(),
            false => tools,
        };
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
    fn tools_row(&mut self, named: bool, room: Pixels, cx: &mut Context<Self>) -> AnyElement {
        let wide = self.island.tools.clone();
        let zoom = size::control_s() * 3. + space::s12();
        let least = size::control_m() * 3. + space::s32() + Island::pad() * 2.;
        let zooms = room >= least + zoom;
        let codes = room >= least + zoom + size::control_m() * 2.5;
        let row = div().relative().flex().flex_none().items_center();
        let row = row.gap(space::s2()).child(noted(move |size| {
            let now = f32::from(size.width);
            (wide.replace(now) - now).abs() > 0.5
        }));
        // What they are at now has its own.
        let chosen = self.several();
        let past = self.past_row(named, cx);
        let holds = match (&past, chosen.is_empty()) {
            (Some(_), _) => Holds::Earlier,
            (None, false) => Holds::Several,
            (None, true) => Holds::Canvas,
        };
        if std::mem::replace(&mut self.island.holds, holds) != holds && !self.reduce() {
            let now = cx.background_executor().now();
            self.island.comes = Fade::start(now, motion::MENU_IN);
        }
        match holds {
            Holds::Earlier => return row.children(past.unwrap_or_default()).into_any_element(),
            Holds::Several => {
                let tools = self.chosen_row(&chosen, named, cx);
                return row.children(tools).into_any_element();
            }
            Holds::Canvas => {}
        }
        row.child(self.pointer_tool(cx))
            .child(apart(cx))
            .child(self.adds(cx))
            .child(self.talk_tool(named, cx))
            .children(
                (codes && !self.store.link.private)
                    .then(|| self.starts(cx))
                    .flatten(),
            )
            .when(zooms, |el| el.child(apart(cx)).child(self.nearness(cx)))
            .into_any_element()
    }
}
