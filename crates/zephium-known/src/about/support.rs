//! Until when something is supported.

use super::{About, Asked};

const ASKING: [&str; 20] = [
    "end of life",
    "end of support",
    "support end date",
    "support ends",
    "support end",
    "supported until",
    "still supported",
    "eol",
    "do kiedy jest wsparcie dla",
    "do kiedy wsparcie dla",
    "do kiedy wsparcie",
    "do kiedy wspierany",
    "do kiedy wspierana",
    "do kiedy wspierane",
    "koniec wsparcia",
    "support ende",
    "supportende",
    "ende des supports",
    "bis wann support",
    "bis wann wird",
];
const BESIDE: [&str; 24] = [
    "is",
    "for",
    "the",
    "of",
    "date",
    "dla",
    "do",
    "kiedy",
    "jest",
    "bedzie",
    "wsparcie",
    "wsparcia",
    "when",
    "does",
    "do",
    "will",
    "how",
    "long",
    "until",
    "von",
    "fur",
    "unterstutzt",
    "wann",
    "bis",
];

pub(super) fn support(words: &str) -> Option<About> {
    let mut asked = Asked::new(words);
    if !asked.take(&ASKING) {
        return None;
    }
    asked.take(&BESIDE);
    let rest: Vec<&str> = asked.rest().map(|w| w.raw.as_str()).collect();
    // A product and perhaps its version.
    let named = rest.iter().any(|w| w.starts_with(char::is_alphabetic));
    (named && rest.len() <= 3).then(|| About::Support {
        product: rest.join(" "),
    })
}
