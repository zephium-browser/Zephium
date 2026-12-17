use super::Date;
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Copy)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum RepeatUnit {
    Day,
    Week,
    Month,
    Year,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Copy)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum RepeatFrom {
    Due,
    Completion,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Copy)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct Repeat {
    pub every: u16,
    pub unit: RepeatUnit,
    pub weekdays: u8,
    pub month_day: Option<u8>,
    pub from: RepeatFrom,
    pub until: Option<Date>,
}
pub type RepeatLabel = Repeat;
impl Repeat {
    pub fn validate(&self) -> bool {
        (1..=365).contains(&self.every)
            && self.weekdays < 128
            && (self.weekdays == 0 || self.unit == RepeatUnit::Week)
            && self
                .month_day
                .is_none_or(|d| self.unit == RepeatUnit::Month && (1..=31).contains(&d))
    }
    pub fn label(&self) -> RepeatLabel {
        *self
    }
    pub fn next_after(&self, due: Date, completed_on: Date) -> Option<Date> {
        if !self.validate() {
            return None;
        }
        let base = match self.from {
            RepeatFrom::Due => due,
            RepeatFrom::Completion => completed_on,
        };
        let cutoff = base.max(completed_on);
        let elapsed = cutoff.ordinal() - base.ordinal();
        let every = i32::from(self.every);
        let next = match self.unit {
            RepeatUnit::Day => base.add_days((elapsed / every + 1) * every)?,
            RepeatUnit::Week => {
                let mask = if self.weekdays == 0 {
                    1 << due.weekday()
                } else {
                    self.weekdays
                };
                let weeks = (elapsed + i32::from(base.weekday())) / 7;
                let monday = (weeks / every) * every * 7 - i32::from(base.weekday());
                [monday, monday + every * 7]
                    .into_iter()
                    .flat_map(|start| {
                        (0..7)
                            .filter(move |day| mask & (1 << day) != 0)
                            .map(move |day| start + day)
                    })
                    .find(|days| *days > elapsed)
                    .and_then(|days| base.add_days(days))?
            }
            RepeatUnit::Month | RepeatUnit::Year => {
                let interval = if self.unit == RepeatUnit::Year {
                    every * 12
                } else {
                    every
                };
                let months = (cutoff.month_index() - base.month_index()) / interval * interval;
                let day = self.month_day.unwrap_or(base.day());
                let candidate = base.add_months(months, day)?;
                if candidate > cutoff {
                    candidate
                } else {
                    base.add_months(months + interval, day)?
                }
            }
        };
        self.until.is_none_or(|last| next <= last).then_some(next)
    }
}
