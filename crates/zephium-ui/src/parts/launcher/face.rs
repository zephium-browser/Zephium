//! What a thing looks like, always in the same place and of the same size.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, Animation, AnimationExt as _, AnyElement, App, Div, Hsla, InteractiveElement,
    IntoElement, ObjectFit, ParentElement, Pixels, RenderImage, RenderOnce, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, Styled, StyledImage as _, Window,
};

use super::{inner, KeyCaps, PieceLook};
use crate::material::edge_layer;
use crate::parts::card::pane_edge;
use crate::parts::{Handler, Typed};
use crate::sign::{Glyph, Sign};
use crate::tokens::{motion, radius, size, space, text, ActiveLook, Look};

/// How much of its own colour lies on the plate behind a thing.
const TINT: [f32; 2] = [0.2, 0.13];
/// The room a system leaves around the drawing of an app's icon.
const GROWN: f32 = if cfg!(target_os = "macos") { 1.15 } else { 1. };

#[derive(IntoElement)]
pub enum Face {
    /// A page as it was seen last. `came` names one that was read only after
    /// its words were there: it comes in over `under`.
    Seen {
        picture: Arc<RenderImage>,
        came: Option<SharedString>,
        under: Box<Face>,
    },
    /// An app by its icon, on a plate of its colour.
    Icon {
        icon: Option<Arc<RenderImage>>,
        tint: Option<Hsla>,
    },
    /// A site without a picture: its letter in its colour.
    Letter {
        name: SharedString,
        tint: Option<Hsla>,
    },
    Sign(Sign),
    /// What was worked out, its unit quieter, and a line below it.
    Figure {
        value: SharedString,
        unit: SharedString,
        about: SharedString,
    },
    Switch {
        on: bool,
        press: Handler,
    },
    Keys {
        keys: SharedString,
        quiet: bool,
    },
    /// Something that was copied, and how far it is read.
    Piece(PieceLook, ScrollHandle),
    /// Drawn on the plate as it is.
    On(AnyElement),
    /// Somebody, who stands there without any plate.
    Who(Arc<RenderImage>),
}

/// An app's icon, as large as other things of this size look.
pub fn icon(picture: Arc<RenderImage>, side: Pixels) -> Div {
    let out = side * (GROWN - 1.) / 2.;
    div().relative().flex_none().size(side).child(
        img(picture)
            .absolute()
            .left(-out)
            .top(-out)
            .size(side * GROWN),
    )
}

fn plate(tint: Option<Hsla>, look: &Look) -> Div {
    let (wide, high) = size::launcher_face();
    let tint = tint.map(|tint| tint.opacity(TINT[usize::from(!look.is_dark())]));
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(wide)
        .h(high)
        .rounded(inner())
        .overflow_hidden()
        .bg(tint.unwrap_or(look.fill.quiet))
        .child(
            div()
                .absolute()
                .inset_0()
                .child(edge_layer(inner(), pane_edge(look))),
        )
}

/// A page begins at its top left, and that is where one knows it by. What
/// doesn't fit is cut at the foot and the right.
fn page(picture: Arc<RenderImage>, look: &Look) -> Div {
    let drawn = gpui::canvas(
        |_, _, _| (),
        move |slot, (), window, _| {
            let own = picture.size(0);
            let (wide, high) = (own.width.0.max(1) as f32, own.height.0.max(1) as f32);
            let grown = (slot.size.width / wide).max(slot.size.height / high);
            let whole = gpui::size(grown * wide, grown * high);
            let _ = window.paint_image(
                slot,
                gpui::Bounds::new(slot.origin, whole),
                gpui::Corners::all(inner()),
                picture,
                0,
                false,
            );
        },
    );
    covered(drawn.size_full(), look)
}

pub(super) fn covering(picture: Arc<RenderImage>, look: &Look) -> Div {
    let picture = img(picture)
        .size_full()
        .object_fit(ObjectFit::Cover)
        .rounded(inner());
    covered(picture, look)
}

fn covered(picture: impl IntoElement, look: &Look) -> Div {
    div()
        .absolute()
        .inset_0()
        .rounded(inner())
        .overflow_hidden()
        .child(picture)
        .child(
            div()
                .absolute()
                .inset_0()
                .child(edge_layer(inner(), pane_edge(look))),
        )
}

impl RenderOnce for Face {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        match self {
            Self::Seen {
                picture,
                came,
                under,
            } => {
                let shown = page(picture, &look);
                let (wide, high) = size::launcher_face();
                let own = div().relative().flex_none().w(wide).h(high);
                match came.filter(|_| !look.reduce_motion) {
                    None => own.child(shown),
                    Some(name) => own.child(*under).child(shown.with_animation(
                        name,
                        Animation::new(motion::switch()),
                        |el, t| el.opacity(t),
                    )),
                }
            }
            Self::Icon { icon: of, tint } => {
                plate(tint, &look).children(of.map(|of| icon(of, size::launcher_icon())))
            }
            Self::Letter { name, tint } => {
                let side = size::launcher_mark();
                let ink = match tint {
                    Some(tint) if crate::recipe::luminance(tint) > 0.45 => gpui::black(),
                    Some(_) => gpui::white(),
                    None => look.ink.primary,
                };
                plate(tint, &look).child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(side)
                        .rounded(side * 0.24)
                        .bg(tint.unwrap_or(look.fill.quiet_on))
                        .step(text::figure())
                        .text_color(ink)
                        .child(crate::parts::marks::first_letter(&name)),
                )
            }
            Self::Sign(sign) => plate(None, &look).child(
                Glyph::new(sign)
                    .size(size::launcher_mark() / 2.)
                    .color(look.ink.secondary),
            ),
            Self::Figure { value, unit, about } => {
                let long = value.chars().count() + unit.chars().count();
                let step = match long {
                    0..=10 => text::figure(),
                    11..=15 => text::display(),
                    16..=26 => text::heading(),
                    _ => text::lead(),
                };
                plate(None, &look).child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .max_w_full()
                        .px(size::launcher_edge())
                        .child(
                            div()
                                .flex()
                                .items_baseline()
                                .gap(space::s8())
                                .step(step)
                                .figures()
                                .text_color(look.ink.primary)
                                .child(value)
                                .when(!unit.is_empty(), |el| {
                                    el.child(div().text_color(look.ink.tertiary).child(unit))
                                }),
                        )
                        .when(!about.is_empty(), |el| {
                            el.child(
                                div()
                                    .step(text::reading())
                                    .text_color(look.ink.tertiary)
                                    .child(about),
                            )
                        }),
                )
            }
            Self::Switch { on, press } => {
                let high = size::launcher_app();
                let wide = high * 1.88;
                let inset = space::s4();
                let slab = high - inset * 2.;
                plate(None, &look).child(
                    div()
                        .id("launcher-switch")
                        .relative()
                        .w(wide)
                        .h(high)
                        .rounded_full()
                        .bg(if on {
                            look.ink.primary
                        } else {
                            look.fill.groove
                        })
                        .child(
                            div()
                                .absolute()
                                .top(inset)
                                .map(|el| if on { el.right(inset) } else { el.left(inset) })
                                .w(slab * 1.25)
                                .h(slab)
                                .rounded_full()
                                .bg(if on {
                                    look.fill.slab_on
                                } else {
                                    look.fill.slab_off
                                })
                                .shadow(look.shadow(crate::tokens::Depth::Slab)),
                        )
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            press(window, cx);
                        }),
                )
            }
            Self::Keys { keys, quiet } => plate(None, &look).child(KeyCaps::new(keys).quiet(quiet)),
            Self::Piece(piece, scroll) => {
                let filled = match &piece {
                    PieceLook::Colour(colour) => Some(*colour),
                    _ => None,
                };
                let over = match &piece {
                    PieceLook::Picture(Some(picture), _) if piece.covers() => {
                        Some(covering(picture.clone(), &look))
                    }
                    _ => None,
                };
                let ground = plate(None, &look).when_some(filled, |el, colour| el.bg(colour));
                match over {
                    Some(over) => ground.child(over),
                    None => ground.child(piece.shown(&scroll, cx)),
                }
            }
            Self::On(what) => plate(None, &look).child(what),
            Self::Who(who) => {
                let (wide, high) = size::launcher_face();
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .w(wide)
                    .h(high)
                    .child(img(who).size(high - space::s12()))
            }
        }
        .rounded(radius::inner(inner(), gpui::Pixels::ZERO))
    }
}
