use gpui::{FontWeight, Styled};

use crate::look::{text, TextStep};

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
