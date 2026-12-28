//! Where copied words stood in their page, so that they can be found again.

use serde::{Deserialize, Serialize};

/// Characters kept of the words, and on each side of them.
const TEXT: usize = 400;
const SIDE: usize = 60;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spot {
    pub before: String,
    pub text: String,
    pub after: String,
}

/// The words are the person's own and are never written to a log.
impl std::fmt::Debug for Spot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Spot").finish_non_exhaustive()
    }
}

impl Spot {
    /// The same within its bounds, or none without words. Long words keep
    /// their beginning, and what follows that follows in the page; what stood
    /// before keeps its end.
    pub fn bounded(self) -> Option<Self> {
        let words = self.text.trim();
        if words.is_empty() {
            return None;
        }
        let cut = words.char_indices().nth(TEXT).map_or(words.len(), |c| c.0);
        let (text, rest) = words.split_at(cut);
        let over = self.before.chars().count().saturating_sub(SIDE);
        Some(Self {
            before: self.before.chars().skip(over).collect(),
            after: rest.chars().chain(self.after.chars()).take(SIDE).collect(),
            text: text.to_owned(),
        })
    }
}

#[test]
fn a_spot_keeps_the_words_next_to_each_other_and_says_none_of_them() {
    let spot = |before: &str, text: &str, after: &str| Spot {
        before: before.into(),
        text: text.into(),
        after: after.into(),
    };
    let long = format!("{}{}", "é".repeat(TEXT), "rest");
    let kept = spot(&format!("far{}", "b".repeat(SIDE)), &long, &"a".repeat(90))
        .bounded()
        .expect("spot");
    assert_eq!(kept.before, "b".repeat(SIDE));
    assert_eq!(kept.text, "é".repeat(TEXT));
    assert_eq!(kept.after, format!("rest{}", "a".repeat(SIDE - 4)));
    assert_eq!(kept.clone().bounded(), Some(kept));
    assert!(spot("a", " \n", "b").bounded().is_none());
    assert_eq!(format!("{:?}", spot("one", "two", "three")), "Spot { .. }");
}
