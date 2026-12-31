//! How dates and waits are said, in the three languages that have their own
//! words for them here; the rest read English.

use jiff::civil::Date;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tongue {
    En,
    Pl,
    De,
}

/// As they stand after a day's number.
const MONTHS: [[&str; 12]; 3] = [
    [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ],
    [
        "stycznia",
        "lutego",
        "marca",
        "kwietnia",
        "maja",
        "czerwca",
        "lipca",
        "sierpnia",
        "września",
        "października",
        "listopada",
        "grudnia",
    ],
    [
        "Januar",
        "Februar",
        "März",
        "April",
        "Mai",
        "Juni",
        "Juli",
        "August",
        "September",
        "Oktober",
        "November",
        "Dezember",
    ],
];

impl Tongue {
    pub fn of(language: &str) -> Self {
        match language.get(..2).map(str::to_ascii_lowercase).as_deref() {
            Some("pl") => Self::Pl,
            Some("de") => Self::De,
            _ => Self::En,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Pl => "pl",
            Self::De => "de",
        }
    }

    /// The one of three phrasings that is this language's.
    pub fn pick<'a>(self, en: &'a str, pl: &'a str, de: &'a str) -> &'a str {
        match self {
            Self::En => en,
            Self::Pl => pl,
            Self::De => de,
        }
    }

    fn month(self, day: Date) -> &'static str {
        MONTHS[self as usize][(day.month() - 1) as usize]
    }

    fn day(self, day: Date) -> String {
        let dot = self.pick("", "", ".");
        format!("{}{dot} {}", day.day(), self.month(day))
    }

    /// "1 February 2027".
    pub fn date(self, day: Date) -> String {
        format!("{} {}", self.day(day), day.year())
    }

    /// "1 to 14 February 2027".
    pub fn span(self, from: Date, to: Date) -> String {
        if from >= to {
            return self.date(from);
        }
        let start = if from.year() != to.year() {
            self.date(from)
        } else if from.month() != to.month() {
            self.day(from)
        } else {
            format!("{}{}", from.day(), self.pick("", "", "."))
        };
        let end = self.date(to);
        match self {
            Self::En => format!("{start} to {end}"),
            Self::Pl => format!("od {start} do {end}"),
            Self::De => format!("{start} bis {end}"),
        }
    }

    /// How far off it is from `today`: "in 32 days".
    pub fn wait(self, today: Date, from: Date, to: Date) -> String {
        let days = |a: Date, b: Date| a.until(b).map_or(0, |span| span.get_days());
        let before = days(today, from);
        match before {
            0 => self.pick("today", "dziś", "heute").to_owned(),
            1 => self.pick("tomorrow", "jutro", "morgen").to_owned(),
            2.. => match self {
                Self::En => format!("in {before} days"),
                Self::Pl => format!("za {before} dni"),
                Self::De => format!("in {before} Tagen"),
            },
            _ if to >= today => {
                let until = self.day(to);
                match self {
                    Self::En => format!("now, until {until}"),
                    Self::Pl => format!("trwa, do {until}"),
                    Self::De => format!("läuft bis {until}"),
                }
            }
            _ => match (self, -days(today, to)) {
                (Self::En, 1) => "ended yesterday".to_owned(),
                (Self::En, n) => format!("ended {n} days ago"),
                (Self::Pl, 1) => "skończyło się wczoraj".to_owned(),
                (Self::Pl, n) => format!("skończyło się {n} dni temu"),
                (Self::De, 1) => "seit gestern vorbei".to_owned(),
                (Self::De, n) => format!("seit {n} Tagen vorbei"),
            },
        }
    }
}
