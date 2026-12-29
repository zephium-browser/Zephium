//! What the launcher over other apps is made of: the line one types in and,
//! apart from it, the piece that shows what the words lead to. On that piece
//! one thing always stands large, and the others are rows below it.

mod face;
mod keys;
mod piece;
mod rest;
mod row;
mod stage;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, AnyElement, App, Div, Entity, InteractiveElement, IntoElement, MouseButton, ParentElement,
    Pixels, RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled, Window,
};
use gpui_component::input::{Input, InputState};

use crate::material::{edge_layer, Reach, Relief};
use crate::parts::{Handler, Typed};
use crate::sign::{Glyph, Sign};
use crate::tokens::{radius, size, space, text, ActiveLook, Depth};

pub use face::{icon, Face};
pub use keys::KeyCaps;
pub use piece::PieceLook;
pub use rest::{Apps, Place};
pub use row::{Choice, Row};
pub use stage::{buttons, Days, Do, Stage};

/// How large the launcher is without the room for its shadow.
pub fn whole() -> gpui::Size<Pixels> {
    gpui::size(
        size::launcher(),
        size::launcher_line() + size::launcher_gap() + size::launcher_piece(),
    )
}

/// The same with it: at the sides, above and below.
pub fn with_air(whole: gpui::Size<Pixels>) -> gpui::Size<Pixels> {
    let (sides, above, below) = size::launcher_air();
    gpui::size(whole.width + sides * 2., whole.height + above + below)
}

/// The corners of the line and of the piece below it.
pub fn corners() -> (Pixels, Pixels) {
    (size::launcher_line() / 2., radius::launcher())
}

/// The corners of what lies at the edge of the piece.
pub fn inner() -> Pixels {
    radius::inner(radius::launcher(), size::launcher_edge())
}

fn pane(round: Pixels, cx: &App) -> Div {
    let look = cx.look();
    // Where the system lays no material of the right form under it, its own
    // ground is whole.
    let cover = if cfg!(target_os = "windows") {
        1.
    } else {
        look.launcher_cover
    };
    div()
        .relative()
        .flex_none()
        .w_full()
        .rounded(round)
        .bg(look.tone.material.opacity(cover))
        .shadow(look.shadow(Depth::Overlay))
        .occlude()
        .child(
            div()
                .absolute()
                .inset_0()
                .child(edge_layer(round, look.edge(Relief::Raised, Reach::Window))),
        )
}

/// The whole of it, in its window. A press beside its two pieces is one
/// somewhere else.
pub fn sheet(line: impl IntoElement, piece: impl IntoElement, leave: Handler, cx: &App) -> Div {
    let (sides, above, below) = size::launcher_air();
    let (line_round, round) = corners();
    div()
        .size_full()
        .flex()
        .flex_col()
        .gap(size::launcher_gap())
        .px(sides)
        .pt(above)
        .pb(below)
        .on_mouse_down(MouseButton::Left, move |_, window, cx| leave(window, cx))
        .child(
            pane(line_round, cx)
                .h(size::launcher_line())
                .debug_selector(|| "launcher-line".into())
                .child(line),
        )
        .child(
            pane(round, cx)
                .flex_1()
                .min_h_0()
                .debug_selector(|| "launcher-piece".into())
                .child(
                    div()
                        .size_full()
                        .flex()
                        .flex_col()
                        .rounded(round)
                        .overflow_hidden()
                        .child(piece),
                ),
        )
}

/// The line one types in. What Return leads to goes on after the words.
#[derive(IntoElement)]
pub struct Line {
    input: Entity<InputState>,
    lead: AnyElement,
    back: Option<Handler>,
    typed: SharedString,
    rest: SharedString,
    hint: SharedString,
    /// The hint is news.
    says: bool,
    end: Option<AnyElement>,
}

impl Line {
    /// `lead` is drawn [`size::icon_l`] large.
    pub fn new(input: Entity<InputState>, lead: impl IntoElement) -> Self {
        Self {
            input,
            lead: lead.into_any_element(),
            back: None,
            typed: "".into(),
            rest: "".into(),
            hint: "".into(),
            says: false,
            end: None,
        }
    }
    /// It is about something, and a press on that lets it go.
    pub fn back(mut self, back: Option<Handler>) -> Self {
        self.back = back;
        self
    }
    /// What stands at the end of it.
    pub fn end(mut self, end: Option<AnyElement>) -> Self {
        self.end = end;
        self
    }
    /// The words, and how what they lead to goes on after them.
    pub fn words(mut self, typed: impl Into<SharedString>, rest: impl Into<SharedString>) -> Self {
        self.typed = typed.into();
        self.rest = rest.into();
        self
    }
    /// What it says while nothing is typed.
    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = hint.into();
        self
    }
    pub fn says(mut self, says: bool) -> Self {
        self.says = says;
        self
    }
}

impl RenderOnce for Line {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let over = || {
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .whitespace_nowrap()
        };
        let lead = div()
            .id("launcher-lead")
            .group("launcher-lead")
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(size::icon_l());
        let lead = match self.back {
            None => lead.child(self.lead),
            // Under the pointer it says what a press does.
            Some(back) => lead
                .role(Role::Button)
                .aria_label("Back")
                .child(
                    div()
                        .group_hover("launcher-lead", |el| el.opacity(0.))
                        .child(self.lead),
                )
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .opacity(0.)
                        .group_hover("launcher-lead", |el| el.opacity(1.))
                        .child(
                            Glyph::new(Sign::Back)
                                .size(size::icon_l())
                                .color(look.ink.primary),
                        ),
                )
                .on_click(move |_, window, cx| back(window, cx)),
        };
        div()
            .flex()
            .size_full()
            .items_center()
            .gap(size::launcher_words() - size::launcher_edge() - size::icon_l())
            .px(size::launcher_edge())
            .step(text::typed())
            .child(lead)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_hidden()
                    .when(self.typed.is_empty(), |el| {
                        el.child(
                            over()
                                .text_color(if self.says {
                                    look.ink.primary
                                } else {
                                    look.ink.tertiary
                                })
                                .child(self.hint.clone()),
                        )
                    })
                    .when(!self.typed.is_empty() && !self.rest.is_empty(), |el| {
                        el.child(
                            over()
                                .text_color(look.ink.tertiary)
                                // The words themselves only take their room.
                                .child(div().flex_none().invisible().child(self.typed.clone()))
                                .child(div().min_w_0().one_line().child(self.rest)),
                        )
                    })
                    .child(
                        over().text_color(look.ink.primary).child(
                            Input::new(&self.input)
                                .appearance(false)
                                .px_0()
                                .py_0()
                                .h(text::typed().line)
                                .text_size(text::typed().size)
                                .aria_label(self.hint),
                        ),
                    ),
            )
            .children(self.end.map(|end| {
                div()
                    .flex_none()
                    .ml(space::s8())
                    .step(text::body())
                    .child(end)
            }))
    }
}
