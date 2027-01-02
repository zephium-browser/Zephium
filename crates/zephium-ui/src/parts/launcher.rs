//! What the launcher over other apps is made of: the line one types in and,
//! apart from it, the piece that shows what the words lead to. The piece is as
//! high as what it holds.

mod asks;
mod beside;
mod days;
mod dock;
mod face;
mod figure;
mod keys;
mod piece;
mod row;
mod says;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, fill, point, px, AnyElement, App, Bounds, Div, Entity, InteractiveElement,
    IntoElement, MouseButton, ParentElement, Pixels, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Styled, Window,
};
use gpui_component::input::{Input, InputState};

use crate::material::{edge_layer, Reach, Relief};
use crate::parts::{Handler, Typed};
use crate::sign::{Glyph, Sign};
use crate::tokens::{radius, size, space, text, ActiveLook, Look};

pub use asks::Asks;
pub use beside::{nothing, page, room, rows, Beside};
pub use days::Days;
pub use dock::{Dock, Tab, TabLead};
pub use face::{icon, Face};
pub use figure::Figure;
pub use keys::KeyCaps;
pub use piece::PieceLook;
pub use row::{deeds, Choice, Row};
pub use says::{buttons, Do, Says};

/// The look of what lies on the pieces: under them can be anything, so its
/// words are stronger than elsewhere.
pub fn glass(cx: &App) -> Look {
    cx.look().over_anything()
}

/// The most the launcher takes, without the room for its shadow.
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

/// The corners of what lies at the edge of the piece: they share its centres.
pub fn inner() -> Pixels {
    radius::inner(radius::launcher(), size::launcher_in())
}

/// Where the line and the piece below it lie in their window, and how round
/// they are. The piece is as high as what it holds. Whatever lies under them,
/// the system's material or a ground of its own, takes its form from here.
pub fn outlines(high: Pixels) -> [(Bounds<Pixels>, Pixels); 2] {
    let (sides, above, _) = size::launcher_air();
    let (line_round, round) = corners();
    let line = size::launcher_line();
    let of = |down, high| {
        Bounds::new(
            point(sides, above + down),
            gpui::size(size::launcher(), high),
        )
    };
    [
        (of(px(0.), line), line_round),
        (of(line + size::launcher_gap(), high), round),
    ]
}

/// The window can be narrower than the usual sheet.
#[cfg(windows)]
pub fn window_outlines(high: Pixels, wide: Pixels) -> [(Bounds<Pixels>, Pixels); 2] {
    outlines(high).map(|(mut bounds, round)| {
        let room = (wide - bounds.left() * 2.).max(px(0.));
        bounds.size.width = bounds.size.width.min(room);
        let radius = round.min(bounds.size.width.min(bounds.size.height) / 2.);
        (bounds, radius.max(px(0.)))
    })
}

/// How much of the ground covers what is behind it, from the top to the foot:
/// nearly all where it begins, less under the words, and at the foot the light
/// of the desktop comes through.
type Falls = [(Pixels, f32); 3];

fn falls(high: Pixels, [top, words, foot]: [f32; 3], lit: Pixels) -> Falls {
    let lit = lit.min(high / 2.);
    [(px(0.), top), (high - lit, words), (high, foot)]
}

/// One gradient has two ends, so each part of the way is its own.
fn paint_ground(
    bounds: Bounds<Pixels>,
    round: Pixels,
    tone: gpui::Hsla,
    falls: Falls,
    window: &mut Window,
) {
    let high = bounds.size.height;
    for part in falls.windows(2) {
        let [(from, thick), (to, thin)] = [part[0], part[1]];
        let of = |at: Pixels, a: f32| gpui::linear_color_stop(tone.opacity(a), at / high);
        let ground = gpui::linear_gradient(180., of(from, thick), of(to, thin));
        let seen = Bounds::new(
            point(bounds.left(), bounds.top() + from),
            gpui::size(bounds.size.width, to - from),
        );
        window.with_content_mask(Some(gpui::ContentMask { bounds: seen }), |window| {
            window.paint_quad(fill(bounds, ground).corner_radii(round));
        });
    }
}

/// What both pieces cast, and then the ground of each: the blurred desktop with
/// nothing of the shadow under it, and what falls over it. A piece's shadow
/// never falls on the other one.
fn grounds(high: Pixels, material: bool, cx: &App) -> impl IntoElement {
    let look = cx.look();
    #[cfg(not(windows))]
    let shadow = look.shadow(crate::tokens::Depth::Alone);
    // Without a material it is a sheet of its own.
    let sheet = (!material || look.launcher_cover >= 1.).then_some(look.tone.overlay);
    let tone = look.fill.launcher;
    let grounds = [
        falls(size::launcher_line(), look.launcher_line, space::s16()),
        falls(high, look.launcher_piece, space::s24()),
    ];
    canvas(
        |_, _, _| (),
        move |window_bounds, (), window, _| {
            #[cfg(windows)]
            let bounds = window_outlines(high, window_bounds.size.width);
            #[cfg(not(windows))]
            let bounds = outlines(high);
            let both = bounds
                .map(|(bounds, round)| (bounds + window_bounds.origin, round))
                .into_iter()
                .filter(|(bounds, _)| bounds.size.height > px(0.));
            #[cfg(not(windows))]
            for (bounds, round) in both.clone() {
                window.paint_drop_shadows(bounds, round.into(), &shadow);
            }
            for ((_key, (bounds, round)), falls) in (1..).zip(both).zip(grounds) {
                #[cfg(not(windows))]
                window.paint_opening(_key, bounds, round.into());
                match sheet {
                    Some(sheet) => window.paint_quad(fill(bounds, sheet).corner_radii(round)),
                    None => paint_ground(bounds, round, tone, falls, window),
                }
            }
        },
    )
    .absolute()
    .inset_0()
}

fn pane(round: Pixels, cx: &App) -> Div {
    let look = cx.look();
    div()
        .relative()
        .flex_none()
        .w_full()
        .rounded(round)
        .occlude()
        .child(
            div()
                .absolute()
                .inset_0()
                .child(edge_layer(round, look.edge(Relief::Raised, Reach::Window))),
        )
}

/// The whole of it, in its window. The piece is so high, and isn't there when
/// it holds nothing. `material` says whether the system lays one under both. A
/// press beside them is one somewhere else.
pub fn sheet(
    line: impl IntoElement,
    piece: impl IntoElement,
    high: Pixels,
    material: bool,
    leave: Handler,
    cx: &App,
) -> Div {
    let (sides, above, below) = size::launcher_air();
    let (line_round, round) = corners();
    div()
        .relative()
        .size_full()
        .px(sides)
        .pt(above)
        .pb(below)
        .on_mouse_down(MouseButton::Left, move |_, window, cx| leave(window, cx))
        .child(grounds(high, material, cx))
        .child(
            div()
                .relative()
                .flex()
                .flex_col()
                .gap(size::launcher_gap())
                .child(
                    pane(line_round, cx)
                        .h(size::launcher_line())
                        .debug_selector(|| "launcher-line".into())
                        .child(line),
                )
                .when(high > px(0.), |el| {
                    el.child(
                        pane(round, cx)
                            .h(high)
                            .debug_selector(|| "launcher-piece".into())
                            .child(
                                div()
                                    .size_full()
                                    .rounded(round)
                                    .overflow_hidden()
                                    .child(piece),
                            ),
                    )
                }),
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
        let look = glass(cx);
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
        // Its sign stands over the middle of those below it.
        let edge = size::launcher_edge() + (size::launcher_lead() - size::icon_l()) / 2.;
        div()
            .flex()
            .size_full()
            .items_center()
            .gap(size::launcher_words() - edge - size::icon_l())
            .pl(edge)
            .pr(size::launcher_edge())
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
                            // The caret has its own room before it.
                            over()
                                .pl(if self.says { px(0.) } else { space::s4() })
                                .text_color(if self.says {
                                    look.ink.primary
                                } else {
                                    look.ink.hint
                                })
                                .child(self.hint.clone()),
                        )
                    })
                    .when(!self.typed.is_empty() && !self.rest.is_empty(), |el| {
                        el.child(
                            over()
                                .text_color(look.ink.hint)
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
                                .line_height(text::typed().line)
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
