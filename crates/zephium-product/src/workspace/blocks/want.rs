//! What a block wants to know that whoever put it up does not have to say:
//! how a thing looks, where a place is, what the sky does there. The app asks
//! for it, once for all the blocks that want it.

use super::*;
use zephium_core::thing::{Kind, Thing, Weather};

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Want {
    /// A thing by its name, and what tells it from others of that name.
    Thing {
        name: String,
        #[serde(default)]
        kind: Kind,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        near: String,
    },
    /// The weather of a place from one day to another.
    Weather {
        place: String,
        from: String,
        to: String,
    },
}

/// What came of it. What is still asked for is not there at all.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Got {
    Thing(Box<Thing>),
    Weather(Box<Weather>),
    /// Nobody knows of it, or nobody answered in time.
    Nothing,
}

/// Longer than any thing is called.
const NAME: usize = 120;
/// No forecast and no journey is longer.
const DAYS: usize = 16;

impl Want {
    /// It names a thing and nothing but that.
    pub fn valid(&self) -> bool {
        let named = |s: &str| safe(s, NAME) && !s.contains(['\n', '@', '/', '\\']);
        match self {
            Self::Thing { name, near, .. } => named(name) && (near.is_empty() || named(near)),
            Self::Weather { place, from, to } => {
                let days = days_between(from, to);
                named(place) && days.is_some_and(|days| days <= DAYS)
            }
        }
    }

    /// What of it would be told outside.
    pub fn told(&self) -> String {
        match self {
            Self::Thing { name, near, .. } => format!("{name} {near}").trim().to_owned(),
            Self::Weather { place, .. } => place.clone(),
        }
    }
}

pub(super) fn date(text: &str) -> Option<jiff::civil::Date> {
    text.trim().get(..10)?.parse().ok()
}

fn days_between(from: &str, to: &str) -> Option<usize> {
    let (from, to) = (date(from)?, date(to)?);
    let days = from.until(to).ok()?.get_days();
    usize::try_from(days).ok()
}

impl Made {
    pub fn wants(&self) -> Vec<Want> {
        let mut out = vec![];
        let mut add = |want: Want| {
            if want.valid() && !out.contains(&want) {
                out.push(want);
            }
        };
        match &self.what {
            What::Weather(ask) => add(Want::Weather {
                place: ask.place.clone(),
                from: ask.from.clone(),
                to: ask.to.clone(),
            }),
            What::Days(days) => {
                let mut dates = days.days.iter().filter_map(|d| date(&d.date));
                if let Some(first) = dates.next().filter(|_| !days.place.is_empty()) {
                    let last = dates.next_back().unwrap_or(first);
                    add(Want::Weather {
                        place: days.place.clone(),
                        from: first.to_string(),
                        to: last.to_string(),
                    });
                }
                let stops = days.days.iter().flat_map(|d| &d.stops);
                for stop in stops.filter(|s| s.seen) {
                    let near = match stop.near.is_empty() {
                        true => days.place.clone(),
                        false => stop.near.clone(),
                    };
                    let kind = Kind::Place;
                    let name = stop.name.clone();
                    add(Want::Thing { name, kind, near });
                }
            }
            _ => {}
        }
        for item in self.items() {
            for item in item.all() {
                add(item.wants());
            }
        }
        out
    }
}
