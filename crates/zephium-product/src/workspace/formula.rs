//! Formulas as a person would write them, and the exact decimals they are
//! worked out in: `s4("$349.99") <= c2`, `c1 * 15.2 / 100 * s3("€0,39")`.
//! `cN` is a control, `sN("...")` an amount copied from source N.
pub(super) use zephium_search::formula::{parse, ONE};

/// An amount as a page writes it: "$349.99", "€1.200", "0,398 €/kWh",
/// "15.2 kWh/100 km". `None` when it holds no number, or two.
pub(super) fn amount(text: &str) -> Option<i128> {
    // "per 100 km" is the measure, not a second number.
    let lower = text.to_lowercase();
    let text = ["/100", "/ 100", "per 100", "pro 100", "auf 100"]
        .iter()
        .find_map(|per| lower.find(per).filter(|at| *at > 0))
        .and_then(|at| text.get(..at))
        .unwrap_or(text);
    // Spaces that group thousands belong to the number: "12 000 km".
    let joined: String = {
        let chars: Vec<char> = text.chars().collect();
        chars
            .iter()
            .enumerate()
            .filter(|(i, c)| {
                let digit = |at: usize| chars.get(at).is_some_and(char::is_ascii_digit);
                let groups = (matches!(c, '\u{a0}' | '\u{202f}' | '\'' | '\u{2019}') || **c == ' ')
                    && *i > 0
                    && digit(i - 1)
                    && (1..=3).all(|n| digit(i + n))
                    && !digit(i + 4);
                !groups
            })
            .map(|(_, c)| *c)
            .collect()
    };
    let mut runs = joined
        .split(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',')))
        .filter(|run| run.bytes().any(|b| b.is_ascii_digit()));
    let digits = runs.next()?.trim_matches(['.', ',']);
    if runs.next().is_some() {
        return None;
    }
    if joined
        .split_once(digits)
        .is_some_and(|(_, rest)| by_measure(digits, rest))
    {
        return decimal(digits);
    }
    let (whole, fraction) = match digits.rfind(['.', ',']) {
        None => (digits, ""),
        Some(at) => {
            let (head, tail) = (&digits[..at], &digits[at + 1..]);
            let both = digits.contains('.') && digits.contains(',');
            let once = digits.matches(['.', ',']).count() == 1;
            // Three digits after a lone mark group thousands, unless
            // nothing stands before it.
            if tail.len() != 3 || both || (once && head == "0") {
                (head, tail)
            } else {
                (digits, "")
            }
        }
    };
    let whole: String = whole.chars().filter(char::is_ascii_digit).collect();
    if whole.len() > 12 || fraction.len() > 6 || (whole.is_empty() && fraction.is_empty()) {
        return None;
    }
    let units = if whole.is_empty() {
        0
    } else {
        whole.parse::<i128>().ok()?
    };
    let parts = format!("{fraction:0<6}").parse::<i128>().ok()?;
    Some(units * ONE + parts)
}

/// Whether a lone mark before three digits is a decimal one, told by what
/// the price is for: "1.659 €/l", "0,289 EUR per kWh".
pub(super) fn by_measure(digits: &str, rest: &str) -> bool {
    let head = digits.split(['.', ',']).next().unwrap_or("");
    if digits.len() != head.len() + 4 || head.len() != 1 {
        return false;
    }
    let rest = rest.to_lowercase();
    let Some((_, unit)) = ["/", " per ", " pro "]
        .iter()
        .find_map(|p| rest.split_once(p))
    else {
        return false;
    };
    matches!(
        unit.trim_start().split(|c: char| !c.is_alphabetic()).next(),
        Some("l" | "kwh" | "litre" | "liter" | "gallon" | "gal" | "km" | "mile")
    )
}

/// Digits whose one mark is a decimal one.
pub(super) fn decimal(digits: &str) -> Option<i128> {
    let (head, tail) = digits.split_once(['.', ','])?;
    let parts = format!("{tail:0<6}").parse::<i128>().ok()?;
    Some(head.parse::<i128>().ok()? * ONE + parts)
}

fn grouped(head: &str) -> String {
    let mut number = String::new();
    for (i, d) in head.chars().enumerate() {
        if i > 0 && (head.len() - i).is_multiple_of(3) {
            number.push(',');
        }
        number.push(d);
    }
    number
}

/// An amount with every decimal it has, two at least when it has any.
pub(super) fn exact(value: i128) -> Option<String> {
    let (head, tail) = (value / ONE, format!("{:06}", value % ONE));
    let tail = tail.trim_end_matches('0');
    let head = (value >= 0).then(|| grouped(&head.to_string()))?;
    Some(if tail.is_empty() {
        head
    } else {
        format!("{head}.{tail:0<2}")
    })
}

/// The nearest whole number, halves away from zero.
pub(super) fn whole(value: i128) -> Option<i64> {
    let half = if value < 0 { -ONE / 2 } else { ONE / 2 };
    i64::try_from(value.checked_add(half)? / ONE).ok()
}

/// A calculated value for a table cell: whole, unless the fraction matters.
pub(super) fn shown(value: i128, unit: &str) -> Option<String> {
    if value % ONE == 0 || value.abs() >= 100 * ONE {
        return whole(value).map(|n| n.to_string());
    }
    let cents = (value.abs() + ONE / 200) / (ONE / 100);
    let number = format!(
        "{}{}.{:02}",
        if value < 0 { "−" } else { "" },
        cents / 100,
        cents % 100
    );
    let unit = unit.trim();
    Some(match unit {
        "" => number,
        "EUR" => format!("€{number}"),
        "USD" => format!("${number}"),
        "GBP" => format!("£{number}"),
        _ => format!("{number} {unit}"),
    })
}

/// A calculated value written out with its unit, as a person would write it.
pub(super) fn written(value: i128, unit: &str, language: &str) -> Option<String> {
    let bare = shown(value, "")?;
    let digits = bare.trim_start_matches(['-', '−']);
    let (head, tail) = digits.split_at(digits.find('.').unwrap_or(digits.len()));
    Some(with_unit(value, &(grouped(head) + tail), unit, language))
}

pub(super) fn precise(value: i128, unit: &str, language: &str, close: bool) -> Option<String> {
    let mut magnitude = value.checked_abs()?;
    if !close && matches!(unit, "EUR" | "USD" | "GBP" | "€" | "$" | "£") {
        let cent = ONE / 100;
        magnitude = magnitude.checked_add(cent / 2)? / cent * cent;
    }
    let digits = exact(magnitude)?;
    Some(with_unit(value, &digits, unit, language))
}

pub(super) fn setting(ticks: i64, decimals: u8, unit: &str, language: &str) -> String {
    let factor = 10_u64.pow(u32::from(decimals));
    let n = ticks.unsigned_abs();
    let mut digits = grouped(&(n / factor).to_string());
    if decimals > 0 {
        digits.push_str(&format!(
            ".{:0width$}",
            n % factor,
            width = usize::from(decimals)
        ));
    }
    let unit = match (ticks == factor as i64, unit.trim()) {
        (true, "people") => "person",
        (true, "nights") => "night",
        (true, "days") => "day",
        _ => unit,
    };
    with_unit(i128::from(ticks), &digits, unit, language)
}

fn with_unit(value: i128, number: &str, unit: &str, language: &str) -> String {
    let sign = if value < 0 { "−" } else { "" };
    let unit = unit.trim();
    let (money, per) = unit.split_once('/').unwrap_or((unit, ""));
    let symbol = match money.trim() {
        "EUR" | "€" => "€",
        "USD" | "$" => "$",
        "GBP" | "£" => "£",
        _ => {
            let number = super::money::display("", number, language);
            return match unit {
                "" => format!("{sign}{number}"),
                "%" => format!("{sign}{number}%"),
                _ => format!("{sign}{number} {unit}"),
            };
        }
    };
    let amount = super::money::display(symbol, number, language);
    if per.is_empty() {
        format!("{sign}{amount}")
    } else {
        format!("{sign}{amount}/{}", per.trim())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_worked_out_cell_is_written_with_its_unit() {
        for (value, unit, text) in [
            (1740, "EUR", "€1,740"),
            (294, "EUR", "€294"),
            (-56, "USD", "−$56"),
            (2220, "kWh", "2,220 kWh"),
            (1234567, "", "1,234,567"),
        ] {
            assert_eq!(written(value * ONE, unit, "en").as_deref(), Some(text));
        }
        assert_eq!(written(6_290_000, "EUR", "en").as_deref(), Some("€6.29"));
    }

    #[test]
    fn amounts_are_read_as_pages_write_them() {
        for (text, millionths) in [
            ("$349.99", Some(349_990_000)),
            ("€1.200", Some(1_200_000_000)),
            ("1,200 EUR", Some(1_200_000_000)),
            ("$1,234.00", Some(1_234_000_000)),
            ("1.234,56 €", Some(1_234_560_000)),
            ("0,398 €/kWh", Some(398_000)),
            ("39,8 Cent", Some(39_800_000)),
            ("15.2 kWh/100 km", Some(15_200_000)),
            ("12 000 km", Some(12_000_000_000)),
            ("from €45.", Some(45_000_000)),
            ("2 nights for €160", None),
            ("free", None),
        ] {
            assert_eq!(amount(text), millionths, "{text}");
        }
    }

    #[test]
    fn small_results_keep_their_cents() {
        assert_eq!(shown(9_424_000, "EUR").as_deref(), Some("€9.42"));
        assert_eq!(shown(630_400_000, "EUR").as_deref(), Some("630"));
        assert_eq!(shown(25 * ONE, "").as_deref(), Some("25"));
        assert_eq!(whole(349_990_000), Some(350));
    }
}
