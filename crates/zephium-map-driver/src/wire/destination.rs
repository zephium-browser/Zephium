use super::*;
use zephium_map::{
    destinations::{Destination, DestinationId, Kind},
    glance::{DateFact, Fact, Glance, TextSource},
    results::Link,
};

mirror!(MapKind from Kind { Page, Article, Video, Discussion, Product, Recipe, Event, Place, Software, Official });
mirror!(MapTextSource from TextSource {Description, Lead});
mirror!(MapDateFact from DateFact {Published, Starts, Updated});

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MapFact {
    Price {
        amount: String,
        currency: String,
    },
    PriceRange {
        low: String,
        high: String,
        currency: String,
    },
    Rating {
        tenths: u8,
        count: Option<u32>,
    },
    Duration {
        seconds: u32,
    },
    Date {
        which: MapDateFact,
        date: String,
    },
    Location {
        value: String,
    },
    Author {
        value: String,
    },
    InStock {
        value: bool,
    },
    Version {
        value: String,
    },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
pub struct MapGlance {
    pub title: Option<String>,
    pub site: Option<String>,
    pub text: Option<String>,
    pub text_source: MapTextSource,
    pub published: Option<String>,
    pub author: Option<String>,
    pub kind: Option<MapKind>,
    pub facts: Vec<MapFact>,
    pub picture: bool,
    pub readable: bool,
    /// The networks the page names its own profiles on; opened by the map, never addressed here.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub social: Vec<MapNetwork>,
}
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
pub struct MapDestination {
    pub id: String,
    pub rank: u8,
    pub kind: MapKind,
    pub title: String,
    pub host: String,
    pub site: String,
    pub official: bool,
    pub snippet: Option<String>,
    pub subpages: Vec<MapSub>,
}
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "ipc-types", derive(specta::Type))]
pub struct MapSub {
    pub id: String,
    pub label: String,
}

pub(crate) fn sub_id(link: &Link) -> Option<String> {
    Some(
        DestinationId::from_key(&PageKey::from_url(&link.url).ok()?)
            .as_str()
            .to_owned(),
    )
}
pub(crate) fn destination(source: &Destination) -> MapDestination {
    let host = hostname(&source.url).unwrap_or_default();
    MapDestination {
        id: source.id.as_str().to_owned(),
        rank: source.rank,
        kind: source.kind.into(),
        title: shown(&source.title).unwrap_or_else(|| host.clone()),
        site: source
            .brand
            .site
            .as_deref()
            .and_then(shown)
            .or_else(|| shown(&source.site))
            .unwrap_or_else(|| host.clone()),
        host,
        official: source.official,
        snippet: source.snippet.as_deref().and_then(shown),
        subpages: source
            .sublinks
            .iter()
            .take(zephium_map::destinations::MAX_SUBLINKS)
            .filter_map(|s| {
                Some(MapSub {
                    id: sub_id(s)?,
                    label: shown(&s.title)?,
                })
            })
            .collect(),
    }
}
impl MapFact {
    fn project(f: &Fact) -> Option<Self> {
        Some(match f {
            Fact::Price { amount, currency } => Self::Price {
                amount: amount.as_str().into(),
                currency: currency.as_str().into(),
            },
            Fact::PriceRange {
                low,
                high,
                currency,
            } => Self::PriceRange {
                low: low.as_str().into(),
                high: high.as_str().into(),
                currency: currency.as_str().into(),
            },
            Fact::Rating { tenths, count } if *tenths <= 50 => Self::Rating {
                tenths: *tenths,
                count: *count,
            },
            Fact::Duration { seconds } if (1..=48 * 3600).contains(seconds) => {
                Self::Duration { seconds: *seconds }
            }
            Fact::Date { which, date } => Self::Date {
                which: (*which).into(),
                date: date.as_str().into(),
            },
            Fact::Location(s) => Self::Location {
                value: zephium_map::shown(s, 80)?,
            },
            Fact::Author(s) => Self::Author {
                value: zephium_map::shown(s, 80)?,
            },
            Fact::InStock(v) => Self::InStock { value: *v },
            Fact::Version(s) => Self::Version {
                value: zephium_map::shown(s, 80)?,
            },
            _ => return None,
        })
    }
}
impl From<&Glance> for MapGlance {
    fn from(g: &Glance) -> Self {
        Self {
            title: g.title.as_deref().and_then(shown),
            site: g.site.as_deref().and_then(shown),
            text: g.text.as_deref().and_then(shown),
            text_source: g.text_source.into(),
            published: g.published.as_ref().map(|d| d.as_str().into()),
            author: g
                .author
                .as_deref()
                .and_then(|name| zephium_map::shown(name, 80)),
            kind: g.kind.map(Into::into),
            facts: g
                .facts
                .iter()
                .filter_map(MapFact::project)
                .take(6)
                .collect(),
            picture: g.picture.as_ref().is_some_and(crate::media::admitted),
            readable: g.readable,
            social: g
                .social
                .iter()
                .map(|profile| MapNetwork::from(profile.network))
                .take(MAX_SOCIAL)
                .collect(),
        }
    }
}

impl MapGlance {
    pub fn cached(self, at: u64) -> Option<Glance> {
        use zephium_map::glance::{Currency, Date, Decimal};
        if self.facts.len() > 6 {
            return None;
        }
        let facts = self
            .facts
            .into_iter()
            .map(|fact| {
                Some(match fact {
                    MapFact::Price { amount, currency } => Fact::Price {
                        amount: Decimal::parse(&amount)?,
                        currency: Currency::parse(&currency)?,
                    },
                    MapFact::PriceRange {
                        low,
                        high,
                        currency,
                    } if low.parse::<f64>().ok()? <= high.parse::<f64>().ok()? => {
                        Fact::PriceRange {
                            low: Decimal::parse(&low)?,
                            high: Decimal::parse(&high)?,
                            currency: Currency::parse(&currency)?,
                        }
                    }
                    MapFact::Rating { tenths, count } if tenths <= 50 => {
                        Fact::Rating { tenths, count }
                    }
                    MapFact::Duration { seconds } if (1..=48 * 3600).contains(&seconds) => {
                        Fact::Duration { seconds }
                    }
                    MapFact::Date { which, date } => Fact::Date {
                        which: which.into(),
                        date: Date::parse(&date, which.into(), at)?,
                    },
                    MapFact::Location { value } => Fact::Location(zephium_map::shown(&value, 80)?),
                    MapFact::Author { value } => Fact::Author(zephium_map::shown(&value, 80)?),
                    MapFact::Version { value } => Fact::Version(zephium_map::shown(&value, 80)?),
                    MapFact::InStock { value } => Fact::InStock(value),
                    _ => return None,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Glance {
            title: self.title.as_deref().and_then(shown),
            site: self.site.as_deref().and_then(shown),
            text: self.text.as_deref().and_then(shown),
            text_source: self.text_source.into(),
            published: match self.published {
                Some(date) => Some(Date::parse(&date, DateFact::Published, at)?),
                None => None,
            },
            author: self
                .author
                .as_deref()
                .and_then(|name| zephium_map::shown(name, 80)),
            kind: self.kind.map(Into::into),
            facts,
            icon: None,
            picture: None,
            readable: self.readable,
            social: Vec::new(),
        })
    }
}
