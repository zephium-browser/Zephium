//! Whole-input matches only. No transport and no profile state here.
use crate::{
    calculation::{self, Clock},
    formula::{self, Op, ONE},
};
use jiff::{
    civil::{Date, Time},
    tz::TimeZone,
    ToSpan, Unit, Zoned,
};
use regex::Regex;
use std::sync::LazyLock;
mod figures;
mod phrases;
mod rates;
mod wording;
pub use figures::write_figures_as;
pub use rates::Rates;
pub use wording::Quick;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstantAnswer {
    Tip {
        tip: i64,
        total: i64,
    },
    Amount {
        cents: i64,
        code: String,
    },
    Difference {
        from: String,
        to: String,
        minutes: i32,
    },
    Time {
        from: Option<String>,
        zone: String,
        origin: Option<Clock>,
        destination: Clock,
        day_change: i32,
    },
    Measure {
        number: String,
        unit: String,
    },
    Sum(String),
    Date(Date),
    Days(i32),
    Currency {
        number: String,
        code: String,
        as_of: Date,
    },
}

pub fn instant(input: &str, rates: Option<&Rates>) -> Option<InstantAnswer> {
    if input.len() > 256 || !input.contains(|c: char| c.is_ascii_digit() || c == ' ') {
        return None;
    }
    answer_at(input, rates, &Zoned::now())
}

pub fn answer_at(input: &str, rates: Option<&Rates>, now: &Zoned) -> Option<InstantAnswer> {
    let s = normalized(input)?;
    let s = s.as_str();
    if let Some(d) = dates(s, now.date()) {
        return Some(d);
    }
    if s.starts_with("time difference ") {
        return phrases::difference(s, now);
    }
    if s.contains(|c: char| c.is_ascii_digit()) {
        if let Some(result) = phrases::extra(s) {
            return Some(result);
        }
        if let Some((value, from, to)) = pair(s) {
            if let (Some(a), Some(b)) = (unit(from), unit(to)) {
                return Some(InstantAnswer::Measure {
                    number: calculation::convert(&value, a, b)?,
                    unit: if a == "US cup" {
                        format!("{b} (US cup)")
                    } else {
                        b.to_owned()
                    },
                });
            }
            return rates?.exchange(&value, from, to, now.timestamp());
        }
        if let Some(n) = sum(s) {
            return Some(InstantAnswer::Sum(n));
        }
    }
    clock(s, now)
}
fn normalized(input: &str) -> Option<String> {
    if input.len() > 256 || input.trim().is_empty() || input.chars().any(char::is_control) {
        return None;
    }
    let s = input
        .trim()
        .trim_end_matches('?')
        .to_lowercase()
        .replace('−', "-");
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    Some(
        strip(
            &s,
            &[
                "ile to ",
                "wie viel sind ",
                "what is ",
                "how much is ",
                "cuánto es ",
                "combien font ",
            ],
        )
        .to_owned(),
    )
}
fn strip<'a>(s: &'a str, prefixes: &[&str]) -> &'a str {
    prefixes.iter().find_map(|p| s.strip_prefix(p)).unwrap_or(s)
}
fn unit(s: &str) -> Option<&'static str> {
    Some(match s {
        "mi" | "mil" | "mile" | "miles" | "mila" | "meilen" | "millas" => "mi",
        "km" | "kilometers" | "kilometres" | "kilometer" | "kilometrów" | "kilómetros" => "km",
        "m" | "meters" | "metres" | "meter" | "metrów" => "m",
        "cm" => "cm",
        "mm" => "mm",
        "in" | "inches" | "inch" | "zoll" | "cali" => "in",
        "ft" | "feet" | "foot" | "stóp" | "fuß" => "ft",
        "kg" | "kilograms" | "kilogramm" | "kilogramów" => "kg",
        "lb" | "lbs" | "pounds" | "funtów" => "lb",
        "g" | "grams" | "gramm" | "gramów" => "g",
        "oz" | "ounces" => "oz",
        "c" | "°c" | "celsius" => "°C",
        "f" | "°f" | "fahrenheit" => "°F",
        "k" | "kelvin" => "K",
        "l" | "liter" | "litres" | "liters" => "L",
        "cup" | "cups" => "US cup",
        "ml" => "ml",
        "s" | "sec" | "seconds" | "sekund" => "s",
        "min" | "minutes" | "minut" => "min",
        "h" | "hrs" | "hours" | "godzin" | "stunden" => "h",
        _ => return None,
    })
}
fn pair(s: &str) -> Option<(String, &str, &str)> {
    static PAIR: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^([+-]?[0-9]{1,12}(?:[.,][0-9]{1,6})?) ?(°?[a-ząćęłńóśźżß€£]{1,16}) (?:to|in|w|na|en|a|auf|=) (°?[a-ząćęłńóśźżß€£]{1,16})$").unwrap()
    });
    let c = PAIR.captures(s)?;
    let value = c.get(1)?.as_str();
    if ambiguous(value) {
        return None;
    }
    Some((
        value.replace(',', "."),
        c.get(2)?.as_str(),
        c.get(3)?.as_str(),
    ))
}
fn ambiguous(n: &str) -> bool {
    n.trim_start_matches(['-', '+'])
        .split_once([',', '.'])
        .is_some_and(|(a, b)| b.len() == 3 && a != "0")
}

/// Writes out the multiplication in `2(3+4)`. Only a group that is a sum
/// itself counts, as a telephone number has brackets too.
fn multiplied(expr: &str) -> String {
    let mut out = String::with_capacity(expr.len() + 4);
    let mut groups = Vec::new();
    let mut last = None;
    let mut gap = false;
    for (i, c) in expr.char_indices() {
        if c == ' ' {
            gap = true;
            out.push(c);
            continue;
        }
        let close = expr[i..].find(')').unwrap_or(0);
        let sums = c == '(' && expr[i..i + close].contains(['+', '-', '*', '/']);
        let after = match last {
            Some((')', summed)) => summed && (sums || c.is_ascii_digit() && !gap),
            Some((before, _)) => before.is_ascii_digit() && sums,
            None => false,
        };
        if after {
            out.push('*');
        }
        if c == '(' {
            groups.push(sums);
        }
        let summed = c == ')' && groups.pop().unwrap_or(false);
        last = Some((c, summed));
        gap = false;
        out.push(c);
    }
    out
}

pub(super) fn sum(s: &str) -> Option<String> {
    // ISO dates are never a subtraction, even while typing the next word.
    if s.as_bytes().get(4) == Some(&b'-') && s.as_bytes().get(7) == Some(&b'-') {
        return None;
    }
    let mut expr = s
        .trim_end_matches('=')
        .trim()
        .replace('×', "*")
        .replace('÷', "/");
    for join in ["of", "von", "z", "de", "di", "sur"] {
        if let Some((a, b)) = expr.split_once(&format!("% {join} ")) {
            expr = format!("{a}% * {b}");
            break;
        }
    }
    // A trailing percentage after addition could mean either a rate or a fraction.
    if let Some((before, _)) = expr.split_once('%')
        && (before.contains(['+', '-'])
            || before
                .trim()
                .rsplit_once([',', '.'])
                .is_some_and(|(_, digits)| {
                    digits.bytes().all(|c| c.is_ascii_digit()) && digits.len() > 4
                }))
    {
        return None;
    }
    if !expr.contains(['+', '-', '*', '/'])
        || !expr
            .chars()
            .all(|c| c.is_ascii_digit() || " +-*/()%., ".contains(c))
    {
        return None;
    }
    if expr
        .split(|c: char| !c.is_ascii_digit() && !matches!(c, '.' | ','))
        .any(ambiguous)
    {
        return None;
    }
    // Avoid interpreting ISO dates, date fragments and phone numbers as sums.
    if !expr.contains([' ', '*', '+', '(']) && expr.matches(['-', '/']).count() > 1 {
        return None;
    }
    if expr.ends_with(['.', ','])
        || expr.contains("..")
        || expr.contains(",,")
        || expr.starts_with('-') && !expr[1..].contains(['+', '-', '*', '/'])
    {
        return None;
    }
    let ops = formula::parse(&multiplied(&expr).replace(',', ".")).ok()?;
    if !ops
        .iter()
        .any(|op| matches!(op, Op::Add | Op::Sub | Op::Mul | Op::Div))
    {
        return None;
    }
    let mut approximate = false;
    let n = formula::evaluate(
        &ops,
        || (),
        |_, op| match op {
            Op::Constant(n) => Ok(i128::from(*n) * ONE),
            Op::Millionths(n) => Ok(i128::from(*n)),
            _ => Err(()),
        },
        |i| {
            // Rounding an intermediate value can be amplified by a later operation.
            approximate = true;
            (i + 1 == ops.len()).then_some(()).ok_or(())
        },
    )
    .ok()?;
    if approximate && n == 0 {
        return None;
    }
    let abs = n.checked_abs()?;
    let frac = format!("{:06}", abs % ONE);
    let frac = frac.trim_end_matches('0');
    let sign = if n < 0 { "−" } else { "" };
    let prefix = if approximate { "≈ " } else { "" };
    Some(format!(
        "{prefix}{sign}{}{}{}",
        abs / ONE,
        if frac.is_empty() { "" } else { "." },
        frac
    ))
}
fn dates(s: &str, today: Date) -> Option<InstantAnswer> {
    let date = |s: &str| match s {
        "christmas" | "christmas day" | "weihnachten" | "noël" | "navidad" | "boże narodzenie" => {
            let year = today.year() + i16::from(today.month() == 12 && today.day() > 25);
            Date::new(year, 12, 25).ok()
        }
        "today" | "dzisiaj" | "dziś" | "heute" | "hoy" | "aujourd'hui" => Some(today),
        _ if s.len() == 10 && s.as_bytes()[4] == b'-' => s.parse::<Date>().ok(),
        _ => None,
    };
    let days = |a: Date, b: Date| {
        Some(InstantAnswer::Days(
            a.until((Unit::Day, b)).ok()?.get_days(),
        ))
    };
    for prefix in [
        "days until ",
        "how many days until ",
        "ile dni do ",
        "tage bis ",
        "días hasta ",
    ] {
        if let Some(b) = s.strip_prefix(prefix) {
            return days(today, date(b)?);
        }
    }
    for suffix in [
        " days from today",
        " days from now",
        " dni od dziś",
        " tage ab heute",
    ] {
        if let Some(n) = s.strip_suffix(suffix) {
            return Some(InstantAnswer::Date(
                today
                    .checked_add(i32::from(n.parse::<u16>().ok()?).days())
                    .ok()?,
            ));
        }
    }
    let s = strip(
        s,
        &[
            "days between ",
            "how many days between ",
            "dni między ",
            "ile dni między ",
            "tage zwischen ",
            "días entre ",
            "jours entre ",
        ],
    );
    let words = s.split_whitespace().collect::<Vec<_>>();
    match words.as_slice() {
        [a, "and" | "to" | "a" | "und" | "et" | "y" | "do", b] => days(date(a)?, date(b)?),
        [a, op @ ("+" | "-"), n, "day" | "days" | "d" | "dni" | "dzień" | "tage" | "tag" | "días" | "jours" | "weeks"
        | "tygodnie" | "wochen"] => {
            let mut n = n.parse::<u16>().ok()? as i32;
            if matches!(words[3], "weeks" | "tygodnie" | "wochen") {
                n *= 7
            }
            if *op == "-" {
                n = -n
            }
            Some(InstantAnswer::Date(date(a)?.checked_add(n.days()).ok()?))
        }
        _ => None,
    }
}

fn zone(s: &str) -> Option<TimeZone> {
    let name = match s {
        "pst sf" | "pst in sf" | "pt" | "sf" | "san francisco" | "los angeles" | "california" => {
            "America/Los_Angeles"
        }
        "pst" => return Some(TimeZone::fixed(jiff::tz::offset(-8))),
        "pdt" => return Some(TimeZone::fixed(jiff::tz::offset(-7))),
        "est" => return Some(TimeZone::fixed(jiff::tz::offset(-5))),
        "edt" => return Some(TimeZone::fixed(jiff::tz::offset(-4))),
        "new york" | "nyc" | "et" | "nowym jorku" => "America/New_York",
        "poland" | "polska" | "polsce" | "polen" | "varsovie" | "warszawa" | "warszawie"
        | "warsaw" | "polonia" => "Europe/Warsaw",
        "london" | "londres" | "londynie" | "londyn" | "uk" => "Europe/London",
        "berlin" | "germany" | "berlinie" | "deutschland" => "Europe/Berlin",
        "paris" | "france" | "paryżu" => "Europe/Paris",
        "madrid" | "madridzie" => "Europe/Madrid",
        "tokyo" | "tokio" | "japan" => "Asia/Tokyo",
        "singapore" => "Asia/Singapore",
        "dubai" => "Asia/Dubai",
        "delhi" | "india" | "mumbai" => "Asia/Kolkata",
        "sydney" => "Australia/Sydney",
        "chicago" => "America/Chicago",
        "seattle" => "America/Los_Angeles",
        "toronto" => "America/Toronto",
        "beijing" => "Asia/Shanghai",
        "seoul" => "Asia/Seoul",
        "kyiv" | "kiev" | "kijowie" => "Europe/Kyiv",
        "amsterdam" => "Europe/Amsterdam",
        "lisbon" | "lisboa" => "Europe/Lisbon",
        "rome" | "roma" => "Europe/Rome",
        "prague" | "praha" => "Europe/Prague",
        "vienna" | "wien" => "Europe/Vienna",
        "zurich" | "zürich" => "Europe/Zurich",
        "denver" => "America/Denver",
        "boston" => "America/New_York",
        "vancouver" => "America/Vancouver",
        "cet" => return Some(TimeZone::fixed(jiff::tz::offset(1))),
        "cest" => return Some(TimeZone::fixed(jiff::tz::offset(2))),
        "utc" | "gmt" => return Some(TimeZone::UTC),
        _ if s.contains('/')
            && s.split('/').all(|segment| {
                !segment.is_empty()
                    && segment
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            }) =>
        {
            s
        }
        _ => return None,
    };
    TimeZone::get(name).ok()
}

fn clock(s: &str, now: &Zoned) -> Option<InstantAnswer> {
    let place = strip(
        s,
        &[
            "time in ",
            "what time is it in ",
            "current time in ",
            "czas w ",
            "która godzina w ",
            "która jest godzina w ",
            "uhrzeit in ",
            "wie spät ist es in ",
            "hora en ",
            "qué hora es en ",
            "heure à ",
            "quelle heure est-il à ",
        ],
    );
    if place != s || s.ends_with(" time") && !s.starts_with(|c: char| c.is_ascii_digit()) {
        let place = place.strip_suffix(" time").unwrap_or(place);
        let z = now.with_time_zone(zone(place)?);
        let day_change = now.date().until((Unit::Day, z.date())).ok()?.get_days();
        return Some(InstantAnswer::Time {
            from: None,
            zone: place.into(),
            origin: Some(calculation::clock(now)),
            destination: calculation::clock(&z),
            day_change,
        });
    }
    static WHEN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"^(?:([0-9]{4}-[0-9]{2}-[0-9]{2}) )?([0-9]{1,2})(?::([0-9]{2}))? ?(am|pm)? (.+)$",
        )
        .unwrap()
    });
    let c = WHEN.captures(s)?;
    let mut hour = c[2].parse::<i8>().ok()?;
    if let Some(half) = c.get(4) {
        if !(1..=12).contains(&hour) {
            return None;
        }
        hour = hour % 12 + if half.as_str() == "pm" { 12 } else { 0 };
    } else if c.get(3).is_none() {
        return None;
    }
    let time = Time::new(
        hour,
        c.get(3).map_or("00", |v| v.as_str()).parse().ok()?,
        0,
        0,
    )
    .ok()?;
    for sep in [" to ", " in ", " w ", " na ", " en ", " à ", " → "] {
        let Some((a, b)) = c[5].rsplit_once(sep) else {
            continue;
        };
        let b = strip(b, &["local time in ", "local time "]).trim_end_matches(" local time");
        let (Some(from), Some(to)) = (zone(a), zone(b)) else {
            continue;
        };
        let date = match c.get(1) {
            Some(d) => d.as_str().parse::<Date>().ok()?,
            None => now.with_time_zone(from.clone()).date(),
        };
        let (origin, destination, day_change) =
            calculation::between(date.to_datetime(time), from, to).ok()?;
        return Some(InstantAnswer::Time {
            from: Some(a.into()),
            zone: b.into(),
            origin: Some(origin),
            destination,
            day_change,
        });
    }
    None
}

/// The amount of money the words ask to exchange, from what, and into what.
pub fn money(words: &str) -> Option<(String, String, String)> {
    let words = normalized(words)?;
    let (amount, from, to) = pair(&words)?;
    let code = |name| rates::code(name).to_uppercase();
    rates::currencies(from, to).then(|| (amount, code(from), code(to)))
}

/// The same measure in the other units people say it in, as words to ask with
/// and the unit's own sign.
pub fn neighbours(words: &str) -> Vec<(String, &'static str)> {
    const NEAR: [&[&str]; 6] = [
        &["km", "mi", "m", "ft"],
        &["m", "ft", "cm", "in"],
        &["cm", "in", "mm", "ft"],
        &["kg", "lb", "g", "oz"],
        &["L", "ml", "US cup"],
        &["h", "min", "s"],
    ];
    let Some(words) = normalized(words) else {
        return Vec::new();
    };
    let Some((amount, from, to)) = pair(&words) else {
        return Vec::new();
    };
    let (Some(from), Some(to)) = (unit(from), unit(to)) else {
        return Vec::new();
    };
    // The one where what they asked for stands first is nearest to it.
    let near = NEAR
        .iter()
        .filter(|near| near.contains(&from) && near.contains(&to));
    let near = near.min_by_key(|near| near.iter().position(|unit| *unit == to));
    let others = near.into_iter().flat_map(|near| near.iter());
    others
        .filter(|unit| **unit != from && **unit != to)
        .map(|unit| {
            let called = if *unit == "US cup" { "cups" } else { unit };
            let from = if from == "US cup" { "cups" } else { from };
            (format!("{amount} {from} in {called}"), *unit)
        })
        .collect()
}

pub fn is_sum(words: &str) -> bool {
    normalized(words).is_some_and(|words| sum(&words).is_some())
}

/// Only a complete currency query may request the daily table.
pub fn currency_query(s: &str) -> bool {
    normalized(s).is_some_and(|s| pair(&s).is_some_and(|(_, a, b)| rates::currencies(a, b)))
}
