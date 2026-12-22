use super::{text, Value};
use regex::Regex;
use std::sync::LazyLock;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalTime {
    pub place: String,
    pub clock: String,
    pub date: Option<String>,
}

pub(super) fn clock_suffix(label: &str) -> Option<&str> {
    static CLOCK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:^|[ ,])([0-9]+:[0-9]+(?: ?[ap]m)?|[0-9]+ ?[ap]m)$")
            .expect("clock suffix")
    });
    Some(CLOCK.captures(label)?.get(1)?.as_str())
}

pub(super) fn valid_clock(input: &str) -> bool {
    let lower = input.to_ascii_lowercase();
    let (clock, twelve) = match lower
        .strip_suffix("am")
        .or_else(|| lower.strip_suffix("pm"))
    {
        Some(clock) => (clock.trim_end(), true),
        None => (lower.as_str(), false),
    };
    let (hours, minutes) = match clock.split_once(':') {
        Some(pair) => pair,
        None if twelve => (clock, "00"),
        None => return false,
    };
    let range = if twelve { 1..=12 } else { 0..=23 };
    hours.len() <= 2
        && minutes.len() == 2
        && hours
            .bytes()
            .chain(minutes.bytes())
            .all(|b| b.is_ascii_digit())
        && hours.parse::<u8>().is_ok_and(|h| range.contains(&h))
        && minutes.parse::<u8>().is_ok_and(|m| m < 60)
}

pub(super) fn read(row: &Value) -> Option<LocalTime> {
    let clock = text(row, "clock", 24)?;
    valid_clock(&clock).then_some(LocalTime {
        place: text(row, "place", 160)?,
        clock,
        date: text(row, "date", 128).filter(|date| clock_suffix(date) != Some(date.as_str())),
    })
}
