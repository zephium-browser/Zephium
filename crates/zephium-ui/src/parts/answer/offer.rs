//! A picture of a thing, and how large a figure is set.

use gpui::{
    div, img, App, IntoElement, ObjectFit, ParentElement, Pixels, RenderOnce, Styled,
    StyledImage as _, Window,
};

use super::Scale;
use crate::material::edge_layer;
use crate::parts::card::pane_edge;
use crate::parts::found::{Pane, Still};
use crate::tokens::{text, ActiveLook, Step};

/// Figures are read from further away than words.
pub fn figure() -> Step {
    Step {
        weight: text::title().weight,
        ..text::heading()
    }
}

/// A picture of a thing with air around it, on the ground it was taken on.
/// Any other fills its place.
#[derive(IntoElement)]
pub struct Plate {
    pub still: Still,
    pub corner: Pixels,
    pub air: Pixels,
    pub scale: Scale,
}

impl RenderOnce for Plate {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let (s, corner) = (self.scale, self.scale.of(self.corner));
        match self.still {
            Still::Ready {
                image,
                ground: Some(ground),
                seen,
            } => div()
                .relative()
                .size_full()
                .rounded(corner)
                .opacity(seen)
                .bg(ground)
                .child(
                    div().absolute().inset(s.of(self.air)).child(
                        img(image)
                            .absolute()
                            .size_full()
                            .object_fit(ObjectFit::Contain),
                    ),
                )
                .child(edge_layer(corner, pane_edge(&look)))
                .into_any_element(),
            still => Pane {
                still,
                corner: self.corner,
                scale: s,
            }
            .into_any_element(),
        }
    }
}
