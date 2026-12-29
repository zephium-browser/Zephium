//! The field: the window's own material, hanging from the top edge into the
//! canvas. Closed it is one line; open it is the line and one row that says
//! who is asked and with what.
//!
//! What it leads to lies in a card of its own [`under`] it, with a gap, so
//! the field never changes its size while words are typed.
//!
//! Its owner keeps how far it is open and says what is in it; this draws it
//! and the one edge around it and the canvas.

pub mod models;
pub mod sites;
pub mod under;

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, point, AnyElement, App, Bounds, Div, ElementId, Entity, Focusable, Hsla,
    InteractiveElement, IntoElement, ParentElement, Pixels, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, Styled, Window,
};
use gpui_component::input::{Input, InputState};

use super::{Changed, Handler, Held, KeyHint, Lead, ListRow, Place, Pointer, Slip, Touch, Typed};
use crate::material::{focus_ring, CanvasCut, Frame, Outline, Reach, Relief};
use crate::movement;
use crate::tokens::{motion, radius, size, space, text, ActiveLook, Depth, Look};

fn pad() -> Pixels {
    space::s12()
}

/// The height of the field when it is open over the row of controls and
/// `rows` rows.
pub fn height(rows: usize) -> Pixels {
    tall(controls_height() + size::control_l() * rows as f32)
}

/// Its height over parts `parts` high.
pub fn tall(parts: Pixels) -> Pixels {
    size::field_bar() + parts + space::s8()
}

/// The height of [`controls`] with the room around them.
pub fn controls_height() -> Pixels {
    space::s4() + size::control_m() + space::s12()
}

/// How wide it is closed in a canvas `wide`, with `beside` free on each side.
pub fn closed(wide: Pixels, beside: Pixels) -> Pixels {
    size::field_closed().min(wide - beside.max(space::s32()) * 2.)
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
    /// Its height when it is open.
    pub tall: Pixels,
    /// How far its sheet goes on below that, for what the words lead to.
    pub below: Pixels,
    /// What stays free on each side of it while it is closed.
    pub beside: Pixels,
    /// Where it lies closed when that isn't the middle: its left and right
    /// edge, counted from the canvas's corner. It opens around the same place.
    pub over: Option<(Pixels, Pixels)>,
    /// Where the window's own buttons end, where they stand in the canvas's
    /// left or right upper corner.
    pub corners: (Option<Pixels>, Option<Pixels>),
}

impl Hang {
    /// How the canvas is cut around it. The width runs ahead of the height.
    fn cut(&self) -> CanvasCut {
        let Self {
            well,
            whole,
            open,
            tall,
            below,
            beside,
            over,
            corners,
        } = *self;
        let mix = |a: Pixels, b: Pixels, t: f32| a + (b - a) * t;
        let wide = (open / motion::width_ahead()).min(1.);
        // Clear of the sides, and of the window's own buttons.
        let from = corners.0.map_or(well.left() + space::s32(), |end| {
            (end + space::s24()).max(well.left() + space::s32())
        });
        let to = corners.1.map_or(well.right() - space::s32(), |end| {
            (end - space::s24()).min(well.right() - space::s32())
        });
        // At rest both sides lie on whole points; on the way they glide.
        let closed = match over {
            Some((left, right)) => (whole.left() + left, whole.left() + right),
            None => {
                let width = closed(whole.size.width, beside);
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
        CanvasCut {
            well,
            radius: radius::well(),
            field_left: mix(closed.0, left, wide),
            field_right: mix(closed.1, left + opened, wide),
            field_bottom: well.top() + mix(size::field_bar(), tall, open) + below,
            field_radius: radius::window(),
            shoulder: radius::well(),
            left: corners.0,
            right: corners.1,
            corner_bottom: well.top() + size::field_bar(),
        }
    }

    pub(super) fn corner(&self) -> Pixels {
        self.cut().field_radius
    }

    /// Where it lies in the window, without what is under it.
    pub fn bounds(&self) -> Bounds<Pixels> {
        let mut line = self.sheet();
        line.size.height -= self.below;
        line
    }

    /// All of the sheet.
    pub fn sheet(&self) -> Bounds<Pixels> {
        let cut = self.cut();
        Bounds::from_corners(
            point(cut.field_left, self.well.top()),
            point(cut.field_right, cut.field_bottom),
        )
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
            let hung = hang.sheet();
            // What is under the open field falls into its shadow.
            window.with_content_mask(Some(gpui::ContentMask { bounds: well }), |window| {
                let mut shadow = look.shadow(Depth::Overlay);
                for s in &mut shadow {
                    s.color = s.color.opacity(open);
                }
                window.paint_drop_shadows(hung, gpui::Corners::all(cut.field_radius), &shadow);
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
            Outline::Cut(hang.cut()).paint(&look.edge(Relief::Raised, Reach::Window), window);
        },
    );
    let at = hang.sheet();
    layer()
        .child(ground.absolute().size_full())
        .children(veil.map(|veil| {
            div()
                .absolute()
                .left(at.left())
                .top(at.top())
                .w(at.size.width)
                .h(at.size.height)
                .rounded_b(hang.corner())
                .overflow_hidden()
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

/// What is written in.
#[derive(Clone)]
pub struct Writing {
    pub input: Entity<InputState>,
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
    parts: Vec<AnyElement>,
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
            parts: Vec::new(),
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
    /// What it opens into, top to bottom.
    pub fn part(mut self, part: impl IntoElement) -> Self {
        self.parts.push(part.into_any_element());
        self
    }
    pub fn children(mut self, parts: Vec<AnyElement>) -> Self {
        self.parts.extend(parts);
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

fn line_of(ink: Hsla) -> Div {
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .items_center()
        .whitespace_nowrap()
        .text_color(ink)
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
        // Everything below the line comes in as one piece, with the foot.
        let shown = movement::between(open, motion::rows_from(), motion::rows_by());
        let rise = motion::menu_rise() * (1. - open);
        let Writing { input, typed, hint } = self.writing;
        let name = hint.clone();
        // The editor must receive Return on the very first frame, before
        // the opening animation has advanced.
        let writes = open > 0. || input.read(cx).focus_handle(cx).is_focused(window);
        let stays = self.rest.hint && !typed;
        let seen = Seen::at(open, stays);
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
                el.child(line_of(look.ink.tertiary).opacity(seen.typed).child(hint))
            })
            .when(writes, |el| {
                el.child(
                    line_of(look.ink.primary).opacity(seen.typed).child(
                        Input::new(&input)
                            .appearance(false)
                            .px_0()
                            .py_0()
                            .h(text::reading().line)
                            .text_size(text::reading().size)
                            .aria_label(name.clone()),
                    ),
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
            .items_center()
            .gap(space::s8())
            .px(pad() + space::s6())
            .pr(pad())
            .h(size::field_bar())
            .step(text::reading())
            .child(
                div()
                    .relative()
                    .flex_none()
                    .size(size::icon_m())
                    .mr(space::s2())
                    .map(|el| match self.lead.filter(|_| writes) {
                        // One mark gives way to the other in the same place.
                        Some(lead) => el
                            .when(seen.rest > 0. && !stays, |el| {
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
                el.child(div().flex_none().opacity(seen.typed).child(token))
            })
            .child(words)
            .when_some(self.rest.keys.filter(|_| closed > 0.), |el, keys| {
                el.child(div().flex_none().opacity(closed).child(KeyHint(keys)))
            })
            .children(self.end)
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
        div()
            .absolute()
            .left(bounds.left())
            .top(bounds.top())
            .w(bounds.size.width)
            .h(bounds.size.height)
            .overflow_hidden()
            .key_context("Field")
            .when(!self.closing, |el| el.occlude())
            .child(movement::pointer_when(!self.closing, line))
            .when(self.closing, |el| {
                let rest = div()
                    .id("field-rest")
                    .absolute()
                    .top_0()
                    .left_0()
                    .w_full()
                    .h(size::field_bar())
                    .occlude();
                el.child(bar.wire(rest, self.open))
            })
            .when(open > 0., |el| {
                let rows = div()
                    .relative()
                    .top(-rise)
                    .opacity(shown)
                    .flex()
                    .flex_col()
                    .px(pad())
                    .children(self.parts);
                el.child(movement::pointer_when(!self.closing, rows))
            })
    }
}

/// The one row with everything: how it is asked on the left, what is added
/// and sent on the right.
pub fn controls(left: Vec<AnyElement>, right: Vec<AnyElement>) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(space::s8())
        .h(size::control_m())
        .mt(space::s4())
        .mb(space::s12())
        .children(left)
        .child(div().flex_1())
        .children(right)
}

/// What was found, with one slip under the chosen row.
#[derive(IntoElement)]
pub struct Found {
    id: ElementId,
    rows: Vec<ListRow>,
    chosen: usize,
    by_keys: bool,
    over: Option<Changed<usize>>,
}

impl Found {
    /// `by_keys` says the keyboard chose the row, so the slip slides there.
    pub fn new(id: impl Into<ElementId>, rows: Vec<ListRow>, chosen: usize, by_keys: bool) -> Self {
        Self {
            id: id.into(),
            rows,
            chosen,
            by_keys,
            over: None,
        }
    }
    /// The pointer came to another row.
    pub fn on_over(mut self, over: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.over = Some(Rc::new(over));
        self
    }
}

impl RenderOnce for Found {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let place = Place::default();
        let slip = Slip::new(self.id.clone(), &place, radius::groove()).at_once(!self.by_keys);
        let rows = self.rows.into_iter().enumerate().map(|(i, row)| {
            let over = self.over.clone().filter(|_| i != self.chosen);
            div()
                .id(("row", i))
                .when_some(over, |el, over| {
                    el.on_mouse_move(move |_, window, cx| over(i, window, cx))
                })
                .child(row.chosen(i == self.chosen).place(&place, i as u128))
        });
        div()
            .id(self.id)
            .role(Role::List)
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .mx(-space::s4())
            .child(div().absolute().top_0().left_0().size_full().child(slip))
            .children(rows)
    }
}
