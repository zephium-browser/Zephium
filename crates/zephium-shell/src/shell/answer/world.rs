//! Facts with a shape of their own: a time somewhere else, an amount in
//! another unit, something to buy or to visit, a day, words to send.

use zephium_host::cards::runs as core;
use zephium_ui::parts::answer::{DayEvent, Reading};
use zephium_ui::sign::Sign;

use super::*;

/// One thing read two ways.
#[derive(Clone)]
pub struct Twofold {
    /// Who it is by, and what it costs.
    pub name: SharedString,
    pub price: SharedString,
    pub from: Reading,
    pub to: Reading,
    pub about: SharedString,
    pub sign: Option<Sign>,
    pub alike: bool,
    pub source: Option<Cite>,
}

impl Twofold {
    /// Whether these words only say again what it shows.
    pub(super) fn repeats(&self, words: &str) -> bool {
        const SHORT: usize = 60;
        let ends = [&self.from.large, &self.to.large];
        let shown = |number: &str| {
            let number = number.trim_start_matches('0').replace(',', ".");
            ends.iter().any(|end| {
                let end = end.trim_end_matches('°').trim_start_matches('0');
                // "1:00 PM" is the 13:00 of a clock.
                let twelve = end.split_once(':').map(|(h, m)| {
                    let h = h.parse::<u8>().unwrap_or(0) % 12;
                    format!("{}:{m}", if h == 0 { 12 } else { h })
                });
                end == number || twelve.as_deref() == Some(&number)
            })
        };
        let numbers = words
            .split(|c: char| !(c.is_ascii_digit() || matches!(c, ':' | '.' | ',')))
            .map(|n| n.trim_matches([':', '.', ',']))
            .filter(|n| !n.is_empty());
        let mut numbers = numbers.peekable();
        !self.alike
            && words.chars().count() <= SHORT
            && numbers.peek().is_some()
            && numbers.all(shown)
    }
}

/// Something that can be had or gone to.
#[derive(Clone)]
pub struct Listing {
    pub name: SharedString,
    pub about: SharedString,
    pub price: SharedString,
    pub source: Cite,
}

/// A part that was worked out or found without a page count as from none.
fn cite(source: Cite) -> Option<Cite> {
    (source > 0).then_some(source)
}

/// "America/Los_Angeles" as people call it.
fn city(zone: &str) -> SharedString {
    zone.rsplit('/')
        .next()
        .unwrap_or(zone)
        .replace('_', " ")
        .into()
}

fn moment(local: &str) -> Option<jiff::civil::DateTime> {
    local.trim().replacen(' ', "T", 1).parse().ok()
}

fn clock(zone: &str, at: jiff::civil::DateTime, note: String) -> Reading {
    Reading {
        clock: Some((at.hour() as u8, at.minute() as u8)),
        large: at.strftime("%H:%M").to_string().into(),
        name: city(zone),
        note: note.into(),
    }
}

/// "Warsaw is 9 hours ahead, so it is already the next day."
fn apart(here: &str, there: &str, minutes: i64, day_change: i32) -> String {
    let (hours, rest) = (minutes.abs() / 60, minutes.abs() % 60);
    let hours = match hours {
        1 => "1 hour".to_owned(),
        n => format!("{n} hours"),
    };
    let long = match rest {
        0 => hours,
        rest if minutes.abs() < 60 => format!("{rest} minutes"),
        rest => format!("{hours} {rest} minutes"),
    };
    let way = match minutes {
        0 => return format!("{there} has the same time as {here}."),
        m if m > 0 => "ahead",
        _ => "behind",
    };
    let day = match day_change {
        1 => ", so it is already the next day",
        -1 => ", so it is still the day before",
        _ => "",
    };
    format!("{there} is {long} {way}{day}.")
}

/// A worked out amount with as many decimals as anyone reads.
fn rounded(value: &str) -> String {
    let Ok(n) = value.parse::<f64>() else {
        return value.to_owned();
    };
    let places = match n.abs() {
        a if a >= 1000. => 0,
        a if a >= 1. => 2,
        _ => return value.to_owned(),
    };
    let shown = format!("{:.places$}", n.abs());
    let (whole, part) = shown.split_once('.').unwrap_or((&shown, ""));
    let whole = whole.parse::<i64>().map_or(whole.into(), |n| amount(n, ""));
    let part = part.trim_end_matches('0');
    let sign = if n < 0. { "−" } else { "" };
    match part {
        "" => format!("{sign}{whole}"),
        part => format!("{sign}{whole}.{part}"),
    }
}

fn unit(name: &str) -> &'static str {
    match name.trim_start_matches('°') {
        "mi" => "miles",
        "km" => "kilometers",
        "m" => "meters",
        "cm" => "centimeters",
        "ft" => "feet",
        "in" => "inches",
        "kg" => "kilograms",
        "lb" => "pounds",
        "g" => "grams",
        "oz" => "ounces",
        "C" => "Celsius",
        "F" => "Fahrenheit",
        "K" => "kelvin",
        "L" => "liters",
        "gal" => "US gallons",
        _ => "",
    }
}

fn measured(value: &str, of: &str) -> Reading {
    let mark = match of.trim_start_matches('°') {
        "C" | "F" => "°",
        _ => "",
    };
    Reading {
        large: format!("{}{mark}", rounded(value)).into(),
        name: unit(of).into(),
        ..Reading::default()
    }
}

fn minute(words: &str) -> Option<u16> {
    let at: jiff::civil::Time = words.parse().ok()?;
    Some(at.hour() as u16 * 60 + at.minute() as u16)
}

/// The facts that are there, in one line.
fn facts<'a>(list: impl IntoIterator<Item = &'a str>) -> SharedString {
    let list = list.into_iter().map(str::trim).filter(|f| !f.is_empty());
    list.collect::<Vec<_>>().join(" · ").into()
}

/// The same moment on two clocks: each a zone and what its clock says.
fn time(from: (&str, &str), to: (&str, &str), day_change: i32) -> Option<Twofold> {
    let (here, there) = (moment(from.1)?, moment(to.1)?);
    let day = |at: jiff::civil::DateTime| at.strftime("%A, %-d %B").to_string();
    let minutes = here.until((jiff::Unit::Minute, there)).ok()?.get_minutes();
    let about = apart(&city(from.0), &city(to.0), minutes, day_change);
    Some(Twofold {
        name: "".into(),
        price: "".into(),
        from: clock(from.0, here, day(here)),
        to: clock(to.0, there, day(there)),
        about: about.into(),
        sign: None,
        alike: false,
        source: None,
    })
}

pub(super) fn shown(part: &core::Part, output: &core::Output) -> Option<Part> {
    use core::{Output as O, Part as P};
    Some(match (part, output) {
        (
            P::Time {
                from, to, source, ..
            },
            O::Time {
                origin,
                destination,
                day_change,
            },
        ) => Part::Pair(Twofold {
            source: cite(*source),
            ..time((from, &origin.local), (to, &destination.local), *day_change)?
        }),
        (
            P::Conversion {
                value,
                from,
                to,
                source,
            },
            O::Conversion(result),
        ) => Part::Pair(Twofold {
            name: "".into(),
            price: "".into(),
            from: measured(value, from),
            to: measured(result, to),
            about: "".into(),
            sign: Some(Sign::Forward),
            alike: false,
            source: cite(*source),
        }),
        (
            P::Flight {
                carrier,
                from,
                to,
                depart,
                arrive,
                price,
                source,
            },
            _,
        ) => {
            let end = |at: &str, place: &str| Reading {
                large: at.to_owned().into(),
                name: place.to_owned().into(),
                ..Reading::default()
            };
            Part::Pair(Twofold {
                name: carrier.clone().into(),
                price: core::regional(price.as_deref().unwrap_or_default()).into(),
                from: end(depart, from),
                to: end(arrive, to),
                about: "".into(),
                sign: Some(Sign::Trip),
                alike: true,
                source: cite(*source),
            })
        }
        (
            P::Product {
                name,
                price,
                detail,
                source,
            },
            _,
        ) => Part::Listing(Listing {
            name: name.clone().into(),
            about: super::read::plain(detail).into(),
            price: core::regional(price.as_deref().unwrap_or_default()).into(),
            source: *source,
        }),
        (
            P::Stay {
                name,
                place,
                price,
                rating,
                source,
            },
            _,
        ) => Part::Listing(Listing {
            name: name.clone().into(),
            about: facts([place.as_str(), rating.as_deref().unwrap_or("")]),
            price: core::regional(price.as_deref().unwrap_or_default()).into(),
            source: *source,
        }),
        (
            P::Place {
                name,
                address,
                source,
            },
            _,
        ) => Part::Listing(Listing {
            name: name.clone().into(),
            about: address.clone().unwrap_or_default().into(),
            price: "".into(),
            source: *source,
        }),
        (P::DayPlan { date, events }, _) => {
            let date: jiff::civil::Date = date.parse().ok()?;
            let events = events.iter().filter_map(|e| {
                Some(DayEvent {
                    from: minute(&e.start)?,
                    to: minute(&e.end)?,
                    title: e.title.clone().into(),
                    source: cite(e.source),
                })
            });
            Part::Day {
                date: date.strftime("%A, %-d %B").to_string().into(),
                events: events.collect(),
            }
        }
        (
            P::MessageDraft {
                to,
                subject,
                body,
                source,
            },
            _,
        ) => Part::Letter {
            to: to.clone().into(),
            subject: subject.clone().into(),
            body: body.clone().into(),
            source: cite(*source),
        },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_elsewhere_says_how_far_and_which_day() {
        let pair = time(
            ("America/Los_Angeles", "2026-12-19 16:00"),
            ("Europe/Warsaw", "2026-12-20 01:00"),
            1,
        );
        let pair = pair.expect("two clocks");
        assert_eq!(pair.from.name, "Los Angeles");
        assert_eq!(pair.to.large, "01:00");
        assert_eq!(pair.to.note, "Sunday, 20 December");
        assert_eq!(
            pair.about,
            "Warsaw is 9 hours ahead, so it is already the next day."
        );
        assert_eq!(
            apart("Delhi", "Lisbon", -330, 0),
            "Lisbon is 5 hours 30 minutes behind."
        );
    }

    #[test]
    fn words_that_say_the_clock_again_are_known() {
        let pair = time(
            ("America/Los_Angeles", "2026-12-19 16:00"),
            ("Europe/Warsaw", "2026-12-20 01:00"),
            1,
        );
        let pair = pair.expect("two clocks");
        assert!(pair.repeats("1:00 AM the next day in Poland."));
        assert!(!pair.repeats("Most offices there open at 9:00."));
        assert!(!pair.repeats("It is a Sunday in Poland."));
    }

    #[test]
    fn an_amount_has_as_many_decimals_as_anyone_reads() {
        let of = ["19.312128", "20", "12345.678", "0.0421", "-40"].map(rounded);
        assert_eq!(of, ["19.31", "20", "12,346", "0.0421", "−40"]);
    }
}
