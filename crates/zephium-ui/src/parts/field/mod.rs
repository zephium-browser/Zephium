//! The field: the window's own material, hanging from the top edge into the
//! canvas. Closed it is one line; open, a smaller [`piece`] comes out beneath
//! the line and says where the words go, who answers and what is added.
//!
//! What it leads to lies in a card of its own [`under`] it, with a gap, so
//! the field never changes its size while words are typed, and the words in
//! it never move.
//!
//! Its owner keeps how far it is open and says what is in it; this draws it
//! and the one edge around it and the canvas.

pub mod piece;
pub mod sites;
pub mod under;

use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, point, AnyElement, App, Bounds, Div, Entity, Focusable, Hsla, InteractiveElement,
    IntoElement, ParentElement, Pixels, RenderOnce, Role, SharedString, StatefulInteractiveElement,
    Styled, Window,
};
use gpui_component::input::{Input, InputState, TextareaState};

use super::{Handler, Held, KeyHint, Lead, Pointer, Touch, Typed};
use crate::material::{focus_ring, CanvasCut, Frame, Outline, Reach, Relief, Step};
use crate::movement;
use crate::tokens::{motion, radius, size, space, text, ActiveLook, Depth, Look};

fn pad() -> Pixels {
    space::s12()
}

/// How far the piece is out at rest: what stands on it hangs right under the
/// line.
fn tab_high() -> Pixels {
    size::field_piece().1 - piece::around()
}

/// How wide it is closed in a canvas `wide`, with `beside` free on each side.
pub fn closed(wide: Pixels, beside: Pixels) -> Pixels {
    let free = wide - beside.max(space::s32()) * 2.;
    size::field_rest().min(free).max(Pixels::ZERO)
}

/// Where the field ends at most in a small window, closed and open: from what
/// stands at its left to what stands at its right.
#[derive(Clone, Copy, Debug)]
pub struct Ends {
    pub closed: (Pixels, Pixels),
    pub open: (Pixels, Pixels),
}

/// How far the field hangs into the canvas.
#[derive(Clone, Copy, Debug)]
pub struct Hang {
    /// The canvas as far as it is seen.
    pub well: Bounds<Pixels>,
    /// All of it. The field keeps to its middle while something comes out
    /// over a side of it.
    pub whole: Bounds<Pixels>,
    /// From 0 to 1.
    pub open: f32,
    /// How wide the piece is that comes out beneath the line, where there is
    /// one.
    pub piece: Option<Pixels>,
    /// How wide what is out of that piece at rest is, and how far it has come
    /// out, from 0 to 1.
    pub tab: Option<(Pixels, f32)>,
    /// How much higher than one line the words are.
    pub grown: Pixels,
    /// What stays free on each side of it while it is closed.
    pub beside: Pixels,
    /// Where it lies closed when that isn't the middle: its left and right
    /// edge, counted from the canvas's corner. It opens around the same place.
    pub over: Option<(Pixels, Pixels)>,
    /// Where the window's own buttons end, where they stand in the canvas's
    /// left or right upper corner.
    pub corners: (Option<Pixels>, Option<Pixels>),
    /// The left edge of a control that stays beside the open field.
    pub right_control: Option<Pixels>,
    /// In a small window it comes nearer to what stands beside it.
    pub ends: Option<Ends>,
}

impl Hang {
    /// How the canvas is cut around it. The width runs ahead of the height.
    fn cut(&self) -> CanvasCut {
        let Self {
            well,
            whole,
            open,
            piece,
            tab,
            grown,
            beside,
            over,
            corners,
            right_control,
            ends,
        } = *self;
        let mix = |a: Pixels, b: Pixels, t: f32| a + (b - a) * t;
        let wide = (open / motion::width_ahead()).min(1.);
        // Clear of the sides with what stands in their corner, and of the
        // window's own buttons.
        let side = size::control_l() + space::s16();
        let from = corners.0.map_or(well.left() + side, |end| {
            (end + space::s24()).max(well.left() + side)
        });
        let mut to = well.right() - side;
        for end in [corners.1, right_control].into_iter().flatten() {
            to = to.min(end - space::s24());
        }
        let mut from = from;
        if let Some(ends) = ends {
            let (narrow, least) = (size::field_narrow(), size::field_least());
            let usual = ((to - from - least) / (narrow - least)).clamp(0., 1.);
            let near = (
                mix(ends.closed.0, ends.open.0, wide),
                mix(ends.closed.1, ends.open.1, wide),
            );
            (from, to) = (mix(near.0, from, usual), mix(near.1, to, usual));
        }
        let to = to.max(from);
        // At rest both sides lie on whole points; on the way they glide.
        let closed = match over {
            Some((left, right)) => (whole.left() + left, whole.left() + right),
            None => {
                let width = closed(whole.size.width, beside);
                // What stands beside it gives way before its words do.
                let width = match ends {
                    Some(_) => width.max(size::field_least().min(to - from)),
                    None => width,
                };
                let middle = whole.center().x.round();
                (middle - width / 2., middle + width / 2.)
            }
        };
        let aside = (from - closed.0).max(Pixels::ZERO);
        let back = (closed.1 + aside - to).max(Pixels::ZERO);
        let closed = (
            (closed.0 + aside - back).max(from),
            (closed.1 + aside - back).max(from),
        );
        let opened = size::field_open().min((to - from).max(Pixels::ZERO));
        let left = (closed.0 + closed.1 - opened) / 2.;
        let left = left.min(to - opened).max(from);
        let (field_left, field_right) = (
            mix(closed.0, left, wide),
            mix(closed.1, left + opened, wide),
        );
        let field_bottom = well.top() + size::field_bar() + grown * open;
        let round = radius::window();
        let step = piece.filter(|_| open > 0. || tab.is_some_and(|(_, out)| out > 0.));
        let step = step.map(|piece| {
            // It keeps clear of the line's own corners.
            let most = field_right - field_left - (round + radius::field_turn()) * 2.;
            let rest = tab.map_or((piece, Pixels::ZERO), |(tab, out)| (tab, tab_high() * out));
            let piece = mix(rest.0, piece, wide).min(most).max(Pixels::ZERO);
            let left = ((field_left + field_right - piece) / 2.).round();
            Step {
                left,
                right: left + piece,
                bottom: field_bottom + mix(rest.1, size::field_piece().1, open),
                radius: round,
                turn: radius::field_turn(),
            }
        });
        CanvasCut {
            well,
            radius: radius::well(),
            field_left,
            field_right,
            field_bottom,
            field_radius: round,
            shoulder: radius::well(),
            left: corners.0,
            right: corners.1,
            corner_bottom: well.top() + size::field_bar(),
            step,
        }
    }

    pub(super) fn corner(&self) -> Pixels {
        self.cut().field_radius
    }

    /// Where its line lies in the window.
    pub fn bounds(&self) -> Bounds<Pixels> {
        let cut = self.cut();
        Bounds::from_corners(
            point(cut.field_left, self.well.top()),
            point(cut.field_right, cut.field_bottom),
        )
    }

    /// Where the piece beneath the line lies, as far as it has come out.
    pub fn piece(&self) -> Option<Bounds<Pixels>> {
        let cut = self.cut();
        cut.step.map(|step| {
            Bounds::from_corners(
                point(step.left, cut.field_bottom),
                point(step.right, step.bottom),
            )
        })
    }

    /// All that is covered by the two.
    pub fn sheet(&self) -> Bounds<Pixels> {
        let line = self.bounds();
        self.piece().map_or(line, |piece| line.union(&piece))
    }

    /// The outline of the material, for what draws it over a live page.
    pub fn shape(&self) -> CanvasCut {
        self.cut()
    }
}

/// What lies where the field hangs.
pub enum Under {
    /// Only what the window draws itself, which makes room for its material.
    Own,
    /// A live page. The window's material is laid over it, or a solid tone
    /// where the system has none for that.
    Page(Option<AnyElement>),
}

/// The field's body and the one edge around it and the canvas, over the whole
/// window.
pub fn body(hang: Hang, under: Under) -> impl IntoElement {
    let layer = || div().absolute().top_0().left_0().size_full();
    let (solid, veil) = match under {
        Under::Own => (false, None),
        Under::Page(veil) => (veil.is_none(), veil),
    };
    let ground = canvas(
        |_, _, _| (),
        move |_, _, window, cx| {
            let look = cx.look();
            let Hang { well, open, .. } = hang;
            let cut = hang.cut();
            // It lies on the canvas at rest, and what is under the open field
            // falls into its shadow.
            window.with_content_mask(Some(gpui::ContentMask { bounds: well }), |window| {
                let round = gpui::Corners::all(cut.field_radius);
                window.paint_drop_shadows(hang.bounds(), round, &look.shadow(Depth::Field));
                if open > 0. {
                    let mut shadow = look.shadow(Depth::Overlay);
                    for s in &mut shadow {
                        s.color = s.color.opacity(open);
                    }
                    let mut whole = hang.sheet();
                    whole.size.height = whole.bottom() - well.top();
                    whole.origin.y = well.top();
                    window.paint_drop_shadows(whole, round, &shadow);
                }
            });
            let frame = Frame::of(&look);
            #[cfg(windows)]
            let frame = if solid {
                Frame {
                    cover: look.tone.material,
                }
            } else {
                frame
            };
            cut.open_corners(&frame, window);
            #[cfg(feature = "measure")]
            let hangs = !cx.try_global::<MeasureField>().is_some_and(|m| m.0);
            #[cfg(not(feature = "measure"))]
            let hangs = true;
            if hangs {
                let cover = if solid {
                    look.tone.material
                } else {
                    frame.cover
                };
                cut.open_field(&Frame { cover }, window);
            }
        },
    );
    let edge = canvas(
        |_, _, _| (),
        move |_, _, window, cx| {
            let look = cx.look();
            let cut = hang.cut();
            Outline::Cut(cut).paint(&look.edge(Relief::Field, Reach::Window), window);
        },
    );
    // It has the outline itself, its shoulders at the window's edge too.
    let at = hang.sheet().extend(gpui::Edges {
        left: radius::well(),
        right: radius::well(),
        ..gpui::Edges::default()
    });
    layer()
        .child(ground.absolute().size_full())
        .children(veil.map(|veil| {
            div()
                .absolute()
                .left(at.left())
                .top(at.top())
                .w(at.size.width)
                .h(at.size.height)
                .child(veil)
        }))
        .child(edge.absolute().size_full())
}

#[cfg(feature = "measure")]
pub struct MeasureField(pub bool);
#[cfg(feature = "measure")]
impl gpui::Global for MeasureField {}

/// What the line says while the field is closed.
#[derive(Clone)]
pub struct Rest {
    pub lead: Lead,
    pub words: SharedString,
    /// More about it, quieter.
    pub detail: Option<SharedString>,
    /// That waits until the pointer is here.
    pub aside: bool,
    /// Only says what the field is for.
    pub hint: bool,
    pub keys: Option<SharedString>,
}

/// The input the words are in.
#[derive(Clone)]
pub enum Words {
    Line(Entity<InputState>),
    /// It grows, and says by how much.
    Lines(Entity<TextareaState>, Rc<Cell<Pixels>>),
}

impl Words {
    fn value(&self, cx: &App) -> SharedString {
        match self {
            Self::Line(input) => input.read(cx).value(),
            Self::Lines(input, _) => input.read(cx).value(),
        }
    }
    fn focused(&self, window: &Window, cx: &App) -> bool {
        let focus = match self {
            Self::Line(input) => input.read(cx).focus_handle(cx),
            Self::Lines(input, _) => input.read(cx).focus_handle(cx),
        };
        focus.is_focused(window)
    }
    fn draw(&self, name: SharedString) -> AnyElement {
        let step = text::reading();
        match self {
            Self::Line(input) => Input::new(input)
                .appearance(false)
                .px_0()
                .py_0()
                .h(step.line)
                .text_size(step.size)
                .aria_label(name)
                .into_any_element(),
            Self::Lines(input, grown) => {
                let grown = grown.clone();
                let high = canvas(
                    move |bounds, window, _| {
                        let more = (bounds.size.height - step.line).max(Pixels::ZERO);
                        if grown.replace(more) != more {
                            window.request_animation_frame();
                        }
                    },
                    |_, _, _, _| (),
                );
                div()
                    .relative()
                    .w_full()
                    .child(crate::parts::inline::lines(input, name, step))
                    .child(high.absolute().size_full())
                    .into_any_element()
            }
        }
    }
}

/// What is written in.
#[derive(Clone)]
pub struct Writing {
    pub input: Words,
    /// Something is typed.
    pub typed: bool,
    /// What it says while nothing is.
    pub hint: SharedString,
}

#[derive(IntoElement)]
pub struct Field {
    hang: Hang,
    rest: Rest,
    writing: Writing,
    lead: Option<AnyElement>,
    token: Option<AnyElement>,
    end: Option<AnyElement>,
    key: Option<AnyElement>,
    piece: Option<AnyElement>,
    open: Option<Handler>,
    closing: bool,
}

impl Field {
    pub fn new(hang: Hang, rest: Rest, writing: Writing) -> Self {
        Self {
            hang,
            rest,
            writing,
            lead: None,
            token: None,
            end: None,
            key: None,
            piece: None,
            open: None,
            closing: false,
        }
    }
    /// The mark before the words while they are written, in place of the one
    /// it has at rest.
    pub fn lead(mut self, lead: impl IntoElement) -> Self {
        self.lead = Some(lead.into_any_element());
        self
    }
    /// Where the words go, when that is not everywhere: it stands before them.
    pub fn token(mut self, token: impl IntoElement) -> Self {
        self.token = Some(token.into_any_element());
        self
    }
    /// What stands at the end of the line, closed or open.
    pub fn end(mut self, end: impl IntoElement) -> Self {
        self.end = Some(end.into_any_element());
        self
    }
    /// What Return does with the words, at the end of the line while there
    /// are any.
    pub fn key(mut self, key: impl IntoElement) -> Self {
        self.key = Some(key.into_any_element());
        self
    }
    /// What is on the piece beneath the line.
    pub fn piece(mut self, piece: impl IntoElement) -> Self {
        self.piece = Some(piece.into_any_element());
        self
    }
    pub fn on_open(mut self, open: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.open = Some(Rc::new(open));
        self
    }

    /// Only the resting line takes presses while the editor folds away.
    pub fn closing(mut self, closing: bool) -> Self {
        self.closing = closing;
        self
    }
}

/// How much of the closed line and of the typed words is seen.
struct Seen {
    rest: f32,
    typed: f32,
}

impl Seen {
    /// The closed words go before the others come, in the same place, so the
    /// two never lie over each other. A hint with nothing typed stays.
    fn at(open: f32, stays: bool) -> Self {
        if stays {
            return Self {
                rest: 1.,
                typed: 1.,
            };
        }
        let gone = motion::hint_gone();
        Self {
            rest: 1. - movement::between(open, 0., gone),
            typed: movement::between(open, gone, motion::words_come()),
        }
    }
}

/// Something beside the words, in the middle of the first of their lines.
fn beside(what: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(size::field_bar())
        .child(what)
}

fn line_of(ink: Hsla) -> Div {
    div()
        .absolute()
        .top_0()
        .left_0()
        .w_full()
        .h(size::field_bar())
        .flex()
        .items_center()
        .whitespace_nowrap()
        .text_color(ink)
}

/// The caret has its own room before what an empty line says.
fn hint_from() -> Pixels {
    space::s2()
}

impl Rest {
    fn words(&self, near: bool, look: &Look) -> Div {
        let ink = match (self.hint, near) {
            (true, false) => look.ink.tertiary,
            (true, true) => look.ink.secondary,
            (false, _) => look.ink.primary,
        };
        line_of(ink)
            .gap(space::s8())
            .when(self.hint, |el| el.pl(hint_from()))
            .child(div().min_w_0().one_line().child(self.words.clone()))
            .children(
                self.detail
                    .clone()
                    .filter(|_| near || !self.aside)
                    .map(|detail| {
                        let detail = div().flex_1().min_w_0().one_line().child(detail);
                        let joined = if self.aside {
                            -space::s8()
                        } else {
                            gpui::px(0.)
                        };
                        detail.ml(joined).text_color(look.ink.tertiary)
                    }),
            )
    }
}

impl RenderOnce for Field {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let open = self.hang.open;
        let bounds = self.hang.bounds();
        let bar = Touch::new(&"field".into(), Held::default(), window, cx);
        let near = open == 0. && bar.pointer(cx) != Pointer::Away;
        let shown = movement::between(open, motion::rows_from(), motion::rows_by());
        let Writing { input, typed, hint } = self.writing;
        let name = hint.clone();
        // The editor must receive Return on the very first frame, before
        // the opening animation has advanced.
        let writes = open > 0. || input.focused(window, cx);
        let stays = self.rest.hint && !typed;
        // What is written stays there as it closes, and is not dimmed for it.
        let same = typed && !self.rest.hint && self.rest.words == input.value(cx);
        let key_seen = Seen::at(open, stays).typed;
        let seen = match same {
            true if writes => Seen {
                rest: 0.,
                typed: 1.,
            },
            true => Seen {
                rest: 1.,
                typed: 1.,
            },
            false => Seen::at(open, stays),
        };
        let words = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .when(seen.rest > 0., |el| {
                el.child(self.rest.words(near, &look).opacity(seen.rest))
            })
            .when(writes && !typed && !stays, |el| {
                el.child(
                    line_of(look.ink.tertiary)
                        .pl(hint_from())
                        .opacity(seen.typed)
                        .child(hint),
                )
            })
            .when(writes, |el| {
                let from = (size::field_bar() - text::reading().line) / 2.;
                el.child(
                    div()
                        .absolute()
                        .top(from)
                        .left_0()
                        .w_full()
                        .text_color(look.ink.primary)
                        .opacity(seen.typed)
                        .child(input.draw(name.clone())),
                )
            });
        let closed = 1. - movement::arrival(open, 0.);
        let lead_ink = if near {
            look.ink.primary
        } else {
            look.ink.secondary
        };
        let line = div()
            .id("field")
            .role(Role::SearchInput)
            .aria_label(if self.rest.hint {
                name
            } else {
                self.rest.words.clone()
            })
            .flex()
            .flex_none()
            .gap(space::s8())
            .px(pad() + space::s6())
            .pr(pad())
            .h_full()
            .step(text::reading())
            .child(
                div()
                    .relative()
                    .flex_none()
                    .size(size::icon_m())
                    .mt((size::field_bar() - size::icon_m()) / 2.)
                    .mr(space::s2())
                    .map(|el| match self.lead.filter(|_| writes || same) {
                        // One mark gives way to the other in the same place.
                        Some(lead) => el
                            .when(seen.rest > 0. && !stays && !same, |el| {
                                el.child(
                                    div()
                                        .absolute()
                                        .opacity(seen.rest)
                                        .child(self.rest.lead.clone().draw(lead_ink, &look)),
                                )
                            })
                            .child(div().absolute().opacity(seen.typed).child(lead)),
                        None => el.child(self.rest.lead.clone().draw(lead_ink, &look)),
                    }),
            )
            .when_some(self.token.filter(|_| writes), |el, token| {
                el.child(beside(token).opacity(seen.typed))
            })
            .child(words)
            .when_some(self.rest.keys.filter(|_| closed > 0.), |el, keys| {
                el.child(beside(KeyHint(keys)).opacity(closed))
            })
            .children(self.end.map(beside))
            // What Return does stands beside the last line.
            .children(
                self.key
                    .filter(|_| writes && typed)
                    .map(|key| beside(key).self_end().mr(-space::s6()).opacity(key_seen)),
            )
            .when(bar.shows_focus(window), |el| {
                el.child(
                    div()
                        .absolute()
                        .inset(space::s6())
                        .h(size::field_bar() - space::s12())
                        .child(focus_ring(radius::groove(), &look)),
                )
            });
        // Open, the line belongs to the words in it.
        // Waiting for the first letter it is still the closed line.
        let line = if !writes || (open == 0. && !typed) {
            bar.wire(line, self.open.clone())
        } else {
            line
        };
        let under = self.hang.piece().zip(self.piece);
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_0()
            .key_context("Field")
            .child(
                div()
                    .absolute()
                    .left(bounds.left())
                    .top(bounds.top())
                    .w(bounds.size.width)
                    .h(bounds.size.height)
                    .overflow_hidden()
                    .occlude()
                    .child(movement::pointer_when(!self.closing, line))
                    // Already closed for the pointer: a press opens it again.
                    .when(self.closing, |el| {
                        let rest = div().id("field-rest").absolute().inset_0();
                        el.child(bar.wire(rest, self.open))
                    }),
            )
            // It slides out from beneath the line with what is on it, which
            // keeps to the middle.
            .when_some(under, |el, (at, piece)| {
                let whole = self.hang.piece.unwrap_or_default().max(at.size.width);
                let whole = match open {
                    1. => at.size.width,
                    _ => whole,
                };
                let sheet = div()
                    .absolute()
                    .left(at.left())
                    .top(at.top())
                    .w(at.size.width)
                    .h(at.size.height)
                    .overflow_hidden()
                    .occlude()
                    .child(
                        div()
                            .absolute()
                            .left((at.size.width - whole) / 2.)
                            .bottom_0()
                            .w(whole)
                            .h(size::field_piece().1)
                            .opacity(self.hang.tab.map_or(0., |(_, out)| out).max(shown))
                            .child(piece),
                    );
                el.child(movement::pointer_when(!self.closing, sheet))
            })
    }
}
