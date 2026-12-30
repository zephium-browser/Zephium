//! Whose work it is and where it stands, near and from far off.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyElement, App, Hsla, IntoElement, ParentElement, Pixels, RenderOnce, SharedString,
    Styled, Window,
};

use super::Scale;
use crate::look::text::mono;
use crate::maker::{Maker, MakerMark};
use crate::material::{Lit as _, Reach, Relief};
use crate::parts::answer::words;
use crate::parts::{marks, RunState, Typed as _};
use crate::sign::{Glyph, Sign};
use crate::tokens::{radius, size, space, text, ActiveLook, Depth};

/// The maker's own mark on a round piece. A light goes around its edge while
/// the agent works, and a dot stands on it where it waits for the person.
#[derive(IntoElement)]
pub struct Mark {
    pub maker: Maker,
    pub state: RunState,
    pub side: Pixels,
}

impl Mark {
    /// How much of its piece the mark takes.
    const PART: f32 = 0.52;
    const DOT: f32 = 0.3;
}

impl RenderOnce for Mark {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let side = self.side;
        let calm = matches!(self.state, RunState::Stopped | RunState::Failed);
        let edge = look.edge(Relief::Raised, Reach::Control);
        let piece = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(side)
            .rounded_full()
            .bg(look.tone.raised)
            .shadow(look.shadow(Depth::Control))
            .child(
                div()
                    .when(calm, |el| el.opacity(0.55))
                    .child(MakerMark::new(self.maker).bare().size(side * Self::PART)),
            )
            .lit(side / 2., edge);
        let dot = side * Self::DOT;
        let status = match self.state {
            RunState::Waiting => Some(look.status.wait.solid),
            RunState::Failed => Some(look.status.bad.solid),
            _ => None,
        };
        piece
            .when_some(
                match self.state {
                    RunState::Working(turning) => Some(turning),
                    RunState::Starting => Some(crate::parts::Turning::Going),
                    _ => None,
                },
                |el, turning| {
                    el.child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .child(marks::working_ring(side, turning).text_color(look.ink.primary)),
                    )
                },
            )
            .when_some(status, |el, ink| {
                el.child(
                    div()
                        .absolute()
                        .top(-dot * 0.1)
                        .right(-dot * 0.1)
                        .size(dot)
                        .rounded_full()
                        .bg(ink)
                        .border(dot * 0.16)
                        .border_color(look.tone.well),
                )
            })
    }
}

/// Its name, over everything it did.
#[derive(IntoElement)]
pub struct Head {
    /// With all of the title, a step smaller.
    pub whole: bool,
    pub maker: Maker,
    pub state: RunState,
    pub title: SharedString,
    /// That nothing holds it back, if so. It is read before the rest.
    pub free: SharedString,
    /// Where it works and with what, as quiet as a caption.
    pub about: SharedString,
    pub end: Option<AnyElement>,
    pub scale: Scale,
}

impl Head {
    pub const MARK: f32 = 36.;
    /// Where the words under the name begin.
    pub const INSET: f32 = Self::MARK + 14.;
}

impl RenderOnce for Head {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let s = self.scale;
        div()
            .flex()
            .items_center()
            .gap(s.at(Self::INSET - Self::MARK))
            .child(Mark {
                maker: self.maker,
                state: self.state,
                side: s.at(Self::MARK),
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(match self.whole {
                        true => words(self.title, text::title(), 2, look.ink.primary, s),
                        false => words(self.title, text::heading(), 1, look.ink.primary, s),
                    })
                    .child(
                        div()
                            .flex()
                            .gap(s.of(space::s8()))
                            .when(!self.free.is_empty(), |el| {
                                let free = words(self.free, text::small(), 1, look.ink.primary, s);
                                el.child(free.flex_none())
                            })
                            .child(
                                words(self.about, text::small(), 1, look.ink.tertiary, s)
                                    .flex_1()
                                    .min_w_0(),
                            ),
                    ),
            )
            .children(self.end)
    }
}

/// The same from far off. It keeps the size it can be read at, whatever the
/// canvas does, and says only what one comes back for.
#[derive(IntoElement)]
pub struct Plate {
    pub maker: Maker,
    pub state: RunState,
    pub title: SharedString,
    /// That nothing holds it back, if so.
    pub free: SharedString,
    /// What it does now, or what it wants.
    pub now: SharedString,
    /// Exactly what it would do, in one line, and what is known of that.
    pub exact: SharedString,
    pub facts: SharedString,
    /// The files it changed, and by how much.
    pub files: SharedString,
    pub changes: Option<super::Counts>,
    /// What was checked at the end, with its sign.
    pub checked: Option<(Sign, Hsla, SharedString)>,
    pub width: Pixels,
    /// Something lies right beside it, so it is a column.
    pub narrow: bool,
    /// What it asks can be answered from here.
    pub answers: Vec<AnyElement>,
}

impl Plate {
    pub const MARK: f32 = 28.;
}

impl RenderOnce for Plate {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let waits = matches!(self.state, RunState::Waiting);
        let ink = match self.state {
            RunState::Waiting => look.status.wait.text,
            RunState::Failed => look.status.bad.text,
            RunState::Done => look.ink.primary,
            _ => look.ink.secondary,
        };
        let ready = matches!(self.state, RunState::Done);
        let checked = self.checked.filter(|(_, _, says)| !says.is_empty());
        let narrow = self.narrow;
        div()
            .flex()
            .items_start()
            .gap(if narrow { space::s8() } else { space::s12() })
            .w(self.width)
            .child(Mark {
                maker: self.maker,
                state: self.state,
                side: px(Self::MARK),
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(if ready { space::s6() } else { space::s2() })
                    .pt(space::s4())
                    .child(
                        div()
                            .step(if narrow { text::label() } else { text::title() })
                            .text_color(look.ink.primary)
                            .lines(if narrow { 3 } else { 2 })
                            .child(self.title),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(space::s6())
                            .step(text::small())
                            // It hangs beside the words, which stay in one line.
                            .when(ready && checked.is_none(), |el| {
                                el.ml(-(size::key_sign() + space::s6())).child(
                                    Glyph::new(Sign::Tick)
                                        .size(size::key_sign())
                                        .color(look.status.good.text),
                                )
                            })
                            .when(!self.free.is_empty(), |el| {
                                let free = div().flex_none().text_color(look.ink.primary);
                                el.child(free.child(self.free))
                            })
                            .child(
                                div()
                                    .min_w_0()
                                    .text_color(ink)
                                    // What came of it is what one looks for.
                                    .lines(match () {
                                        _ if narrow => 5,
                                        _ if waits => 2,
                                        _ if ready => 3,
                                        _ => 1,
                                    })
                                    .child(self.now),
                            ),
                    )
                    .when(!self.files.is_empty(), |el| {
                        el.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(space::s6())
                                .step(text::small())
                                .text_color(look.ink.tertiary)
                                .child(div().min_w_0().lines(1).child(self.files))
                                .children(self.changes.map(|c| c.quiet())),
                        )
                    })
                    .children(checked.map(|(sign, ink, says)| {
                        div()
                            .flex()
                            .items_center()
                            .gap(space::s6())
                            .step(text::small())
                            .text_color(look.ink.tertiary)
                            .child(Glyph::new(sign).size(size::key_sign()).color(ink))
                            .child(div().min_w_0().lines(1).child(says))
                    }))
                    .when(!self.exact.is_empty(), |el| {
                        el.child(
                            div()
                                .mt(space::s4())
                                .px(space::s8())
                                .py(space::s4())
                                .rounded(radius::row())
                                .bg(look.fill.quiet)
                                .font_family(mono())
                                .step(text::small())
                                .text_color(look.ink.primary)
                                .child(self.exact),
                        )
                    })
                    .when(!self.facts.is_empty(), |el| {
                        el.child(
                            div()
                                .pt(space::s2())
                                .step(text::small())
                                .text_color(look.ink.secondary)
                                .child(self.facts),
                        )
                    })
                    .when(!self.answers.is_empty(), |el| {
                        el.child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(space::s6())
                                .pt(space::s6())
                                .children(self.answers),
                        )
                    }),
            )
    }
}
