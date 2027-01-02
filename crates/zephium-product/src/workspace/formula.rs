//! Formulas as a person would write them, and the exact decimals they are
//! worked out in: `s4("$349.99") <= c2`, `c1 * 15.2 / 100 * s3("€0,39")`.
//! `cN` is a control, `sN("...")` an amount copied from source N.
pub(super) use zephium_search::formula::{parse, ONE};

/// An amount as a page writes it: "$349.99", "€1.200", "0,398 €/kWh",
/// "15.2 kWh/100 km". `None` when it holds no number, or two.
/// Spaces that group thousands belong to the number: "12 000 km".
pub(super) fn joined(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    chars
        .iter()
        .enumerate()
        .filter(|(i, c)| {
            let digit = |at: usize| chars.get(at).is_some_and(char::is_ascii_digit);
            let groups = matches!(c, '\u{a0}' | '\u{202f}' | '\'' | '\u{2019}' | ' ')
                && *i > 0
                && digit(i - 1)
                && (1..=3).all(|n| digit(i + n))
                && !digit(i + 4);
            !groups
        })
        .map(|(_, c)| *c)
        .collect()
}

pub(super) fn amount(text: &str) -> Option<i128> {
    // "per 100 km" is the measure, not a second number.
    let lower = text.to_lowercase();
    let text = ["/100", "/ 100", "per 100", "pro 100", "auf 100"]
        .iter()
        .find_map(|per| lower.find(per).filter(|at| *at > 0))
        .and_then(|at| text.get(..at))
        .unwrap_or(text);
    let joined = joined(text);
    let mut runs = joined
        .split(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',')))
        .filter(|run| run.bytes().any(|b| b.is_ascii_digit()));
    let digits = runs.next()?.trim_matches(['.', ',']);
    if runs.next().is_some() {
        return None;
    }
    let rest = joined.split_once(digits).map_or("", |(_, rest)| rest);
    if by_measure(digits, rest) {
        return decimal(digits);
    }
    let (whole, fraction) = match digits.rfind(['.', ',']) {
        None => (digits, ""),
        Some(at) => {
            let (head, tail) = (&digits[..at], &digits[at + 1..]);
            let both = digits.contains('.') && digits.contains(',');
            let once = digits.matches(['.', ',']).count() == 1;
            let decimals = tail.len() != 3
                || both
                || once
                    && match lone(digits, rest, mark(&joined)) {
                        Lone::Decimals => true,
                        Lone::Thousands => false,
                        Lone::Unsaid => digits.contains('.'),
                    };
            match decimals {
                true => (head, tail),
                false => (digits, ""),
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

/// What one mark before three digits is: "14.351 Wh" is a little over
/// fourteen where an English page says it, and fourteen thousand in German.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Lone {
    Thousands,
    Decimals,
    /// Nothing around it tells. Read as an English answer writes it where it
    /// has to be one of the two, and shown as it stands where it doesn't.
    Unsaid,
}

/// Units one measures in parts of, as against what is counted or paid.
const FINE: [&str; 37] = [
    "wh", "kwh", "mwh", "gwh", "w", "kw", "mw", "v", "mah", "ah", "hz", "khz", "mhz", "ghz", "mm",
    "cm", "m", "km", "nm", "in", "inch", "inches", "ft", "mi", "miles", "g", "kg", "mg", "lb",
    "lbs", "oz", "l", "ml", "bar", "zoll", "cal", "kcal",
];

/// `known` is the mark that stands before decimals where this was written.
pub(super) fn lone(digits: &str, rest: &str, known: Option<char>) -> Lone {
    let Some(at) = digits.find(['.', ',']) else {
        return Lone::Thousands;
    };
    let (head, tail) = (&digits[..at], &digits[at + 1..]);
    if head == "0" || head.len() > 3 || tail.len() != 3 || by_measure(digits, rest) {
        return Lone::Decimals;
    }
    // Nobody weighs anything to three noughts.
    if tail == "000" {
        return Lone::Thousands;
    }
    if let Some(mark) = known {
        return match digits[at..].starts_with(mark) {
            true => Lone::Decimals,
            false => Lone::Thousands,
        };
    }
    let unit = rest.trim_start_matches([' ', '\u{a0}', '\u{202f}']);
    let end = unit.find(|c: char| !c.is_alphabetic());
    let unit = unit[..end.unwrap_or(unit.len())].to_lowercase();
    match FINE.contains(&unit.as_str()) {
        true => Lone::Unsaid,
        false => Lone::Thousands,
    }
}

/// The mark before decimals in `text`, where a figure in it can only be read
/// one way and none says otherwise.
pub(super) fn mark(text: &str) -> Option<char> {
    let mut said = None;
    let runs = text.split(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',')));
    for run in runs {
        let run = run.trim_matches(['.', ',']);
        let marks = || run.chars().filter(|c| !c.is_ascii_digit());
        let Some(last) = marks().next_back() else {
            continue;
        };
        let after = run.len() - run.rfind(last).map_or(0, |at| at + 1);
        let same = marks().filter(|c| *c == last).count();
        let other = if last == '.' { ',' } else { '.' };
        let groups = run.split(['.', ',']).skip(1).all(|part| part.len() == 3);
        let is = match (marks().count(), same) {
            (1, _) if after != 3 || run.starts_with("0.") || run.starts_with("0,") => last,
            (1, _) => continue,
            // "1.234.567" is grouped, "16.03.2027" a day.
            (all, same) if all == same && groups => other,
            (all, same) if all == same => continue,
            _ => last,
        };
        if said.is_some_and(|said| said != is) {
            return None;
        }
        said = Some(is);
    }
    said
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
            ("14.351 Wh", Some(14_351_000)),
            ("3.887 V", Some(3_887_000)),
            ("1,285 m", Some(1_285_000_000)),
            ("1.285 reviews", Some(1_285_000_000)),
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
