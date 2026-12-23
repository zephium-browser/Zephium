//! What a place shows while there is nothing in it: its words, and under them
//! papers that look over the lower edge. On each one something can begin.

use std::rc::Rc;

use gpui::{
    div, AnyElement, App, Div, ElementId, InteractiveElement as _, IntoElement, ParentElement,
    Pixels, RenderOnce, Role, SharedString, Stateful, StatefulInteractiveElement as _, Styled,
    Window,
};

use super::card::{close, piece, Hold};
use super::{Handler, Held, Pointer, Touch, Typed as _};
use crate::movement::Opening;
use crate::tokens::{size, space, text, ActiveLook as _};

/// How much further a paper comes up for the pointer.
fn rise() -> Pixels {
    space::s24()
}

/// The least number of papers the edge is made for, where there is room.
const PAPERS: f32 = 4.;
/// How the free room is shared out above and under the words.
const ABOVE: f32 = 0.58;

/// One paper at the edge.
#[derive(IntoElement)]
pub struct Sheet {
    id: ElementId,
    label: SharedString,
    looks: Pixels,
    wide: Pixels,
    /// It lies on the ground with all four corners, not over the edge.
    lies: bool,
    /// Something is held over it that it would take.
    called: bool,
    wiring: Option<Wiring>,
    body: AnyElement,
    press: Handler,
}

/// What a paper listens to besides a press.
type Wiring = Box<dyn FnOnce(Stateful<Div>) -> Stateful<Div>>;

impl Sheet {
    /// `looks` is how much of it is seen at rest.
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        looks: Pixels,
        body: impl IntoElement,
        press: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            looks,
            wide: size::menu_choices(),
            lies: false,
            called: false,
            wiring: None,
            body: body.into_any_element(),
            press: Rc::new(press),
        }
    }

    /// Things can be let go on it. It comes up while one is `held` over it.
    pub fn takes(
        mut self,
        held: bool,
        wiring: impl FnOnce(Stateful<Div>) -> Stateful<Div> + 'static,
    ) -> Self {
        self.called = held;
        self.wiring = Some(Box::new(wiring));
        self
    }
}

impl RenderOnce for Sheet {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx).part();
        let over = self.called || touch.pointer(cx) != Pointer::Away;
        let heat = window.use_keyed_state((self.id.clone(), "up"), cx, |_, _| Opening::warmth());
        let now = cx.background_executor().now();
        let (near, moving) = heat.update(cx, |heat, _| {
            heat.turn(over, look.reduce_motion);
            let moving = heat.step(now);
            (heat.part(), moving)
        });
        if moving {
            window.request_animation_frame();
        }
        // With less motion only the edge says where the pointer is.
        let up = if look.reduce_motion || self.lies {
            0.
        } else {
            near
        };
        let hold = Hold {
            lift: if look.reduce_motion { 0. } else { near * 0.5 },
            over,
            chosen: false,
        };
        let card = piece(hold, &look)
            .w(self.wide)
            .h(if self.lies {
                self.looks
            } else {
                self.looks + rise() + space::s32()
            })
            .bg(look.tone.overlay)
            .px(if self.lies {
                space::s12()
            } else {
                space::s16()
            })
            .pt(space::s16())
            .child(self.body);
        let el = div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(self.label)
            .flex_none()
            .relative()
            .w(self.wide)
            .h(self.looks + rise() * up)
            // What stands above it stays where it is.
            .mt(-rise() * up)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .child(close(card, hold, &look)),
            );
        let el = match self.wiring {
            Some(wiring) => wiring(el),
            None => el,
        };
        touch.wire(el, Some(self.press))
    }
}

/// The words of an empty place and its papers, in a room this wide. They fill
/// the height they are given, down to the edge. Without words only the papers
/// stand there, under what the place holds.
#[derive(IntoElement)]
pub struct Sheets {
    words: SharedString,
    room: Pixels,
    over: bool,
    sheets: Vec<Sheet>,
}

impl Sheets {
    pub fn new(words: impl Into<SharedString>, room: Pixels, sheets: Vec<Sheet>) -> Self {
        Self {
            words: words.into(),
            room,
            over: false,
            sheets,
        }
    }

    /// Papers with little on them lie a little over each other.
    pub fn over(mut self) -> Self {
        self.over = true;
        self
    }
}

impl RenderOnce for Sheets {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        // Beside a page two of them say it, whole.
        let small = self.room < size::menu_wide() * 3.;
        let gap = match (small, self.over) {
            (true, _) => space::s8(),
            (_, true) => -space::s24(),
            _ => space::s12(),
        };
        let most = if small { 2 } else { PAPERS as usize };
        let count = self.sheets.len().clamp(1, most) as f32;
        let least = if small { count } else { count.max(PAPERS) };
        let wide = (self.room + gap) / least - gap;
        let free = |part: f32| div().min_h(space::s24()).flex_grow(part);
        // Whole ones are all as high as the highest.
        let high = self.sheets.iter().take(most).map(|s| s.looks);
        let high = high.fold(Pixels::ZERO, Pixels::max);
        let edge = div()
            .flex()
            .flex_none()
            .justify_center()
            .items_end()
            .children(
                self.sheets
                    .into_iter()
                    .take(most)
                    .enumerate()
                    .map(|(n, sheet)| {
                        let looks = if small { high } else { sheet.looks };
                        let sheet = Sheet {
                            wide,
                            looks,
                            lies: small,
                            ..sheet
                        };
                        div()
                            .ml(if n > 0 { gap } else { Pixels::ZERO })
                            .child(sheet)
                    }),
            );
        if self.words.is_empty() {
            return edge.pt(space::s24());
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .overflow_hidden()
            .child(free(ABOVE))
            .child(
                div().flex().flex_col().flex_none().items_center().child(
                    div()
                        .step(if small {
                            text::title()
                        } else {
                            text::display()
                        })
                        .text_color(look.ink.tertiary)
                        .child(self.words),
                ),
            )
            .child(free(1. - ABOVE).max_h(space::s32() * 8.))
            .child(edge)
    }
}
