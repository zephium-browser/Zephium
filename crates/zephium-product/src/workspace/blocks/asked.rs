//! The amounts of money a page asks for, however it writes them: a label
//! often runs into one ("from154 zł"), and the money into the figure
//! ("180zł").

use super::value::{same_money, Number};
use crate::workspace::{formula, money};
use std::ops::Range;

const BLANK: [char; 3] = [' ', '\u{a0}', '\u{202f}'];
const SIGNS: &str = "$€£¥₴₽₹₺₩₪฿₫₸₾";

/// Every amount in `text` with the money it is in.
pub(super) fn amounts(text: &str) -> impl Iterator<Item = Number> + '_ {
    spots(text).map(|(_, number)| number)
}

/// The same, each with where it stands, and its money with it.
pub(super) fn spots(text: &str) -> impl Iterator<Item = (Range<usize>, Number)> + '_ {
    let digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
    let mut from = 0;
    std::iter::from_fn(move || loop {
        let at = from + text[from..].find(|c: char| c.is_ascii_digit())?;
        let mut end = at;
        while let Some(c) = text[end..].chars().next() {
            let rest = &text[end + c.len_utf8()..];
            let ahead = rest.chars().take_while(char::is_ascii_digit).count();
            let goes = match c {
                '0'..='9' => true,
                '.' | ',' | '\'' => ahead > 0,
                c if BLANK.contains(&c) => ahead == 3,
                _ => false,
            };
            if !goes {
                break;
            }
            end += c.len_utf8();
        }
        from = end;
        // The end of a longer one that began somewhere else.
        let mut before = text[..at].chars().rev();
        if matches!(before.next(), Some('.' | ',')) && digit(before.next()) {
            continue;
        }
        let Some(is) = formula::amount(&text[at..end]) else {
            continue;
        };
        let after = text[end..].trim_start_matches(BLANK);
        let after = after.trim_start_matches([',', '.', '-', '–']);
        let after = after.trim_start_matches(BLANK);
        let ahead = text[..at].trim_end_matches(BLANK);
        // A sign says it, whatever it runs into; a word has to be one.
        let sign = |c: Option<char>| c.filter(|c| SIGNS.contains(*c)).map(String::from);
        let word = |w: &str| money::currency(w).then(|| w.to_owned());
        let other = |c: char| !c.is_alphabetic();
        let behind = sign(after.chars().next())
            .or_else(|| word(&after[..after.find(other).unwrap_or(after.len())]));
        let before = sign(ahead.chars().next_back())
            .or_else(|| word(&ahead[ahead.trim_end_matches(char::is_uppercase).len()..]));
        // "$5 USD" says it on both sides.
        let begins = before.as_ref().map_or(at, |w| ahead.len() - w.len());
        let ends = text.len() - after.len() + behind.as_ref().map_or(0, String::len);
        let ends = if behind.is_some() { ends } else { end };
        if let Some(unit) = behind.or(before) {
            let unit = same_money(&unit).to_owned();
            return Some((begins..ends, Number { is, unit }));
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::blocks::value::priced;

    #[test]
    fn an_amount_is_read_however_a_page_runs_it_together() {
        let page =
            "Ceny z 19 stronod235 zł Zinar\n180zł / noc w weekend. 1 299,00 zł, from€80 a night, \
                    USD 1,249.50 or 99,- Kč; it weighs 254 g and has 4 stars";
        let there = |text: &str| {
            let want = priced(text).unwrap();
            amounts(page).any(|is| is == want)
        };
        for text in ["235 zł", "180 PLN", "1299 zł", "€80", "$1249.50", "99 Kč"] {
            assert!(there(text), "{text}");
        }
        for text in ["35 zł", "299 zł", "19 zł", "254 zł", "€180", "4 zł"] {
            assert!(!there(text), "{text}");
        }
    }
}
