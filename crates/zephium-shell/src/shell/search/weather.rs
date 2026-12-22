//! The weather of a search, put into the parts for hours and for days.

use super::*;
use zephium_search::answers::{Hour, Sky, TemperatureUnit, Weather};
use zephium_ui::parts::found::{Course, Moment, Scale, Shelf, Span};
use zephium_ui::sign::Sign;

/// Less than this is not worth a word beside a day.
const TOLD: u8 = 20;

fn sign(sky: Sky, night: bool) -> Sign {
    match (sky, night) {
        (Sky::Clear, false) => Sign::Today,
        (Sky::Clear, true) => Sign::Moon,
        (Sky::Partly, false) => Sign::CloudSun,
        (Sky::Partly, true) => Sign::CloudMoon,
        (Sky::Cloudy, _) => Sign::Cloud,
        (Sky::Fog, _) => Sign::Fog,
        (Sky::Rain, _) => Sign::Rain,
        (Sky::Snow, _) => Sign::Snow,
        (Sky::Storm, _) => Sign::Storm,
        (Sky::Wind, _) => Sign::Wind,
    }
}

/// The first of the days is today, whatever its name.
fn day_name(weather: &Weather, day: usize) -> Option<String> {
    let name = &weather.days.get(day)?.name;
    let mut letters = name.chars();
    let first = letters.next()?.to_uppercase();
    Some(match day {
        0 => "Today".into(),
        _ => first.collect::<String>() + letters.as_str(),
    })
}

impl SearchLayer {
    fn weather(&self) -> Option<&Weather> {
        self.sheet()?.weather.as_ref()
    }

    /// How the sky looks where the weather was asked for.
    pub(super) fn sky(&self) -> Option<Sign> {
        let weather = self.weather()?;
        Some(sign(Sky::read(&weather.condition)?, weather.at_night()))
    }

    pub(super) fn has_course(&self, day: usize) -> bool {
        self.weather().is_some_and(|w| !w.course(day).is_empty())
    }

    /// The hours of the day that is looked at.
    pub(super) fn course(&self, scale: Scale) -> Option<Course> {
        let weather = self.weather()?;
        let day = self.now.as_ref()?.day;
        let hours = weather.course(day);
        if hours.is_empty() {
            return None;
        }
        let name = match day {
            0 => format!("Next {} hours", hours.len()),
            _ => day_name(weather, day)?,
        };
        let moment = |(i, hour): (usize, &Hour)| {
            let shown = format!("{}°", hour.temperature);
            let wind = hour.wind.as_ref();
            let rain = hour.rain.map(|rain| format!("Rain {rain}%"));
            let blows = wind.map(|wind| format!("Wind {}", wind.speed));
            let told = [Some(hour.at.clone()), Some(shown.clone()), rain, blows];
            let told: Vec<String> = told.into_iter().flatten().collect();
            Moment {
                at: match (day, i) {
                    (0, 0) => "Now".into(),
                    _ => hour.at.clone().into(),
                },
                value: hour.temperature.into(),
                shown: shown.into(),
                falls: hour.rain.map(|rain| f32::from(rain) / 100.),
                blows: wind.map(|wind| {
                    let number = wind.speed.split_whitespace().next();
                    let turned = f32::from(wind.turned.unwrap_or_default());
                    (
                        number.unwrap_or_default().to_owned().into(),
                        turned.to_radians(),
                    )
                }),
                told: told.join("   ").into(),
                begins: i > 0 && hours[i - 1].day != hour.day,
            }
        };
        Some(Course {
            name: name.into(),
            moments: hours.iter().enumerate().map(moment).collect(),
            least: match weather.unit {
                TemperatureUnit::Celsius => 6.,
                TemperatureUnit::Fahrenheit => 11.,
            },
            rounded: 0.5,
            wide: self.breadth.list,
            scale,
        })
    }

    /// One of the days, from its coldest to its warmest hour.
    pub(super) fn span(&self, day: usize, shelf: Shelf, scale: Scale) -> Option<Span> {
        let weather = self.weather()?;
        let here = weather.days.get(day)?;
        let all = weather.days.iter();
        let low = all.clone().map(|d| d.low).min()?;
        let high = all.map(|d| d.high).max()?;
        let end = |value: i16| (f32::from(value), SharedString::from(format!("{value}°")));
        let rain = weather.rain_on(day).filter(|rain| *rain >= TOLD);
        let sky = here.condition.as_deref().and_then(Sky::read);
        Some(Span {
            name: day_name(weather, day)?.into(),
            sign: sky.map(|sky| sign(sky, false)),
            falls: rain
                .map_or_else(String::new, |rain| format!("{rain}%"))
                .into(),
            from: end(here.low),
            to: end(here.high),
            all: (low.into(), high.into()),
            shelf,
            scale,
        })
    }

    /// The same for who does not see it.
    pub(super) fn span_name(&self, day: usize) -> Option<SharedString> {
        let weather = self.weather()?;
        let here = weather.days.get(day)?;
        let mut said = vec![day_name(weather, day)?];
        said.extend(here.condition.clone());
        said.push(format!("{}° to {}°", here.low, here.high));
        said.extend(weather.rain_on(day).map(|rain| format!("rain {rain}%")));
        Some(said.join(", ").into())
    }
}
