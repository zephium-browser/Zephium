//! What a thing looks like, always in the same place.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, AnyElement, App, Div, IntoElement, ObjectFit, ParentElement, Pixels, RenderImage,
    RenderOnce, ScrollHandle, Styled, StyledImage as _, Window,
};

use super::{inner, PieceLook};
use crate::material::edge_layer;
use crate::parts::card::pane_edge;
use crate::tokens::{radius, Look};

/// The room a system leaves around the drawing of an app's icon.
const GROWN: f32 = if cfg!(target_os = "macos") { 1.15 } else { 1. };

#[derive(IntoElement)]
pub enum Face {
    /// A page as it was seen last.
    Seen(Arc<RenderImage>),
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

fn plate(look: &Look) -> Div {
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size_full()
        .rounded(inner())
        .overflow_hidden()
        .bg(look.fill.quiet)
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
        let look = super::glass(cx);
        match self {
            Self::Seen(picture) => div()
                .relative()
                .flex_none()
                .size_full()
                .child(page(picture, &look)),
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
                let ground = plate(&look).when_some(filled, |el, colour| el.bg(colour));
                match over {
                    Some(over) => ground.child(over),
                    None => ground.child(piece.shown(&scroll, cx)),
                }
            }
            Self::On(what) => plate(&look).child(what),
        }
        .rounded(radius::inner(inner(), gpui::Pixels::ZERO))
    }
}
