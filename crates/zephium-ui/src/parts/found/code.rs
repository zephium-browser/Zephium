//! What somebody types or pastes, inside a sentence. It stands in the font of
//! code and is measured as it is drawn, so that no line breaks otherwise.

use std::ops::Range;

use gpui::{SharedString, StyledText, TextRun};

use crate::look::text::mono;
use crate::tokens::Step;

/// Where code begins and ends. Nothing anybody writes has these.
const BEGINS: char = '\u{e000}';
const ENDS: char = '\u{e001}';
const TICK: char = '`';

/// `words` with what stands between ticks as code. Everything else of it is
/// said as `plain` says it, so that no figure of a command changes.
pub fn coded(words: &str, plain: impl Fn(&str) -> String) -> String {
    let pieces: Vec<&str> = words.split(TICK).collect();
    if pieces.len().is_multiple_of(2) {
        // One of them belongs to nothing.
        return plain(&words.replace(TICK, ""));
    }
    let piece = |(i, piece): (usize, &&str)| match i % 2 {
        0 if piece.is_empty() => String::new(),
        0 => plain(piece),
        _ => format!("{BEGINS}{piece}{ENDS}"),
    };
    pieces.iter().enumerate().map(piece).collect()
}

/// Words as they are set: without the marks, and where the code is.
pub(super) struct Set {
    pub words: String,
    pub codes: Vec<Range<usize>>,
    /// Where each of the marks stood, in the words as they are now.
    marks: Vec<usize>,
}

impl Set {
    pub fn of(words: &str) -> Option<Self> {
        if !words.contains(BEGINS) {
            return None;
        }
        let mut set = Self {
            words: String::with_capacity(words.len()),
            codes: vec![],
            marks: vec![],
        };
        let mut from = None;
        for c in words.chars() {
            match c {
                BEGINS => from = Some(set.words.len()),
                // Words that were cut may have lost its end.
                ENDS => set
                    .codes
                    .extend(from.take().map(|from| from..set.words.len())),
                _ => {
                    set.words.push(c);
                    continue;
                }
            }
            set.marks.push(set.words.len());
        }
        set.codes.extend(from.map(|from| from..set.words.len()));
        Some(set)
    }

    /// Where a place in these words is in those with the marks.
    pub fn back(&self, at: usize) -> usize {
        let before = self.marks.iter().filter(|mark| **mark < at).count();
        at + before * BEGINS.len_utf8()
    }

    pub fn runs(&self, step: Step) -> Vec<TextRun> {
        let run = |len, is_code: bool| {
            let mut font = step.font();
            if is_code {
                font.family = mono().into();
            }
            TextRun {
                len,
                font,
                color: gpui::black(),
                background_color: None,
                underline: None,
                strikethrough: None,
            }
        };
        let mut out = vec![];
        let mut at = 0;
        for code in &self.codes {
            out.push(run(code.start - at, false));
            out.push(run(code.len(), true));
            at = code.end;
        }
        out.push(run(self.words.len() - at, false));
        out.retain(|run| run.len > 0);
        out
    }

    pub fn drawn(self) -> StyledText {
        let code = |at: &Range<usize>| (at.clone(), mono().into());
        let codes: Vec<(_, SharedString)> = self.codes.iter().map(code).collect();
        // Another font is only given to what is set by itself.
        let itself = self.codes.into_iter().map(|at| (at, Default::default()));
        StyledText::new(self.words)
            .with_highlights(itself)
            .with_font_family_overrides(codes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_keeps_its_figures_and_its_place() {
        let words = coded("Set 1.5 with `use 1.85`, then `go`.", |said| {
            said.replace('.', ",")
        });
        let set = Set::of(&words).unwrap();
        assert_eq!(set.words, "Set 1,5 with use 1.85, then go,");
        let codes: Vec<&str> = set.codes.iter().map(|at| &set.words[at.clone()]).collect();
        assert_eq!(codes, ["use 1.85", "go"]);
        for word in ["with", "use", "then", "go", ","] {
            let (own, with) = (set.words.rfind(word), words.rfind(word));
            let back = set.back(own.unwrap());
            // A line that begins with code begins before its mark.
            assert!(words[back..]
                .trim_start_matches([BEGINS, ENDS])
                .starts_with(word));
            assert!(back <= with.unwrap());
        }
        // A tick that belongs to nothing, and words without one.
        assert_eq!(coded("rock `n roll", str::to_owned), "rock n roll");
        assert!(Set::of("plain").is_none());
    }
}
