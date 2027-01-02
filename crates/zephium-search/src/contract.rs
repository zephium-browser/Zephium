use crate::{Error, Extra, Result};
use serde::{Deserialize, Serialize};
use url::Url;
use zephium_core::{navigation, product::bounded};
use zephium_map::PageKey;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Everything,
    Shopping,
    Companies,
    People,
    Finance,
    Research,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Web,
    Image,
    Video,
    News,
    Discussion,
    Product,
    Offer,
    Organization,
    Person,
    Paper,
    Filing,
    Series,
    Place,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Safe {
    Strict,
    #[default]
    Moderate,
    Off,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refine {
    pub price_max: Option<Money>,
    pub since: Option<String>,
    pub site: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    /// A one-time choice. Never accepted from storage or sent over the wire.
    #[serde(skip)]
    pub depth: Depth,
    /// How many of the first pages it goes on after. Only an engine is asked so.
    #[serde(skip)]
    pub after: u16,
    pub query: String,
    pub mode: Mode,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<Kind>,
    pub refine: Refine,
    pub country: String,
    pub language: String,
    pub safe: Safe,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Depth {
    #[default]
    Engine,
    Deeper,
    /// The engine, and beside it one thing of the service's.
    With(Extra),
}

impl Request {
    pub(crate) fn check_deeper(&self) -> Result<()> {
        if self.depth != Depth::Deeper {
            return Err(Error::Refused);
        }
        self.check()
    }

    pub fn new(query: impl Into<String>, mode: Mode) -> Self {
        Self {
            query: query.into(),
            mode,
            ..Default::default()
        }
    }
    pub fn check(&self) -> Result<()> {
        let locale =
            |s: &str| s.len() <= 32 && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-');
        if !bounded(&self.query, 2048)
            || self.query.chars().any(char::is_control)
            || navigation::search_query(&self.query).is_none()
            || self.parts.len() > 13
            || !locale(&self.country)
            || !locale(&self.language)
            || self.refine.price_max.as_ref().is_some_and(|p| !p.valid())
            || self
                .refine
                .since
                .as_ref()
                .is_some_and(|d| d.parse::<zephium_core::product::Date>().is_err())
            || self.refine.site.as_ref().is_some_and(|s| {
                !bounded(s, 253)
                    || !s
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
            })
        {
            return Err(Error::Invalid);
        }
        Ok(())
    }
    pub(crate) fn accepts(&self, kind: Kind) -> bool {
        self.parts.is_empty() || self.parts.contains(&kind)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Keep {
    Session,
    Always,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Picture {
    pub url: Url,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub shape: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Site {
    pub name: String,
    pub icon: Option<Url>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    pub kind: Kind,
    pub title: String,
    pub url: Url,
    pub site: Site,
    pub text: Option<String>,
    pub picture: Option<Picture>,
    pub published: Option<String>,
    pub facts: Vec<Fact>,
    #[serde(default)]
    pub about: Vec<String>,
    pub keep: Keep,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Money {
    pub amount: String,
    pub currency: String,
}

fn decimal(s: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let v = s.strip_prefix('-').unwrap_or(s);
    s.len() <= 64
        && v.split_once('.')
            .map_or_else(|| digits(v), |(i, f)| digits(i) && digits(f))
}
impl Money {
    pub fn valid(&self) -> bool {
        decimal(&self.amount)
            && self.currency.len() == 3
            && self.currency.bytes().all(|b| b.is_ascii_uppercase())
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value {
    Money(Money),
    Series { points: Vec<(String, String)> },
    Text(String),
    Number(serde_json::Number),
    Flag(bool),
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Fact {
    pub name: String,
    pub value: Value,
    pub unit: Option<String>,
    pub as_of: Option<String>,
    pub source: Option<Url>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Link {
    pub name: String,
    pub url: Url,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Related {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub why: String,
    pub picture: Option<Picture>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Entity {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub text: Option<String>,
    pub picture: Option<Picture>,
    pub facts: Vec<Fact>,
    pub links: Vec<Link>,
    pub related: Vec<Related>,
}

pub(crate) fn address(u: &Url) -> bool {
    navigation::is_allowed(u) && !navigation::is_result_endpoint(u) && PageKey::from_url(u).is_ok()
}
fn optional(s: &Option<String>, limit: usize) -> bool {
    s.as_ref().is_none_or(|s| bounded(s, limit))
}
fn picture(p: &Option<Picture>) -> bool {
    p.as_ref().is_none_or(|p| {
        address(&p.url)
            && optional(&p.shape, 64)
            && [p.width, p.height]
                .into_iter()
                .flatten()
                .all(|v| (1..=100_000).contains(&v))
    })
}
fn facts(facts: &[Fact]) -> bool {
    facts.len() <= 128
        && facts.iter().all(|f| {
            bounded(&f.name, 128)
                && optional(&f.unit, 64)
                && optional(&f.as_of, 64)
                && f.source.as_ref().is_none_or(address)
                && match &f.value {
                    Value::Text(t) => bounded(t, 4096),
                    Value::Money(p) => p.valid(),
                    Value::Series { points } => {
                        points.len() <= 4096
                            && points
                                .iter()
                                .all(|(date, v)| bounded(date, 64) && decimal(v))
                    }
                    _ => true,
                }
        })
}
impl Item {
    pub(crate) fn clean_title(&mut self) {
        self.title = crate::page_title(&self.title);
        if self.title.is_empty() {
            self.title = self.url.host_str().unwrap_or_default().to_owned();
        }
    }

    pub(crate) fn valid(&self) -> bool {
        bounded(&self.id, 256)
            && bounded(&self.title, 4096)
            && (address(&self.url) || navigation::is_result_redirect(&self.url))
            && bounded(&self.site.name, 512)
            && self.site.icon.as_ref().is_none_or(address)
            && optional(&self.text, 16384)
            && picture(&self.picture)
            && optional(&self.published, 64)
            && facts(&self.facts)
            && self.about.len() <= 32
            && self.about.iter().all(|id| bounded(id, 256))
    }
}
impl Entity {
    pub(crate) fn valid(&self) -> bool {
        bounded(&self.id, 256)
            && bounded(&self.name, 1024)
            && bounded(&self.kind, 64)
            && optional(&self.text, 16384)
            && picture(&self.picture)
            && facts(&self.facts)
            && self.links.len() <= 64
            && self
                .links
                .iter()
                .all(|l| bounded(&l.name, 256) && address(&l.url))
            && self.related.len() <= 64
            && self.related.iter().all(|r| {
                bounded(&r.id, 256)
                    && bounded(&r.kind, 64)
                    && bounded(&r.name, 1024)
                    && bounded(&r.why, 1024)
                    && picture(&r.picture)
            })
    }
}
