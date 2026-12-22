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
        ground: ground(&picture),
        image: picture,
        seen: 1.,
    }
}

/// The tone a thing was photographed on, also where the picture ends so close
/// that the thing touches its rim.
pub(in crate::shell::answer) fn ground(image: &RenderImage) -> Option<gpui::Hsla> {
    crate::shell::search::reads::ground(image).or_else(|| {
        let size = image.size(0);
        let (w, h) = (size.width.0.max(0) as usize, size.height.0.max(0) as usize);
        let bytes = image.as_bytes(0)?;
        if w < 32 || h < 32 || bytes.len() < w * h * 4 {
            return None;
        }
        let light = |x: usize, y: usize| {
            let at = (y * w + x) * 4;
            bytes[at..at + 3].iter().all(|b| *b > 246)
        };
        let (right, bottom) = (w - 1, h - 1);
        let corners = [(0, 0), (right, 0), (0, bottom), (right, bottom)];
        let corners = corners.iter().filter(|(x, y)| light(*x, *y)).count();
        let rim = (0..32).flat_map(|i| {
            let (x, y) = (right * i / 31, bottom * i / 31);
            [(x, 0), (x, bottom), (0, y), (right, y)]
        });
        let rim = rim.filter(|(x, y)| light(*x, *y)).count();
        (corners >= 3 && rim >= 72).then(gpui::white)
    })
}
