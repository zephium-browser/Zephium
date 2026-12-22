use super::{items, text, Value};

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
    pub days: Vec<Day>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hour {
    pub at: String,
    pub temperature: i16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Day {
    pub name: String,
    pub condition: Option<String>,
    pub low: i16,
    pub high: i16,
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
    if super::time::clock_suffix(&at).is_some_and(|clock| !super::time::valid_clock(clock)) {
        return None;
    }
    let percent = |key| {
        let said = text(row, key, 8)?;
        let said = said.trim_end_matches(['%', ' ', '\u{a0}', '\u{202f}']);
        said.parse::<u8>().ok().filter(|n| *n <= 100)
    };
    Some(Weather {
        place: text(row, "place", 160)
            .filter(|place| !is_title(place))
            .unwrap_or_else(|| asked(query)),
        rain: percent("rain"),
        humidity: percent("humidity"),
        wind: text(row, "wind", 32),
        at,
        condition: text(row, "condition", 128)?,
        temperature: temperature(row, "temperature")?,
        unit,
        hourly: items(row, "hourly", 24, |item| {
            let at = text(item, "at", 32)?;
            super::time::valid_clock(&at).then_some(Hour {
                at,
                temperature: temperature(item, "temperature")?,
            })
        }),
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
