//! What a page says of a thing in its own words, and how much of that is
//! enough to know what the thing is.

use crate::words::tokens;

/// The names of a shop's shelves that ran together are nothing one reads:
/// "Coffee · Filters · Basic 20 · Intense".
pub(crate) fn is_menu(text: &str) -> bool {
    const SAYS: usize = 7;
    let parts: Vec<&str> = text.split(" · ").collect();
    let says = |part: &&&str| part.split_whitespace().count() >= SAYS;
    parts.len() > 2 && parts.iter().filter(says).count() * 3 < parts.len()
}

/// The ends of its sentences, each behind its last sign. A point after one
/// letter or a figure ends none: "J. Smith", "4.2 GHz", "ul. Długa".
fn ends(text: &str) -> impl Iterator<Item = usize> + '_ {
    let marks = text.match_indices(['.', '!', '?']);
    marks.filter_map(|(at, mark)| {
        let end = at + mark.len();
        let after = text[end..].trim_start_matches(['”', '"', ')']);
        let begins = after.is_empty()
            || after
                .strip_prefix(' ')
                .is_some_and(|next| next.starts_with(|c: char| !c.is_lowercase()));
        let word = text[..at].rsplit(' ').next().unwrap_or_default();
        let count = |is: fn(char) -> bool| word.chars().filter(|c| is(*c)).count();
        let is_short = count(char::is_alphabetic) < 3 && count(char::is_numeric) < 3;
        let is_short = mark == "." && is_short;
        (begins && (!is_short || after.is_empty())).then_some(end)
    })
}

/// Its first words up to where one has understood what it is: whole
/// sentences, and no more than stand on three lines.
pub(crate) fn understood(text: &str) -> String {
    const ENOUGH: usize = 90;
    const MOST: usize = 240;
    let text = text.trim();
    let long = |end: usize| text[..end].chars().count();
    let mut best = None;
    for end in ends(text) {
        if best.is_some() && long(end) > MOST {
            break;
        }
        best = Some(end);
        if long(end) >= ENOUGH {
            break;
        }
    }
    best.map_or(text, |end| &text[..end]).to_owned()
}

/// The sentence of a page that says what the thing of this name is, "The 6205
/// is a ball bearing that …", if it begins with one.
pub(crate) fn defines(text: &str, name: &str) -> Option<String> {
    const IS: [&str; 20] = [
        "is", "was", "are", "were", "to", "jest", "są", "był", "była", "ist", "war", "sind", "est",
        "es", "è", "é", "belongs", "–", "—", "-",
    ];
    const LEAST: usize = 50;
    let name = tokens(name);
    let end = ends(text).next().unwrap_or(text.len());
    let first = text[..end].trim();
    let words: Vec<&str> = first.split_whitespace().collect();
    let is = words.iter().position(|word| IS.contains(word))?;
    // "Intel Core i7 (first generation) –".
    let before = words[..is].join(" ");
    let before = before.split(" (").next().unwrap_or_default();
    let before = tokens(before);
    let whole = before.concat();
    let all = tokens(first);
    let is_before = |word: &String| before.contains(word) || whole.contains(word.as_str());
    let has_figure = |word: &String| word.bytes().any(|b| b.is_ascii_digit());
    // "The 6205 is a ball bearing" says it of the "6205 bearing".
    let named = name
        .iter()
        .all(|w| is_before(w) || !has_figure(w) && all.contains(w));
    let is_told = named
        && name.iter().any(is_before)
        && before
            .last()
            .is_some_and(|last| name.iter().any(|w| w.contains(last)))
        && is <= name.len() + 5
        && first.chars().count() >= LEAST;
    (is_told && !is_menu(first)).then(|| first.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_menu_is_told_from_what_a_page_says() {
        assert!(is_menu(
            "Coffee · Filters · Basic 20 - beans 1 kg · Intense"
        ));
        assert!(!is_menu("Turn it off at the wall and wait · Hold the small button down for about a minute · Turn it on"));
        assert!(!is_menu("One sentence that says something of it."));
    }

    #[test]
    fn words_end_where_one_has_understood() {
        let text = "The river is 1,047 km long. It runs from the hills of Baden to the sea at St. \
                    Nowhere, past nine capitals. A third sentence tells of fish. And a fourth one.";
        let told = understood(text);
        assert!(told.ends_with("nine capitals."), "{told}");
        assert_eq!(understood("No end to it"), "No end to it");
    }

    #[test]
    fn what_a_thing_is_stands_in_the_first_sentence() {
        let says = |text: &str, name: &str| defines(text, name);
        let whole = "The 6205 is a 25 mm ball bearing that can be used in many machines.";
        assert_eq!(says(whole, "6205 bearing").as_deref(), Some(whole));
        assert_eq!(says(whole, "6305 bearing"), None);
        let card = "The GeForce RTX 4090 was a graphics card for those who wanted the most, out in 2022. More.";
        assert!(says(card, "RTX 4090").is_some_and(|said| said.ends_with("2022.")));
        assert_eq!(
            says(
                "Buy the RTX 4090 here. It is cheap and it is good and here today.",
                "RTX 4090"
            ),
            None
        );
    }
}
