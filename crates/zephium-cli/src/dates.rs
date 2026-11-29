use jiff::{civil::Date, Span, Timestamp};

pub fn parse(input: &str, today: Date) -> Option<Date> {
    let days = match input.to_ascii_lowercase().as_str() {
        "today" => 0,
        "tomorrow" => 1,
        "mon" | "monday" => until(today, 0),
        "tue" | "tuesday" => until(today, 1),
        "wed" | "wednesday" => until(today, 2),
        "thu" | "thursday" => until(today, 3),
        "fri" | "friday" => until(today, 4),
        "sat" | "saturday" => until(today, 5),
        "sun" | "sunday" => until(today, 6),
        relative if relative.starts_with('+') && relative.ends_with('d') => {
            relative[1..relative.len() - 1].parse::<u32>().ok()?
        }
        _ => {
            let date = input.parse::<Date>().ok()?;
            return (date.to_string() == input).then_some(date);
        }
    };
    today.checked_add(Span::new().try_days(days).ok()?).ok()
}

fn until(today: Date, weekday: i8) -> u32 {
    (weekday - today.weekday().to_monday_zero_offset()).rem_euclid(7) as u32
}

pub fn label(input: &str, today: Date, long: bool) -> String {
    let Ok(date) = input.parse::<Date>() else {
        return "—".into();
    };
    if date == today {
        "today".into()
    } else if !long && date.duration_since(today).as_secs().abs() < 7 * 86_400 {
        date.strftime("%a").to_string()
    } else {
        date.strftime("%a %-d %b").to_string()
    }
}

pub fn relative(input: &str, now: Timestamp) -> String {
    let Ok(then) = input.parse::<Timestamp>() else {
        return "—".into();
    };
    let seconds = now.as_second() - then.as_second();
    let (value, unit) = match seconds.abs() {
        0..60 => return "just now".into(),
        60..3600 => (seconds.abs() / 60, "m"),
        3600..86400 => (seconds.abs() / 3600, "h"),
        _ => (seconds.abs() / 86400, "d"),
    };
    if seconds < 0 {
        format!("in {value}{unit}")
    } else {
        format!("{value}{unit} ago")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_local_relative_and_iso_dates() {
        let today = "2025-12-03".parse().unwrap();
        for (input, expected) in [
            ("today", "2025-12-03"),
            ("tomorrow", "2025-12-04"),
            ("Friday", "2025-12-05"),
            ("sun", "2025-12-07"),
            ("mon", "2025-12-08"),
            ("+3d", "2025-12-06"),
            ("2024-02-29", "2024-02-29"),
        ] {
            assert_eq!(parse(input, today).unwrap().to_string(), expected);
        }
        for input in [
            "2025-02-29",
            "2025-12-03T00:00",
            "+4294967295d",
            "-2d",
            "fri!",
            "",
        ] {
            assert_eq!(parse(input, today), None, "{input}");
        }
    }

    #[test]
    fn formats_dates_and_relative_times() {
        let today = "2025-12-03".parse().unwrap();
        assert_eq!(label("2025-12-05", today, false), "Fri");
        assert_eq!(label("2025-12-05", today, true), "Fri 5 Dec");
        let now = "2025-12-03T10:00:00Z".parse().unwrap();
        assert_eq!(relative("2025-12-03T09:35:00Z", now), "25m ago");
        assert_eq!(relative("2025-12-04T10:00:00Z", now), "in 1d");
    }
}
