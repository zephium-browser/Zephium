//! Days that are over, the way a person remembers them: "yesterday", "last
//! week", "3 days ago", "12 March".
use super::*;

/// The words without those that name days, and the first and last of the days.
pub(in crate::shell) fn past(
    text: &str,
    today: Date,
    week_start: u8,
) -> Option<(String, Date, Date)> {
    let said: Vec<&str> = text.split_whitespace().take(24).collect();
    let words: Vec<String> = said
        .iter()
        .map(|w| w.trim_matches([',', '.']).to_lowercase())
        .collect();
    (0..words.len()).find_map(|at| {
        let (used, first, last) = days(&words[at..], today, week_start)?;
        // "on Monday", "in March" are said with one more word.
        let led = at > 0 && matches!(words[at - 1].as_str(), "on" | "in" | "from" | "since");
        let before = &said[..at - usize::from(led)];
        let rest = [before, &said[at + used..]].concat().join(" ");
        (first <= today).then(|| (rest, first, last.min(today)))
    })
}

fn days(words: &[String], today: Date, week_start: u8) -> Option<(usize, Date, Date)> {
    let at = |i: usize| words.get(i).map_or("", String::as_str);
    let one = |used, day: Date| Some((used, day, day));
    let week = |back: i32| {
        let into = i32::from((today.weekday() + 7 - week_start) % 7);
        let first = today.add_days(-into - 7 * back)?;
        Some((first, first.add_days(6)?))
    };
    let whole = |month: Date| {
        let first = month.add_days(1 - i32::from(month.day()))?;
        Some((first, first.add_months(1, 1)?.add_days(-1)?))
    };
    let gone = |weekday: u8| {
        let back = (i32::from(today.weekday()) + 7 - i32::from(weekday)) % 7;
        today.add_days(-if back == 0 { 7 } else { back })
    };
    match at(0) {
        "today" => return one(1, today),
        "yesterday" => return one(1, today.add_days(-1)?),
        "last" | "this" => {
            let back = i32::from(at(0) == "last");
            if let Some(day) = weekday(at(1), true) {
                return one(2, gone(day)?);
            }
            let (first, last) = match at(1) {
                "week" => week(back)?,
                "month" => whole(today.add_months(-back, 1)?)?,
                _ => return None,
            };
            return Some((2, first, last));
        }
        _ => {}
    }
    if let Some(day) = weekday(at(0), false) {
        return one(1, gone(day)?);
    }
    if at(2) == "ago"
        && let Some(n) = count(at(0)).map(i32::from)
    {
        let (first, last) = match unit(at(1))? {
            RepeatUnit::Day => (today.add_days(-n)?, today.add_days(-n)?),
            RepeatUnit::Week => week(n)?,
            RepeatUnit::Month => whole(today.add_months(-n, 1)?)?,
            RepeatUnit::Year => return None,
        };
        return Some((3, first, last));
    }
    if let Ok(date) = at(0).parse::<Date>() {
        return one(1, date);
    }
    let year = |i: usize| at(i).parse().ok().filter(|y| (1990..2200).contains(y));
    let named = match (ordinal(at(0)), month(at(1)), month(at(0)), ordinal(at(1))) {
        (Some(day), Some(month), ..) => Some((day, month)),
        (_, _, Some(month), Some(day)) => Some((day, month)),
        _ => None,
    };
    if let Some((day, month)) = named {
        if let Some(year) = year(2) {
            return one(3, Date::new(year, month, day)?);
        }
        // The last time it was that day.
        let date = (0..=8)
            .filter_map(|back| Date::new(today.year() - back, month, day))
            .find(|date| *date <= today)?;
        return one(2, date);
    }
    let month = MONTHS.iter().position(|m| *m == at(0))? as u8 + 1;
    let (used, date) = match year(1) {
        Some(year) => (2, Date::new(year, month, 1)?),
        None => {
            let this = Date::new(today.year(), month, 1)?;
            let last = Date::new(today.year() - 1, month, 1)?;
            (1, if this <= today { this } else { last })
        }
    };
    let (first, last) = whole(date)?;
    Some((used, first, last))
}

/// "Today", "Friday, 18 December", "18 December 2025"; and for more than one
/// day "December 2026" or "14 – 20 December".
pub(in crate::shell) fn say_past(first: Date, last: Date, today: Date) -> String {
    if first != last {
        let month = first.day() == 1 && first.month() == last.month() && last.day() > 7;
        return if month {
            say_month(first)
        } else {
            say_week(first, last, today)
        };
    }
    if first == today || today.add_days(-1) == Some(first) {
        say_day(first, today)
    } else if first.year() == today.year() {
        say_whole_day(first)
    } else {
        format!("{} {}", first.day(), say_month(first))
    }
}

/// The Unix seconds from the first of these days to the end of the last.
pub(in crate::shell) fn span(first: Date, last: Date) -> Option<(i64, i64)> {
    let start = |day: Date| {
        let day = jiff::civil::date(day.year() as i16, day.month() as i8, day.day() as i8);
        let start = day.to_zoned(jiff::tz::TimeZone::system()).ok()?;
        Some(start.timestamp().as_second())
    };
    Some((start(first)?, start(last.add_days(1)?)?))
}

/// The day and the minute of many moments that lie near each other.
pub(in crate::shell) struct LocalDays {
    zone: jiff::tz::TimeZone,
    /// A day that has the same time from its start to its end.
    known: Option<(Range<i64>, Date)>,
}

impl Default for LocalDays {
    fn default() -> Self {
        Self {
            zone: jiff::tz::TimeZone::system(),
            known: None,
        }
    }
}

impl LocalDays {
    pub fn at(&mut self, seconds: i64) -> Option<(Date, u16)> {
        if let Some((day, date)) = &self.known
            && day.contains(&seconds)
        {
            return Some((*date, ((seconds - day.start) / 60) as u16));
        }
        let then = jiff::Timestamp::from_second(seconds).ok()?;
        let then = then.to_zoned(self.zone.clone());
        let date = local_date(&then)?;
        self.known = span(date, date)
            .filter(|(start, end)| end - start == 24 * 3600)
            .map(|(start, end)| (start..end, date));
        Some((date, then.hour() as u16 * 60 + then.minute() as u16))
    }
}

#[test]
fn days_that_are_over_are_the_last_ones_of_that_name() {
    let day = |s: &str| s.parse::<Date>().unwrap();
    // A Tuesday.
    let today = day("2026-12-22");
    for (text, rest, first, last) in [
        ("yesterday", "", "2026-12-21", "2026-12-21"),
        ("figma on monday", "figma", "2026-12-21", "2026-12-21"),
        ("Tuesday", "", "2026-12-15", "2026-12-15"),
        ("recipe 3 days ago", "recipe", "2026-12-19", "2026-12-19"),
        ("last week ferry", "ferry", "2026-12-14", "2026-12-20"),
        ("24 December", "", "2025-12-24", "2025-12-24"),
        ("march 3rd", "", "2026-03-03", "2026-03-03"),
        ("in december", "", "2026-12-01", "2026-12-22"),
        ("november hotel", "hotel", "2026-11-01", "2026-11-30"),
    ] {
        assert_eq!(
            past(text, today, 0),
            Some((rest.to_owned(), day(first), day(last))),
            "{text}"
        );
    }
    for text in ["figma", "a week in lisbon", "2026-12-23", "mon amour"] {
        assert_eq!(past(text, today, 0), None, "{text}");
    }
}
