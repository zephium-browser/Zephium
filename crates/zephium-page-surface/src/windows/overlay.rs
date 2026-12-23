//! A page is below the GPUI base and shows through a cutout. The base also
//! owns the window chrome. Move only the card within it, keeping layout,
//! native exclusions and GPUI hits on the same physical pixel each frame.
use gpui::{
    px, BoxShadow, Div, HoverListenerMode, Hsla, Pixels, Stateful, StatefulInteractiveElement as _,
    Styled, Window,
};

pub struct EdgeSlide {
    offset: Pixels,
    progress: f32,
}

impl EdgeSlide {
    /// Left edge for a card whose resting position is inset from the window.
    /// Pass the full distance (width plus inset) to `from_left`.
    pub fn left(&self, inset: Pixels) -> Pixels {
        self.offset + inset
    }

    /// Drive just the enclosing cached view. A closing card stays mounted
    /// until the supplied spring has come to rest, including on reversal.
    pub fn from_left(
        window: &Window,
        width: Pixels,
        open: bool,
        advance: impl FnOnce(f32) -> (f32, bool),
    ) -> Option<Self> {
        let (progress, moving) = advance(if open { 1. } else { 0. });
        if moving {
            window.request_animation_frame();
        } else if !open {
            return None;
        }
        let progress = progress.clamp(0., 1.);
        let scale = window.scale_factor();
        Some(Self {
            offset: translation(width, progress, scale),
            progress,
        })
    }

    /// The D3D11 quad and shadow pipelines blend straight source colours
    /// into the premultiplied composition target. Fade only the cast shadow
    /// as its caster retreats offscreen, so no penumbra pops at removal.
    pub fn surface(
        self,
        slot: Stateful<Div>,
        radius: Pixels,
        fill: Hsla,
        mut shadows: Vec<BoxShadow>,
    ) -> Stateful<Div> {
        for shadow in &mut shadows {
            shadow.color.a *= self.progress;
        }
        slot.left(self.offset)
            .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
            .rounded(radius)
            .bg(fill)
            .shadow(shadows)
    }
}

// Snap the translation itself. Rounding just the right edge can move the
// left edge a half pixel into the window at 125% or 150%.
fn translation(width: Pixels, progress: f32, scale: f32) -> Pixels {
    px(((progress - 1.) * f32::from(width) * scale).round() / scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn odd_width_cards_meet_the_window_edge_at_fractional_scale() {
        for scale in [1., 1.25, 1.5] {
            let width = px(253.);
            assert_eq!(translation(width, 1., scale), px(0.));
            let mut last = -width;
            for step in 1..=100 {
                let offset = translation(width, step as f32 / 100., scale);
                assert!(offset >= last && offset <= px(0.));
                let physical = f32::from(offset) * scale;
                assert!((physical - physical.round()).abs() < 0.0001);
                last = offset;
            }
        }
    }
}
