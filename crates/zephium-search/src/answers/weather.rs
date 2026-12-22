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

pub(super) fn read(row: &Value) -> Option<Weather> {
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
    // Some layouts head the box with its own name and say the place elsewhere.
    let place = text(row, "place", 160)?;
    if ["weather", "météo"].contains(&place.to_lowercase().as_str()) {
        return None;
    }
    Some(Weather {
        place,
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
