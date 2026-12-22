//! The weather somewhere: now, over the next days and for each hour of them.

use super::{items, text, Value};
use crate::person::read_clock;
use crate::Person;

mod days;
mod sky;
pub use sky::Sky;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TemperatureUnit {
    Celsius,
    Fahrenheit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Weather {
    pub place: String,
    pub at: String,
    pub condition: String,
    pub temperature: i16,
    pub unit: TemperatureUnit,
    /// How likely rain is, and how damp it is, in percent.
    pub rain: Option<u8>,
    pub humidity: Option<u8>,
    pub wind: Option<String>,
    pub hourly: Vec<Hour>,
    /// Today is the first of them.
    pub days: Vec<Day>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hour {
    pub at: String,
    /// Which of the days it belongs to.
    pub day: usize,
    pub temperature: i16,
    pub rain: Option<u8>,
    pub wind: Option<Blow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Blow {
    pub speed: String,
    /// Which way it goes, turned from the east in degrees.
    pub turned: Option<i16>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Day {
    pub name: String,
    pub condition: Option<String>,
    pub low: i16,
    pub high: i16,
}

/// From here on people take an umbrella, or at least think of it. Below the
/// last it does not rain.
const LIKELY: u8 = 50;
const MAYBE: u8 = 30;
const DRY: u8 = 20;
/// What is said of today holds for this long.
const AHEAD: usize = 24;
/// Fewer hours than these are no course of anything.
const COURSE: usize = 6;

impl Weather {
    /// The hours of one of the days, from now on for today. None where too
    /// few of them are known.
    pub fn course(&self, day: usize) -> &[Hour] {
        let from = match day {
            0 => 0,
            _ => self.hourly.partition_point(|hour| hour.day < day),
        };
        let rest = &self.hourly[from..];
        let most = match day {
            0 => AHEAD,
            _ => rest.partition_point(|hour| hour.day == day),
        };
        let hours = &rest[..most.min(rest.len())];
        if hours.len() < COURSE {
            &[]
        } else {
            hours
        }
    }

    /// How likely rain is on one of the days at most.
    pub fn rain_on(&self, day: usize) -> Option<u8> {
        let hours = self.hourly.iter().filter(|hour| hour.day == day);
        hours.filter_map(|hour| hour.rain).max()
    }

    /// Whether it falls as snow when it is this cold.
    fn may_snow(&self, temperature: i16) -> bool {
        temperature
            <= match self.unit {
                TemperatureUnit::Celsius => 1,
                TemperatureUnit::Fahrenheit => 34,
            }
    }

    /// Whether it is dark there, about.
    pub fn at_night(&self) -> bool {
        let clock = super::time::clock_suffix(&self.at).and_then(read_clock);
        clock.is_some_and(|(hour, _)| !(7..19).contains(&hour))
    }

    /// What is worth knowing before going out, in one sentence.
    pub fn outlook(&self) -> Option<String> {
        let hours = self.course(0);
        let rain = |hour: &Hour| hour.rain.unwrap_or_default();
        if hours.iter().filter(|hour| hour.rain.is_some()).count() < COURSE {
            return None;
        }
        let when = |hour: &Hour| match hour.day {
            0 => hour.at.clone(),
            _ => format!("{} tomorrow", hour.at),
        };
        if rain(&hours[0]) >= LIKELY {
            let end = hours.iter().find(|hour| rain(hour) < LIKELY);
            return Some(end.map_or_else(
                || "It goes on for the next 24 hours.".into(),
                |hour| format!("It should end around {}.", when(hour)),
            ));
        }
        let what = |hour: &Hour| match self.may_snow(hour.temperature) {
            true => "rain or snow",
            false => "rain",
        };
        let from = |least: u8| hours.iter().find(|hour| rain(hour) >= least);
        Some(if let Some(hour) = from(LIKELY) {
            let what = what(hour);
            let what = format!("{}{}", what[..1].to_uppercase(), &what[1..]);
            format!("{what} is likely from {}.", when(hour))
        } else if let Some(hour) = from(MAYBE) {
            format!("A chance of {} from {}.", what(hour), when(hour))
        } else if from(DRY).is_some() {
            "Little chance of rain in the next 24 hours.".into()
        } else {
            "No rain expected in the next 24 hours.".into()
        })
    }

    /// In the words the app has for the sky and the days where the page is in
    /// another language than the app.
    fn in_words(&mut self) {
        let own = |name: &str| days::called(name).filter(|own| *own != name);
        if !self.days.iter().any(|day| own(&day.name).is_some()) {
            return;
        }
        let plain = |words: &mut String| {
            if let Some(sky) = Sky::read(words) {
                *words = sky.name().to_owned();
            }
        };
        plain(&mut self.condition);
        for day in &mut self.days {
            day.condition.iter_mut().for_each(plain);
            if let Some(own) = own(&day.name) {
                day.name = own.to_owned();
            }
        }
    }

    /// The same in the measures of who asked.
    pub fn told_to(&self, person: Person) -> Self {
        let mut told = self.clone();
        told.in_words();
        let hot = self.unit == TemperatureUnit::Fahrenheit;
        let degrees = |value: i16| person.degrees(value, hot);
        told.unit = match person.fahrenheit {
            true => TemperatureUnit::Fahrenheit,
            false => TemperatureUnit::Celsius,
        };
        told.temperature = degrees(self.temperature);
        told.wind = self.wind.as_deref().map(|wind| person.speed(wind));
        for hour in &mut told.hourly {
            hour.at = person.clock(&hour.at);
            hour.temperature = degrees(hour.temperature);
            if let Some(wind) = &mut hour.wind {
                wind.speed = person.speed(&wind.speed);
            }
        }
        for day in &mut told.days {
            (day.low, day.high) = (degrees(day.low), degrees(day.high));
        }
        told
    }
}

/// Counts the days on from `now` as the hours pass midnight, where the first
/// may be the hour that has begun, and gives each
/// hour the wind of the one next to it that has some.
fn in_order(hours: &mut [Hour], now: Option<&str>) {
    let minutes = |clock: &str| read_clock(clock).map(|(h, m)| i32::from(h) * 60 + i32::from(m));
    let mut before = now.and_then(minutes);
    let mut day = 0;
    for hour in hours.iter_mut() {
        let at = minutes(&hour.at);
        if let (Some(before), Some(at)) = (before, at)
            && at + 60 < before
        {
            day += 1;
        }
        hour.day = day;
        before = at.or(before);
    }
    let told: Vec<_> = hours.iter().map(|hour| hour.wind.clone()).collect();
    let near = |i: usize| {
        let around = [i.checked_sub(1), Some(i + 1), i.checked_sub(2), Some(i + 2)];
        around
            .into_iter()
            .flatten()
            .find_map(|i| told.get(i)?.clone())
    };
    for (i, hour) in hours.iter_mut().enumerate() {
        hour.wind = hour.wind.take().or_else(|| near(i));
    }
}

/// Some pages head the box with its own name, not with the place.
fn is_title(place: &str) -> bool {
    matches!(
        place.to_lowercase().as_str(),
        "weather" | "météo" | "wetter" | "pogoda" | "tiempo"
    )
}

/// The place that was asked about, as it was written. Nothing is left of
/// "weather tomorrow", and then the box is about here.
fn asked(query: &str) -> String {
    const OTHERS: [&str; 34] = [
        "weather",
        "forecast",
        "météo",
        "meteo",
        "wetter",
        "pogoda",
        "tiempo",
        "temperature",
        "température",
        "in",
        "at",
        "for",
        "the",
        "à",
        "a",
        "au",
        "en",
        "de",
        "w",
        "we",
        "today",
        "tomorrow",
        "tonight",
        "now",
        "week",
        "weekend",
        "this",
        "next",
        "demain",
        "aujourd'hui",
        "semaine",
        "heute",
        "morgen",
        "jutro",
    ];
    let left = query.split([' ', ',', '?']).filter(|word| {
        !word.is_empty()
            && !OTHERS.contains(&word.to_lowercase().as_str())
            && !word.chars().any(|c| c.is_ascii_digit())
    });
    let mut out = String::new();
    for word in left {
        if !out.is_empty() {
            out.push(' ');
        }
        let mut letters = word.chars();
        out.extend(letters.next().into_iter().flat_map(char::to_uppercase));
        out.push_str(letters.as_str());
    }
    out
}

pub(super) fn read(row: &Value, query: &str) -> Option<Weather> {
    let unit = match text(row, "unit", 8)?.as_str() {
        "°C" => TemperatureUnit::Celsius,
        "°F" => TemperatureUnit::Fahrenheit,
        _ => return None,
    };
    let temperature = |value: &Value, key| {
        let value = text(value, key, 12)?;
        let t = value
            .strip_suffix('°')
            .unwrap_or(&value)
            .replace('−', "-")
            .parse::<i16>()
            .ok()?;
        let range = match unit {
            TemperatureUnit::Celsius => -100..=70,
            TemperatureUnit::Fahrenheit => -148..=158,
        };
        range.contains(&t).then_some(t)
    };
    let at = text(row, "at", 128)?;
    let now = super::time::clock_suffix(&at);
    if now.is_some_and(|clock| !super::time::valid_clock(clock)) {
        return None;
    }
    let percent = |value: &Value, key| {
        let said = text(value, key, 8)?;
        let said = said.trim_end_matches(['%', ' ', '\u{a0}', '\u{202f}']);
        said.parse::<u8>().ok().filter(|n| *n <= 100)
    };
    let mut hourly = items(row, "hourly", 192, |item| {
        let at = text(item, "at", 32)?;
        super::time::valid_clock(&at).then_some(Hour {
            at,
            day: 0,
            temperature: temperature(item, "temperature")?,
            rain: percent(item, "rain"),
            wind: text(item, "wind", 32).map(|speed| Blow {
                speed,
                turned: text(item, "turned", 8)
                    .and_then(|turned| turned.parse::<i16>().ok())
                    .map(|turned| turned.rem_euclid(360)),
            }),
        })
    });
    in_order(&mut hourly, now);
    Some(Weather {
        place: text(row, "place", 160)
            .filter(|place| !is_title(place))
            .unwrap_or_else(|| asked(query)),
        rain: percent(row, "rain"),
        humidity: percent(row, "humidity"),
        wind: text(row, "wind", 32),
        at,
        condition: text(row, "condition", 128)?,
        temperature: temperature(row, "temperature")?,
        unit,
        hourly,
        days: items(row, "days", 10, |item| {
            let low = temperature(item, "low")?;
            let high = temperature(item, "high")?;
            (low <= high).then_some(Day {
                name: text(item, "name", 64)?,
                condition: text(item, "condition", 128),
                low,
                high,
            })
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// From `now` on, with the rain of each hour.
    fn weather(now: u8, rain: &[u8]) -> Weather {
        let mut hourly: Vec<Hour> = rain
            .iter()
            .enumerate()
            .map(|(i, rain)| Hour {
                at: format!("{:02}:00", (usize::from(now) + i) % 24),
                day: 0,
                temperature: 9,
                rain: Some(*rain),
                wind: i.is_multiple_of(3).then(|| Blow {
                    speed: format!("{i} km/h"),
                    turned: None,
                }),
            })
            .collect();
        in_order(&mut hourly, Some(&format!("{now:02}:00")));
        Weather {
            place: String::new(),
            at: String::new(),
            condition: "Cloudy".into(),
            temperature: 9,
            unit: TemperatureUnit::Celsius,
            rain: None,
            humidity: None,
            wind: None,
            hourly,
            days: Vec::new(),
        }
    }

    #[test]
    fn it_says_when_to_take_an_umbrella() {
        let hours = |from: usize, much: u8| {
            let mut all = [0; 40];
            all[from..].fill(much);
            all
        };
        for (rain, want) in [
            (hours(39, 90), "No rain expected in the next 24 hours."),
            (hours(3, 20), "Little chance of rain in the next 24 hours."),
            (hours(2, 35), "A chance of rain from 20:00."),
            (hours(4, 80), "Rain is likely from 22:00."),
            (hours(9, 80), "Rain is likely from 03:00 tomorrow."),
            (hours(0, 80), "It goes on for the next 24 hours."),
        ] {
            assert_eq!(weather(18, &rain).outlook().as_deref(), Some(want));
        }
        let mut ends = [0; 24];
        ends[..5].fill(90);
        let ends = weather(18, &ends);
        assert_eq!(
            ends.outlook().as_deref(),
            Some("It should end around 23:00.")
        );
        let mut cold = weather(18, &hours(4, 80));
        cold.hourly[4].temperature = 0;
        let said = cold.outlook();
        assert_eq!(said.as_deref(), Some("Rain or snow is likely from 22:00."));
        // Without the hours nothing is promised.
        assert_eq!(weather(18, &[0; 4]).outlook(), None);
    }

    #[test]
    fn each_day_has_its_own_hours() {
        let w = weather(18, &(0..60).collect::<Vec<u8>>());
        assert_eq!(w.course(0).len(), 24);
        assert_eq!(w.course(0)[0].at, "18:00");
        let next = w.course(1);
        assert_eq!((next.len(), &*next[0].at), (24, "00:00"));
        assert_eq!(w.course(2).len(), 24);
        assert!(w.course(3).len() == 6 && w.course(4).is_empty());
        assert_eq!(w.rain_on(0), Some(5));
        assert_eq!(w.rain_on(1), Some(29));
        assert_eq!(w.rain_on(9), None);
        // Every hour has the wind of the nearest that is told.
        let winds = w.hourly.iter().filter_map(|h| h.wind.as_ref());
        let winds: Vec<_> = winds.take(5).map(|w| &*w.speed).collect();
        assert_eq!(winds, ["0 km/h", "0 km/h", "3 km/h", "3 km/h", "3 km/h"]);
        // The first hour that is told may be tomorrow's.
        let mut late = weather(0, &[0; 8]).hourly;
        in_order(&mut late, Some("11:20 PM"));
        assert!(late.iter().all(|hour| hour.day == 1));
    }

    #[test]
    fn it_is_told_in_the_measures_of_who_asks() {
        let w = weather(18, &[0; 24]);
        let us = w.told_to(Person::of("en-US"));
        assert_eq!((us.temperature, us.unit), (48, TemperatureUnit::Fahrenheit));
        assert_eq!(us.hourly[0].at, "6 PM");
        assert_eq!(us.hourly[3].wind.as_ref().unwrap().speed, "2 mph");
        let again = us.told_to(Person::of("de-DE"));
        assert_eq!((again.temperature, &*again.hourly[0].at), (9, "18:00"));
        assert_eq!(w.told_to(Person::of("de-DE")), w);
        // A page in another language is told in the words of the app.
        let mut w = w;
        w.condition = "Forte pluie".into();
        w.days = ["mardi", "mercredi"]
            .map(|name| Day {
                name: name.into(),
                condition: Some("Éclaircies".into()),
                low: 1,
                high: 2,
            })
            .into();
        let told = w.told_to(Person::of("fr-FR"));
        assert_eq!(
            (&*told.condition, &*told.days[1].name),
            ("Rain", "Wednesday")
        );
        assert_eq!(told.days[0].condition.as_deref(), Some("Partly cloudy"));
    }
}
