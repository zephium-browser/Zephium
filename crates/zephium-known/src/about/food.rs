//! What is in a food, by its name or the number under its bar code.

use super::{About, Asked};

/// The number of a bar code: 8, 12 or 13 digits whose last checks the rest,
/// which a phone or account number very seldom does.
pub(crate) fn barcode(word: &str) -> bool {
    if !matches!(word.len(), 8 | 12 | 13) || !word.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let sum: u32 = word
        .bytes()
        .rev()
        .enumerate()
        .map(|(at, b)| u32::from(b - b'0') * if at % 2 == 1 { 3 } else { 1 })
        .sum();
    sum.is_multiple_of(10)
}

const ASKING: [&str; 22] = [
    "ile kalorii ma",
    "ile kalorii",
    "ile kcal ma",
    "wartosci odzywcze",
    "wartosc odzywcza",
    "kalorie",
    "kalorii",
    "kalorycznosc",
    "alergeny",
    "how many calories in",
    "calories in",
    "nutrition facts",
    "calories",
    "kcal",
    "nutrition",
    "ingredients",
    "allergens",
    "wie viele kalorien hat",
    "kalorien",
    "nahrwerte",
    "zutaten",
    "allergene",
];
const BESIDE: [&str; 8] = ["w", "ma", "a", "an", "the", "in", "of", "von"];
/// With these it is a recipe, a diet or the body that is asked about.
const OTHER: [&str; 24] = [
    "for",
    "dla",
    "fur",
    "do",
    "na",
    "przepis",
    "recipe",
    "rezept",
    "burn",
    "burned",
    "burning",
    "spalam",
    "spalic",
    "spalanie",
    "verbrennen",
    "verbrennt",
    "day",
    "dziennie",
    "tag",
    "deficit",
    "deficyt",
    "i",
    "my",
    "how",
];

pub(super) fn food(words: &str) -> Option<About> {
    let mut asked = Asked::new(words);
    let asking = asked.take(&ASKING);
    let code: Vec<String> = asked
        .rest()
        .filter(|w| barcode(&w.plain))
        .map(|w| w.plain.clone())
        .collect();
    if let [code] = &code[..] {
        asked.take(&[code]);
        return asked.done().then(|| About::Food {
            name_or_code: code.clone(),
        });
    }
    asked.take(&BESIDE);
    let rest: Vec<&str> = asked.rest().map(|w| w.raw.as_str()).collect();
    let other = asked.rest().any(|w| OTHER.contains(&w.plain.as_str()));
    (asking && !other && (1..=4).contains(&rest.len())).then(|| About::Food {
        name_or_code: rest.join(" "),
    })
}
