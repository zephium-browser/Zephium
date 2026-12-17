use crate::tasks::{Date, Repeat, RepeatFrom, RepeatUnit};
pub(crate) fn weekday(word: &str) -> Option<u8> {
    Some(match word {
        "mon" | "monday" => 0,
        "tue" | "tues" | "tuesday" => 1,
        "wed" | "weds" | "wednesday" => 2,
        "thu" | "thur" | "thurs" | "thursday" => 3,
        "fri" | "friday" => 4,
        "sat" | "saturday" => 5,
        "sun" | "sunday" => 6,
        _ => return None,
    })
}
fn month(word: &str) -> Option<u8> {
    Some(match word.trim_end_matches('.') {
        "jan" | "january" => 1,
        "feb" | "february" => 2,
        "mar" | "march" => 3,
        "apr" | "april" => 4,
        "may" => 5,
        "jun" | "june" => 6,
        "jul" | "july" => 7,
        "aug" | "august" => 8,
        "sep" | "sept" | "september" => 9,
        "oct" | "october" => 10,
        "nov" | "november" => 11,
        "dec" | "december" => 12,
        _ => return None,
    })
}
fn number(s: &str, max: usize) -> Option<u16> {
    (!s.is_empty() && s.len() <= max && s.bytes().all(|b| b.is_ascii_digit()))
        .then(|| s.parse().ok())
        .flatten()
}
fn day_number(s: &str) -> Option<u8> {
    let digits = s.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let n = number(digits, 2)? as u8;
    let suffix = &s[digits.len()..];
    let expected = match n {
        11..=13 => "th",
        _ => match n % 10 {
            1 => "st",
            2 => "nd",
            3 => "rd",
            _ => "th",
        },
    };
    ((1..=31).contains(&n) && (suffix.is_empty() || suffix == expected)).then_some(n)
}
pub(crate) fn day(words: &[&str], today: Date) -> Option<Date> {
    match words {
        ["today" | "tonight"] => Some(today),
        ["tomorrow" | "tmr" | "tmrw"] => today.add_days(1),
        ["next", "week"] => today.add_days(7 - i32::from(today.weekday())),
        ["next", w] if weekday(w).is_some() => {
            today.add_days(7 - i32::from(today.weekday()) + i32::from(weekday(w)?))
        }
        ["weekend"] | ["this" | "next", "weekend"] => {
            today.add_days((5 - i32::from(today.weekday()) - 1).rem_euclid(7) + 1)
        }
        [w] if weekday(w).is_some() => today
            .add_days((i32::from(weekday(w)?) - i32::from(today.weekday()) - 1).rem_euclid(7) + 1),
        ["in", n, unit] => {
            let n = i32::from(number(n, 3)?);
            if n == 0 {
                return None;
            }
            match *unit {
                "day" | "days" => today.add_days(n),
                "week" | "weeks" if n * 7 <= 3650 => today.add_days(7 * n),
                "month" | "months" => today.add_months(n, today.day()),
                _ => None,
            }
        }
        [a, b] => {
            let (m, d) = month(a)
                .zip(day_number(b))
                .or_else(|| month(b).zip(day_number(a)))?;
            (today.year()..=today.year().saturating_add(8).min(9999))
                .find_map(|y| Date::new(y, m, d).filter(|v| *v >= today))
        }
        [s] => s.parse().ok(),
        _ => None,
    }
}
fn clock(s: &str, meridiem: Option<&str>, bare: bool) -> Option<String> {
    let (h, m) = if let Some((h, m)) = s.split_once(':') {
        if m.len() != 2 {
            return None;
        }
        (number(h, 2)?, number(m, 2)?)
    } else if meridiem.is_some() || bare {
        (number(s, 2)?, 0)
    } else {
        return None;
    };
    let h = match meridiem {
        Some("am" | "pm") if (1..=12).contains(&h) => {
            h % 12 + 12 * u16::from(meridiem == Some("pm"))
        }
        None => h,
        _ => return None,
    };
    (h < 24 && m < 60).then(|| format!("{h:02}:{m:02}"))
}
fn time(words: &[&str], bare: bool) -> Option<String> {
    match words {
        ["noon" | "midday"] => Some("12:00".into()),
        ["midnight"] => Some("00:00".into()),
        [s] => {
            for end in ["am", "pm"] {
                if let Some(raw) = s.strip_suffix(end) {
                    return clock(raw, Some(end), bare);
                }
            }
            clock(s, None, bare)
        }
        [s, am @ ("am" | "pm")] => clock(s, Some(am), bare),
        _ => None,
    }
}
fn repeat_rule(words: &[&str]) -> Option<Repeat> {
    let mut r = Repeat {
        every: 1,
        unit: RepeatUnit::Day,
        weekdays: 0,
        month_day: None,
        from: RepeatFrom::Due,
        until: None,
    };
    match words {
        ["daily"] | ["every", "day"] => {}
        ["weekly"] | ["every", "week"] => r.unit = RepeatUnit::Week,
        ["monthly"] | ["every", "month"] => r.unit = RepeatUnit::Month,
        ["yearly"] | ["every", "year"] => r.unit = RepeatUnit::Year,
        ["every", "weekday"] => {
            r.unit = RepeatUnit::Week;
            r.weekdays = 31
        }
        ["every", "month", "on", "the", d] | ["every", d]
            if ["st", "nd", "rd", "th"]
                .iter()
                .any(|suffix| d.ends_with(suffix)) =>
        {
            r.unit = RepeatUnit::Month;
            r.month_day = Some(day_number(d)?)
        }
        ["every", n, unit] if number(n, 3).is_some() => {
            r.every = number(n, 3)?;
            r.unit = match *unit {
                "day" | "days" => RepeatUnit::Day,
                "week" | "weeks" => RepeatUnit::Week,
                "month" | "months" => RepeatUnit::Month,
                "year" | "years" => RepeatUnit::Year,
                _ => return None,
            }
        }
        ["every", rest @ ..] if !rest.is_empty() => {
            r.unit = RepeatUnit::Week;
            let mut expect_day = true;
            for token in rest {
                for (i, part) in token.split(',').enumerate() {
                    if i > 0 {
                        if expect_day {
                            return None;
                        }
                        expect_day = true;
                    }
                    if part.is_empty() {
                        continue;
                    }
                    if !expect_day {
                        return None;
                    }
                    r.weekdays |= 1 << weekday(part)?;
                    expect_day = false
                }
            }
            if expect_day {
                return None;
            }
        }
        _ => return None,
    }
    r.validate().then_some(r)
}
pub(crate) struct Schedule {
    pub date: Date,
    pub time: Option<String>,
    pub repeat: Option<Repeat>,
    pub clock_words: Option<std::ops::Range<usize>>,
}
fn recurrence(words: &[&str], today: Date) -> Option<Schedule> {
    let (words, from) = if let Some(w) = words.strip_suffix(&["after", "done"]) {
        (w, RepeatFrom::Completion)
    } else {
        (words, RepeatFrom::Due)
    };
    let (words, until) = if let Some(at) = words.iter().position(|w| *w == "until") {
        (&words[..at], Some(day(&words[at + 1..], today)?))
    } else {
        (words, None)
    };
    let (rule, time) = if let Some(at) = words.iter().position(|w| *w == "at") {
        (&words[..at], Some(time(&words[at + 1..], true)?))
    } else {
        (words, None)
    };
    let mut repeat = repeat_rule(rule)?;
    repeat.from = from;
    repeat.until = until;
    let date = if repeat.weekdays != 0 {
        (0..7).find_map(|d| {
            today
                .add_days(d)
                .filter(|date| repeat.weekdays & (1 << date.weekday()) != 0)
        })?
    } else if let Some(d) = repeat.month_day {
        let here = today.add_months(0, d)?;
        if here >= today {
            here
        } else {
            today.add_months(1, d)?
        }
    } else {
        today
    };
    until.is_none_or(|last| last >= date).then_some(Schedule {
        date,
        time,
        repeat: Some(repeat),
        clock_words: None,
    })
}
fn connector(w: &str) -> bool {
    matches!(w, "at" | "on" | "by" | "due" | "@")
}
pub(crate) fn schedule(words: &[&str], today: Date) -> Option<Schedule> {
    if matches!(
        words.first(),
        Some(&("every" | "daily" | "monthly" | "weekly" | "yearly"))
    ) {
        return recurrence(words, today);
    }
    if words.len() > 9 {
        return None;
    }
    let length = words.len();
    let had_connector = words.first().is_some_and(|w| connector(w));
    let words = if had_connector { &words[1..] } else { words };
    if let Some(date) = day(words, today) {
        return Some(Schedule {
            date,
            time: words.contains(&"tonight").then(|| "20:00".into()),
            repeat: None,
            clock_words: None,
        });
    }
    if let Some(time) = time(words, had_connector) {
        return Some(Schedule {
            date: today,
            time: Some(time),
            repeat: None,
            clock_words: Some(0..length),
        });
    }
    for split in 1..words.len() {
        let (left, right) = words.split_at(split);
        let right = if right.first().is_some_and(|w| connector(w)) {
            &right[1..]
        } else {
            right
        };
        let boundary = split + usize::from(had_connector);
        let matched = day(left, today)
            .zip(time(right, true))
            .map(|(d, t)| (d, t, boundary..length))
            .or_else(|| {
                time(left, true)
                    .zip(day(right, today))
                    .map(|(t, d)| (d, t, 0..boundary))
            });
        if let Some((date, time, clock_words)) = matched {
            return Some(Schedule {
                date,
                time: Some(time),
                repeat: None,
                clock_words: Some(clock_words),
            });
        }
    }
    None
}
