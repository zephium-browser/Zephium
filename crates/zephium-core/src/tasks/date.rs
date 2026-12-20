use std::{fmt, str::FromStr};

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(try_from = "String", into = "String")]
#[cfg_attr(feature = "ipc-types", derive(specta::Type), specta(type = String))]
pub struct Date {
    year: u16,
    month: u8,
    day: u8,
}

impl Date {
    pub fn new(year: u16, month: u8, day: u8) -> Option<Self> {
        if !(1..=9999).contains(&year) || !(1..=12).contains(&month) {
            return None;
        }
        let date = Self { year, month, day };
        (day > 0 && day <= date.month_length()).then_some(date)
    }
    pub fn year(self) -> u16 {
        self.year
    }
    pub fn month(self) -> u8 {
        self.month
    }
    pub fn day(self) -> u8 {
        self.day
    }
    fn month_length(self) -> u8 {
        match self.month {
            2 if self.year.is_multiple_of(4)
                && (!self.year.is_multiple_of(100) || self.year.is_multiple_of(400)) =>
            {
                29
            }
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        }
    }
    fn year_start(year: i32) -> i32 {
        let y = year - 1;
        y * 365 + y / 4 - y / 100 + y / 400
    }
    pub(crate) fn ordinal(self) -> i32 {
        let before =
            [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334][usize::from(self.month - 1)];
        let leap = self.month > 2
            && Self::year_start(i32::from(self.year) + 1) - Self::year_start(i32::from(self.year))
                == 366;
        Self::year_start(i32::from(self.year)) + before + i32::from(leap) + i32::from(self.day) - 1
    }
    pub fn epoch_days(self) -> i32 {
        self.ordinal() - Self::year_start(1970)
    }
    pub fn weekday(self) -> u8 {
        (self.ordinal() % 7) as u8
    }
    pub fn add_days(self, days: i32) -> Option<Self> {
        let ordinal = self.ordinal().checked_add(days)?;
        if !(0..Self::year_start(10000)).contains(&ordinal) {
            return None;
        }
        let mut year = ordinal * 400 / 146097 + 1;
        if Self::year_start(year + 1) <= ordinal {
            year += 1;
        }
        let mut day = ordinal - Self::year_start(year) + 1;
        let mut date = Self::new(year as u16, 1, 1)?;
        while day > i32::from(date.month_length()) {
            day -= i32::from(date.month_length());
            date.month += 1;
        }
        date.day = day as u8;
        Some(date)
    }
    pub(crate) fn month_index(self) -> i32 {
        i32::from(self.year) * 12 + i32::from(self.month) - 1
    }
    pub fn add_months(self, months: i32, wanted_day: u8) -> Option<Self> {
        let index = self.month_index().checked_add(months)?;
        let mut date = Self::new(
            u16::try_from(index.div_euclid(12)).ok()?,
            (index.rem_euclid(12) + 1) as u8,
            1,
        )?;
        if !(1..=31).contains(&wanted_day) {
            return None;
        }
        date.day = wanted_day.min(date.month_length());
        Some(date)
    }
}
impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}
impl FromStr for Date {
    type Err = &'static str;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let invalid = "invalid calendar date";
        if s.len() != 10
            || !s.bytes().enumerate().all(|(i, b)| {
                if i == 4 || i == 7 {
                    b == b'-'
                } else {
                    b.is_ascii_digit()
                }
            })
        {
            return Err(invalid);
        }
        Self::new(
            s[..4].parse().map_err(|_| invalid)?,
            s[5..7].parse().map_err(|_| invalid)?,
            s[8..].parse().map_err(|_| invalid)?,
        )
        .ok_or(invalid)
    }
}
impl TryFrom<String> for Date {
    type Error = &'static str;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        s.parse()
    }
}
impl From<Date> for String {
    fn from(d: Date) -> Self {
        d.to_string()
    }
}
