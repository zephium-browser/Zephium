use crate::*;
use std::collections::HashMap;

/// One clock per profile. Local wall time is read again on every wake,
/// including a resume from sleep. Repeated local minutes run only once.
#[derive(Default)]
pub struct Clock {
    fired: HashMap<ResourceId, Date>,
}

impl Clock {
    /// The person's day and minute of a Unix time.
    pub fn local_at(seconds: i64) -> Option<(Date, u16)> {
        let then = jiff::Timestamp::from_second(seconds)
            .ok()?
            .to_zoned(jiff::tz::TimeZone::system());
        let day = then.date().to_string().parse().ok()?;
        Some((day, then.hour() as u16 * 60 + then.minute() as u16))
    }

    /// When the person's day began, as a Unix time.
    pub fn day_start() -> Option<i64> {
        let start = jiff::Zoned::now().start_of_day().ok()?;
        Some(start.timestamp().as_second())
    }

    pub fn local_minute() -> Result<(Date, u16), Error> {
        let now = jiff::Zoned::now();
        let today = now
            .date()
            .to_string()
            .parse::<Date>()
            .map_err(|_| Error::Unavailable)?;
        Ok((today, now.hour() as u16 * 60 + now.minute() as u16))
    }

    // At most one occurrence, even if a laptop slept through several weekdays.
    pub fn due_since(s: &Schedule, last: Option<(Date, u16)>, now: (Date, u16)) -> bool {
        let minute = u16::from(s.hour) * 60 + u16::from(s.minute);
        (0..=7).any(|days| {
            let Some(date) = now.0.add_days(-days) else {
                return false;
            };
            let when = (date, minute);
            when <= now
                && last.map_or(days == 0, |t| t < when)
                && (s.weekdays.is_empty() || s.weekdays.contains(&(date.weekday() + 1)))
        })
    }

    pub fn due(&mut self, w: &Workflow, today: Date, minute: u16) -> bool {
        let Some(s) = &w.schedule else { return false };
        if !Self::due_since(s, None, (today, minute))
            || self.fired.get(&w.id).is_some_and(|last| *last >= today)
        {
            return false;
        }
        self.fired.insert(w.id, today);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_missed_minute_fires_once_on_resume_even_if_the_wall_clock_goes_back() {
        let w = Workflow {
            id: ResourceId::generate(),
            name: "Prices".into(),
            command: "/prices".into(),
            steps: vec![Step::Visit("https://fruit.example/".into())],
            collects: vec![],
            schedule: Some(Schedule {
                hour: 8,
                minute: 15,
                weekdays: vec![1],
            }),
        };
        let mon = Date::new(2026, 12, 14).unwrap();
        let mut clock = Clock::default();
        assert!(!clock.due(&w, mon, 490));
        assert!(clock.due(&w, mon, 600));
        assert!(!clock.due(&w, mon, 495));
        assert!(!clock.due(&w, mon.add_days(1).unwrap(), 510));
        assert!(clock.due(&w, mon.add_days(7).unwrap(), 495));
    }
}
