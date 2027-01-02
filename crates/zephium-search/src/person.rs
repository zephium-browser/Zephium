//! How the person reads measures and dates. A page writes them for wherever
//! the engine took it to be asked from, so what it tells is written again the
//! way their own system has it. The words of a page stay as they are.

use std::borrow::Cow;
use std::sync::{LazyLock, RwLock};

use regex::{Captures, Regex};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Person {
    pub fahrenheit: bool,
    /// Feet, pounds and square miles.
    pub feet: bool,
    /// Speed and long ways in miles.
    pub miles: bool,
    /// "3 PM" for "15:00".
    pub twelve: bool,
    /// "July 13" for "13 July".
    pub month_first: bool,
    /// The country they live in, by its two letters.
    pub country: Option<[u8; 2]>,
}

/// Where they live and what they pay with, as this computer has it. An agent
/// goes by it. It never stands in what is asked of a site.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Home {
    /// Two letters.
    pub country: String,
    /// Three letters.
    pub currency: String,
    /// What the country is called in English.
    pub name: String,
    /// What it is called there.
    pub there: Vec<String>,
    /// How its money is written there.
    pub signs: Vec<String>,
}

struct Region {
    person: Option<Person>,
    home: Option<Home>,
}

static REGION: RwLock<Region> = RwLock::new(Region {
    person: None,
    home: None,
});

impl Region {
    fn replace(&mut self, person: Person, home: Option<Home>) {
        self.person = Some(person);
        self.home = home.filter(Home::valid);
    }
}

#[test]
fn a_failed_read_clears_the_previous_currency() {
    let mut region = Region {
        person: Some(Person::of("en-GB")),
        home: Some(Home {
            country: "GB".into(),
            currency: "GBP".into(),
            ..Home::default()
        }),
    };
    region.replace(Person::of("pl-PL"), None);
    assert_eq!(region.person.unwrap().country, Some(*b"PL"));
    assert!(region.home.is_none());
}

/// Whether a word is the name, in whichever case it stands: "Polsce" and
/// "polskie" are of "Polska".
fn names(word: &str, name: &str, inflected: bool) -> bool {
    let bare = |word: &str| {
        let word = word.trim_matches(|c: char| !c.is_alphanumeric());
        word.to_lowercase().chars().collect::<Vec<_>>()
    };
    let (word, name) = (bare(word), bare(name));
    if name.is_empty() || !inflected || name.len() < 6 {
        return !name.is_empty() && word == name;
    }
    let same = word.iter().zip(&name).take_while(|(a, b)| a == b).count();
    same + 1 >= name.len() || same + 2 >= name.len() && word.len() == name.len()
}

impl Home {
    fn valid(&self) -> bool {
        let letters = |s: &str, n| s.len() == n && s.bytes().all(|b| b.is_ascii_uppercase());
        letters(&self.country, 2) && letters(&self.currency, 3)
    }

    pub fn set(self) {
        if self.valid()
            && let Ok(mut region) = REGION.write()
        {
            region.home = Some(self);
        }
    }

    pub fn get() -> Option<Self> {
        REGION.read().ok().and_then(|region| region.home.clone())
    }

    /// The query without the country and its money. What they said themselves
    /// stays.
    pub fn leave_out(&self, query: &str, said: &str) -> String {
        let said: Vec<_> = said.split_whitespace().collect();
        let mut words: Vec<_> = query.split_whitespace().collect();
        let exact = [&self.name, &self.currency].into_iter().chain(&self.signs);
        let exact = exact.map(|name| (name, false));
        let there = self.there.iter().filter(|name| **name != self.name);
        let there = there.map(|name| (name, true));
        for (name, inflected) in exact.chain(there) {
            let name: Vec<_> = name.split_whitespace().collect();
            let stands =
                |words: &[&str]| (words.iter().zip(&name)).all(|(w, n)| names(w, n, inflected));
            if name.is_empty() || said.windows(name.len()).any(stands) {
                continue;
            }
            while let Some(at) = words.windows(name.len()).position(stands) {
                words.drain(at..at + name.len());
                // The "in" of "in Poland".
                let small = |w: &str| w.len() <= 3 && w.chars().all(char::is_lowercase);
                if at > 0 && small(words[at - 1]) {
                    words.remove(at - 1);
                }
            }
        }
        words.join(" ")
    }
}

impl Person {
    /// What is usual where this language and country are.
    pub fn of(locale: &str) -> Self {
        let mut parts = locale.split(['-', '_', '.']);
        let language = parts.next().unwrap_or_default().to_lowercase();
        let country = parts.find(|part| part.len() == 2);
        let country = country.unwrap_or_default().to_uppercase();
        let country = match (&*language, &*country) {
            ("en" | "", "") => "US",
            (_, country) => country,
        };
        let us = country == "US";
        let named = <[u8; 2]>::try_from(country.as_bytes());
        Self {
            fahrenheit: matches!(country, "US" | "BS" | "BZ" | "KY" | "LR" | "PW"),
            feet: matches!(country, "US" | "LR"),
            miles: matches!(country, "US" | "LR" | "GB"),
            twelve: us
                || matches!(country, "AU" | "CA" | "IN" | "NZ" | "PH" | "PK") && language != "fr",
            month_first: us || country == "PH",
            country: named.ok(),
        }
    }

    /// Whom everything is told to from now on.
    pub fn set(self) {
        if let Ok(mut region) = REGION.write() {
            region.person = Some(self);
        }
    }

    /// Replace both together, even when the new currency is unknown.
    pub fn set_region(self, home: Option<Home>) {
        if let Ok(mut region) = REGION.write() {
            region.replace(self, home);
        }
    }

    /// Until it is known who asks, a page is told as it is.
    pub fn here() -> Option<Self> {
        REGION.read().ok().and_then(|region| region.person)
    }

    /// The country set on this computer, which its language does not tell:
    /// many who live in Poland have it speak English.
    pub(crate) fn lives_in() -> Option<String> {
        Self::here()?.country_code()
    }

    pub(crate) fn country_code(self) -> Option<String> {
        let country = self.country?;
        let is_one = country.iter().all(u8::is_ascii_alphabetic);
        is_one.then(|| {
            country
                .iter()
                .map(|b| char::from(*b).to_ascii_uppercase())
                .collect()
        })
    }

    /// "6:00 AM" is "06:00" and the other way round. Full hours of a clock
    /// with halves are short.
    pub fn clock(self, clock: &str) -> String {
        let Some((hour, minute)) = read_clock(clock) else {
            return clock.to_owned();
        };
        self.minutes(u16::from(hour) * 60 + u16::from(minute))
    }

    /// The same of a minute of the day.
    pub(crate) fn minutes(self, minute: u16) -> String {
        let (hour, minute) = (minute / 60 % 24, minute % 60);
        if !self.twelve {
            return format!("{hour:02}:{minute:02}");
        }
        let half = if hour < 12 { "AM" } else { "PM" };
        match (minute, (hour + 11) % 12 + 1) {
            (0, hour) => format!("{hour} {half}"),
            (minute, hour) => format!("{hour}:{minute:02} {half}"),
        }
    }

    pub fn degrees(self, value: i16, fahrenheit: bool) -> i16 {
        let value = f64::from(value);
        let told = match (fahrenheit, self.fahrenheit) {
            (true, false) => (value - 32.) / 1.8,
            (false, true) => value * 1.8 + 32.,
            _ => value,
        };
        told.round() as i16
    }

    /// "10 mph" is "16 km/h".
    pub fn speed(self, raw: &str) -> String {
        static SPEED: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"^(\d{1,3})\s*(mph|km/h)$").expect("a pattern"));
        let raw = raw.trim();
        let Some(read) = SPEED.captures(raw) else {
            return raw.to_owned();
        };
        let value: f64 = read[1].parse().unwrap_or_default();
        match (&read[2], self.miles) {
            ("mph", false) => format!("{:.0} km/h", value * MILE),
            ("km/h", true) => format!("{:.0} mph", value / MILE),
            _ => raw.to_owned(),
        }
    }

    /// The lengths, weights and dates of a single value that is known.
    pub fn value(self, raw: &str) -> String {
        let told = if self.feet {
            to_feet(raw)
        } else {
            to_metres(raw)
        };
        self.date(&told)
    }

    /// Running text with its heat, ways and weights as they read them. Where
    /// these are somebody else's words, their own figure stays behind it.
    pub fn text(self, raw: &str, quoted: bool) -> String {
        static BOTH: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(-?\d{1,3} ?° ?[CF]) ?(?:/ ?|\()(-?\d{1,3} ?° ?[CF])\)?")
                .expect("a pattern")
        });
        static HEAT: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(?:(-?\b\d{1,3})(?: ?°(?: ?[CF])?)?( ?[–-] ?| (?:to|and|bis|do|a|à) ))?(-?\b\d{1,3}) ?(?:° ?|degrees )(C|F|Celsius|Fahrenheit)\b")
                .expect("a pattern")
        });
        static REST: LazyLock<Regex> = LazyLock::new(|| {
            let units = "feet|ft|miles|mi|mph|lbs|lb|ounces|oz|km/h|km|kg";
            Regex::new(&format!(r"\b({DIGITS}) ?({units})\b")).expect("a pattern")
        });
        let theirs = if self.fahrenheit { 'F' } else { 'C' };
        // A page that has both already says it.
        let raw = replaced(raw, &BOTH, |c| {
            let own = [&c[1], &c[2]].into_iter().find(|one| one.ends_with(theirs));
            own.unwrap_or(&c[0]).to_owned()
        });
        let kept = |told: String, was: &str| match quoted {
            true => format!("{told} ({was})"),
            false => told,
        };
        let told_ = replaced(&raw, &HEAT, |c| {
            if c[4].starts_with(theirs) {
                return c[0].to_owned();
            }
            let degrees = |raw: &str| {
                let value = self.degrees(raw.parse().unwrap_or_default(), !self.fahrenheit);
                // An oven is set by fives.
                match value.abs() > 110 {
                    true => (value + 2).div_euclid(5) * 5,
                    false => value,
                }
            };
            let last = format!("{} °{theirs}", degrees(&c[3]));
            let all = match (c.get(1), c.get(2)) {
                (Some(first), Some(to)) => {
                    format!("{}{}{last}", degrees(first.as_str()), to.as_str())
                }
                _ => last,
            };
            kept(all, &c[0])
        });
        replaced(&told_, &REST, |c| {
            if unsure(&c[1], &c[2]) {
                return c[0].to_owned();
            }
            let value = number(&c[1]);
            let (value, unit) = match (&c[2], self.feet, self.miles) {
                ("feet" | "ft", false, _) => (value * FOOT, "m"),
                ("miles" | "mi", _, false) => (value * MILE, "km"),
                ("mph", _, false) => (value * MILE, "km/h"),
                ("lbs" | "lb", false, _) => (value * POUND, "kg"),
                ("ounces" | "oz", false, _) => (value * POUND * 1000. / 16., "g"),
                ("km", _, true) => (value / MILE, "miles"),
                ("km/h", _, true) => (value / MILE, "mph"),
                ("kg", true, _) => (value / POUND, "lb"),
                _ => return c[0].to_owned(),
            };
            let value = match value < 10. {
                true => (value * 10.).round() / 10.,
                false => value.round(),
            };
            kept(format!("{} {unit}", told(value)), &c[0])
        })
    }

    /// "Jul 13, 2010" is "13 Jul 2010".
    pub fn date(self, raw: &str) -> String {
        const MONTH: &str = r"(Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec|January|February|March|April|June|July|August|September|October|November|December)";
        static FIRST: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(&format!(r"\b{MONTH} (\d{{1,2}}), (\d{{4}})\b")).expect("a pattern")
        });
        static SECOND: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(&format!(r"\b(\d{{1,2}}) {MONTH} (\d{{4}})\b")).expect("a pattern")
        });
        static SHORT: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(&format!(r"^{MONTH} (\d{{1,2}})$")).expect("a pattern"));
        let told = if self.month_first {
            SECOND.replace_all(raw, "$2 $1, $3")
        } else if SHORT.is_match(raw) {
            SHORT.replace(raw, "$2 $1")
        } else {
            FIRST.replace_all(raw, "$2 $1 $3")
        };
        told.into_owned()
    }
}

const FOOT: f64 = 0.3048;
const MILE: f64 = 1.609_344;
const POUND: f64 = 0.453_592_37;

/// The hour and minute of "6:00 AM", "6 PM" or "18:00".
pub(crate) fn read_clock(clock: &str) -> Option<(u8, u8)> {
    let clock = clock.trim().to_uppercase();
    let half = ["AM", "PM"].iter().find(|half| clock.ends_with(**half));
    let time = half.map_or(&*clock, |half| clock.trim_end_matches(half));
    let time = time.trim_end_matches([' ', '\u{a0}', '\u{202f}']);
    let (hour, minute) = time.split_once(':').unwrap_or((time, "0"));
    let (hour, minute): (u8, u8) = (hour.parse().ok()?, minute.parse().ok()?);
    let hour = match half {
        Some(_) if !(1..=12).contains(&hour) => return None,
        Some(&"PM") => hour % 12 + 12,
        Some(_) => hour % 12,
        None => hour,
    };
    (hour < 24 && minute < 60).then_some((hour, minute))
}

/// "12.500 km" are more than twelve thousand where a German page says it, and
/// twelve and a half in an English one. Only English pages count miles.
fn unsure(raw: &str, unit: &str) -> bool {
    let split = raw.split_once('.');
    matches!(unit, "km" | "kg" | "km/h" | "m" | "km²" | "m²" | "ha")
        && split.is_some_and(|(head, tail)| head != "0" && !head.contains(',') && tail.len() == 3)
}

/// A number as an English page writes it, or with a comma for its part.
fn number(raw: &str) -> f64 {
    let thousands = |raw: &str| {
        let mut groups = raw.split([',', '\u{202f}', '\u{a0}']).skip(1).peekable();
        groups.peek().is_some() && groups.all(|g| g.len() == 3)
    };
    let raw = match raw.contains('.') || thousands(raw) {
        true => raw.replace([',', '\u{202f}', '\u{a0}'], ""),
        false => raw.replace(',', "."),
    };
    raw.parse().unwrap_or_default()
}

/// With as many places as say something, and its thousands apart.
fn told(value: f64) -> String {
    let places = match value.abs() {
        v if v < 10. => 2,
        v if v < 100. => 1,
        _ => 0,
    };
    let shown = format!("{value:.places$}");
    let shown = match shown.contains('.') {
        true => shown.trim_end_matches('0').trim_end_matches('.'),
        false => &shown,
    };
    let (whole, part) = shown.split_once('.').unwrap_or((shown, ""));
    let mut out = String::new();
    for (i, digit) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    if !part.is_empty() {
        out.push('.');
        out.push_str(part);
    }
    out
}

const DIGITS: &str = r"\d{1,3}(?:[,\x{202f}\x{a0}]\d{3})+(?:\.\d+)?|\d+(?:[.,]\d+)?";

fn replaced(raw: &str, pattern: &Regex, with: impl Fn(&Captures) -> String) -> String {
    match pattern.replace_all(raw, with) {
        Cow::Borrowed(_) => raw.to_owned(),
        Cow::Owned(told) => told,
    }
}

fn to_metres(raw: &str) -> String {
    static TALL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"\b(\d)(?:′|'| ?ft) ?(\d{1,2})(?:″|"|''| ?in\b)"#).expect("a pattern")
    });
    static ONE: LazyLock<Regex> = LazyLock::new(|| {
        let units = "′|ft²|sq ft|ft|feet|foot|mi²|sq mi|mi|miles|mile|lbs|lb|pounds|acres";
        Regex::new(&format!(r"\b({DIGITS})\s?({units})(\W|$)")).expect("a pattern")
    });
    let told_ = replaced(raw, &TALL, |c| {
        let inches = number(&c[1]) * 12. + number(&c[2]);
        format!("{:.2} m", inches * FOOT / 12.)
    });
    replaced(&told_, &ONE, |c| {
        let value = number(&c[1]);
        let (value, unit) = match &c[2] {
            "′" | "ft" | "feet" | "foot" => (value * FOOT, "m"),
            "ft²" | "sq ft" => (value * FOOT * FOOT, "m²"),
            "mi²" | "sq mi" => (value * MILE * MILE, "km²"),
            "mi" | "mile" | "miles" => (value * MILE, "km"),
            "acres" => (value * 0.404_686, "ha"),
            _ => (value * POUND, "kg"),
        };
        format!("{} {unit}{}", told(value), &c[3])
    })
}

fn to_feet(raw: &str) -> String {
    static ONE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(
            r"\b({DIGITS})(?:\s?(m²|km²|km|kg|ha)|\s(m))(\W|$)"
        ))
        .expect("a pattern")
    });
    replaced(raw, &ONE, |c| {
        let value = number(&c[1]);
        let unit = c
            .get(2)
            .or_else(|| c.get(3))
            .map_or("", |unit| unit.as_str());
        if unsure(&c[1], unit) {
            return c[0].to_owned();
        }
        let told = match unit {
            // As tall as somebody is.
            "m" if (0.5..2.6).contains(&value) => {
                let inches = (value / FOOT * 12.).round() as i64;
                format!("{} ft {} in", inches / 12, inches % 12)
            }
            "m" => format!("{} ft", told(value / FOOT)),
            "m²" => format!("{} sq ft", told(value / FOOT / FOOT)),
            "km²" => format!("{} sq mi", told(value / MILE / MILE)),
            "km" => format!("{} mi", told(value / MILE)),
            "ha" => format!("{} acres", told(value / 0.404_686)),
            _ => format!("{} lb", told(value / POUND)),
        };
        format!("{told}{}", &c[4])
    })
}

#[test]
fn everyone_reads_their_own_measures() {
    let (us, gb, de) = (
        Person::of("en-US"),
        Person::of("en_GB"),
        Person::of("de-DE"),
    );
    for (raw, want) in [
        ("984′, 1,083′ to tip", "300 m, 330 m to tip"),
        ("29,032′", "8,849 m"),
        ("5′ 9″", "1.75 m"),
        ("0.62 mi²", "1.61 km²"),
        ("3,430 mi", "5,520 km"),
        ("330 m", "330 m"),
        ("July 13, 2010 (USA)", "13 July 2010 (USA)"),
        ("Nov 7, 1867, Warsaw, Poland", "7 Nov 1867, Warsaw, Poland"),
        ("21 juillet 2010 (France)", "21 juillet 2010 (France)"),
        ("2008 · Drama · 5 seasons", "2008 · Drama · 5 seasons"),
        ("160 million USD", "160 million USD"),
    ] {
        assert_eq!(de.value(raw), want);
    }
    for (raw, want) in [
        ("300 m", "984 ft"),
        ("8\u{202f}849 m", "29,032 ft"),
        ("1,75 m", "5 ft 9 in"),
        ("984′, 1,083′ to tip", "984′, 1,083′ to tip"),
        ("13 July 2010", "July 13, 2010"),
        ("2h 28m", "2h 28m"),
        ("Pierre Curie (m. 1895–1906)", "Pierre Curie (m. 1895–1906)"),
    ] {
        assert_eq!(us.value(raw), want);
    }
    assert_eq!(gb.value("5′ 9″"), "1.75 m");
}

#[test]
fn running_text_has_their_measures() {
    let (us, gb, de) = (
        Person::of("en-US"),
        Person::of("en-GB"),
        Person::of("de-DE"),
    );
    for (raw, want) in [
        (
            "keep the dough around 75–80°F and wait",
            "keep the dough around 24–27 °C and wait",
        ),
        ("At 75°F or above", "At 24 °C or above"),
        ("Bake at 450 °F to 475 °F", "Bake at 230 to 245 °C"),
        (
            "Bake at 230°C (450°F) for 20 minutes",
            "Bake at 230°C for 20 minutes",
        ),
        ("70 degrees Fahrenheit", "21 °C"),
        ("a walk of 5 miles, 300 feet up", "a walk of 8 km, 91 m up"),
        (
            "8 oz of flour, 2 lb of meat",
            "227 g of flour, 0.9 kg of meat",
        ),
        ("It costs 250 pounds", "It costs 250 pounds"),
        ("6.7 inches, 24°C", "6.7 inches, 24°C"),
        (
            "Vitamin C, 3 Feet Under, page 40 F",
            "Vitamin C, 3 Feet Under, page 40 F",
        ),
    ] {
        assert_eq!(de.text(raw, false), want);
    }
    assert_eq!(
        de.text("At 75°F or above", true),
        "At 24 °C (75°F) or above"
    );
    assert_eq!(
        us.text("10–15 °C, 20 km away", false),
        "50–59 °F, 12 miles away"
    );
    assert_eq!(
        gb.text("10 °C, 5 miles, 20 km/h", false),
        "10 °C, 5 miles, 12 mph"
    );
}

#[test]
fn the_weather_is_told_in_their_units() {
    let (us, gb, de) = (
        Person::of("en-US"),
        Person::of("en-GB"),
        Person::of("de-DE"),
    );
    assert_eq!(de.degrees(40, true), 4);
    assert_eq!(de.degrees(-4, false), -4);
    assert_eq!(us.degrees(-4, false), 25);
    let speeds = |one: Person| [one.speed("10 mph"), one.speed("14 km/h"), one.speed("calm")];
    assert_eq!(speeds(de), ["16 km/h", "14 km/h", "calm"]);
    assert_eq!(speeds(gb), ["10 mph", "9 mph", "calm"]);
    let clocks =
        |one: Person| ["6:00 AM", "12:00 AM", "12:30 PM", "18:00", "noon"].map(|c| one.clock(c));
    assert_eq!(clocks(de), ["06:00", "00:00", "12:30", "18:00", "noon"]);
    assert_eq!(clocks(us), ["6 AM", "12 AM", "12:30 PM", "6 PM", "noon"]);
    // A country without a language, and nothing at all.
    assert!(!Person::of("pl").feet && Person::of("en").feet);
    assert!(Person::of("").month_first);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn where_they_live_is_not_told_to_a_search() {
        let home = Home {
            country: "PL".into(),
            currency: "PLN".into(),
            name: "Poland".into(),
            there: vec!["Poland".into(), "Polska".into()],
            signs: vec!["zł".into()],
        };
        for (asked, told) in [
            ("WH-1000XM6 price in Poland PLN", "WH-1000XM6 price"),
            ("figma pro cena w Polsce", "figma pro cena"),
            ("polskie sklepy słuchawki", "sklepy słuchawki"),
            ("Polar H10 pulse", "Polar H10 pulse"),
            ("Polan street", "Polan street"),
            ("słuchawki do 1200 zł", "słuchawki do 1200"),
            ("Poland", ""),
        ] {
            assert_eq!(home.leave_out(asked, "which one is better"), told);
        }
        let asked = "clock change Poland 2027";
        assert_eq!(
            home.leave_out(asked, "when do clocks change in Poland?"),
            asked
        );
        let away = Home {
            name: "United Kingdom".into(),
            ..home
        };
        assert_eq!(
            away.leave_out("United fans in the United Kingdom", ""),
            "United fans in"
        );
    }
}
