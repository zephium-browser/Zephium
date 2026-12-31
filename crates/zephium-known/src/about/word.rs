//! What a word means.

use super::{About, Asked};

/// The asking words of each language, and what may stand beside the word.
const ASKING: [(&str, &[&str], &[&str]); 3] = [
    (
        "en",
        &[
            "what does",
            "meaning of",
            "definition of",
            "define",
            "meaning",
            "definition",
        ],
        &["mean", "the", "word", "a"],
    ),
    (
        "pl",
        &[
            "co to znaczy",
            "co znaczy",
            "co oznacza",
            "co to oznacza",
            "znaczenie",
            "definicja",
        ],
        &["slowo", "slowa", "wyraz", "wyrazu"],
    ),
    (
        "de",
        &[
            "was bedeutet",
            "bedeutung von",
            "bedeutung",
            "definition von",
        ],
        &["das", "wort", "des", "wortes"],
    ),
];

pub(super) fn meaning(words: &str) -> Option<About> {
    ASKING.iter().find_map(|(language, asking, beside)| {
        let mut asked = Asked::new(words);
        // "define" and "meaning" stand at one end of what is asked.
        let count = asked.words.len();
        let ends = |phrase: &str| {
            let long = phrase.split(' ').count();
            let said = |from: usize| {
                let window = asked.words.get(from..from + long)?;
                let window: Vec<&str> = window.iter().map(|w| w.plain.as_str()).collect();
                Some(window.join(" ") == phrase)
            };
            long < count && (said(0) == Some(true) || said(count - long) == Some(true))
        };
        let starts = asking.iter().any(|phrase| ends(phrase));
        // "what does X mean" closes with its own word.
        // "what does the fox say" asks for no meaning.
        let said = |word: &str| asked.words.iter().any(|w| w.plain == word);
        let open = said("does") && !said("mean");
        if !starts || open || !asked.take(asking) {
            return None;
        }
        asked.take(beside);
        let rest: Vec<&str> = asked.rest().map(|w| w.raw.as_str()).collect();
        let letters = |word: &&str| {
            word.chars()
                .all(|c| c.is_alphabetic() || matches!(c, '-' | '\''))
        };
        // The meaning of life is not in a dictionary.
        let asks = (1..=2).contains(&rest.len()) && rest != ["life"];
        (asks && rest.iter().all(letters)).then(|| About::Word {
            word: rest.join(" "),
            language: (*language).to_owned(),
        })
    })
}
