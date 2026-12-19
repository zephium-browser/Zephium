//! Local calculations and observations tied to the page that supplied them.
use super::*;
use jiff::{
    civil::{Date, DateTime, Time},
    tz::TimeZone,
};

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Appointment {
    pub start: String,
    pub end: String,
    pub title: String,
    pub source: Citation,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Clock {
    pub local: String,
    pub offset: String,
}

fn time(at: &str, from: &str, to: &str) -> Result<Output> {
    require(safe(at, 32) && safe(from, 80) && safe(to, 80))?;
    let zone = |s: &str| TimeZone::get(s).map_err(|_| why("Use IANA zone names".into()));
    let local = at
        .parse::<DateTime>()
        .map_err(|_| why("Use local YYYY-MM-DDTHH:MM".into()))?;
    let origin = zone(from)?
        .to_ambiguous_zoned(local)
        .unambiguous()
        .map_err(|_| {
            why("That wall time is skipped or occurs twice. Ask which instant was intended.".into())
        })?;
    let destination = origin.with_time_zone(zone(to)?);
    let clock = |z: &jiff::Zoned| Clock {
        local: z.strftime("%Y-%m-%d %H:%M").to_string(),
        offset: z.offset().to_string(),
    };
    let days = origin
        .date()
        .until((jiff::Unit::Day, destination.date()))
        .map_err(|_| Error::Invalid)?
        .get_days();
    Ok(Output::Time {
        origin: clock(&origin),
        destination: clock(&destination),
        day_change: days,
    })
}

// Ratios to metres, grams, litres and kelvin. The gallon is US liquid.
fn convert(value: &str, from: &str, to: &str) -> Result<Output> {
    let unit = |name: &str| {
        Some(match name.trim_start_matches('°') {
            "mi" => (0, 1609.344, 0.),
            "km" => (0, 1000., 0.),
            "m" => (0, 1., 0.),
            "cm" => (0, 0.01, 0.),
            "ft" => (0, 0.3048, 0.),
            "in" => (0, 0.0254, 0.),
            "kg" => (1, 1000., 0.),
            "lb" => (1, 453.59237, 0.),
            "g" => (1, 1., 0.),
            "oz" => (1, 28.349523125, 0.),
            "C" => (2, 1., 273.15),
            "F" => (2, 5. / 9., 459.67),
            "K" => (2, 1., 0.),
            "L" => (3, 1., 0.),
            "gal" => (3, 3.785411784, 0.),
            _ => return None,
        })
    };
    let (a, scale, bias) = unit(from).ok_or(Error::Invalid)?;
    let (b, divisor, shift) = unit(to).ok_or(Error::Invalid)?;
    let n = value.parse::<f64>().map_err(|_| Error::Invalid)?;
    let base = (n + bias) * scale;
    require(a == b && n.abs() <= 1e12 && (a != 2 || base >= 0.))?;
    let result = base / divisor - shift;
    let shown = if result.abs() < 1e-10 {
        "0".into()
    } else if result.abs() < 0.0001 {
        format!("{result:.6e}")
    } else {
        format!("{result:.8}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned()
    };
    Ok(Output::Conversion(shown))
}

pub(super) fn numeric<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<String, D::Error> {
    match serde_json::Value::deserialize(d)? {
        serde_json::Value::Number(n) => Ok(n.to_string()),
        serde_json::Value::String(s) => Ok(s),
        _ => Err(serde::de::Error::custom("expected a number")),
    }
}

impl Context<'_> {
    pub(super) fn world(&self, part: &Part) -> Result<Output> {
        let local = |n: Citation| {
            if n == 0 {
                Ok(())
            } else {
                self.source(n).map(|_| ())
            }
        };
        let listing = |id: Citation, name: &str, price: Option<&str>| {
            let s = self.source(id)?;
            require(s.page.is_some() && safe(name, 160) && contains_value(&s.text, name))?;
            if let Some(price) = price {
                require(safe(price, 64) && listed_price(&s.text, name, price)).map_err(|_| {
                    why("Leave out prices not shown next to this option on its page".into())
                })?;
            }
            Ok::<_, Error>(&s.text)
        };
        match part {
            Part::Time {
                source,
                from,
                to,
                at,
            } => {
                local(*source)?;
                return time(at, from, to);
            }
            Part::Conversion {
                source,
                value,
                from,
                to,
            } => {
                require(safe(value, 32) && safe(from, 8) && safe(to, 8))?;
                let given = |words: &str| {
                    let normalized = words
                        .to_lowercase()
                        .replace('−', "-")
                        .replace("minus ", "-")
                        .replace("moins ", "-")
                        .replace("menos ", "-");
                    contains_value(&normalized, value)
                        && (value.starts_with('-')
                            || !contains_value(&normalized, &format!("-{value}")))
                };
                if *source == 0 {
                    require(
                        given(self.request)
                            || self.sources.iter().any(|s| {
                                matches!(s.kind, CardKind::Answer(_))
                                    && s.page.is_none()
                                    && given(&s.text)
                            }),
                    )?;
                } else {
                    require(given(&self.source(*source)?.text))?;
                }
                return convert(value, from, to);
            }
            Part::Product {
                name,
                price,
                source,
                detail,
            } => {
                listing(*source, name, price.as_deref())?;
                require(maybe(detail, 512))?;
                if unsourced_amount(detail, std::slice::from_ref(self.source(*source)?), "")
                    .is_some()
                {
                    return Err(Error::Invalid);
                }
            }
            Part::Stay {
                name,
                place,
                price,
                rating,
                source,
            } => {
                let text = listing(*source, name, price.as_deref())?;
                require(
                    (place.is_empty() || (safe(place, 160) && contains_value(text, place)))
                        && rating
                            .as_ref()
                            .is_none_or(|v| safe(v, 32) && contains_value(text, v)),
                )?;
            }
            Part::Flight {
                carrier,
                from,
                to,
                depart,
                arrive,
                price,
                source,
            } => {
                let text = listing(*source, carrier, price.as_deref())?;
                require(
                    [from, to, depart, arrive]
                        .iter()
                        .all(|v| safe(v, 96) && contains_value(text, v)),
                )?;
            }
            Part::Place {
                name,
                address,
                source,
            } => {
                let text = listing(*source, name, None)?;
                require(
                    address
                        .as_ref()
                        .is_none_or(|v| safe(v, 256) && contains_value(text, v)),
                )?;
            }
            Part::DayPlan { date, events } => {
                require(date.parse::<Date>().is_ok() && (1..=48).contains(&events.len()))?;
                let mut last = None;
                for e in events {
                    local(e.source)?;
                    let parse = |s: &str| s.parse::<Time>().map_err(|_| Error::Invalid);
                    let (start, end) = (parse(&e.start)?, parse(&e.end)?);
                    require(safe(&e.title, 256) && start < end && last.is_none_or(|t| t <= start))?;
                    last = Some(end);
                }
            }
            Part::MessageDraft {
                source,
                to,
                subject,
                body,
            } => {
                local(*source)?;
                require(maybe(to, 256) && maybe(subject, 256) && safe(body, 8192))?;
            }
            _ => return Err(Error::Invalid),
        }
        Ok(Output::Static)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_times_need_one_instant_and_conversions_need_matching_dimensions() {
        let pacific = |at| time(at, "America/Los_Angeles", "Europe/Warsaw");
        assert!(pacific("2026-03-08T02:30").is_err());
        assert!(pacific("2026-11-01T01:30").is_err());
        assert!(
            matches!(pacific("2026-12-19T16:00"), Ok(Output::Time { destination, day_change:1, .. }) if destination.local=="2026-12-20 01:00")
        );
        assert!(convert("12", "mi", "kg").is_err());
        assert!(matches!(convert("68","F","C"),Ok(Output::Conversion(n)) if n=="20"));
    }
}
