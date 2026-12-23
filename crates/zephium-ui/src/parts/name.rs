//! A name on one line. Where it is too long it ends between two words.

use gpui::{
    canvas, App, IntoElement, ParentElement, Pixels, RenderOnce, ShapedLine, SharedString, Styled,
    TextAlign, TextRun, TextStyle, TruncateFrom, Window, WindowTextSystem,
};

use super::Step;

/// How much of `words` to keep when only `room` bytes of it fit: whole words,
/// and no little one at the end that only leads to the next. A first word that
/// is longer than most of the room is cut where it must be.
pub fn whole_words(words: &str, room: usize) -> usize {
    let mut room = room.min(words.len());
    while !words.is_char_boundary(room) {
        room -= 1;
    }
    let fits = &words[..room];
    let ends = words[room..].chars().next().is_none_or(char::is_whitespace);
    let mut kept = match fits.rfind(char::is_whitespace) {
        _ if ends => fits,
        Some(at) => &fits[..at],
        None => return room,
    };
    if kept.len() * 2 < room {
        return room;
    }
    while let Some((before, last)) = kept.trim_end().rsplit_once(char::is_whitespace) {
        let leads = last.chars().count() < 4 && last.chars().all(char::is_lowercase);
        // Rather than waste a good part of the room it stays.
        if !leads || before.len() * 4 < room * 3 {
            break;
        }
        kept = before;
    }
    kept.trim_end_matches(|c: char| c.is_whitespace() || ",:;.-–—·|".contains(c))
        .len()
}

/// A name in the style of what it stands in.
#[derive(IntoElement)]
pub struct Name(SharedString);

impl Name {
    pub fn new(name: impl Into<SharedString>) -> Self {
        Self(name.into())
    }

    /// What is seen of a name in this much room, and how wide that is.
    pub fn seen(name: &SharedString, step: Step, room: Pixels, cx: &App) -> (SharedString, Pixels) {
        let font = step.font();
        let style = TextStyle {
            font_family: font.family,
            font_features: font.features,
            font_fallbacks: font.fallbacks,
            font_weight: font.weight,
            font_style: font.style,
            ..Default::default()
        };
        let system = WindowTextSystem::new(cx.text_system().clone());
        let line = Self::shaped(name, room, (&style, step.size), &system, cx);
        (line.text.clone(), line.width().ceil())
    }

    fn shaped(
        name: &SharedString,
        room: Pixels,
        (style, size): (&TextStyle, Pixels),
        system: &WindowTextSystem,
        cx: &App,
    ) -> ShapedLine {
        let runs = |words: &SharedString| -> [TextRun; 1] { [style.to_run(words.len())] };
        let shape = |words: SharedString| {
            let runs = runs(&words);
            system.shape_line(words, size, &runs, None)
        };
        let whole = shape(name.clone());
        // Less than a point over is rounding, not a name too long.
        if whole.width().floor() <= room {
            return whole;
        }
        let cut = cx
            .text_system()
            .line_wrapper(style.font(), size)
            .truncation_range(name, room, "…", TruncateFrom::End);
        let Some(cut) = cut else { return whole };
        let kept = whole_words(name, cut.start);
        shape(format!("{}…", &name[..kept]).into())
    }
}

impl RenderOnce for Name {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let high = window.line_height();
        let name = self.0.clone();
        // The words themselves give it its width; they are drawn cut.
        gpui::div()
            .relative()
            .min_w_0()
            .h(high)
            .overflow_hidden()
            .whitespace_nowrap()
            .child(gpui::div().invisible().child(self.0))
            .child(
                canvas(
                    move |at, window, cx| {
                        let style = window.text_style();
                        let size = style.font_size.to_pixels(window.rem_size());
                        let system = window.text_system();
                        Self::shaped(&name, at.size.width, (&style, size), system, cx)
                    },
                    |at, line, window, cx| {
                        let high = window.line_height();
                        let _ = line.paint(at.origin, high, TextAlign::Left, None, window, cx);
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::whole_words;

    #[test]
    fn a_name_ends_between_two_words() {
        let of = |words: &'static str, room| &words[..whole_words(words, room)];
        assert_eq!(of("Noise cancelling headphones", 22), "Noise cancelling");
        assert_eq!(of("Noise cancelling headphones", 16), "Noise cancelling");
        assert_eq!(
            of("A weekend in the north of Italy", 18),
            "A weekend in the"
        );
        assert_eq!(of("Bread, flour and water", 7), "Bread");
        // One long word, or a long one after a short one, fills the room.
        assert_eq!(of("Donaudampfschifffahrt", 9), "Donaudamp");
        assert_eq!(of("Die Donaudampfschifffahrt", 14), "Die Donaudampf");
        assert_eq!(of("Grüße", 3), "Gr");
    }
}
