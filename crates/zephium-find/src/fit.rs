//! How well a name fits the words typed so far.

use unicode_normalization::{char::is_combining_mark, UnicodeNormalization as _};

/// Small letters without their accents, as names and words are compared.
pub fn fold(text: &str) -> String {
    if text.is_ascii() {
        return text.to_ascii_lowercase();
    }
    let mut plain = String::with_capacity(text.len());
    for c in text.nfd().filter(|c| !is_combining_mark(*c)) {
        match c {
            'ł' | 'Ł' => plain.push('l'),
            'ø' | 'Ø' => plain.push('o'),
            'đ' | 'Đ' => plain.push('d'),
            'ı' => plain.push('i'),
            'ß' => plain.push_str("ss"),
            'æ' | 'Æ' => plain.push_str("ae"),
            'œ' | 'Œ' => plain.push_str("oe"),
            '’' => plain.push('\''),
            c => plain.extend(c.to_lowercase()),
        }
    }
    plain
}

/// Which letters are in a text. A name without one of the letters typed is
/// put aside without being read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Letters(u64);

fn letter(c: char) -> u64 {
    1 << match c {
        'a'..='z' => c as u32 - 'a' as u32,
        '0'..='9' => 26 + c as u32 - '0' as u32,
        c => 36 + (c as u32 % 28),
    }
}

impl Letters {
    pub fn of(plain: &str) -> Self {
        let mut letters = plain.chars().filter(|c| !c.is_whitespace());
        Self(letters.by_ref().fold(0, |all, c| all | letter(c)))
    }
    /// The letters its words begin with.
    pub fn first(plain: &str) -> Self {
        Self(starts(plain).fold(0, |all, word| all | word.chars().next().map_or(0, letter)))
    }
    pub fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
    pub fn has(self, some: Self) -> bool {
        self.0 & some.0 == some.0
    }
}

fn starts(plain: &str) -> impl Iterator<Item = &str> {
    plain
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
}

/// What was typed, read once for all that it is compared with.
pub struct Typed {
    pub plain: String,
    letters: Letters,
    /// With one letter only the beginning of a word is meant.
    first: Option<Letters>,
}

impl Typed {
    pub fn new(words: &str) -> Self {
        let plain = fold(words.trim());
        let letters = Letters::of(&plain);
        let one = plain.chars().nth(1).is_none();
        Self {
            first: (one && plain.chars().all(char::is_alphanumeric)).then_some(letters),
            letters,
            plain,
        }
    }
    pub fn is_empty(&self) -> bool {
        self.plain.is_empty()
    }
    pub fn words(&self) -> impl Iterator<Item = &str> {
        self.plain.split_whitespace()
    }
    /// Whether a text with these letters is worth reading.
    pub fn may_fit(&self, letters: Letters, first: Letters) -> bool {
        letters.has(self.letters) && self.first.is_none_or(|own| first.has(own))
    }
}

/// What fits less than this has the word only in the middle of one of its own.
pub const BEGINS: f32 = 60.;

/// How well a name and an address fit every one of the words; nothing when
/// one of them is in neither. All of it is folded.
pub fn page(typed: &str, name: &str, address: &str) -> Option<f32> {
    let host = address.split(['/', '?']).next().unwrap_or_default();
    let mut least = f32::MAX;
    for word in typed.split_whitespace() {
        let begins = |text: &str| starts(text).any(|w| w.starts_with(word));
        let fit = if host.starts_with(word) {
            90.
        } else if begins(host) {
            80.
        } else if begins(name) {
            70.
        } else if address.contains(word) {
            35.
        } else if word.len() > 2 && name.contains(word) {
            25.
        } else {
            return None;
        };
        least = least.min(fit);
    }
    let whole = name.starts_with(typed);
    (least < f32::MAX).then_some(least + if whole { 12. } else { 0. })
}

/// How well a name alone fits: also by the first letters of its words, and
/// one that is typed in full comes before one it only begins.
pub fn name(typed: &str, name: &str) -> Option<f32> {
    if typed.is_empty() {
        return None;
    }
    if name == typed {
        return Some(100.);
    }
    if let Some(fit) = page(typed, name, "") {
        return Some(fit);
    }
    // "vsc" is Visual Studio Code.
    let short = typed.len() > 1 && !typed.contains(char::is_whitespace);
    let mut firsts = starts(name).filter_map(|w| w.chars().next());
    (short && typed.chars().all(|c| firsts.next() == Some(c))).then_some(64.)
}

/// How surely a name is meant: every word typed is a whole word of it, or
/// long enough at the beginning of one that it is no accident.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Sure {
    No,
    Begun,
    Whole,
}

pub fn sure(typed: &str, name: &str) -> Sure {
    let mut least = Sure::No;
    for word in typed.split_whitespace() {
        let many = word.chars().count();
        let sure = if many < 3 {
            continue;
        } else if starts(name).any(|w| w == word) {
            Sure::Whole
        } else if many > 3 && starts(name).any(|w| w.starts_with(word)) {
            Sure::Begun
        } else {
            return Sure::No;
        };
        least = if least == Sure::No {
            sure
        } else {
            least.min(sure)
        };
    }
    least
}

/// A slip is only read as one in words of so many letters.
const SLIPS: usize = 5;

/// Whether a word typed in haste is the beginning of a name: one letter
/// wrong, missing, too many, or two the wrong way round. In a short word any
/// slip is another word: "rust" is not "rest".
pub fn nearly(typed: &str, name: &str) -> bool {
    let typed: Vec<char> = typed.chars().collect();
    let name: Vec<char> = name.chars().take(typed.len() + 1).collect();
    if typed.len() < SLIPS || typed.first() != name.first() {
        return false;
    }
    let same = typed.iter().zip(&name).take_while(|(a, b)| a == b).count();
    let (rest, there) = (&typed[same..], &name[same..]);
    let begins = |a: &[char], b: &[char]| b.starts_with(a);
    match (rest, there) {
        ([], _) => true,
        ([a, b, rest @ ..], [c, d, there @ ..]) if a == d && b == c && begins(rest, there) => true,
        ([_, rest @ ..], [_, there @ ..]) if begins(rest, there) => true,
        ([_, rest @ ..], there) if begins(rest, there) => true,
        (rest, [_, there @ ..]) => begins(rest, there),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_found_as_people_type_them() {
        assert!(name("vsc", "visual studio code").is_some());
        assert!(name("cafe", &fold("Café Łódź")).is_some());
        assert!(name("lodz", &fold("Café Łódź")).is_some());
        assert!(name("saf", "safari") > name("saf", "unsafari"));
        assert!(name("notes", "notes") > name("notes", "notes of a trip"));
        assert!(name("xq", "safari").is_none());
        assert!(nearly("safrai", "safari"));
        assert!(nearly("calender", "calendar"));
        assert!(nearly("musci", "music"));
        assert!(!nearly("musc", "music"));
        assert!(!nearly("rust", "restore page"));
        assert!(!nearly("saturn", "safari"));
    }

    #[test]
    fn letters_never_hide_what_fits() {
        let plain = fold("Über Zürich, 12 Seiten");
        for typed in ["uber", "zur", "12", "s", "seiten 12"] {
            let typed = Typed::new(typed);
            assert!(typed.may_fit(Letters::of(&plain), Letters::first(&plain)));
            assert!(page(&typed.plain, &plain, "").is_some());
        }
        let one = Typed::new("e");
        assert!(!one.may_fit(Letters::of(&plain), Letters::first(&plain)));
    }
}
