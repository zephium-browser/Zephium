use super::*;

// Counts (including literal conversion factors) can supply an implicit
// denominator, but cannot create or remove money or convert currencies.
#[derive(Default, PartialEq, Eq)]
struct Measure {
    powers: BTreeMap<&'static str, i16>,
    counts: i16,
}

fn dimension(word: &str) -> Option<&'static str> {
    Some(match word {
        "€" | "eur" | "euro" | "euros" => "EUR",
        "$" | "usd" | "dollar" | "dollars" => "USD",
        "£" | "gbp" | "pounds" => "GBP",
        "year" | "years" | "yr" | "jahr" | "jahre" | "an" | "ans" => "year",
        "month" | "months" | "mo" | "monat" | "monate" | "mois" | "mes" | "meses" => "month",
        "week" | "weeks" => "week",
        "day" | "days" | "jour" | "jours" | "tage" => "day",
        "night" | "nights" | "nächte" | "nuits" => "night",
        "h" | "hrs" | "hour" | "hours" | "heures" | "horas" | "stunden" | "min" | "minutes"
        | "mins" | "seconds" => "time",
        "kwh" | "wh" | "kilowatt-hour" => "energy",
        "km" | "kilometers" | "kilometres" | "miles" | "mi" => "distance",
        "g" | "kg" | "grams" | "gramm" | "gramos" => "mass",
        "tb" | "gb" | "mb" => "storage",
        "l" | "liter" | "litre" | "liters" | "litres" => "volume",
        "%" | "percent" => "percent",
        _ => return None,
    })
}

impl Measure {
    fn read(text: &str) -> Self {
        let mut m = Self::default();
        let mut lower = String::new();
        for c in text.chars().flat_map(char::to_lowercase) {
            if "€$£%/".contains(c) {
                lower.push(' ');
                lower.push(c);
                lower.push(' ');
            } else {
                lower.push(c);
            }
        }
        let mut power = 1;
        for word in lower.split(|c: char| !(c.is_alphabetic() || "€$£%/-".contains(c))) {
            if word == "for" {
                break;
            }
            if matches!(word, "per" | "pro" | "par" | "por" | "/") {
                power = -1;
            } else if let Some(key) = dimension(word.trim_matches('-')) {
                m.powers.insert(key, power);
            } else if matches!(word, "monthly" | "yearly" | "annually" | "daily" | "weekly") {
                m.powers.insert(
                    match word {
                        "monthly" => "month",
                        "daily" => "day",
                        "weekly" => "week",
                        _ => "year",
                    },
                    -1,
                );
            }
        }
        m
    }

    fn product(mut self, other: Self, divide: bool) -> Self {
        let sign = if divide { -1 } else { 1 };
        self.counts += sign * other.counts;
        for (key, n) in other.powers {
            *self.powers.entry(key).or_default() += n * sign;
        }
        self.powers.retain(|_, n| *n != 0);
        self
    }

    fn compatible(&self, other: &Self) -> bool {
        let mut counts = self.counts;
        for (&key, &power) in &self.powers {
            let missing = other.powers.get(key).copied().unwrap_or_default() - power;
            if missing != 0 {
                if key.starts_with(char::is_uppercase)
                    || missing.signum() != counts.signum()
                    || missing.abs() > counts.abs()
                {
                    return false;
                }
                counts -= missing;
            }
        }
        for (&key, &power) in &other.powers {
            if self.powers.contains_key(key) {
                continue;
            }
            if power != -1 {
                return false;
            }
            // A bare price can be quoted under a period heading.
            if matches!(key, "month" | "year" | "day" | "week" | "night")
                && !self.powers.iter().any(|(k, v)| {
                    *v < 0 && matches!(*k, "month" | "year" | "day" | "week" | "night")
                })
            {
                continue;
            }
            if counts >= 0 {
                return false;
            }
            counts += 1;
        }
        true
    }
}

pub(super) fn same(a: &Op, b: &Op) -> bool {
    matches!((a,b),(Op::Money{text:x,..},Op::Money{text:y,..}) if Measure::read(x).powers==Measure::read(y).powers)
}

pub(super) fn check(ops: &Formula, measures: &[&str], unit: &str) -> Result<()> {
    let bad = || {
        why(format!("The units do not work out to {unit}. Multiply rates by matching quantities and check the currency."))
    };
    let mut stack = Vec::new();
    let mut known = false;
    for (op, text) in ops.iter().zip(measures) {
        let result = match op {
            Op::Unit(_) => continue,
            Op::Constant(_) | Op::Millionths(_) => Measure {
                counts: 1,
                ..Default::default()
            },
            Op::Money { .. } | Op::Value { .. } | Op::Control(_) => Measure::read(text),
            _ => {
                let b: Measure = stack.pop().ok_or(Error::Invalid)?;
                let a: Measure = stack.pop().ok_or(Error::Invalid)?;
                match op {
                    Op::Mul | Op::Div => a.product(b, matches!(op, Op::Div)),
                    Op::If | Op::Add | Op::Sub | Op::Eq | Op::Le => {
                        if matches!(op, Op::If) {
                            stack.pop().ok_or(Error::Invalid)?;
                        }
                        if !a.powers.is_empty()
                            && !b.powers.is_empty()
                            && !a.compatible(&b)
                            && !b.compatible(&a)
                        {
                            return Err(bad());
                        }
                        if matches!(op, Op::Eq | Op::Le) {
                            Measure::default()
                        } else if a.powers.is_empty() || a.compatible(&b) {
                            b
                        } else {
                            a
                        }
                    }
                    _ => return Err(Error::Invalid),
                }
            }
        };
        known |= !result.powers.is_empty();
        stack.push(result);
    }
    let mut got = stack.pop().ok_or(Error::Invalid)?;
    let expected = Measure::read(unit);
    // A usage control may already express the requested reporting
    // period. Its per-period quantity covers one such period.
    for (op, text) in ops.iter().zip(measures) {
        // A bare site or room price may have the period in a separate
        // heading. In a money total the duration counts billing periods.
        if matches!(op, Op::Control(_))
            && expected
                .powers
                .keys()
                .any(|key| key.starts_with(char::is_uppercase))
            && let Some(period @ ("night" | "month" | "year" | "day" | "week" | "storage")) =
                dimension(&text.to_lowercase())
            && got.powers.get(period) == Some(&1)
            && !expected.powers.contains_key(period)
            && !measures
                .iter()
                .any(|m| Measure::read(m).powers.get(period) == Some(&-1))
        {
            got.powers.remove(period);
        }
        if matches!(op, Op::Control(_)) && !text.contains(['€', '$', '£']) {
            let quantity = Measure::read(text);
            if quantity
                .powers
                .keys()
                .any(|k| k.starts_with(char::is_uppercase))
            {
                continue;
            }
            for (key, n) in quantity.powers {
                if n == -1
                    && matches!(key, "year" | "month" | "week" | "day")
                    && got.powers.get(key) == Some(&-1)
                    && !expected.powers.contains_key(key)
                {
                    got.powers.remove(key);
                }
            }
        }
    }
    if !expected.powers.is_empty() && known && !got.compatible(&expected) {
        return Err(bad());
    }
    Ok(())
}

// A quote often stops at the price. Keep an adjacent denominator, also
// when it follows the other endpoint of a range.
pub(super) fn quoted<'a>(page: &'a str, text: &'a str) -> &'a str {
    if text.contains('/') || text.contains(" per ") {
        return text;
    }
    let Some((at, _)) = page.match_indices(text).next() else {
        return text;
    };
    let rest = &page[at + text.len()..];
    let end = rest.find(['\n', '|', ';', ')']).unwrap_or(rest.len());
    let tail = &rest[..end];
    let next = tail.trim_start();
    if !["/", "per ", "pro ", "to ", "–", "-", "monthly", "yearly"]
        .iter()
        .any(|p| next.starts_with(p))
    {
        return text;
    }
    let Some(mark) = ["/", "per ", "pro ", "monthly", "yearly"]
        .into_iter()
        .filter_map(|s| tail.find(s).map(|pos| (pos, s)))
        .min_by_key(|(pos, _)| *pos)
    else {
        return text;
    };
    if mark.0 > 24 {
        return text;
    }
    let after = &tail[mark.0 + mark.1.len()..];
    let end = if matches!(mark.1, "monthly" | "yearly") {
        0
    } else {
        after.len() - after.trim_start().len()
            + after
                .trim_start()
                .find(|c: char| !c.is_alphabetic())
                .unwrap_or(after.trim_start().len())
    };
    &page[at..at + text.len() + mark.0 + mark.1.len() + end]
}

pub(in crate::workspace::answer) fn same_currency(a: &str, b: &str) -> bool {
    dimension(&a.to_lowercase()).is_some_and(|k| {
        k.starts_with(char::is_uppercase) && Some(k) == dimension(&b.to_lowercase())
    })
}

pub(in crate::workspace::answer) fn price_rate(unit: &str) -> bool {
    let m = Measure::read(unit);
    m.powers.keys().any(|k| k.starts_with(char::is_uppercase)) && m.powers.values().any(|n| *n < 0)
}
