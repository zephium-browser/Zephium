//! Every number that is shown is written here, the way the person's own
//! region writes it.

use std::sync::OnceLock;

static MARKS: OnceLock<(char, char)> = OnceLock::new();

/// The mark before the decimals and the one between thousands. Set once, by
/// whoever starts the app: only it may ask the system.
pub fn write_figures_as(decimal: char, group: char) {
    let _ = MARKS.set((decimal, group));
}

pub(super) fn marks() -> (char, char) {
    MARKS.get().copied().unwrap_or(('.', ','))
}

/// A number to work with elsewhere: only its decimal mark is the region's.
pub(super) fn bare(number: &str) -> String {
    number.replace('.', &marks().0.to_string())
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
    use super::written;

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
