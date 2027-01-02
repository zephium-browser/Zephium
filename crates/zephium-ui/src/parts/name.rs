//! A name on one line. Where it is too long it ends between two words, and a
//! file's name is cut in its middle, so that what kind of file it is stays.

use gpui::{
    canvas, div, App, Div, IntoElement, ParentElement, Pixels, RenderOnce, ShapedLine,
    SharedString, Styled, TextAlign, TextRun, TextStyle, TruncateFrom, Window, WindowTextSystem,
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

/// Words as they can stand on one line. Much of what is named comes from
/// outside, and a line break among it stops the shaper: it and every other
/// sign that only steers text becomes one space.
pub fn one_line(words: impl Into<SharedString>) -> SharedString {
    let words = words.into();
    let breaks = |c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}');
    if !words.contains(breaks) {
        return words;
    }
    let lines = words.split(breaks).map(str::trim);
    let lines: Vec<_> = lines.filter(|line| !line.is_empty()).collect();
    lines.join(" ").into()
}

/// A file's name as a person may judge it. Whoever sends a file chooses its
/// name, so nothing in it may turn the direction of writing round, hide, or
/// push its real ending away.
pub fn file_name(name: &str) -> String {
    let unseen = |c: char| {
        matches!(c,
            '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'
            | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}')
    };
    let blank = |c: char| {
        c.is_whitespace()
            || c.is_control()
            || matches!(
                c,
                '\u{115f}' | '\u{1160}' | '\u{2800}' | '\u{3164}' | '\u{ffa0}'
            )
    };
    let seen: String = name.chars().filter(|&c| !unseen(c)).collect();
    let words: Vec<&str> = seen.split(blank).filter(|word| !word.is_empty()).collect();
    let mut name = words.join(" ");
    if let Some(dot) = name.rfind('.') {
        let stem = name[..dot].trim_end().len();
        name.replace_range(stem..dot, "");
    }
    name
}

/// Where the part of a file's name begins that must stay in sight: its ending,
/// and a little before it, where a second one would be.
pub fn ending_at(name: &str) -> usize {
    const ENDING: usize = 8;
    const LONGEST: usize = 24;
    let little = name
        .char_indices()
        .rev()
        .nth(ENDING - 1)
        .map_or(0, |(at, _)| at);
    let dot = name.rfind('.');
    let dot = dot.filter(|&dot| name[dot..].chars().count() <= LONGEST);
    dot.map_or(little, |dot| dot.min(little))
}

/// A file's name cut to so many characters, in its middle.
pub fn cut_name(name: &str, most: usize) -> SharedString {
    let tail = &name[ending_at(name)..];
    if name.chars().count() <= most {
        return SharedString::from(name.to_owned());
    }
    let room = most.saturating_sub(tail.chars().count() + 1);
    let head: String = name.chars().take(room).collect();
    format!("{head}…{tail}").into()
}

/// A file's name on one line, cut in its middle where it does not fit.
pub(crate) fn with_ending(name: SharedString) -> Div {
    let at = ending_at(&name);
    let (head, tail) = (name[..at].to_owned(), name[at..].to_owned());
    div()
        .flex()
        .min_w_0()
        .overflow_hidden()
        .whitespace_nowrap()
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .child(head),
        )
        .child(
            div()
                .flex_none()
                .max_w_full()
                .overflow_hidden()
                .text_ellipsis_start()
                .child(tail),
        )
}

/// A name in the style of what it stands in.
#[derive(IntoElement)]
pub struct Name(SharedString);

impl Name {
    pub fn new(name: impl Into<SharedString>) -> Self {
        Self(one_line(name))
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
        let name = one_line(name.clone());
        let line = Self::shaped(&name, room, (&style, step.size), &system, cx);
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
    use gpui::{div, Context, IntoElement, ParentElement, Render, Styled, TestAppContext, Window};

    use super::{one_line, whole_words, Name};
    use crate::parts::{Segment, Segmented};
    use crate::tokens::size;

    #[test]
    fn a_line_break_becomes_one_space() {
        assert_eq!(one_line("Fix it \r\n\n then\ttest"), "Fix it then test");
        assert_eq!(one_line("\nAbove\u{2028}below\n"), "Above below");
        assert_eq!(one_line("  As it was  "), "  As it was  ");
    }

    const SAID: &str = "Fix the login\nand then\nlook at the tests";

    struct Shown;

    impl Render for Shown {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let choices = vec![Segment::new(SAID), Segment::new("No")];
            div()
                .w(size::menu_wide())
                .child(Name::new(SAID))
                .child(Segmented::new("ask", "Which", choices, 0))
        }
    }

    /// The shaper of one line stops the app at a line break.
    #[gpui::test]
    fn words_of_several_lines_can_be_drawn(cx: &mut TestAppContext) {
        cx.update(gpui_component::init);
        let (_, cx) = cx.add_window_view(|_, _| Shown);
        cx.run_until_parked();
        cx.update(|_, cx| {
            let step = crate::tokens::text::body();
            let (seen, _) = Name::seen(&SAID.into(), step, size::menu_wide() * 4., cx);
            assert_eq!(seen, "Fix the login and then look at the tests");
            crate::parts::found::width(SAID, step, cx);
        });
    }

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
