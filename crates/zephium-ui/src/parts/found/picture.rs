//! Pictures on the map, which are never a grey box: until one is there its
//! place is a calm tone, and one that never comes leaves no place behind.

use std::sync::Arc;

use gpui::{
    div, img, App, Hsla, IntoElement, ObjectFit, ParentElement, Pixels, RenderImage, RenderOnce,
    Styled, StyledImage as _, Window,
};

use super::Scale;
use crate::material::edge_layer;
use crate::parts::card::pane_edge;
use crate::tokens::ActiveLook;

/// A picture on its way.
#[derive(Clone, Default)]
pub enum Still {
    /// There is none, so nothing keeps a place for it.
    #[default]
    None,
    Coming,
    Ready {
        image: Arc<RenderImage>,
        /// The tone around a thing photographed alone. It is shown whole on it.
        ground: Option<Hsla>,
        /// How far it has come in, from 0 to 1.
        seen: f32,
    },
}

impl Still {
    pub fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }
}

/// What a mark that has no ground of its own is seen on.
pub fn ground_for(dark_mark: bool) -> Hsla {
    if dark_mark {
        gpui::white().blend(gpui::black().opacity(0.03))
    } else {
        gpui::black().blend(gpui::white().opacity(0.1))
    }
}

/// A picture in a place of its own size.
#[derive(IntoElement)]
pub struct Pane {
    pub still: Still,
    pub corner: Pixels,
    pub scale: Scale,
}

impl RenderOnce for Pane {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let corner = self.scale.of(self.corner);
        let place = div()
            .relative()
            .size_full()
            .flex_none()
            .rounded(corner)
            .overflow_hidden();
        match self.still {
            Still::None => place,
            Still::Coming => place.bg(look.ink.primary.opacity(0.035)),
            Still::Ready {
                image,
                ground,
                seen,
            } => {
                let shown = img(image)
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .rounded(corner);
                let shown = match ground {
                    Some(_) => shown.object_fit(ObjectFit::Contain),
                    None => shown.object_fit(ObjectFit::Cover),
                };
                place
                    .bg(look.ink.primary.opacity(0.035))
                    .child(
                        div()
                            .relative()
                            .size_full()
                            .rounded(corner)
                            .opacity(seen)
                            .bg(ground.unwrap_or(gpui::transparent_black()))
                            .child(shown),
                    )
                    .child(edge_layer(corner, pane_edge(&look)))
            }
        }
    }
}
