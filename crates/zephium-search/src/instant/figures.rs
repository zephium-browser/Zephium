//! Every number that is shown is written here, the way the person's own
//! region writes it.

use std::sync::atomic::{AtomicU64, Ordering};

struct Marks(AtomicU64);

impl Marks {
    const fn new() -> Self {
        Self(AtomicU64::new(Self::pair('.', ',')))
    }

    const fn pair(decimal: char, group: char) -> u64 {
        ((decimal as u64) << 32) | group as u64
    }

    fn set(&self, decimal: char, group: char) {
        self.0.store(Self::pair(decimal, group), Ordering::Relaxed);
    }

    fn get(&self) -> (char, char) {
        // Both marks come from the same reading of the settings.
        let pair = self.0.load(Ordering::Relaxed);
        (
            char::from_u32((pair >> 32) as u32).unwrap_or('.'),
            char::from_u32(pair as u32).unwrap_or(','),
        )
    }
}

static MARKS: Marks = Marks::new();

/// The mark before the decimals and the one between thousands.
pub fn write_figures_as(decimal: char, group: char) {
    MARKS.set(decimal, group);
}

pub(super) fn marks() -> (char, char) {
    MARKS.get()
}

/// Writes a plain number like "-1234.5" with these marks, also behind "≈ ".
/// Anything else, a date or a time among it, stays as it is.
pub(super) fn written(text: &str, (decimal, group): (char, char)) -> String {
    let number = text.trim_start_matches(['≈', ' ', '+', '-', '−']);
    let before = &text[..text.len() - number.len()];
    let (mantissa, power) = number.split_at(number.find('e').unwrap_or(number.len()));
    let (whole, part) = match mantissa.split_once('.') {
        Some((whole, part)) => (whole, Some(part)),
        None => (mantissa, None),
    };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(whole) || part.is_some_and(|part| !digits(part)) {
        return text.to_owned();
    }
    let mut out = before.to_owned();
    for (i, digit) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(group);
        }
        out.push(digit);
    }
    if let Some(part) = part {
        out.push(decimal);
        out += part;
    }
    out + power
}

#[cfg(test)]
mod tests {
    use super::{written, Marks};

    #[test]
    fn the_next_number_uses_both_new_marks() {
        let marks = Marks::new();
        let number = || written("1234.5", marks.get());
        assert_eq!(number(), "1,234.5");
        marks.set(',', '\u{202f}');
        assert_eq!(number(), "1\u{202f}234,5");
        marks.set('.', ',');
        assert_eq!(number(), "1,234.5");
    }

    #[test]
    fn only_numbers_take_the_marks_of_a_region() {
        for (marks, four, long, half) in [
            (('.', ','), "1,512", "-1,234,567.891", "0.5"),
            ((',', ' '), "1 512", "-1 234 567,891", "0,5"),
            ((',', '.'), "1.512", "-1.234.567,891", "0,5"),
        ] {
            assert_eq!(written("1512", marks), four);
            assert_eq!(written("-1234567.891", marks), long);
            assert_eq!(written("0.5", marks), half);
            for same in ["1e21", "words", "", "2026-12-20", "20.12.2026", "01:00"] {
                assert_eq!(written(same, marks), same);
            }
        }
        assert_eq!(written("≈ −1234.5", (',', '.')), "≈ −1.234,5");
    }
}
