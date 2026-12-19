//! A picture from one of the pages.

use zephium_ui::parts::found::{Pane, Still};
use zephium_ui::tokens::radius;

use super::*;

impl AnswerLayer {
    pub(super) fn image(&self, block: &Block, width: f32, sight: &Sight) -> Option<Drawn> {
        let Part::Image {
            picture,
            alt,
            source,
        } = &block.part
        else {
            return None;
        };
        // One that never came leaves no empty frame behind.
        let picture = picture.clone()?;
        let pane = div().h(sight.scale.at(width * 0.56)).child(Pane {
            still: still(picture),
            corner: radius::row(),
            scale: sight.scale,
        });
        Some(Drawn::new(alt.clone(), pane).from(vec![*source]))
    }
}

/// A picture that is already there.
pub(in crate::shell::answer) fn still(picture: Arc<RenderImage>) -> Still {
    Still::Ready {
        ground: crate::shell::search::reads::ground(&picture),
        image: picture,
        seen: 1.,
    }
}
