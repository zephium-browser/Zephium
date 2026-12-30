//! What a page says: its words as they are kept, and the place in them where
//! something looked for stands.
use std::ops::Range;
use unicode_normalization::UnicodeNormalization;

/// The most that is kept of one page's text.
pub const MAX_PAGE_WORDS: usize = 12 * 1024;
const BEFORE: usize = 32;
const AFTER: usize = 90;

fn folded(word: &str) -> String {
    word.nfd()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .flat_map(char::to_lowercase)
        .collect()
}

fn words(text: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    let mut rest = 0;
    std::iter::from_fn(move || {
        let start = rest + text[rest..].find(char::is_alphanumeric)?;
        let end = text[start..]
            .find(|c: char| !c.is_alphanumeric())
            .map_or(text.len(), |at| start + at);
        rest = end;
        Some(start..end)
    })
}

/// Each word of `query` as it is compared.
fn asked(query: &str) -> Vec<String> {
    words(query).map(|at| folded(&query[at])).collect()
}

/// Where words of `text` begin with a word of `query`, in order.
pub fn marks(text: &str, query: &str) -> Vec<Range<usize>> {
    let asked = asked(query);
    words(text)
        .filter_map(|at| {
            let word = folded(&text[at.clone()]);
            let found = asked.iter().find(|a| word.starts_with(a.as_str()))?;
            // An accent can make the word longer than what was typed.
            let count = found.chars().count();
            let end = text[at.clone()]
                .char_indices()
                .nth(count)
                .map_or(at.end, |(i, _)| at.start + i);
            Some(at.start..end)
        })
        .collect()
}

/// Whether every word of `query` begins a word of `text`.
pub fn holds(text: &str, query: &str) -> bool {
    let asked = asked(query);
    let there: Vec<String> = words(text).map(|at| folded(&text[at])).collect();
    asked
        .iter()
        .all(|a| there.iter().any(|w| w.starts_with(a.as_str())))
}

/// The sentence around the first word of `query` in `text`, on one line.
pub fn around(text: &str, query: &str) -> Option<String> {
    let first = marks(text, query).into_iter().next()?;
    let line = text[..first.start].rfind(['\n', '\r']).map_or(0, |i| i + 1);
    let sentence = text[line..first.start]
        .rfind(". ")
        .map_or(line, |i| line + i + 2);
    let mut start = sentence;
    let mut cut = false;
    if text[start..first.start].chars().count() > BEFORE {
        let back = text[..first.start]
            .char_indices()
            .rev()
            .take(BEFORE)
            .last()
            .map_or(first.start, |(i, _)| i);
        start = text[back..first.start]
            .find(' ')
            .map_or(first.start, |i| back + i + 1);
        cut = true;
    }
    let after = &text[first.start..];
    let end = after.find(['\n', '\r']).unwrap_or(after.len());
    let mut end = first.start + end;
    if let Some((i, _)) = text[first.start..end].char_indices().nth(AFTER) {
        let there = first.start + i;
        end = text[first.start..there]
            .rfind(' ')
            .map_or(there, |i| first.start + i);
    }
    let words = text[start..end].trim();
    Some(match cut {
        true => format!("\u{2026}{words}"),
        false => words.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_found_as_it_is_typed_and_shown_in_its_sentence() {
        let text = "Belém Tower\nOpen from ten. The tower is closed on Mondays and on the first of May.\nTickets";
        assert_eq!(
            around(text, "monday").unwrap(),
            "\u{2026}The tower is closed on Mondays and on the first of May."
                .trim_start_matches('\u{2026}')
        );
        assert!(holds(text, "belem tick"));
        assert!(!holds(text, "belem lift"));
        let line = "Belém Tower";
        assert_eq!(&line[marks(line, "belem")[0].clone()], "Belém");
        assert!(around(text, "lift").is_none());
        let long = "word ".repeat(40) + "needle " + &"more ".repeat(60);
        let found = around(&long, "needle").unwrap();
        assert!(found.starts_with('\u{2026}') && found.chars().count() < 130);
    }
}
