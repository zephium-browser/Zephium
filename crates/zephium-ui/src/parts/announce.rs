//! What a screen reader is told when something happens that nobody asked
//! about: an answer has come, a page is there, a download is done. Nothing is
//! drawn and the keyboard stays where it is.

use gpui::{IntoElement, SharedString, Styled as _};
use gpui_component::live_region::LiveRegion;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Announcer {
    said: SharedString,
    /// The platforms speak a change only: the same words said twice differ by
    /// a mark nobody hears.
    again: bool,
}

/// No more than this is read out. A title may be a whole paragraph.
const LONGEST: usize = 240;

impl Announcer {
    pub fn say(&mut self, words: &str) {
        let mut words = words.trim().to_owned();
        if let Some((at, _)) = words.char_indices().nth(LONGEST) {
            words.truncate(at);
        }
        self.again = words == self.said.trim_end_matches('\u{200b}') && !self.again;
        if self.again {
            words.push('\u{200b}');
        }
        self.said = words.into();
    }

    /// The last words, for whoever checks what was said.
    pub fn said(&self) -> &str {
        self.said.trim_end_matches('\u{200b}')
    }

    /// Stands in the window all the time, so that only its words change.
    pub fn region(&self) -> impl IntoElement {
        LiveRegion::new("announcer", self.said.clone())
            .absolute()
            .size_0()
            .overflow_hidden()
    }
}

#[cfg(test)]
mod tests {
    use super::Announcer;

    #[test]
    fn the_same_words_twice_are_a_change_and_long_ones_are_cut() {
        let mut said = Announcer::default();
        let mut heard = Vec::new();
        for _ in 0..3 {
            said.say("Copied");
            heard.push(said.said.to_string());
            assert_eq!(said.said(), "Copied");
        }
        assert_ne!(heard[0], heard[1]);
        assert_ne!(heard[1], heard[2]);
        said.say(&"é".repeat(400));
        assert_eq!(said.said().chars().count(), super::LONGEST);
    }
}
