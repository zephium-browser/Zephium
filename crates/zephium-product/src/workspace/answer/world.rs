//! Local calculations and observations tied to the page that supplied them.
use super::*;
use jiff::civil::{Date, Time};

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Appointment {
    pub start: String,
    pub end: String,
    pub title: String,
    pub source: Citation,
}

pub use zephium_search::calculation::Clock;
fn time(at: &str, from: &str, to: &str) -> Result<Output> {
    require(safe(at, 32) && safe(from, 80) && safe(to, 80))?;
    let (origin, destination, day_change) =
        zephium_search::calculation::time(at, from, to).map_err(|s| why(s.into()))?;
    Ok(Output::Time {
        origin,
        destination,
        day_change,
    })
}
fn convert(value: &str, from: &str, to: &str) -> Result<Output> {
    zephium_search::calculation::convert(value, from, to)
        .map(Output::Conversion)
        .ok_or(Error::Invalid)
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
