//! What a thing looks like, always in the same place.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, Animation, AnimationExt as _, AnyElement, App, Div, Hsla, IntoElement, ObjectFit,
    ParentElement, Pixels, RenderImage, RenderOnce, ScrollHandle, SharedString, Styled,
    StyledImage as _, Window,
};

use super::{inner, PieceLook};
use crate::material::edge_layer;
use crate::parts::card::pane_edge;
use crate::parts::Typed;
use crate::tokens::{motion, radius, size, text, ActiveLook, Look};

/// How much of its own colour lies on the plate behind a thing.
const TINT: [f32; 2] = [0.2, 0.13];
/// The room a system leaves around the drawing of an app's icon.
const GROWN: f32 = if cfg!(target_os = "macos") { 1.15 } else { 1. };

#[derive(IntoElement)]
pub enum Face {
    /// A page as it was seen last, and one that was read only after its words
    /// were there: it comes in over what stood for it.
    Seen(Arc<RenderImage>),
    Came {
        picture: Arc<RenderImage>,
        name: SharedString,
        over: Box<Face>,
    },
    /// A site without a picture: its letter in its colour.
    Letter {
        name: SharedString,
        tint: Option<Hsla>,
    },
    /// Something that was copied, and how far it is read.
    Piece(PieceLook, ScrollHandle),
    /// Drawn on the plate as it is.
    On(AnyElement),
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

impl Face {
    /// How tall it is, for what isn't drawn as large as any other thing.
    pub(super) fn height(&self, cx: &App) -> Option<Pixels> {
        match self {
            Self::Piece(piece, _) => piece.height(cx),
            _ => None,
        }
    }
}

fn plate(tint: Option<Hsla>, look: &Look) -> Div {
    let tint = tint.map(|tint| tint.opacity(TINT[usize::from(!look.is_dark())]));
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size_full()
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
            Self::Seen(picture) => div()
                .relative()
                .flex_none()
                .size_full()
                .child(page(picture, &look)),
            Self::Came {
                picture,
                name,
                over,
            } => {
                let shown = page(picture, &look);
                let own = div().relative().flex_none().size_full();
                if look.reduce_motion {
                    own.child(shown)
                } else {
                    let comes = Animation::new(motion::switch());
                    own.child(*over)
                        .child(shown.with_animation(name, comes, |el, t| el.opacity(t)))
                }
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
        }
        .rounded(radius::inner(inner(), gpui::Pixels::ZERO))
    }
}
