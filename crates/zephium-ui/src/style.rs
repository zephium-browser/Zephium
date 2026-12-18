use gpui::{div, px, Div, FocusHandle, FontWeight, Pixels, Styled, Window};

use crate::look::{line, text, Look, TextStep};

/// Type helpers shared by every part.
pub trait TextStyled: Styled + Sized {
    fn text_step(self, step: TextStep) -> Self {
        self.text_size(step.size).line_height(step.line)
    }

    fn ui_font(self) -> Self {
        self.font_family(text::family())
    }

    fn medium(self) -> Self {
        self.font_weight(FontWeight::MEDIUM)
    }

    fn semibold(self) -> Self {
        self.font_weight(FontWeight::SEMIBOLD)
    }

    /// Wraps up to `lines`, then ends with an ellipsis.
    fn clamp_lines(self, lines: usize) -> Self {
        self.line_clamp(lines).text_ellipsis()
    }

    fn one_line(self) -> Self {
        self.whitespace_nowrap().overflow_hidden().text_ellipsis()
    }
}

impl<T: Styled> TextStyled for T {}

/// The keyboard focus ring around a shape whose corners have `radius`: two
/// points wide, two points out, its corners sharing the shape's centres.
/// Place it in a `relative()` parent that does not clip.
pub fn focus_ring(radius: Pixels, look: &Look) -> Div {
    let out = line::RING + line::RING_OFFSET;
    div()
        .absolute()
        .top(-out)
        .left(-out)
        .right(-out)
        .bottom(-out)
        .rounded(radius + out)
        .border_2()
        .border_color(look.palette.focus)
}

/// Whether `focus` holds the keyboard and was reached by it.
pub fn focus_visible(focus: &FocusHandle, window: &Window) -> bool {
    focus.is_focused(window) && window.last_input_was_keyboard()
}

/// One device pixel, for edges that must stay fine on any display.
pub fn hairline(window: &Window) -> Pixels {
    px(1. / window.scale_factor().max(1.))
}
