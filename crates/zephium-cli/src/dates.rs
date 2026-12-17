use jiff::{civil::Date, Timestamp};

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
    fn formats_dates_and_relative_times() {
        let today = "2025-12-03".parse().unwrap();
        assert_eq!(label("2025-12-05", today, false), "Fri");
        assert_eq!(label("2025-12-05", today, true), "Fri 5 Dec");
        let now = "2025-12-03T10:00:00Z".parse().unwrap();
        assert_eq!(relative("2025-12-03T09:35:00Z", now), "25m ago");
        assert_eq!(relative("2025-12-04T10:00:00Z", now), "in 1d");
    }
}
