//! A picture from one of the pages.

use zephium_ui::parts::found::{Pane, Still};
use zephium_ui::tokens::radius;

use std::hash::{DefaultHasher, Hash, Hasher};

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

/// Whether a picture was taken and not made: a photograph has a great many
/// tones, and no few of them fill it. A title card, a logo or a screen of an
/// app shows nothing of a thing beside its name. A shop shows its things alone
/// on white, which is as good. What it gives is the same for the same
/// photograph, wherever that was found.
pub(in crate::shell) fn photograph(image: &RenderImage) -> Option<u64> {
    /// Bits of what a tone says, where the pixels are spread over tones.
    const TONES: f32 = 5.;
    const MOST: f32 = 0.3;
    /// The same of a thing alone on plain white, and how much of it there is.
    const THING: f32 = 3.;
    const LEAST: f32 = 0.06;
    let (tones, all) = tones(image)?;
    let most = tones.iter().copied().max().unwrap_or(0);
    let spread = |of: f32, without: u32| {
        let parts = tones.iter().filter(|n| **n > 0 && **n != without);
        let parts = parts.map(|n| *n as f32 / of.max(1.));
        parts.fold(0., |said, part| said - part * part.log2())
    };
    let (part, rest) = (most as f32 / all, all - most as f32);
    let scene = part <= MOST && spread(all, 0) >= TONES;
    let white = || ground(image).is_some_and(|tone| tone.l > 0.96);
    let thing = || rest / all >= LEAST && spread(rest, most) >= THING && white();
    (scene || thing()).then(|| {
        let mut hash = DefaultHasher::new();
        tones.hash(&mut hash);
        hash.finish()
    })
}

/// How many of its pixels are of each tone, and how many were looked at.
fn tones(image: &RenderImage) -> Option<(Vec<u32>, f32)> {
    const LOOKS: usize = 24_000;
    let pixels = image.as_bytes(0)?.as_chunks::<4>().0;
    let mut tones = vec![0u32; 1 << 12];
    // An odd step, so that it isn't the same columns in each line.
    let step = (pixels.len() / LOOKS).max(1) | 1;
    for [b, g, r, _] in pixels.iter().step_by(step) {
        let tone = [r, g, b]
            .iter()
            .fold(0, |t, c| t << 4 | usize::from(**c >> 4));
        tones[tone] += 1;
    }
    let all = tones.iter().sum::<u32>().max(1) as f32;
    Some((tones, all))
}

/// The tone a thing was photographed on, also where the picture ends so close
/// that the thing touches its rim.
pub(in crate::shell) fn ground(image: &RenderImage) -> Option<gpui::Hsla> {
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
